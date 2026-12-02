// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: Copyright The Lance Authors

//! Byte-bounded admission control for concurrent batch decode readahead.
//!
//! `batch_readahead` bounds the number of in-flight decode tasks, not the
//! decoded memory those tasks hold simultaneously. For wide projections (for
//! example 180 KiB strings or large binary columns) on high-core hosts,
//! saturating a row-count readahead queue can accumulate many gigabytes of
//! live decoded Arrow buffers and retained compressed inputs before the first
//! batch reaches the consumer.
//!
//! [`DecodeReadaheadBudget`] pairs with `batch_readahead` the same way
//! `batch_size_bytes` pairs with `batch_size`: admission proceeds only while
//! both limits allow another batch, while always permitting at least one
//! oversized batch when no other batch is reserved so reads can never
//! deadlock.

use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use lance_table_runtime::fragment::read_defaults::parse_env_var;
use tokio::sync::Notify;

use arrow_array::RecordBatch;
use arrow_schema::{Schema as ArrowSchema, SchemaRef};
use lance_core::datatypes::Schema as LanceSchema;
use lance_encoding::decoder::estimate_bytes_per_row as decoder_estimate_bytes_per_row;
use lance_table::utils::stream::RetainedBatch;
use lance_table_runtime::fragment::{MergeReadEstimate, MergeTaskReservation};
use std::collections::{HashMap, HashSet};

use super::column_width::{self, MeasuredWidths};
use super::utils::{estimated_bytes_per_row, schema_fixes_width};
use crate::Dataset;

/// Environment variable overriding the default decode readahead byte budget.
///
/// Setting `0` disables byte-bounded decode admission and restores purely
/// batch-count-bounded `batch_readahead`.
const ENV_DECODE_READAHEAD_BYTES: &str = "LANCE_DECODE_READAHEAD_BYTES";

/// Default maximum decoded Arrow bytes reserved simultaneously across
/// in-flight and buffered-for-delivery batches in a scan (1 GiB).
///
/// Chosen from a 780-trial Linux sweep of scan throughput and memory use.
const DEFAULT_DECODE_READAHEAD_BYTES: u64 = 1024 * 1024 * 1024;

/// Resolve the active decode readahead byte limit for a scan.
///
/// Precedence: explicit scan option → `LANCE_DECODE_READAHEAD_BYTES` env var →
/// [`DEFAULT_DECODE_READAHEAD_BYTES`]. A resolved value of `0` disables the
/// budget (`None`).
pub(super) fn resolve_decode_readahead_bytes(explicit: Option<u64>) -> Option<u64> {
    let raw = explicit
        .or_else(|| {
            parse_env_var::<u64>(
                ENV_DECODE_READAHEAD_BYTES,
                &DEFAULT_DECODE_READAHEAD_BYTES.to_string(),
            )
        })
        .unwrap_or(DEFAULT_DECODE_READAHEAD_BYTES);
    (raw > 0).then_some(raw)
}

pub(super) fn decode_projection_spec(
    read_arrow: &ArrowSchema,
    dataset_schema: &LanceSchema,
    measured_widths: &MeasuredWidths,
) -> DecodeProjectionSpec {
    let needs_cold_start_probe = read_arrow.fields().iter().any(|field| {
        !schema_fixes_width(field.data_type()) && measured_widths.get(field).is_none()
    });
    let initial_bytes_per_row =
        estimated_bytes_per_row(read_arrow, dataset_schema, measured_widths).unwrap_or_else(|| {
            // Planner statistics intentionally omit blob payloads and unmeasured
            // dictionaries. Admission still needs the measured widths of their siblings.
            read_arrow
                .fields()
                .iter()
                .map(|field| {
                    measured_widths
                        .get(field)
                        .filter(|_| !schema_fixes_width(field.data_type()))
                        .unwrap_or_else(|| decoder_estimate_bytes_per_row(field.data_type()))
                })
                .sum::<f64>()
        });
    DecodeProjectionSpec {
        needs_cold_start_probe,
        initial_bytes_per_row,
    }
}

pub(super) async fn resolve_missing_measured_widths(
    dataset: &Dataset,
    existing: &MeasuredWidths,
    schemas: &[SchemaRef],
) -> MeasuredWidths {
    let mut resolved = existing.clone();
    let mut missing_fields = Vec::new();
    let mut seen = HashSet::new();
    for schema in schemas {
        for field in schema.fields() {
            if !schema_fixes_width(field.data_type())
                && resolved.get(field).is_none()
                && seen.insert((field.name(), field.data_type()))
            {
                missing_fields.push(field.as_ref());
            }
        }
    }
    if !missing_fields.is_empty() {
        let fetched = column_width::resolve(
            &dataset.table_state.metadata_cache,
            dataset.manifest().version,
            dataset.table_state.manifest_location.e_tag.as_deref(),
            missing_fields.into_iter(),
        )
        .await;
        resolved.merge(&fetched);
    }
    resolved
}

/// Identifies a single decode task's physical projection and upper bound on
/// rows it can produce.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct TaskAdmissionSpec {
    pub(super) projection_id: usize,
    pub(super) max_rows: u64,
    pub(super) fragment_id: Option<u64>,
    pub(super) merge: Option<MergeReadEstimate>,
}

impl TaskAdmissionSpec {
    pub(super) const fn new(projection_id: usize, max_rows: u64) -> Self {
        Self {
            projection_id,
            max_rows,
            fragment_id: None,
            merge: None,
        }
    }
}

/// Static width characteristics for one distinct physical read projection
/// within a scan.
#[derive(Debug, Clone, Copy)]
pub(super) struct DecodeProjectionSpec {
    /// An unmeasured variable-width projection must finish one non-empty
    /// decode before opening full concurrency.
    pub(super) needs_cold_start_probe: bool,
    /// Best known decoded Arrow bytes per row (exact for fixed-width columns,
    /// cached `MeasuredWidths` when available, else schema seed).
    pub(super) initial_bytes_per_row: f64,
}

