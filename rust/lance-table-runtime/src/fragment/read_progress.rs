// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: Copyright The Lance Authors

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock, Weak};

use futures::FutureExt;
use lance_core::Error;
use lance_encoding::decoder::{DecodeBatchSizing, estimate_bytes_per_row};
use lance_table::utils::stream::{
    MergeAccounting, ReadBatchTask, ReadBatchTaskStream, RetainedBatch,
};

use super::GenericFileReader;

/// Transfers credit between the admitted merge poll and a shared file batch.
#[doc(hidden)]
pub trait MergeTaskReservation: Send + Sync {
    fn retain(&self, owner: u64, bytes: u64) -> Arc<dyn RetainedBatch>;
    fn reclaim(&self, owner: u64, batch: &dyn RetainedBatch);
}

/// Native file allocations for one merge poll, including any compacted output slices.
#[doc(hidden)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MergeReadEstimate {
    native_bytes: u64,
    file_output_bytes: u64,
}

impl MergeReadEstimate {
    /// Replace the emitted file columns' share of the projection with the native work for this poll.
    pub fn required_bytes(self, projected_bytes: u64) -> u64 {
        self.native_bytes
            .saturating_add(projected_bytes.saturating_sub(self.file_output_bytes))
    }
}

/// Fragment-local progress for predicting the next range-read task before polling it.
pub struct RangeReadProgress {
    fragment_id: u64,
    remaining_planned_rows: AtomicU64,
    native_byte_target: bool,
    files: Vec<FileProgress>,
    // A cancelled poll may leave native tasks parked in the cursor. Only those
    // tasks keep credit; the next caller supplies its own admission reservation.
    current: Mutex<Option<Weak<dyn MergeTaskReservation>>>,
}

struct FileProgress {
    sizing: OnceLock<DecodeBatchSizing>,
    schema_width: f64,
    buffered_rows: AtomicU64,
    is_split: AtomicBool,
}

impl FileProgress {
    fn next_rows(&self, cap: u64) -> u64 {
        let buffered = self.buffered_rows.load(Ordering::Relaxed);
        if buffered > 0 {
            return buffered.min(cap);
        }
        self.sizing
            .get()
            .map_or(cap, |sizing| sizing.next_rows(cap))
    }

    fn bytes(&self, rows: u64) -> u64 {
        let width = self.sizing.get().map_or(self.schema_width, |sizing| {
            self.schema_width
                .max(sizing.feedback_bytes_per_row() as f64)
        });
        (width * rows as f64).ceil() as u64
    }
}

impl RangeReadProgress {
    pub(super) fn new(
        fragment_id: u64,
        readers: &[Box<dyn GenericFileReader>],
        native_byte_target: bool,
    ) -> Self {
        let readers = if native_byte_target || readers.len() > 1 {
            readers
        } else {
            &[]
        };
        Self {
            fragment_id,
            remaining_planned_rows: AtomicU64::default(),
            native_byte_target,
            files: readers
                .iter()
                .map(|reader| FileProgress {
                    sizing: OnceLock::new(),
                    schema_width: reader
                        .projection()
                        .fields
                        .iter()
                        .map(|f| estimate_bytes_per_row(&f.data_type()))
                        .sum::<f64>()
                        .max(1.0),
                    buffered_rows: AtomicU64::default(),
                    is_split: AtomicBool::default(),
                })
                .collect(),
            current: Mutex::default(),
        }
    }

    pub(super) fn set_planned_rows(&self, rows: u64) {
        self.remaining_planned_rows.store(rows, Ordering::Relaxed);
    }

    pub(super) fn issue(&self, task: ReadBatchTask) -> ReadBatchTask {
        let issued = u64::from(task.num_rows);
        match self.remaining_planned_rows.fetch_update(
            Ordering::Relaxed,
            Ordering::Relaxed,
            |remaining| remaining.checked_sub(issued),
        ) {
            Ok(_) => task,
            Err(remaining) => ReadBatchTask {
                num_rows: 0,
                task: futures::future::ready(Err(Error::internal(format!(
                    "fragment reader issued {issued} rows with {remaining} planned rows remaining"
                ))))
                .boxed(),
            },
        }
    }

