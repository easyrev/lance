// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: Copyright The Lance Authors

//! Budgeted delivery of sparse scan output and staging of keyed input.

use std::sync::Arc;
use std::task::Poll;

use arrow_array::RecordBatch;
use datafusion::common::runtime::SpawnedTask;
use datafusion::error::{DataFusionError, Result as DataFusionResult};
use datafusion::execution::SendableRecordBatchStream;
use futures::stream::BoxStream;
use futures::{FutureExt, Stream, StreamExt, TryStreamExt};
use lance_table_runtime::blob::MaterializedBlobBatch;

use super::{DecodeReadaheadBudget, DecodeReservation, ReservedBatch};

/// Both budgets travel with buffered constituents through concatenation and delivery.
#[derive(Default)]
pub(super) struct ConsolidationBuffer {
    batches: Vec<MaterializedBlobBatch>,
    reservations: Vec<DecodeReservation>,
    rows: usize,
    bytes: u64,
}

type ConsolidatedBatch = (MaterializedBlobBatch, Vec<DecodeReservation>);

impl ConsolidationBuffer {
    pub(super) fn fits(&self, next: &ReservedBatch, rows: usize, bytes: u64) -> bool {
        self.rows + next.0.batch().num_rows() <= rows
            && self
                .bytes
                .saturating_add(next.0.batch().get_array_memory_size() as u64)
                <= bytes
    }

    pub(super) fn push(&mut self, (batch, reservation): ReservedBatch) {
        self.rows += batch.batch().num_rows();
        self.bytes = self
            .bytes
            .saturating_add(batch.batch().get_array_memory_size() as u64);
        self.batches.push(batch);
        self.reservations.extend(reservation);
    }

    pub(super) fn finish(mut self) -> DataFusionResult<ConsolidatedBatch> {
        let Some(last) = self.batches.pop() else {
            return Err(DataFusionError::Internal(
                "empty filtered read consolidation buffer".into(),
            ));
        };
        let batch = if self.batches.is_empty() {
            last
        } else {
            let schema = last.batch().schema();
            self.batches.push(last);
            MaterializedBlobBatch::concat(&schema, self.batches)?
        };
        Ok((batch, self.reservations))
    }
}

pub(super) fn budgeted_consolidated_stream(
    mut inner: BoxStream<'static, DataFusionResult<ReservedBatch>>,
    target: usize,
    budget: Arc<DecodeReadaheadBudget>,
) -> BoxStream<'static, DataFusionResult<RecordBatch>> {
    let (tx, rx) = tokio::sync::mpsc::channel(4);
    let producer = SpawnedTask::spawn(async move {
        let mut buffer = ConsolidationBuffer::default();
        loop {
            let next = if buffer.rows == 0 {
                inner.try_next().await?
            } else {
                tokio::select! {
                    biased;
                    _ = budget.under_pressure() => {
                        if tx.send(std::mem::take(&mut buffer).finish()?).await.is_err() { break; }
                        continue;
                    }
                    next = inner.try_next() => next?,
                }
            };
            let Some(next) = next else {
                if buffer.rows > 0 {
                    let _ = tx.send(buffer.finish()?).await;
                }
                break;
            };
            if buffer.rows > 0
                && !buffer.fits(&next, target, budget.limit())
                && tx
                    .send(std::mem::take(&mut buffer).finish()?)
                    .await
                    .is_err()
            {
                break;
            }
            let holds_blob_credit = next.0.has_blob_reservation();
            buffer.push(next);
            // A blob ticket may be the only credit the next decode needs.
            if (buffer.rows >= target || buffer.bytes >= budget.limit() || holds_blob_credit)
                && tx
                    .send(std::mem::take(&mut buffer).finish()?)
                    .await
                    .is_err()
            {
                break;
            }
        }
        Ok::<(), DataFusionError>(())
    });
    futures::stream::try_unfold((rx, producer), |(mut rx, producer)| async move {
        if let Some((batch, _reservations)) = rx.recv().await {
            Ok(Some((batch.into_batch(), (rx, producer))))
        } else {
            producer
                .await
                .map_err(|err| DataFusionError::External(Box::new(err)))??;
            Ok(None)
        }
    })
    .boxed()
}