#[derive(Debug, Clone)]
pub(super) struct DecodeBudgetConfig {
    pub(super) limit: u64,
    pub(super) projections: Vec<DecodeProjectionSpec>,
}

#[derive(Debug, PartialEq, Eq)]
enum Probe {
    Needed,
    Running,
    Done,
}

#[derive(Debug)]
struct ProjectionState {
    probe: Probe,
    observed_retained_bytes_per_row: u64,
}

#[derive(Debug)]
struct DecodeBudgetState {
    // Reconciliation may grow several independent reservations above the limit.
    active_reserved: u128,
    active_tasks: usize,
    parked_input_reserved: u128,
    staging_input: bool,
    merge_retained: HashMap<u64, u128>,
    projections: Vec<ProjectionState>,
    version: u64,
    has_waiters: bool,
    #[cfg(test)]
    peak_reserved: u128,
}

impl DecodeBudgetState {
    fn total_reserved(&self) -> u128 {
        self.active_reserved
            + self.parked_input_reserved
            + self.merge_retained.values().sum::<u128>()
    }

    fn fits(&self, bytes: u64, current: u64, owner: Option<u64>, limit: u64) -> bool {
        let active = self.active_reserved - u128::from(current);
        (active == 0
            && self.active_tasks <= usize::from(current != 0)
            && self.parked_input_reserved == 0
            && (self.merge_retained.is_empty()
                || owner.is_some_and(|id| self.merge_retained.contains_key(&id))))
            || self.total_reserved() - u128::from(current) + u128::from(bytes) <= u128::from(limit)
    }

    fn fits_parked_upgrade(&self, bytes: u64, current: u64, limit: u64) -> bool {
        (self.active_reserved == 0 && self.active_tasks == 0 && self.merge_retained.is_empty())
            || self.total_reserved() - u128::from(current) + u128::from(bytes) <= u128::from(limit)
    }

    fn record_peak(&mut self) {
        #[cfg(test)]
        {
            self.peak_reserved = self.peak_reserved.max(self.total_reserved());
        }
    }

    fn resize_retained(&mut self, owner: u64, old: u64, new: u64) {
        let bytes = self.merge_retained.entry(owner).or_default();
        *bytes = *bytes - u128::from(old) + u128::from(new);
        if *bytes == 0 {
            self.merge_retained.remove(&owner);
        }
        self.record_peak();
    }
}

/// Shared scan-wide byte budget governing how many decoded batch bytes may be
/// simultaneously in flight (decoding or buffered in ordered delivery queues).
///
/// Admission is non-FIFO so an unpolled partition or speculative prefetch
/// cannot wedge another partition when bytes are free. Within each ordered
/// single-partition stream, callers acquire sequentially before entering
/// `try_buffered`, so head-of-line deadlock cannot occur.
#[derive(Debug)]
pub(super) struct DecodeReadaheadBudget {
    limit: u64,
    projections: Vec<DecodeProjectionSpec>,
    state: Mutex<DecodeBudgetState>,
    notify: Notify,
    waiters: AtomicUsize,
    pressure: Notify,
}

impl DecodeReadaheadBudget {
    pub(super) fn new(config: DecodeBudgetConfig) -> Arc<Self> {
        let projection_states = config
            .projections
            .iter()
            .map(|spec| ProjectionState {
                probe: if spec.needs_cold_start_probe {
                    Probe::Needed
                } else {
                    Probe::Done
                },
                observed_retained_bytes_per_row: 0,
            })
            .collect();

        Arc::new(Self {
            limit: config.limit,
            projections: config.projections,
            state: Mutex::new(DecodeBudgetState {
                active_reserved: 0,
                active_tasks: 0,
                parked_input_reserved: 0,
                staging_input: false,
                merge_retained: HashMap::new(),
                projections: projection_states,
                version: 0,
                has_waiters: false,
                #[cfg(test)]
                peak_reserved: 0,
            }),
            notify: Notify::new(),
            waiters: AtomicUsize::default(),
            pressure: Notify::new(),
        })
    }

    fn estimate_task_bytes(&self, state: &DecodeBudgetState, spec: TaskAdmissionSpec) -> u64 {
        let proj_spec = &self.projections[spec.projection_id];
        let proj_state = &state.projections[spec.projection_id];
        let max_rows = spec.max_rows.max(1);
        let observed = proj_state.observed_retained_bytes_per_row;
        let width = if observed > 0 {
            observed as f64
        } else {
            proj_spec.initial_bytes_per_row
        };
        let projected = ((width * max_rows as f64).ceil() as u64).max(1);
        spec.merge
            .map_or(projected, |merge| merge.required_bytes(projected).max(1))
    }

    fn try_acquire_locked(
        self: &Arc<Self>,
        state: &mut DecodeBudgetState,
        spec: TaskAdmissionSpec,
        extending_group: bool,
        staging_input: bool,
        allow_parked: bool,
    ) -> Option<DecodeReservation> {
        let bytes = self.estimate_task_bytes(state, spec);
        let fits = if allow_parked {
            state.fits_parked_upgrade(bytes, 0, self.limit)
        } else {
            state.fits(bytes, 0, spec.fragment_id, self.limit)
        };
        if (staging_input && state.staging_input) || !fits {
            return None;
        }

        let proj = &mut state.projections[spec.projection_id];
        let is_probe = match proj.probe {
            _ if extending_group => false,
            Probe::Running => return None,
            Probe::Needed => {
                proj.probe = Probe::Running;
                true
            }
            Probe::Done => false,
        };

        let bytes = if staging_input {
            state.staging_input = true;
            1
        } else {
            bytes
        };
        state.active_tasks += 1;
        state.active_reserved += u128::from(bytes);
        state.record_peak();

        Some(DecodeReservation {
            observed_retained_bytes_per_row: None,
            guard: Arc::new(ReservationGuard {
                budget: Arc::clone(self),
                projection_id: spec.projection_id,
                bytes: AtomicU64::new(bytes),
                is_probe: AtomicBool::new(is_probe),
                is_task: AtomicBool::new(true),
                staging_input: AtomicBool::new(staging_input),
                parked_input: AtomicBool::new(false),
            }),
        })
    }

