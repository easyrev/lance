# Verbatim handoff and scope decisions (thread 2b0f990a-3f62-4888-abea-cc88335c6176)

No external handoff document was pasted for PR A; the scope and decisions below are quoted verbatim from the interactive thread and the archived ECS execution brief.

## 1. User selection of Route A (run 18, position 450)

```text
io_buffer_size 太复杂了，不考虑做。我倾向走路线A，你展开讲讲
```

## 2. Route A / Plan 1 specification agreed by user (run 18, position 476)

读完 `#11619`（[builder.rs:1543-1577](file:///Users/salamanca/workspace/personal/Lance/rust/lance/src/dataset/scanner/builder.rs#L1543-L1577)）、[decoder.rs:2377-2498](file:///Users/salamanca/workspace/personal/Lance/rust/lance-encoding/src/decoder.rs#L2377-L2498)、[filtered_read.rs:1494-1529](file:///Users/salamanca/workspace/personal/Lance/rust/lance/src/io/exec/filtered_read.rs#L1494-L1529) 以及 Lance 刚合入的 [BlobMaterializationBudget](file:///Users/salamanca/workspace/personal/Lance/rust/lance-table-runtime/src/blob/materialize.rs#L74-L146) 后，路线 A 的路径非常清晰——而且**完全不需要碰 `io_buffer_size` / `lance-io`**。

---

### 一、为什么必须先补一块「解码在途字节预算」，而不是只修 `#11619`

6 组 OOM 其实分属两个缺口：
1. **`16 GiB auto`（及 `main` 自己也挂掉的 `8 GiB auto`）**：[automatic_batch_size_bytes](file:///Users/salamanca/workspace/personal/Lance/rust/lance/src/dataset/scanner/builder.rs#L1543-L1577) 只看静态 schema（`LargeUtf8` 写死 64 B/行种子），180 KB 字符串列算出 `72 B × 8192 = 589 KiB < 16 MiB`，直接跳过字节分批，每批吐 1.47 GiB。
2. **`8 GiB bs=1024`（default `ra=62` 和 `ra=64`）**：用户显式传了 `batch_size=1024`（`#11619` 按设计遇到显式 `batch_size` 必须退让），但 [filtered_read.rs:1519](file:///Users/salamanca/workspace/personal/Lance/rust/lance/src/io/exec/filtered_read.rs#L1519) 的 `.try_buffered(62)` **只限批数、不限字节数**，62 × 176 MiB = 10.64 GiB，必然打穿 8 GiB。

只修 `#11619` 救不了显式 `batch_size=1024`；而**补上解码在途字节预算**，**一次把这两类 OOM 全部兜住**，且不改变任何输出 batch 的行数和切分边界。

---

### 二、路线 A 详细方案（复用 Lance 现有原生模式，改动克制）

#### 核心机制：`DecodeReadAheadBudget`（对称于已有的 `batch_size_bytes` 和 `materialization_readahead_bytes`）

Lance 里已经有现成、维护者审核过的同类模板：
- 单批上限：`min(batch_size, batch_size_bytes)`（[scanner.rs:464-467](file:///Users/salamanca/workspace/personal/Lance/rust/lance/src/dataset/scanner.rs#L464-L467)）
- Blob 异步物化预读：`BlobMaterializationBudget`（FIFO 票据 + `oversized_and_idle` 防死锁 + `Reservation` 挂在 `MaterializedBlobBatch` 上直到离开 `.try_buffered()` 才释放，[materialize.rs:74-146](file:///Users/salamanca/workspace/personal/Lance/rust/lance-table-runtime/src/blob/materialize.rs#L74-L146)）

**我们把完全一样的机制加在普通解码预读入口（[filtered_read.rs:1494-1522](file:///Users/salamanca/workspace/personal/Lance/rust/lance/src/io/exec/filtered_read.rs#L1494-L1522)）**：

1. **在哪扣预算（最关键：同时锁住输入 + 输出两笔内存）**：
   - 在 `futures_stream` 调用 `task_stream.lock().await.next().await` **之前**申请字节预留。
   - 预算满时根本不 poll `StructuralBatchDecodeStream::next_batch_task()`，因此**既不会提前拉取后续压缩页（截住 1.9 GiB 输入堆积），也不会提前 `tokio::spawn` 分配后续输出缓冲（截住 3.7 GiB 输出堆积）**——一刀切掉 `pagemap` 抓到的两块主因，完全不碰 `io_buffer_size`。
2. **在哪还预算（关键：覆盖重排队列滞留期）**：
   - 把 `Reservation` 挂在 `try_buffered(num_threads)` 的输出批次包装对象上（直接复用现有 `.try_buffered() ... .map_ok(MaterializedBlobBatch::into_batch)` 这一层），**批次离开重排队列交付给下游消费（或流被 drop/取消）时才释放**，避免乱序完成的后批提前释放导致重排队列爆掉。
3. **如何防死锁**：
   - 沿用 `BlobMaterializationBudget` 的 `oversized_and_idle` 规则：`reserved == 0` 时，即使单批（如 1.47 GiB 的 `auto` 批）大于预算也必放行 1 批，**数学上不可能死锁**。
4. **如何防「冷启动惊群」（ECS 实测踩出的关键坑）**：
   - ECS 追踪显示 Candidate 在第 0 批完成前 500 ms 内就并发涌入 48 批（`auto` 涌入 10 批）。如果冷启动期用 64 B/行估算，所有 48 批都会在第 0 批反馈回来前漏过预算！
   - 解法非常干净，分两类：
     - **定宽列**：Schema 已有精确每行字节数，直接按 `batch_rows × width` 预留，零冷启动等待；
     - **含未测量变长列**：首批冷启动时用 `Fragment` / `DataFile::file_size_bytes / physical_rows`（manifest 里已有，零 I/O）或探测首批（冷启动只先放行 1 批拿到真实 `batch.get_array_memory_size()`，完成后立刻按实测 `observed_batch_bytes` 放开并发——对于窄列/小值文件，因 `file_size_bytes / physical_rows` 很小，根本不触发冷启动等待，**小值扫描零额外延迟**）。
5. **预算档位与预期效果（直接拿刚才 ECS 数据对表）**：
   - 若默认预算取 **1 GiB ~ 1.5 GiB**（实际允许并行的任务数 = `min(batch_readahead, budget / batch_bytes)`）：
     - **窄列 / 小值**（32 B ~ 4 KB）：62 批总计几 MB << 1 GiB → **完全不限流，40/40 小值提速原封不动**；
     - **`bytes16m`（16 MiB/批）**：62 × 16 MiB ≈ 1 GiB → **满并发不降速，保留 -30%~-43% 提速**；
     - **宽列 `bs=1024`（176 MiB/批）**：有效在途收敛到 **6–9 批**（落在实测 `ra=4~16` 的甜点区）→ 8 GiB 容器峰值从 **OOM 降到 ~3.6–5.2 GiB（反而比 `main` 7.4 GiB 低 ~30%）**，同时保住 **-26%~-35%** 速度收益；
     - **宽列 `auto`（1.47 GiB/批）**：自动收敛到 **1 批在途** → **16 GiB 从 OOM 降到 ~6 GiB，而且连 `main` 自己在 `8 GiB auto` 上的 0/3 OOM 都能一并修成 3/3 通过！**

---

### 三、这套路线 A 在 PR 拆分与 Storytelling 上怎么排最漂亮

1. **PR A（独立前置 PR：`perf(scan)` / `fix(scan)` — 解码在途字节预算）**
   - 改动极聚焦（主要在 `filtered_read.rs` + 复用/抽出轻量 `ByteBudget`），**不改任何 batch 行数切分、不碰 `io_buffer_size`、不碰编码格式**。
   - **独立价值拉满**：单独合入就能把 `main` 在 8 GiB 容器下 `wide-75000 auto`（0/3 OOM）和 `bs1024-slow`（1/3 OOM）修成 3/3 全通过，且窄列零回归。
2. **PR B（我们已写好的 Compact Sliced FullZip，零修改叠在 PR A 上复测）**
   - 复跑同一套 8/16 GiB cgroup 矩阵，把之前的 HOLD 翻成 **8G/16G 全过 0 OOM + 宽列 -26%~-44% + 40/40 小值提速 + 峰值内存反降 20%~30%**。
   - **Storytelling 无懈可击**：`#11540`（消除跨页重复拷贝）→ PR A（在严格 cgroup 压测中发现并补齐解码预读字节背压，根治宽列 OOM）→ PR B（零拷贝 Sliced FullZip 解码，在有界内存下安全释放 30~44% 扫描加速）。
3. **可选后续 PR A-2（补 `#11619` 冷启动变长列宽度估计）**：
   - 建议**不和 PR A 混在一起**，因为改 `automatic_batch_size_bytes` 会改变输出批数与过滤晚物化交互，审查周期长；等 PR A + PR B 落地后再决定要不要单独补。

---

### 需要你确认的 2 个拍板点

1. **边界确认**：先只做 **PR A（解码在途字节预算）**，把 `#11619` 自动宽度估计拆出去不耦合，同意吗？
2. **配置暴露范围**（参考 `#11626` 的克制做法）：
   - **方案 1（推荐，最轻最快过审）**：先作为内置默认保护 + 环境变量开关/阈值（如 `LANCE_DECODE_READAHEAD_BYTES`，设 `0` 可关闭回退旧行为）+ 内部 `FilteredReadOptions` 字段，不急着改 Python/Java 公共 API 签名；
   - **方案 2**：同步给 Rust `Scanner` + Python + Java 加上公开的 `decode_readahead_bytes` API。

你拍板这两个点后，我先用源码核实 `FilteredReadStream` 在多 partition / 多 fragment / `MultiplePartitions` 下的全部入口（确认零遗漏、零死锁），再给出具体改动清单并开工。

## 3. User approval of Plan 1 (run 19, position 478)

```text
1. 同意
2. 选择方案1
你编排 ecs 上 gpt-6.2-astra-max 做和你互补的工作
```

## 4. User scope concern and slim-down approval (runs 25, 27, 32)

Run 25:
```text
这轮ECS跑完先汇报当前情况，我担心太多轮的 codereview 审查会导致 scope 扩大之类的问题
```

Run 27:
```text
同意你的看法，推进工作吧
```

Run 32:
```text
先不提PR吧，把现状有个 $issue-branches 组织一下，我去和 chat 模型做些沟通调研的工作
```

## 5. Archived ECS execution brief (`pr_a_dev_prompt.md`, verbatim)

```markdown
Complete, audit, polish, test, and lint the PR A implementation in `/data/lance/worktrees/pr_a_dev` (detached HEAD at `d5977c42f`, uncommitted PR A edits already applied).

## Environment (64-vCPU Linux with mold linker & warm target cache)
Always run Rust build/test/clippy commands with:
```bash
export CARGO_TARGET_DIR=/data/lance/target
export RUSTFLAGS="-C link-arg=-fuse-ld=mold"
```
Do NOT modify `/data/lance/worktrees/arm0_main` or `/data/lance/pr-a-work/`. Work ONLY inside `/data/lance/worktrees/pr_a_dev` and write summary/patch artifacts to `/data/lance/pr-a-dev/`.

## Scope (Plan 1 — strict boundaries)
- Scan-wide in-flight decode readahead byte budget (`DecodeReadaheadBudget`, default `1 GiB` = `1024 * 1024 * 1024`, confirmed by 780-trial Linux Pareto sweep) + `LANCE_DECODE_READAHEAD_BYTES` env override (`0` disables) + crate-internal `FilteredReadOptions.decode_readahead_bytes`.
- Zero breaking public Rust/Python/Java API signature changes.
- Zero `lance-io` / `io_buffer_size` changes and zero `#11619` `automatic_batch_size_bytes` changes.
- Strictly follow `AGENTS.md` and `rust/AGENTS.md` (no inline `use` inside function bodies, no `.unwrap()` in production code, no `wrapping_add` counters, no drive-by refactors, keep tests lightweight).
- Do NOT commit or push.

## Touched files
- `rust/lance-table-runtime/src/blob/materialize.rs`
- `rust/lance/src/io/exec.rs`
- `rust/lance/src/io/exec/column_width.rs`
- `rust/lance/src/io/exec/decode_budget.rs` (new)
- `rust/lance/src/io/exec/filtered_read.rs`

## Prior adversarial review findings (audit every single fix ruthlessly and close any remaining gap or bug!)
1. **P1 (RowStream two-partition hang)**: Speculative batch 2 on partition A must not block partition B when partition A pauses after yielding batch 1 with 0 bytes reserved. Currently addressed by removing FIFO ticket blocking from `DecodeReadaheadBudget` (also removing `wrapping_add`). Verify two-partition `RowStream` polling A once, keeping A alive, then awaiting B under timeout always succeeds even with 1 credit and with/without blob budgeting.
2. **P1 (`MultiplePartitions` split-batch hang)**: In `MultiplePartitions`, when A yields piece 1 of an oversized split batch (blob budgeting disabled), remaining split pieces must not wedge B (including when B only needs to drain ready pieces or discover EOF). Currently addressed via per-piece `finish_decode_pieces` + `SharedReadyBatches` + `acquire_or` + `OnDropStream` cleanup. Verify zero deadlocks, zero leaks on early drop (including when all partition streams are dropped early after yielding only piece 1), and accurate metrics.
3. **P1 (Blob v2 byte accounting)**: `BlobMaterializationReservation.bytes` includes input Arrow bytes + payload, so subtracting it could zero out a 64 MiB ordinary column beside a tiny blob; conversely, keyed gathers with blob budget disabled (`None`) previously charged only descriptors. Currently addressed via `MaterializedBlobBatch::unreserved_memory_bytes(blob_schema)` subtracting only retained materialized blob v2 leaf arrays when a live blob reservation exists, and reconciling BOTH normal scan and keyed gather AFTER materialization and splitting. Verify nested structs/lists of blobs, filtered batches, and unbudgeted blob gathers (including both scan and keyed gather).
4. **P1 (Fixed-width `batch_size_bytes` + generated columns)**: `decoder.rs:2386` applies the 128-row startup cap ONLY when `has_variable_width` is true, so a 2 KiB fixed-width vector with 8,192 rows and 16 MiB target must reserve ~16 MiB (not 256 KiB) before batch 0 completes. `_rowaddr`-only / system-column scans must include generated column widths (`to_schema()` + `_fragment_id`). Verify both initial admission count before first decode completes and `_rowaddr`-only seeding.
5. **P1 (Per-projection cold-start probing + zero-row empty Arrow arrays)**: A narrow index-covered fragment must not complete the probe for a later unindexed fragment reading a wide predicate column. An all-stale keyed batch or all-deleted fragment produces real empty Arrow arrays with nonzero `get_array_memory_size()` and must NOT complete the probe. Currently addressed via per-projection `ProjectionState` + `FragmentTaskStream::peek_next_spec`/`pop_task_for_spec` + ignoring `rows == 0` in `record_decoded_batch_bytes` and requiring `has_non_empty_observation`. Verify BOTH transitions end-to-end with real Arrow batches! Also check if `hybrid_indexed_narrow_fragment_and_all_stale_keyed_batch_preserve_probing` properly exercises the real two-projection transition!
6. **P1 (Detached native decode worker cancellation)**: Dropping a partition during structural decode (`decoder.rs:2453` spawns `into_batch` on a detached task) must keep the decode reservation alive until the native worker exits and drops its `RecordBatch`. Currently addressed via `DecodeReservation::hold()` + `run_native_decode_with_hold` using `lance_core::utils::tokio::spawn` returning `(res, hold)` (dropping `res` before `hold`). Verify cancellation while native worker is parked AND verify `early_stream_drop_releases_all_decode_reservations` is rock-solid.
7. **P2 (Sparse fragment & keyed-gather row capping)**: Cap predicted rows by each fragment's planned rows (`scoped.batch_size.min(fragment_planned_rows.max(1))`) and by `input_batch.num_rows()` for keyed gathers. Add an integration test in `filtered_read.rs` verifying sparse multi-fragment reads (e.g. 1 wide row per fragment with `batch_size = 8192` and warm widths) do not serialize under a 1 MiB budget, in addition to the unit test in `decode_budget.rs`.
8. **P2 (Targeted `MeasuredWidths` resolution & override-first check)**: Check `resolve_decode_readahead_bytes` BEFORE touching `metadata_cache` (so disabled budget does zero lookups); resolve only missing variable-width fields for the actual physical layouts (including partial-struct layouts and predicate-only fields) in both normal scans and keyed gathers; carry `measured_widths` through `with_measured_widths` / `carry_measured_width` / `with_projection` / `with_new_children` / `with_fetch`. Add/verify test coverage for predicate-only warm widths and disabled-budget skipping as well as partial structs and keyed gathers.

## Cleanup, Verification, and Patch Export
1. Clean up all inline `use` statements inside test functions (e.g. in `rust/lance-table-runtime/src/blob/materialize.rs` and `rust/lance/src/io/exec/filtered_read.rs`) per `rust/AGENTS.md`.
2. Run `cargo fmt --all`.
3. Run tests:
   - `cargo test -p lance-table-runtime --lib -- blob::materialize`
   - `cargo test -p lance --lib -- io::exec::decode_budget io::exec::filtered_read::tests io::exec::column_width dataset::blob dataset::scanner`
4. Run clippy with `-D warnings` per `AGENTS.md`:
   - `cargo clippy -p lance-table-runtime -p lance --tests --benches -- -D warnings`
   - If fast on this 64-vCPU host, also run `cargo clippy --all --tests --benches -- -D warnings` (or confirm zero warnings across the workspace).
5. Export the complete unified patch (including new file `rust/lance/src/io/exec/decode_budget.rs`) to `/data/lance/pr-a-dev/pr_a_final.patch`:
   ```bash
   git add -N rust/lance/src/io/exec/decode_budget.rs
   git diff > /data/lance/pr-a-dev/pr_a_final.patch
   git reset -- rust/lance/src/io/exec/decode_budget.rs
   ```
6. Leave `/data/lance/worktrees/pr_a_dev` clean of stray temp files (only the intended PR A changes) and report exact commands run, test pass counts, clippy status, and any additional bugs caught and fixed.
```
