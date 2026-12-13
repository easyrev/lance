// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: Copyright The Lance Authors

use std::ops::Range;

use arrow_array::{Array, GenericListArray, OffsetSizeTrait, cast::AsArray};
use arrow_schema::DataType;

// Keep the usual accumulation and encoding choices for batches of many small
// lists. As for wide binary values, only target payloads above 32 KiB per row.
const MIN_AVERAGE_ROW_BYTES: u64 = 32 * 1024;

// Polling a few independent encodes at once preserves page-level parallelism.
// Cap the input represented by one group at four page targets, except for a
// single larger row, which always runs on its own.
const MAX_SLICES_PER_GROUP: usize = 4;

#[derive(Debug, PartialEq, Eq)]
pub(super) struct Slice {
    pub rows: Range<usize>,
    oversized: bool,
}

pub(super) fn groups(slices: &[Slice]) -> impl Iterator<Item = &[Slice]> {
    slices
        .chunk_by(|a, b| !a.oversized && !b.oversized)
        .flat_map(|run| run.chunks(MAX_SLICES_PER_GROUP))
}

/// Plan before descending into the child encoder: by the time a primitive page
/// is planned its repetition and definition levels have already been allocated.
pub(super) fn slices(array: &dyn Array, target: u64) -> Option<Vec<Slice>> {
    if target == 0 || array.len() < 2 {
        return None;
    }
    match array.data_type() {
        DataType::List(_) => plan(array.as_list::<i32>(), target),
        DataType::LargeList(_) => plan(array.as_list::<i64>(), target),
        _ => None,
    }
}

fn plan<O: OffsetSizeTrait>(list: &GenericListArray<O>, target: u64) -> Option<Vec<Slice>> {
    let width = list.values().data_type().primitive_width()? as u64;
    let offsets = list.value_offsets();
    // A slice can reference the entire parent values buffer. Only charge the
    // visible span, then exclude any garbage hidden by null list slots.
    let span = (offsets[list.len()] - offsets[0]).as_usize() as u64;
    let minimum = target.max(MIN_AVERAGE_ROW_BYTES.saturating_mul(list.len() as u64));
    if span.saturating_mul(width) <= minimum {
        return None;
    }
    let mut slices = Vec::new();
    let mut start = 0;
    let mut bytes = 0_u64;
    let mut total = 0_u64;
    for (row, pair) in offsets.windows(2).enumerate() {
        if list.is_null(row) {
            continue;
        }
        let size = ((pair[1] - pair[0]).as_usize() as u64).saturating_mul(width);
        if size != 0 && bytes != 0 && bytes.saturating_add(size) > target {
            slices.push(Slice {
                rows: start..row,
                oversized: bytes > target,
            });
            start = row;
            bytes = 0;
        }
        bytes = bytes.saturating_add(size);
        total = total.saturating_add(size);
    }
    if slices.is_empty() || total <= minimum {
        return None;
    }
    slices.push(Slice {
        rows: start..list.len(),
        oversized: bytes > target,
    });
    Some(slices)
}

#[cfg(test)]
mod tests {
    use super::*;
    use arrow_array::{Int16Array, ListArray};
    use arrow_buffer::{NullBuffer, OffsetBuffer};
    use arrow_schema::Field;
    use std::sync::Arc;

    #[test]
    fn wide_list_limits_parallelism_and_isolates_oversized_rows() {
        let width = 32 * 1024;
        let mut lengths = [width; 13];
        lengths[6] = 5 * width;
        lengths[7] = 2 * width;
        let array = ListArray::new(
            Arc::new(Field::new("item", DataType::Int16, true)),
            OffsetBuffer::from_lengths(lengths),
            Arc::new(Int16Array::from(vec![0; lengths.iter().sum()])),
            None,
        );
        let plan = slices(&array, 2 * width as u64).unwrap();
        assert_eq!(
            groups(&plan).map(<[_]>::len).collect::<Vec<_>>(),
            [4, 2, 1, 1, 4, 1]
        );
        assert_eq!(
            plan.into_iter().flat_map(|s| s.rows).collect::<Vec<_>>(),
            (0..13).collect::<Vec<_>>()
        );
    }

    #[test]
    fn wide_list_charges_only_visible_values() {
        let width = 32 * 1024;
        let lengths = [1, width, width, width * 4, width, width, 8, 0];
        let values = Int16Array::from(vec![0; lengths.iter().sum()]);
        let array = ListArray::new(
            Arc::new(Field::new("item", DataType::Int16, true)),
            OffsetBuffer::from_lengths(lengths),
            Arc::new(values),
            Some(NullBuffer::from(vec![
                true, true, true, false, true, true, true, true,
            ])),
        );
        let target = 128 * 1024;
        let planned = slices(&array.slice(1, 5), target).unwrap();
        assert_eq!(
            planned.into_iter().map(|s| s.rows).collect::<Vec<_>>(),
            [0..3, 3..5]
        );
        assert!(slices(&array.slice(1, 3), target).is_none());
        assert!(slices(&array.slice(6, 2), 8).is_none());
        assert!(slices(&array.slice(1, 1), 8).is_none());
        assert!(slices(&array, 0).is_none());
    }
}