    fn wake_waiters(&self, mut state: std::sync::MutexGuard<'_, DecodeBudgetState>) {
        state.version = state.version.wrapping_add(1);
        let should_wake = std::mem::take(&mut state.has_waiters);
        drop(state);
        if should_wake {
            self.notify.notify_waiters();
        }
    }

    /// Wait until a state change advances the budget past `seen_version`.
    ///
    /// Cancellation-safe: dropping the returned future before completion holds
    /// no state and cannot block any other waiter.
    pub(super) async fn wait_for_change(&self, seen_version: u64) {
        let notified = self.notify.notified();
        tokio::pin!(notified);
        notified.as_mut().enable();
        {
            let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
            if state.version != seen_version {
                return;
            }
            state.has_waiters = true;
        }
        self.waiters.fetch_add(1, Ordering::Release);
        let _waiting = WaitingForCredit(self);
        self.pressure.notify_waiters();
        notified.await;
    }

    /// Acquire a byte reservation before polling the next decode task.
    ///
    /// Cancellation-safe: dropping the returned future before completion holds
    /// no state and cannot block any other waiter.
    #[cfg(test)]
    pub(super) async fn acquire(self: &Arc<Self>, spec: TaskAdmissionSpec) -> DecodeReservation {
        loop {
            match self.try_acquire_or_version(spec) {
                Ok(permit) => return permit,
                Err(version) => self.wait_for_change(version).await,
            }
        }
    }

    pub(super) async fn acquire_keyed_input(self: &Arc<Self>) -> DecodeReservation {
        loop {
            let version = {
                let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
                if let Some(permit) = self.try_acquire_locked(
                    &mut state,
                    TaskAdmissionSpec::new(0, 1),
                    false,
                    true,
                    false,
                ) {
                    return permit;
                }
                state.version
            };
            self.wait_for_change(version).await;
        }
    }

    /// Acquire credit for a remaining keyed-batch suffix without blocking on
    /// parked lookahead inputs when no active tasks are running.
    pub(super) async fn acquire_keyed_suffix(
        self: &Arc<Self>,
        spec: TaskAdmissionSpec,
    ) -> DecodeReservation {
        loop {
            let version = {
                let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
                if let Some(permit) = self.try_acquire_locked(&mut state, spec, false, false, true)
                {
                    return permit;
                }
                state.version
            };
            self.wait_for_change(version).await;
        }
    }

    pub(super) fn try_acquire_or_version(
        self: &Arc<Self>,
        spec: TaskAdmissionSpec,
    ) -> Result<DecodeReservation, u64> {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        self.try_acquire_locked(&mut state, spec, false, false, false)
            .ok_or(state.version)
    }

    pub(super) fn cursor_advanced(&self) {
        let state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        self.wake_waiters(state);
    }

    /// Additional ready inputs can join the current gather's cold probe.
    /// When credit is exhausted the caller flushes its admitted group.
    pub(super) fn try_extend_keyed_group(self: &Arc<Self>) -> Option<DecodeReservation> {
        let mut state = self.state.lock().unwrap_or_else(|err| err.into_inner());
        self.try_acquire_locked(&mut state, TaskAdmissionSpec::new(0, 1), true, true, false)
    }

    pub(super) fn limit(&self) -> u64 {
        self.limit
    }

    /// A coalescer holding credit must be able to flush even when the next
    /// decode is oversized and cannot start until the buffered output is delivered.
    pub(super) async fn under_pressure(&self) {
        loop {
            let notified = self.pressure.notified();
            tokio::pin!(notified);
            notified.as_mut().enable();
            if self.waiters.load(Ordering::Acquire) != 0 {
                return;
            }
            notified.await;
        }
    }

    #[cfg(test)]
    pub(super) fn peak_reserved_bytes(&self) -> u64 {
        self.state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .peak_reserved
            .try_into()
            .unwrap()
    }

    #[cfg(test)]
    pub(super) fn reserved_bytes(&self) -> u64 {
        self.state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .total_reserved()
            .try_into()
            .unwrap()
    }

    #[cfg(test)]
    pub(super) fn needs_cold_start_probe(&self, projection_id: usize) -> bool {
        self.projections
            .get(projection_id)
            .is_some_and(|spec| spec.needs_cold_start_probe)
    }

    #[cfg(test)]
    pub(super) fn is_cold_start_done(&self, projection_id: usize) -> bool {
        self.state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .projections
            .get(projection_id)
            .is_some_and(|state| state.probe == Probe::Done)
    }

    pub(super) fn estimated_bytes(&self, spec: TaskAdmissionSpec) -> u64 {
        let state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        self.estimate_task_bytes(&state, spec)
    }
}

struct WaitingForCredit<'a>(&'a DecodeReadaheadBudget);

impl Drop for WaitingForCredit<'_> {
    fn drop(&mut self) {
        self.0.waiters.fetch_sub(1, Ordering::Relaxed);
    }
}

/// Shared drop guard keeping a decode reservation alive until both the outer
/// stream task and any detached native decode worker have dropped.
#[derive(Debug)]
pub(super) struct ReservationGuard {
    budget: Arc<DecodeReadaheadBudget>,
    projection_id: usize,
    bytes: AtomicU64,
    is_probe: AtomicBool,
    is_task: AtomicBool,
    staging_input: AtomicBool,
    parked_input: AtomicBool,
}

impl Drop for ReservationGuard {
    fn drop(&mut self) {
        let bytes = *self.bytes.get_mut();
        let is_probe = *self.is_probe.get_mut();
        let is_task = *self.is_task.get_mut();
        let staging = *self.staging_input.get_mut();
        let parked = *self.parked_input.get_mut();
        if bytes == 0 && !is_probe && !is_task && !staging && !parked {
            return;
        }
        let mut state = self.budget.state.lock().unwrap_or_else(|e| e.into_inner());
        if parked {
            state.parked_input_reserved -= u128::from(bytes);
        } else {
            state.active_reserved -= u128::from(bytes);
            if is_task {
                state.active_tasks -= 1;
            }
        }
        if staging {
            state.staging_input = false;
        }
        if is_probe {
            // Release the probe lock so a successor can probe if this task
            // errored or was cancelled before finishing decode.
            state.projections[self.projection_id].probe = Probe::Needed;
        }
        self.budget.wake_waiters(state);
    }
}