type KeyedInputBatch = (RecordBatch, Option<DecodeReservation>);

/// Admit before each synchronous child poll. A pending child keeps its waker
/// but immediately gives up its staging permit, allowing a channel-coupled
/// partition to supply the missing input. Only the single-partition row-based
/// path coalesces more than one input under a gather's probe.
pub(super) fn stage_keyed_input(
    input: SendableRecordBatchStream,
    budget: Arc<DecodeReadaheadBudget>,
    row_cap: usize,
) -> impl Stream<Item = DataFusionResult<KeyedInputBatch>> {
    let mut input = input.fuse();
    let mut pending: Option<(RecordBatch, DecodeReservation)> = None;
    let mut waiting = None;
    futures::stream::poll_fn(move |cx| {
        if input.is_done() && pending.is_none() && waiting.is_none() {
            return Poll::Ready(None);
        }
        let acquire = waiting.get_or_insert_with(|| {
            let budget = budget.clone();
            let pending = pending.take();
            async move {
                if let Some((batch, permit)) = pending {
                    permit.begin_keyed_group(&batch).await;
                    (Some(batch), permit)
                } else {
                    (None, budget.acquire_keyed_input().await)
                }
            }
            .boxed()
        });
        let (staged, mut permit) = std::task::ready!(acquire.poll_unpin(cx));
        waiting = None;
        let mut already_admitted = staged.is_some();
        let mut next = staged.map_or_else(
            || input.poll_next_unpin(cx),
            |batch| Poll::Ready(Some(Ok(batch))),
        );
        let mut batches = Vec::new();
        let mut reservations = Vec::new();
        let mut bytes = 0u64;
        let mut rows = 0usize;
        loop {
            match next {
                Poll::Ready(Some(Ok(batch))) if batch.num_rows() > 0 => {
                    let admitted = std::mem::take(&mut already_admitted);
                    let size = permit.estimate_staged_input(&batch);
                    let group_full = rows != 0
                        && (rows + batch.num_rows() > row_cap
                            || bytes.saturating_add(size) > budget.limit());
                    if group_full || (!admitted && !permit.try_charge_staged_input(size)) {
                        permit.park_keyed_input(batch.get_array_memory_size() as u64);
                        pending = Some((batch, permit));
                        if rows == 0 {
                            cx.waker().wake_by_ref();
                            return Poll::Pending;
                        }
                        break;
                    }
                    if rows == 0 && (batch.num_rows() >= row_cap || size >= budget.limit()) {
                        return Poll::Ready(Some(Ok((batch, Some(permit)))));
                    }
                    bytes = bytes.saturating_add(size);
                    rows += batch.num_rows();
                    batches.push(batch);
                    reservations.push(permit);
                    if bytes >= budget.limit() || rows >= row_cap {
                        break;
                    }
                }
                Poll::Ready(Some(Ok(empty))) if batches.is_empty() => {
                    return Poll::Ready(Some(Ok((empty, None))));
                }
                Poll::Ready(Some(Ok(_))) => drop(permit),
                Poll::Ready(Some(Err(err))) => return Poll::Ready(Some(Err(err))),
                Poll::Pending if batches.is_empty() => return Poll::Pending,
                Poll::Ready(None) if batches.is_empty() => return Poll::Ready(None),
                _ => break,
            }
            let Some(extra) = budget.try_extend_keyed_group() else {
                break;
            };
            permit = extra;
            next = input.poll_next_unpin(cx);
        }
        let mut batches = batches.into_iter();
        let Some(first) = batches.next() else {
            return Poll::Ready(None);
        };
        let merged = if batches.len() == 0 {
            Ok(first)
        } else {
            arrow::compute::concat_batches(
                &first.schema(),
                std::iter::once(&first).chain(batches.as_slice()),
            )
            .map_err(Into::into)
        };
        Poll::Ready(Some(merged.map(|batch| {
            let mut reservations = reservations.into_iter();
            let reservation = reservations.next();
            if let Some(permit) = &reservation
                && !reservations.as_slice().is_empty()
            {
                permit.stage_rows(
                    batch.num_rows() as u64,
                    batch.get_array_memory_size() as u64,
                    reservations.as_slice(),
                );
            }
            (batch, reservation)
        })))
    })
}