    /// Number of selected physical rows whose tasks have yet to be issued.
    pub fn remaining_planned_rows(&self) -> u64 {
        self.remaining_planned_rows.load(Ordering::Relaxed)
    }

    /// Upper row estimate for the next merged batch, or zero after the final issued task.
    pub fn next_rows(&self, batch_size: u64) -> u64 {
        let cap = self.remaining_planned_rows().min(batch_size);
        if self.native_byte_target && self.files.iter().all(|file| file.sizing.get().is_some()) {
            self.files
                .iter()
                .map(|file| file.next_rows(cap))
                .min()
                .unwrap_or(cap)
        } else {
            cap
        }
    }

    /// Whether native file batches can require row alignment.
    pub fn is_multi_file(&self) -> bool {
        self.files.len() > 1
    }

    /// Charge each fresh native allocation and each detached slice. An aligned
    /// file already buffered by a cancelled poll transfers its existing credit.
    pub fn merge_estimate(&self, batch_size: u64, output_rows: u64) -> Option<MergeReadEstimate> {
        if !self.is_multi_file() {
            return None;
        }
        let cap = self.remaining_planned_rows().min(batch_size);
        let mut estimate = MergeReadEstimate {
            native_bytes: 0,
            file_output_bytes: 0,
        };
        for file in &self.files {
            let rows = file.next_rows(cap);
            let emitted = file.bytes(rows.min(output_rows));
            estimate.file_output_bytes = estimate.file_output_bytes.saturating_add(emitted);
            if file.buffered_rows.load(Ordering::Relaxed) == 0 {
                estimate.native_bytes = estimate.native_bytes.saturating_add(file.bytes(rows));
            }
            if rows > output_rows || file.is_split.load(Ordering::Relaxed) {
                estimate.native_bytes = estimate.native_bytes.saturating_add(emitted);
            }
        }
        Some(estimate)
    }

    /// Width of the aligned file buffers and detached slices in the issued output.
    pub fn file_output_bytes(&self, rows: u64) -> u64 {
        if self.is_multi_file() {
            self.files
                .iter()
                .map(|file| file.bytes(rows))
                .fold(0, u64::saturating_add)
        } else {
            0
        }
    }

    /// Associate newly pulled file batches with the reservation for this poll.
    pub fn begin_poll(&self, reservation: Arc<dyn MergeTaskReservation>) {
        if self.files.len() > 1 {
            *self.current.lock().unwrap_or_else(|e| e.into_inner()) =
                Some(Arc::downgrade(&reservation));
        }
    }

    pub(super) fn observe_file(
        &self,
        file: usize,
        sizing: Option<DecodeBatchSizing>,
        stream: ReadBatchTaskStream,
    ) -> ReadBatchTaskStream {
        if let Some(sizing) = sizing.filter(|_| self.native_byte_target) {
            let _ = self.files[file].sizing.set(sizing);
        }
        stream
    }
}

impl MergeAccounting for RangeReadProgress {
    fn buffered(&self, file: usize, rows: u32) -> Option<Arc<dyn RetainedBatch>> {
        let file = &self.files[file];
        file.is_split.store(false, Ordering::Relaxed);
        file.buffered_rows.store(u64::from(rows), Ordering::Relaxed);
        let current = self.current.lock().unwrap_or_else(|e| e.into_inner());
        Some(
            current
                .as_ref()?
                .upgrade()?
                .retain(self.fragment_id, file.bytes(u64::from(rows))),
        )
    }

    fn consumed(&self, file: usize, rows: u32, aligned: Option<&dyn RetainedBatch>) {
        let file = &self.files[file];
        let old = file
            .buffered_rows
            .fetch_sub(u64::from(rows), Ordering::Relaxed);
        file.is_split
            .store(old > u64::from(rows), Ordering::Relaxed);
        if let Some(batch) = aligned
            && let Some(current) = self
                .current
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .as_ref()
                .and_then(Weak::upgrade)
        {
            current.reclaim(self.fragment_id, batch);
        }
    }
}