/// Native buffers outlive an individual merge poll when sibling files have
/// different batch boundaries. The fragment owning them can drain them on an idle budget.
struct NativeBatchReservation {
    budget: Arc<DecodeReadaheadBudget>,
    fragment_id: u64,
    bytes: AtomicU64,
}

impl RetainedBatch for NativeBatchReservation {
    fn resize(&self, bytes: u64) {
        let mut state = self.budget.state.lock().unwrap_or_else(|e| e.into_inner());
        let old = self.bytes.swap(bytes, Ordering::Relaxed);
        state.resize_retained(self.fragment_id, old, bytes);
        if bytes < old {
            self.budget.wake_waiters(state);
        }
    }

    fn take_bytes(&self) -> u64 {
        self.bytes.swap(0, Ordering::Relaxed)
    }
}

impl Drop for NativeBatchReservation {
    fn drop(&mut self) {
        if *self.bytes.get_mut() != 0 {
            self.resize(0);
        }
    }
}

impl MergeTaskReservation for ReservationGuard {
    fn retain(&self, owner: u64, bytes: u64) -> Arc<dyn RetainedBatch> {
        let mut state = self.budget.state.lock().unwrap_or_else(|e| e.into_inner());
        let current = self.bytes.load(Ordering::Relaxed);
        // The admitted task stays active even if all its bytes move into the cursor.
        let transfer = bytes.min(current);
        self.bytes.store(current - transfer, Ordering::Relaxed);
        state.active_reserved -= u128::from(transfer);
        state.resize_retained(owner, 0, bytes);
        Arc::new(NativeBatchReservation {
            budget: self.budget.clone(),
            fragment_id: owner,
            bytes: AtomicU64::new(bytes),
        })
    }

    fn reclaim(&self, owner: u64, batch: &dyn RetainedBatch) {
        let mut state = self.budget.state.lock().unwrap_or_else(|e| e.into_inner());
        let bytes = batch.take_bytes();
        state.resize_retained(owner, bytes, 0);
        let current = self.bytes.load(Ordering::Relaxed);
        let new = current.saturating_add(bytes);
        self.bytes.store(new, Ordering::Relaxed);
        state.active_reserved += u128::from(new - current);
    }
}

/// RAII byte reservation held from before pulling a decode task until its
/// decoded Arrow batch(es) leave the readahead buffer for downstream
/// consumption.
#[derive(Debug)]
pub(super) struct DecodeReservation {
    guard: Arc<ReservationGuard>,
    observed_retained_bytes_per_row: Option<u64>,
}

impl DecodeReservation {
    /// Clone a keep-alive handle for a detached native decode worker so
    /// dropping the outer partition future mid-decode does not refund the
    /// reservation before the worker releases its decoded buffers.
    pub(super) fn hold(&self) -> Arc<ReservationGuard> {
        Arc::clone(&self.guard)
    }

    fn staged_bytes(&self, state: &DecodeBudgetState, rows: u64, input_bytes: u64) -> u64 {
        let budget = &self.guard.budget;
        let spec = TaskAdmissionSpec::new(self.guard.projection_id, rows);
        let estimate = budget.estimate_task_bytes(state, spec);
        let fetched = budget.projections[spec.projection_id].initial_bytes_per_row * rows as f64;
        estimate.max(input_bytes.saturating_add(fetched.ceil() as u64))
    }

    pub(super) fn estimate_staged_input(&self, batch: &RecordBatch) -> u64 {
        let state = self
            .guard
            .budget
            .state
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        self.staged_bytes(
            &state,
            batch.num_rows() as u64,
            batch.get_array_memory_size() as u64,
        )
    }

    fn finish_staging(&self, state: &mut DecodeBudgetState) -> bool {
        if self.guard.staging_input.swap(false, Ordering::Release) {
            state.staging_input = false;
            true
        } else {
            false
        }
    }

    pub(super) fn try_charge_staged_input(&self, bytes: u64) -> bool {
        let budget = &self.guard.budget;
        let mut state = budget.state.lock().unwrap_or_else(|e| e.into_inner());
        if !state.fits(
            bytes,
            self.guard.bytes.load(Ordering::Relaxed),
            None,
            budget.limit,
        ) {
            return false;
        }
        let freed_staging = self.finish_staging(&mut state);
        let freed_bytes = self.resize_locked(&mut state, bytes, &[]);
        if freed_staging || freed_bytes {
            budget.wake_waiters(state);
        }
        true
    }

    pub(super) fn park_keyed_input(&self, bytes: u64) {
        let mut state = self
            .guard
            .budget
            .state
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if self.guard.is_probe.swap(false, Ordering::Relaxed) {
            state.projections[self.guard.projection_id].probe = Probe::Needed;
        }
        if self.guard.staging_input.swap(false, Ordering::Release) {
            state.staging_input = false;
        }
        let old = self.guard.bytes.swap(bytes, Ordering::AcqRel);
        if self.guard.parked_input.swap(true, Ordering::AcqRel) {
            state.parked_input_reserved =
                state.parked_input_reserved - u128::from(old) + u128::from(bytes);
        } else {
            state.active_reserved -= u128::from(old);
            if self.guard.is_task.load(Ordering::Acquire) {
                state.active_tasks -= 1;
            }
            state.parked_input_reserved += u128::from(bytes);
        }
        state.record_peak();
        self.guard.budget.wake_waiters(state);
    }

    /// Upgrade the parked input and claim the next probe in one admission decision.
    pub(super) async fn begin_keyed_group(&self, batch: &RecordBatch) {
        let budget = &self.guard.budget;
        let input_bytes = batch.get_array_memory_size() as u64;
        loop {
            let version = {
                let mut state = budget.state.lock().unwrap_or_else(|err| err.into_inner());
                let bytes = self.staged_bytes(&state, batch.num_rows() as u64, input_bytes);
                let current = self.guard.bytes.load(Ordering::Relaxed);
                let parked = self.guard.parked_input.load(Ordering::Acquire);
                let fits = if parked {
                    state.fits_parked_upgrade(bytes, current, budget.limit)
                } else {
                    state.fits(bytes, current, None, budget.limit)
                };
                if fits {
                    let proj = &mut state.projections[self.guard.projection_id];
                    if proj.probe != Probe::Running {
                        if proj.probe == Probe::Needed {
                            proj.probe = Probe::Running;
                            self.guard.is_probe.store(true, Ordering::Release);
                        }
                        let freed_staging = self.finish_staging(&mut state);
                        let freed_bytes = if parked {
                            self.guard.parked_input.store(false, Ordering::Release);
                            let old = self.guard.bytes.swap(bytes, Ordering::AcqRel);
                            state.parked_input_reserved -= u128::from(old);
                            state.active_reserved += u128::from(bytes);
                            if self.guard.is_task.load(Ordering::Acquire) {
                                state.active_tasks += 1;
                            }
                            state.record_peak();
                            bytes < old
                        } else {
                            self.resize_locked(&mut state, bytes, &[])
                        };
                        if freed_staging || freed_bytes {
                            budget.wake_waiters(state);
                        }
                        return;
                    }
                }
                state.version
            };
            budget.wait_for_change(version).await;
        }
    }

    pub(super) fn stage_rows(&self, rows: u64, input_bytes: u64, coalesced: &[Self]) {
        let mut state = self
            .guard
            .budget
            .state
            .lock()
            .unwrap_or_else(|err| err.into_inner());
        let bytes = self.staged_bytes(&state, rows, input_bytes);
        if self.resize_locked(&mut state, bytes, coalesced) {
            self.guard.budget.wake_waiters(state);
        }
    }

    pub(super) fn reconcile_file_rows(&self, rows: u64, file_bytes: u64) {
        let budget = &self.guard.budget;
        let mut state = budget.state.lock().unwrap_or_else(|err| err.into_inner());
        let projected = budget.estimate_task_bytes(
            &state,
            TaskAdmissionSpec::new(self.guard.projection_id, rows),
        );
        if self.resize_locked(&mut state, projected.max(file_bytes), &[]) {
            budget.wake_waiters(state);
        }
    }

    fn resize_locked(&self, state: &mut DecodeBudgetState, bytes: u64, coalesced: &[Self]) -> bool {
        // Coalescing transfers all constituent charges in the same critical
        // section, so another gather cannot claim their bytes mid-transfer.
        let old = u128::from(self.guard.bytes.swap(bytes, Ordering::AcqRel))
            + coalesced
                .iter()
                .map(|reservation| u128::from(reservation.guard.bytes.swap(0, Ordering::AcqRel)))
                .sum::<u128>();
        state.active_reserved = state.active_reserved - old + u128::from(bytes);
        state.record_peak();
        u128::from(bytes) < old
    }

    /// Keep the unfiltered width with this task until it completes successfully.
    /// Empty Arrow arrays have allocation overhead but cannot measure a row.
    pub(super) fn record_decoded_batch_bytes(&mut self, bytes: u64, rows: u64) {
        self.observed_retained_bytes_per_row = (rows > 0).then(|| bytes.div_ceil(rows));
    }

    fn complete_task_locked(
        &self,
        state: &mut DecodeBudgetState,
        new_bytes: u64,
        total_queued: u128,
    ) {
        let old_bytes = self.guard.bytes.swap(new_bytes, Ordering::AcqRel);
        state.active_reserved = state.active_reserved - u128::from(old_bytes) + total_queued;
        if self.guard.is_task.swap(false, Ordering::AcqRel) {
            state.active_tasks -= 1;
        }
        state.record_peak();
        let projection = &mut state.projections[self.guard.projection_id];
        if let Some(width) = self.observed_retained_bytes_per_row {
            let previous = projection.observed_retained_bytes_per_row;
            projection.observed_retained_bytes_per_row = if width >= previous {
                width
            } else {
                previous.midpoint(width)
            };
        }
        if self.guard.is_probe.swap(false, Ordering::AcqRel) {
            projection.probe = if self.observed_retained_bytes_per_row.is_some() {
                Probe::Done
            } else {
                Probe::Needed
            };
        }
    }

    /// Reconcile this reservation in place for a single output batch without
    /// allocating a replacement guard or taking a second drop lock.
    pub(super) fn finish_decode_single(mut self, output_bytes: u64) -> Self {
        let mut state = self
            .guard
            .budget
            .state
            .lock()
            .unwrap_or_else(|err| err.into_inner());
        self.complete_task_locked(&mut state, output_bytes, u128::from(output_bytes));
        self.guard.budget.wake_waiters(state);
        self.observed_retained_bytes_per_row = None;
        self
    }

    /// Atomically reconcile this reservation to the actual retained non-blob
    /// byte sizes of each output piece and complete the projection's
    /// cold-start probe if a non-empty pre-filter batch has been observed.
    ///
    /// Returns one independent [`DecodeReservation`] per piece so yielding or
    /// draining an earlier split piece releases its own bytes immediately.
    pub(super) fn finish_decode_pieces(
        self,
        mut piece_bytes: impl ExactSizeIterator<Item = u64>,
    ) -> Vec<Self> {
        if piece_bytes.len() == 1
            && let Some(bytes) = piece_bytes.next()
        {
            return vec![self.finish_decode_single(bytes)];
        }
        let budget = Arc::clone(&self.guard.budget);
        let projection_id = self.guard.projection_id;

        let mut total_queued = 0u128;
        let mut pieces = Vec::with_capacity(piece_bytes.len());
        for bytes in piece_bytes {
            total_queued += u128::from(bytes);
            pieces.push(Self {
                observed_retained_bytes_per_row: None,
                guard: Arc::new(ReservationGuard {
                    budget: Arc::clone(&budget),
                    projection_id,
                    bytes: AtomicU64::new(bytes),
                    is_probe: AtomicBool::new(false),
                    is_task: AtomicBool::new(false),
                    staging_input: AtomicBool::new(false),
                    parked_input: AtomicBool::new(false),
                }),
            });
        }

        let mut state = budget.state.lock().unwrap_or_else(|err| err.into_inner());
        self.complete_task_locked(&mut state, 0, total_queued);
        budget.wake_waiters(state);
        pieces
    }
}

#[cfg(test)]
mod tests {
    use futures::{FutureExt, StreamExt, stream};
    use lance_core::Error;
    use lance_table::utils::stream::{
        MergeAccounting, ReadBatchTask, merge_streams_with_accounting,
    };
    use std::sync::Weak;

    use super::*;

    const SPEC_0_1024: TaskAdmissionSpec = TaskAdmissionSpec::new(0, 1024);

    fn fixed_budget(limit: u64, batch_bytes: u64) -> Arc<DecodeReadaheadBudget> {
        let bpr = batch_bytes as f64 / 1024.0;
        DecodeReadaheadBudget::new(DecodeBudgetConfig {
            limit,

            projections: vec![DecodeProjectionSpec {
                needs_cold_start_probe: false,
                initial_bytes_per_row: bpr,
            }],
        })
    }

    #[tokio::test]
    async fn merge_error_refunds_native_sibling_with_unconsumed_rows() {
        struct Accounting(Weak<ReservationGuard>);

        impl MergeAccounting for Accounting {
            fn buffered(&self, _file: usize, rows: u32) -> Option<Arc<dyn RetainedBatch>> {
                Some(self.0.upgrade()?.retain(0, u64::from(rows) * 4))
            }

            fn consumed(&self, _file: usize, _rows: u32, aligned: Option<&dyn RetainedBatch>) {
                if let Some(batch) = aligned {
                    self.0.upgrade().unwrap().reclaim(0, batch);
                }
            }
        }

        let budget = fixed_budget(32, 4096);
        let admitted = budget.acquire(TaskAdmissionSpec::new(0, 4)).await;
        let accounting = Arc::new(Accounting(Arc::downgrade(&admitted.hold())));
        let narrow = arrow_array::record_batch!(("narrow", Int32, [1, 2, 3])).unwrap();
        let wide = arrow_array::record_batch!(("wide", Int32, [1])).unwrap();
        let task = |batch, num_rows| ReadBatchTask {
            task: std::future::ready(batch).boxed(),
            num_rows,
        };
        let mut merged = merge_streams_with_accounting(
            vec![
                stream::iter([
                    task(Ok(wide), 1),
                    task(Err(Error::internal("second file read failed")), 1),
                ])
                .boxed(),
                stream::iter([task(Ok(narrow), 3)]).boxed(),
            ],
            Some(accounting),
        );
        drop(merged.next().await.unwrap().task.await.unwrap());
        assert!(budget.reserved_bytes() > 32);
        let error = merged.next().await.unwrap().task.await.unwrap_err();
        assert!(matches!(error, Error::Internal { .. }));
        assert!(error.to_string().contains("second file read failed"));
        drop(admitted);
        assert_eq!(budget.reserved_bytes(), 0);
        assert!(merged.next().await.is_none());
    }

    fn cold_probe_budget(limit: u64) -> Arc<DecodeReadaheadBudget> {
        DecodeReadaheadBudget::new(DecodeBudgetConfig {
            limit,

            projections: vec![DecodeProjectionSpec {
                needs_cold_start_probe: true,
                initial_bytes_per_row: 64.0,
            }],
        })
    }

    #[test]
    fn resolve_explicit_and_zero_disable() {
        let expected = match std::env::var(ENV_DECODE_READAHEAD_BYTES)
            .ok()
            .and_then(|value| value.parse::<u64>().ok())
        {
            Some(0) => None,
            Some(bytes) => Some(bytes),
            None => Some(1024 * 1024 * 1024),
        };
        assert_eq!(resolve_decode_readahead_bytes(None), expected);
        assert_eq!(resolve_decode_readahead_bytes(Some(0)), None);
        assert_eq!(resolve_decode_readahead_bytes(Some(512)), Some(512));
    }

    #[tokio::test]
    async fn oversized_batch_admitted_when_idle_and_blocks_second_until_drop() {
        let budget = fixed_budget(100_000, 250_000);
        let first = budget.acquire(SPEC_0_1024).await;
        assert_eq!(budget.reserved_bytes(), 250_000);

        let mut second_task = std::pin::pin!(budget.acquire(SPEC_0_1024));
        assert!(futures::poll!(second_task.as_mut()).is_pending());

        drop(first);
        let second = second_task
            .now_or_never()
            .expect("second oversized batch must unblock after first drops");
        assert_eq!(budget.reserved_bytes(), 250_000);
        drop(second);
        assert_eq!(budget.reserved_bytes(), 0);
    }

    #[tokio::test]
    async fn unpolled_waiter_does_not_block_other_partition_when_free() {
        let budget = fixed_budget(100_000, 100_000);
        let first = budget.acquire(SPEC_0_1024).await;

        // Partition A queues a speculative waiter and is never polled again.
        let mut parked_speculative = Box::pin(budget.acquire(SPEC_0_1024));
        assert!(futures::poll!(&mut parked_speculative).is_pending());

        // Partition A yields batch 1, freeing all reserved bytes, while keeping
        // its speculative future alive (not dropped and not polled).
        drop(first);
        assert_eq!(budget.reserved_bytes(), 0);

        // Partition B must acquire immediately without waiting on Partition A.
        let second = budget
            .acquire(SPEC_0_1024)
            .now_or_never()
            .expect("unpolled speculative waiter must not block partition B");
        assert_eq!(budget.reserved_bytes(), 100_000);
        drop(second);
        drop(parked_speculative);
        assert_eq!(budget.reserved_bytes(), 0);
    }

    #[tokio::test]
    async fn cold_start_probe_serializes_first_batch_then_enforces_observed_size() {
        const MIB: u64 = 1024 * 1024;
        let budget = cold_probe_budget(400 * MIB);
        assert!(budget.needs_cold_start_probe(0));

        let mut first = budget.acquire(SPEC_0_1024).await;
        let mut second_task = std::pin::pin!(budget.acquire(SPEC_0_1024));
        assert!(
            futures::poll!(second_task.as_mut()).is_pending(),
            "second batch must wait for cold-start probe to measure true width"
        );

        first.record_decoded_batch_bytes(180 * MIB, 1024);
        let first_pieces = first.finish_decode_pieces([180 * MIB].into_iter());

        let second = second_task
            .now_or_never()
            .expect("second batch must unblock after probe finishes");
        assert_eq!(budget.reserved_bytes(), 360 * MIB);

        let mut third_task = std::pin::pin!(budget.acquire(SPEC_0_1024));
        assert!(
            futures::poll!(third_task.as_mut()).is_pending(),
            "third batch must wait until reserved drops below 400 MiB"
        );

        drop(first_pieces);
        let third = third_task
            .now_or_never()
            .expect("third batch must unblock once first leaves delivery queue");
        assert_eq!(budget.peak_reserved_bytes(), 360 * MIB);
        drop(second);
        drop(third);
        assert_eq!(budget.reserved_bytes(), 0);
    }

    #[tokio::test]
    async fn empty_first_batch_with_nonzero_buffer_overhead_keeps_probing() {
        const MIB: u64 = 1024 * 1024;
        let budget = cold_probe_budget(400 * MIB);

        let mut empty_probe = budget.acquire(SPEC_0_1024).await;
        let mut second_task = std::pin::pin!(budget.acquire(SPEC_0_1024));
        assert!(futures::poll!(second_task.as_mut()).is_pending());

        // Simulates an all-stale keyed batch or all-deleted fragment: 0 rows
        // with non-zero empty Arrow offset buffer overhead (192 bytes).
        empty_probe.record_decoded_batch_bytes(192, 0);
        let empty_pieces = empty_probe.finish_decode_pieces([192].into_iter());
        assert!(
            !budget.is_cold_start_done(0),
            "zero-row batch must not complete cold-start probe even with non-zero buffer overhead"
        );
        drop(empty_pieces);

        let mut second = second_task
            .now_or_never()
            .expect("second batch must wake after empty probe");
        let mut third_task = std::pin::pin!(budget.acquire(SPEC_0_1024));
        assert!(
            futures::poll!(third_task.as_mut()).is_pending(),
            "third batch must wait while second batch probes after an empty first batch"
        );

        second.record_decoded_batch_bytes(180 * MIB, 1024);
        let second_pieces = second.finish_decode_pieces([180 * MIB].into_iter());
        assert!(budget.is_cold_start_done(0));
        let third = third_task
            .now_or_never()
            .expect("third batch must wake once non-empty probe finishes");
        assert_eq!(budget.reserved_bytes(), 360 * MIB);
        drop(second_pieces);
        drop(third);
        assert_eq!(budget.reserved_bytes(), 0);
    }

    #[tokio::test]
    async fn distinct_physical_projections_probe_independently() {
        const MIB: u64 = 1024 * 1024;
        let budget = DecodeReadaheadBudget::new(DecodeBudgetConfig {
            limit: 400 * MIB,
            projections: vec![
                // Projection 0: narrow index-covered fragment (`id: Int32`).
                DecodeProjectionSpec {
                    needs_cold_start_probe: false,
                    initial_bytes_per_row: 4.0,
                },
                // Projection 1: unindexed fragment needing wide predicate column.
                DecodeProjectionSpec {
                    needs_cold_start_probe: true,
                    initial_bytes_per_row: 64.0,
                },
            ],
        });

        let narrow_spec = TaskAdmissionSpec::new(0, 1024);
        let wide_spec = TaskAdmissionSpec::new(1, 1024);

        // Complete a narrow fragment batch on projection 0.
        let mut narrow = budget.acquire(narrow_spec).await;
        narrow.record_decoded_batch_bytes(4096, 1024);
        drop(narrow.finish_decode_pieces([4096].into_iter()));

        // Projection 1 must still require its own cold-start probe.
        assert!(!budget.is_cold_start_done(1));
        let mut wide_probe = budget.acquire(wide_spec).await;
        let mut second_wide = std::pin::pin!(budget.acquire(wide_spec));
        assert!(
            futures::poll!(second_wide.as_mut()).is_pending(),
            "wide projection must probe even after narrow projection finished"
        );

        wide_probe.record_decoded_batch_bytes(180 * MIB, 1024);
        let wide_pieces = wide_probe.finish_decode_pieces([180 * MIB].into_iter());
        assert!(budget.is_cold_start_done(1));
        let second = second_wide
            .now_or_never()
            .expect("second wide batch must wake after projection 1 probe finishes");
        assert_eq!(budget.reserved_bytes(), 360 * MIB);
        drop(wide_pieces);
        drop(second);
        assert_eq!(budget.reserved_bytes(), 0);
    }

    #[tokio::test]
    async fn dropping_cold_start_probe_on_error_transfers_probe_without_wedging() {
        const MIB: u64 = 1024 * 1024;
        let budget = cold_probe_budget(400 * MIB);

        let probe = budget.acquire(SPEC_0_1024).await;
        let mut second_task = std::pin::pin!(budget.acquire(SPEC_0_1024));
        assert!(futures::poll!(second_task.as_mut()).is_pending());

        drop(probe);
        let mut second = second_task
            .now_or_never()
            .expect("dropped probe must release subsequent waiters");
        second.record_decoded_batch_bytes(32 * 1024, 1024);
        drop(second.finish_decode_pieces([32 * 1024].into_iter()));
        assert_eq!(budget.reserved_bytes(), 0);
    }

    #[tokio::test]
    async fn selective_filter_reconcile_shrinks_reservation_and_keeps_pre_filter_width() {
        const MIB: u64 = 1024 * 1024;
        let budget = fixed_budget(200 * MIB, 180 * MIB);
        let mut first = budget.acquire(SPEC_0_1024).await;
        assert_eq!(budget.reserved_bytes(), 180 * MIB);

        let mut second_task = std::pin::pin!(budget.acquire(SPEC_0_1024));
        assert!(futures::poll!(second_task.as_mut()).is_pending());

        // Pre-filter decoded 180 MiB (1024 rows), then filter dropped 99% of rows,
        // leaving 2 MiB in the delivery queue.
        first.record_decoded_batch_bytes(180 * MIB, 1024);
        let first_pieces = first.finish_decode_pieces([2 * MIB].into_iter());
        let second = second_task
            .now_or_never()
            .expect("shrinking reservation after filter must wake next batch");
        assert_eq!(budget.reserved_bytes(), 182 * MIB);
        drop(first_pieces);
        drop(second);
        assert_eq!(budget.reserved_bytes(), 0);
    }

    #[tokio::test]
    async fn fully_filtered_wide_probe_completes_probe_and_keeps_pre_filter_width() {
        const MIB: u64 = 1024 * 1024;
        let budget = cold_probe_budget(400 * MIB);

        let mut first = budget.acquire(SPEC_0_1024).await;
        let mut second_task = std::pin::pin!(budget.acquire(SPEC_0_1024));
        assert!(futures::poll!(second_task.as_mut()).is_pending());

        // Decoded 180 MiB before filter, then filter kept 0 rows (0 bytes queued).
        first.record_decoded_batch_bytes(180 * MIB, 1024);
        let first_pieces = first.finish_decode_pieces([].into_iter());
        assert_eq!(budget.reserved_bytes(), 0);

        let second = second_task
            .now_or_never()
            .expect("fully filtered probe must unblock next batch");
        // Next batch still reserves the pre-filter decode width (180 MiB), not 0.
        assert_eq!(budget.reserved_bytes(), 180 * MIB);
        let third = budget.acquire(SPEC_0_1024).await;
        assert_eq!(budget.reserved_bytes(), 360 * MIB);
        drop(first_pieces);
        drop(second);
        drop(third);
        assert_eq!(budget.reserved_bytes(), 0);
    }

    #[tokio::test]
    async fn fixed_width_tasks_reserve_issued_rows_before_first_decode() {
        const MIB: u64 = 1024 * 1024;
        // 2 KiB fixed-width vector, 8,192 rows, 16 MiB target, 32 MiB budget.
        // The fragment reader can issue the full row cap for a fixed-width file.
        let budget = DecodeReadaheadBudget::new(DecodeBudgetConfig {
            limit: 32 * MIB,
            projections: vec![DecodeProjectionSpec {
                needs_cold_start_probe: false,
                initial_bytes_per_row: 2048.0,
            }],
        });
        let spec = TaskAdmissionSpec::new(0, 8192);
        assert_eq!(budget.estimated_bytes(spec), 16 * MIB);

        let first = budget.acquire(spec).await;
        let second = budget.acquire(spec).await;
        assert_eq!(budget.reserved_bytes(), 32 * MIB);

        let mut third_task = std::pin::pin!(budget.acquire(spec));
        assert!(
            futures::poll!(third_task.as_mut()).is_pending(),
            "third 16 MiB fixed-width batch must wait inside a 32 MiB budget"
        );

        drop(first);
        let third = third_task
            .now_or_never()
            .expect("third batch must wake once first drops");
        drop(second);
        drop(third);
        assert_eq!(budget.reserved_bytes(), 0);
    }

    #[tokio::test]
    async fn sparse_planned_rows_cap_predicted_batch_bytes() {
        const KIB: u64 = 1024;
        const MIB: u64 = 1024 * 1024;
        // 256 KiB/row wide strings with a 1 MiB budget: an 8,192-row task would
        // predict 2 GiB and serialize, but 1-row sparse fragments predict 256 KiB
        // each and admit 4 concurrently.
        let budget = DecodeReadaheadBudget::new(DecodeBudgetConfig {
            limit: MIB,
            projections: vec![DecodeProjectionSpec {
                needs_cold_start_probe: false,
                initial_bytes_per_row: (256 * KIB) as f64,
            }],
        });
        let sparse_spec = TaskAdmissionSpec::new(0, 1);
        assert_eq!(budget.estimated_bytes(sparse_spec), 256 * KIB);

        let r1 = budget.acquire(sparse_spec).await;
        let r2 = budget.acquire(sparse_spec).await;
        let r3 = budget.acquire(sparse_spec).await;
        let r4 = budget.acquire(sparse_spec).await;
        assert_eq!(budget.reserved_bytes(), MIB);
        drop((r1, r2, r3, r4));
        assert_eq!(budget.reserved_bytes(), 0);
    }

    #[tokio::test]
    async fn reservation_hold_blocks_second_oversized_decode_until_worker_drops() {
        let budget = fixed_budget(100_000, 250_000);
        let first = budget.acquire(SPEC_0_1024).await;
        let worker_hold = first.hold();

        // Dropping the outer partition reservation while the detached worker
        // still owns `worker_hold` must keep the reservation live.
        drop(first);
        assert_eq!(budget.reserved_bytes(), 250_000);

        let mut second_task = std::pin::pin!(budget.acquire(SPEC_0_1024));
        assert!(
            futures::poll!(second_task.as_mut()).is_pending(),
            "second oversized decode must wait while detached worker still holds buffers"
        );

        drop(worker_hold);
        let second = second_task
            .now_or_never()
            .expect("second decode must unblock once worker releases hold");
        drop(second);
        assert_eq!(budget.reserved_bytes(), 0);
    }

    #[tokio::test]
    async fn split_piece_reservations_release_independently() {
        let budget = fixed_budget(200, 200);
        let res = budget.acquire(SPEC_0_1024).await;
        let mut pieces = res.finish_decode_pieces([120, 80].into_iter());
        assert_eq!(budget.reserved_bytes(), 200);

        let first = pieces.remove(0);
        drop(first);
        assert_eq!(budget.reserved_bytes(), 80);

        let second = pieces.remove(0);
        drop(second);
        assert_eq!(budget.reserved_bytes(), 0);
    }
}
