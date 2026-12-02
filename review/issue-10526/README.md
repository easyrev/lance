# Issue 10526: decode-readahead-byte-budget — execution record

Handoff: [handoff.md](handoff.md) (verbatim). This record states facts only; reviewers judge them.

## Branches and commits

| Role | Ref | Commit |
| --- | --- | --- |
| Pure PR | none — review-only stage (implementation commit on this branch) | `a1a06db5be6d7d463ce14bbd8f0eee9e7056030f` |
| Review | `review/10526-decode-readahead-byte-budget` | HEAD of this branch |
| Upstream baseline | `upstream/main` (base of implementation commit) | `d5977c42fcddb0489039edc9ac5c67b64faae721` |
| Upstream PR | not opened | — |

Sibling approaches: `review/10526-reader-sliced-and-mixed-bridging`, `review/10526-wide-value-page-split` (also local companion candidate `perf/sliced-fullzip-decode` at `a26f4cc3c`, exported on `lance-ecs` as `pr2_compact_full.patch`, sha256 `fa8374eed46ea78ba73f9b6def1a5c0dd4c1a8cdd52c0e46e00a12ed244e3920`).

Pre-existing untouched local branch `fix/decode-readahead-byte-budget` remains at `d5977c42fcddb0489039edc9ac5c67b64faae721`.

## Environment

See [results/environment.txt](results/environment.txt). Summary:
- Machine: `lance-ecs` (`iZuf68ss48lqfy75wh7vfpZ`), AMD EPYC 7T83 (64 CPUs, 1 socket, 32 cores x 2 threads), 121 GiB RAM, Swap 0 B.
- OS / kernel / libc: Ubuntu 26.04.1 LTS, Linux `7.0.0-38-generic`, glibc `2.43` (`Ubuntu GLIBC 2.43-2ubuntu2.7`).
- Toolchain: `rustc 1.98.1`, `cargo 1.98.1`, Python `3.14.4`, PyArrow `25.0.1`, linker `RUSTFLAGS="-C link-arg=-fuse-ld=mold"`, wheel profile `release-with-debug`.
- Native extension binaries (`lance.abi3.so`) compared:
  - `main` (`d5977c42f`): `b7de7a0ac827e0de4b29a437b2a3b2eafe75d001d12d8e5ec1633bcaf05233a2`
  - `pr-a` pre-fix12 slim (`pr_a_slim_upload.patch`, sha256 `8bc680abbdd1e91ace5ccdbd28d3136d351ce64072b52cde5cbe5a178050ab64`): `cb2a8a216a903fcbd17cbfb9c585235dd09b479e91b3ece3b6d02c7c8beb150e`
  - `pr-ab` pre-fix12 slim + `pr2_compact_full.patch`: `a02d82eae2dbd0e61dd67b192454f20944caf7ace9a8c67c4322356a2a379033`
  - `pr-a` current commit (`a1a06db5b`, `pr_a_fix12.patch`, sha256 `9a30d4e2ade7d5adf26aae83ede22d3b8e7af521d8abe29d4e1dde9770d625ec`): `0abc4fae2e1eb01d3b6e3cf893644d7ed76d8ff384614bd6355c55b08142aa06`

## Commands run

```bash
# 1. Pre-fix12 slim patch (sha256 8bc680ab...) verification & full 3-arm matrix on lance-ecs
cd /data/lance/worktrees/pr_a_dev
CARGO_TARGET_DIR=/data/lance/target RUSTFLAGS="-C link-arg=-fuse-ld=mold" cargo fmt --all -- --check
CARGO_TARGET_DIR=/data/lance/target RUSTFLAGS="-C link-arg=-fuse-ld=mold" cargo test -q -p lance-encoding --lib -- decoder::tests
CARGO_TARGET_DIR=/data/lance/target RUSTFLAGS="-C link-arg=-fuse-ld=mold" cargo test -q -p lance-table --lib -- utils::stream
CARGO_TARGET_DIR=/data/lance/target RUSTFLAGS="-C link-arg=-fuse-ld=mold" cargo test -q -p lance-table-runtime --lib -- blob::materialize
CARGO_TARGET_DIR=/data/lance/target RUSTFLAGS="-C link-arg=-fuse-ld=mold" cargo test -q -p lance --lib -- io::exec::decode_budget io::exec::filtered_read::tests io::exec::column_width dataset::blob dataset::scanner
CARGO_TARGET_DIR=/data/lance/target RUSTFLAGS="-C link-arg=-fuse-ld=mold" cargo test -q -p lance-table-runtime --doc -- unreserved_memory_bytes
CARGO_TARGET_DIR=/data/lance/target RUSTFLAGS="-C link-arg=-fuse-ld=mold" cargo test -q -p lance-table-runtime --doc -- read_ranges_with_progress
# 5x LANCE_CPU_THREADS=1 + 5x default-pool stress across lance-table, lance-table-runtime, lance
CARGO_TARGET_DIR=/data/lance/target RUSTFLAGS="-C link-arg=-fuse-ld=mold" cargo clippy --all --tests --benches -- -D warnings

/usr/bin/python3 -B /data/lance/pr-a-work/verify_3arm.py \
  --main-py /data/lance/venvs/pr2_base_d5977c42f/bin/python \
  --pr-a-py /data/lance/venvs/pr_a_cand/bin/python \
  --pr-ab-py /data/lance/venvs/pr_ab_cand/bin/python \
  --output-dir /data/lance/pr-a-work/verification_slim

# 2. Single-batch RSS check on wide-75000 (main bs=8192 ra=1 vs pre-fix12 pr-a auto vs pr-ab auto)
/usr/bin/python3 /tmp/check_auto_peak.py

# 3. Current commit a1a06db5b (pr_a_fix12.patch, sha256 9a30d4e2...) Rust checks, wheel rebuild, and 11-case targeted cgroup-v2 comparison
cd /data/lance/worktrees/pr_a_dev
CARGO_TARGET_DIR=/data/lance/target RUSTFLAGS="-C link-arg=-fuse-ld=mold" cargo fmt --all -- --check
CARGO_TARGET_DIR=/data/lance/target RUSTFLAGS="-C link-arg=-fuse-ld=mold" cargo test -q -p lance-table-runtime --lib -- blob::materialize
CARGO_TARGET_DIR=/data/lance/target RUSTFLAGS="-C link-arg=-fuse-ld=mold" cargo test -q -p lance --lib -- io::exec::decode_budget io::exec::filtered_read::tests io::exec::column_width
CARGO_TARGET_DIR=/data/lance/target RUSTFLAGS="-C link-arg=-fuse-ld=mold" cargo clippy --all --tests --benches -- -D warnings
cd /data/lance/worktrees/pr_a_dev/python
CARGO_TARGET_DIR=/data/lance/target RUSTFLAGS="-C link-arg=-fuse-ld=mold" \
  uv run --frozen --no-sync maturin develop --uv --profile release-with-debug
# 11-case interleaved 3-repeat cgroup-v2 scan via bench_core.run_scan (cap=8 GiB, delay=0 ms)
```

## Results

### Implementation size and iteration progression

See [results/patch_evolution.txt](results/patch_evolution.txt).

| Revision | Patch bytes | Files changed | Lines (+/-) | Patch sha256 (12) |
| --- | ---: | ---: | --- | --- |
| V0 (`pr_a_tracked.patch`, tracked files only) | 132,390 | 4 | +2,202 / -213 | `4b4276b73b15` |
| R1/R2 (`pr_a_final.patch`) | 265,062 | 13 | +4,871 / -425 | `0c67116e3b7d` |
| R3 (`pr_a_final_r3.patch`) | 333,454 | 16 | +6,097 / -534 | `cfb76384f714` |
| R4 (`pr_a_final_r4.patch`) | 397,539 | 18 | +7,677 / -556 | `270b28376ab8` |
| R5 (`pr_a_final_r5_full.patch`) | 438,843 | 19 | +8,628 / -578 | `151b2e8bab6c` |
| Slim pre-fix12 (`pr_a_slim_upload.patch`) | 347,561 | 15 | +6,489 / -538 | `8bc680abbdd1` |
| Current commit `a1a06db5b` (`pr_a_fix12.patch`) | 351,097 | 15 | +6,566 / -531 (prod +3,199 / -510; test +3,367 / -21) | `9a30d4e2ade7` |

### Rust formatting, tests, and Clippy

See [results/rust-checks.txt](results/rust-checks.txt).

| Check | Tested build | Result |
| --- | --- | --- |
| `cargo fmt --all -- --check` | `a1a06db5b` | exit code 0 |
| `cargo test -q -p lance-table-runtime --lib -- blob::materialize` | `a1a06db5b` | 8 ok, 0 errors, exit code 0 |
| `cargo test -q -p lance --lib -- io::exec::decode_budget io::exec::filtered_read::tests io::exec::column_width` | `a1a06db5b` | 285 ok, 0 errors, exit code 0 |
| `cargo clippy --all --tests --benches -- -D warnings` | `a1a06db5b` | exit code 0 (4m 54s) |
| Patch stack check (`pr_a_fix12.patch` + `pr2_compact_full.patch` on `d5977c42f`) | `a1a06db5b` | exit code 0 (0 conflicts) |
| Full pre-fix12 suite + 10x concurrency stress + doctests | pre-fix12 `8bc680ab` | 55 + 21 + 8 + 531 + 2 + 1 ok; 10x stress 3,060 ok; clippy exit code 0 |

### Targeted 11-case Linux cgroup-v2 comparison on current commit `a1a06db5b`

Raw data: [results/targeted_fix12_raw.json](results/targeted_fix12_raw.json). All runs used `MemoryMax=8 GiB`, `MemorySwapMax=0`, `delay=0 ms`, interleaved AB/BA order, 3 repeats per arm. Baseline: `main` (`d5977c42f`, `.so` `b7de7a0a...`); candidate: `pr-a` (`a1a06db5b`, `.so` `0abc4fae...`).

| Case | Build | Runs (ok) | Peak memory median (min–max) | Scan wall median (min–max) | Scan CPU median (min–max) | Handoff criterion |
| --- | --- | --- | --- | --- | --- | --- |
| `wide-75000:bs1024` | `main` | 3 (3 ok) | 7.74 GiB (7.41–8.00) | 3707.5 ms (3482.4–29810.8) | 33819.3 ms (33503.7–33855.0) | 8 GiB cap, 0 OOM; target ~3.6–5.2 GiB |
| `wide-75000:bs1024` | `pr-a` | 3 (3 ok) | 5.46 GiB (5.22–7.34) | 6703.1 ms (5748.4–17788.8) | 31727.4 ms (31303.0–32591.2) | 8 GiB cap, 0 OOM; target ~3.6–5.2 GiB |
| `wide-75000:bytes16m` | `main` | 3 (3 ok) | 2.82 GiB (2.82–3.03) | 1251.8 ms (1214.6–1313.1) | 23798.0 ms (23339.2–24157.2) | No concurrency throttle at 1 GiB budget |
| `wide-75000:bytes16m` | `pr-a` | 3 (3 ok) | 2.81 GiB (2.79–2.89) | 1257.9 ms (1242.4–1263.7) | 23514.6 ms (23452.6–23977.3) | No concurrency throttle at 1 GiB budget |
| `wide-75000:bytes128m-ra8` | `main` | 3 (3 ok) | 5.38 GiB (5.01–5.48) | 3709.3 ms (3686.6–3787.0) | 30254.2 ms (30189.9–30664.6) | Byte-targeted control |
| `wide-75000:bytes128m-ra8` | `pr-a` | 3 (3 ok) | 5.43 GiB (5.32–5.53) | 3751.8 ms (3695.6–3837.6) | 30500.6 ms (30456.0–30888.1) | Byte-targeted control |
| `wide-unique-139p:bytes16m` | `main` | 3 (3 ok) | 2.44 GiB (2.39–2.58) | 542.2 ms (531.3–567.3) | 8550.3 ms (8545.1–8567.9) | Byte-targeted control |
| `wide-unique-139p:bytes16m` | `pr-a` | 3 (3 ok) | 2.51 GiB (2.47–2.60) | 575.6 ms (557.1–579.7) | 8361.2 ms (8149.0–8609.8) | Byte-targeted control |
| `vec-1536d:bsauto-rad` | `main` | 3 (3 ok) | 1.06 GiB (0.87–1.39) | 108.0 ms (106.1–2285.4) | 1156.1 ms (1088.1–1455.5) | Fixed-width zero cold-start wait |
| `vec-1536d:bsauto-rad` | `pr-a` | 3 (3 ok) | 1.08 GiB (1.05–1.11) | 117.0 ms (102.3–117.8) | 1270.6 ms (1171.3–1313.1) | Fixed-width zero cold-start wait |
| `vec-1536d:bsauto-ra32` | `main` | 3 (3 ok) | 0.97 GiB (0.97–1.06) | 107.3 ms (104.9–107.8) | 1203.2 ms (1135.8–1221.6) | Fixed-width zero cold-start wait |
| `vec-1536d:bsauto-ra32` | `pr-a` | 3 (3 ok) | 1.07 GiB (1.03–1.08) | 106.1 ms (103.8–108.8) | 1184.2 ms (1168.9–1189.2) | Fixed-width zero cold-start wait |
| `vec-1536d:bs1024-ra32` | `main` | 3 (3 ok) | 0.65 GiB (0.62–0.70) | 104.7 ms (93.7–116.8) | 1066.6 ms (1066.4–1127.6) | Non-target vector control |
| `vec-1536d:bs1024-ra32` | `pr-a` | 3 (3 ok) | 0.71 GiB (0.68–0.72) | 99.8 ms (94.0–110.7) | 1092.2 ms (1064.3–1138.4) | Non-target vector control |
| `narrow-mixed:bs1024` | `main` | 3 (3 ok) | 0.12 GiB (0.12–0.13) | 24.7 ms (23.9–44.1) | 80.5 ms (77.3–83.3) | Narrow scan no throttling |
| `narrow-mixed:bs1024` | `pr-a` | 3 (3 ok) | 0.12 GiB (0.12–0.12) | 22.0 ms (20.9–22.2) | 82.1 ms (76.8–100.8) | Narrow scan no throttling |
| `narrow-mixed:auto` | `main` | 3 (3 ok) | 0.13 GiB (0.13–0.13) | 14.8 ms (13.7–14.9) | 91.0 ms (83.5–92.6) | Narrow scan no throttling |
| `narrow-mixed:auto` | `pr-a` | 3 (3 ok) | 0.14 GiB (0.14–0.14) | 13.8 ms (13.4–14.0) | 103.8 ms (89.4–104.6) | Narrow scan no throttling |
| `v2.2-32b-zstd:bs1024` | `main` | 3 (3 ok) | 0.10 GiB (0.10–0.11) | 10.9 ms (10.5–21.7) | 21.1 ms (20.5–21.1) | Small-value scan zero extra latency |
| `v2.2-32b-zstd:bs1024` | `pr-a` | 3 (3 ok) | 0.11 GiB (0.11–0.11) | 9.2 ms (9.1–9.3) | 20.1 ms (19.0–20.4) | Small-value scan zero extra latency |
| `v2.2-4kb-zstd:bs1024` | `main` | 3 (3 ok) | 0.12 GiB (0.12–0.12) | 13.4 ms (12.1–15.9) | 31.1 ms (29.6–31.4) | Small-value scan zero extra latency |
| `v2.2-4kb-zstd:bs1024` | `pr-a` | 3 (3 ok) | 0.13 GiB (0.13–0.13) | 15.1 ms (14.9–15.2) | 26.3 ms (26.1–26.4) | Small-value scan zero extra latency |

### Full 5,014-trial 3-arm Linux cgroup-v2 matrix on pre-fix12 slim patch (`8bc680ab`)

Raw data: [results/verify_3arm_plan.json](results/verify_3arm_plan.json), [results/verify_3arm_release.json](results/verify_3arm_release.json). Totals: 2,520 timed scan trials, 2,422 canonical SHA-256 IPC hash trials (0 hash mismatches, 0 timeouts, 0 errors), 72 take processes. Harness script verdict: `HOLD` (`blocking: 174`, `needs_review: 145`; 24 of 174 `blocking` entries were OOM/headroom items, all on `pr-a` `wide-75000` / `4frag` `auto` under 8 GiB cap; 150 of 174 were positive unanimous paired metric medians under the harness's >0.0% rule).

Representative cells (full 840-cell table in `results/verify_3arm_release.json`):

| Case | Arm | Runs (ok, oom) | Peak memory median (min–max) | Scan wall median (min–max) | Scan CPU median (min–max) |
| --- | --- | --- | --- | --- | --- |
| `wide-wide-75000-bs1024-8g-0ms` | `main` | 3 (2 ok, 1 oom) | 7.14 GiB (6.98–8.00) | 3758.0 ms (3684.1–3832.0) | 33615.1 ms (33519.5–33710.7) |
| `wide-wide-75000-bs1024-8g-0ms` | `pr-a` | 3 (3 ok, 0 oom) | 5.49 GiB (5.46–5.56) | 6093.1 ms (5813.4–6179.9) | 31566.8 ms (31373.8–31821.3) |
| `wide-wide-75000-bs1024-8g-0ms` | `pr-ab` | 3 (3 ok, 0 oom) | 3.67 GiB (3.62–3.73) | 5671.5 ms (5537.0–5760.2) | 30645.9 ms (30300.4–30829.0) |
| `wide-wide-75000-bs1024-8g-50ms` | `main` | 3 (3 ok, 0 oom) | 7.73 GiB (7.69–7.85) | 5641.7 ms (5640.7–5647.1) | 33036.9 ms (32700.1–33055.0) |
| `wide-wide-75000-bs1024-8g-50ms` | `pr-a` | 3 (3 ok, 0 oom) | 6.10 GiB (5.68–6.22) | 5956.5 ms (5945.2–5957.4) | 31764.4 ms (31623.6–32392.4) |
| `wide-wide-75000-bs1024-8g-50ms` | `pr-ab` | 3 (3 ok, 0 oom) | 4.34 GiB (4.00–4.42) | 5905.1 ms (5879.7–5928.7) | 30622.3 ms (30530.5–30662.3) |
| `wide-wide-75000-auto-8g-0ms` | `main` | 3 (0 ok, 3 oom) | 8.00 GiB (8.00–8.00) | N/A | N/A |
| `wide-wide-75000-auto-8g-0ms` | `pr-a` | 3 (1 ok, 2 oom) | 8.00 GiB (7.79–8.00) | 23882.3 ms (23882.3–23882.3) | 33550.8 ms (33550.8–33550.8) |
| `wide-wide-75000-auto-8g-0ms` | `pr-ab` | 3 (3 ok, 0 oom) | 5.95 GiB (5.66–6.03) | 22293.3 ms (22198.1–22308.1) | 31479.1 ms (31264.6–31686.3) |
| `wide-wide-75000-auto-8g-50ms` | `main` | 3 (0 ok, 3 oom) | 8.00 GiB (8.00–8.00) | N/A | N/A |
| `wide-wide-75000-auto-8g-50ms` | `pr-a` | 3 (3 ok, 0 oom) | 7.07 GiB (6.59–7.96) | 23748.8 ms (23677.2–24075.9) | 33231.6 ms (32599.9–33885.9) |
| `wide-wide-75000-auto-8g-50ms` | `pr-ab` | 3 (3 ok, 0 oom) | 6.31 GiB (5.75–6.36) | 22344.5 ms (22332.9–22347.5) | 31783.2 ms (31112.2–31914.4) |
| `wide-wide-75000-auto-16g-0ms` | `main` | 3 (2 ok, 1 oom) | 15.22 GiB (14.43–16.00) | 4753.2 ms (4646.6–4859.9) | 35223.1 ms (34773.5–35672.7) |
| `wide-wide-75000-auto-16g-0ms` | `pr-a` | 3 (3 ok, 0 oom) | 8.08 GiB (8.01–8.37) | 23886.6 ms (23750.7–24083.6) | 33623.4 ms (33463.9–33856.7) |
| `wide-wide-75000-auto-16g-0ms` | `pr-ab` | 3 (3 ok, 0 oom) | 6.18 GiB (5.84–6.30) | 22281.6 ms (22272.5–22284.1) | 31554.1 ms (31323.9–31771.4) |
| `wide-wide-75000-bytes16m-8g-0ms` | `main` | 3 (3 ok, 0 oom) | 2.90 GiB (2.78–2.91) | 1266.1 ms (1263.5–1267.5) | 22825.1 ms (22664.9–22998.1) |
| `wide-wide-75000-bytes16m-8g-0ms` | `pr-a` | 3 (3 ok, 0 oom) | 1.87 GiB (1.87–1.97) | 16106.1 ms (15970.4–16442.7) | 19999.9 ms (19995.8–20516.2) |
| `wide-wide-75000-bytes16m-8g-0ms` | `pr-ab` | 3 (3 ok, 0 oom) | 2.19 GiB (2.14–2.19) | 13704.6 ms (13629.3–13871.9) | 18053.2 ms (17916.9–18536.6) |
| `wide-wide-75000-ra1-8g-0ms` | `main` | 3 (3 ok, 0 oom) | 3.02 GiB (2.94–3.15) | 23968.1 ms (23956.7–24010.0) | 29107.7 ms (29095.5–29194.5) |
| `wide-wide-75000-ra1-8g-0ms` | `pr-a` | 3 (3 ok, 0 oom) | 3.27 GiB (2.84–3.28) | 24142.4 ms (23999.5–24193.1) | 29314.8 ms (28898.6–29382.0) |
| `wide-wide-75000-ra1-8g-0ms` | `pr-ab` | 3 (3 ok, 0 oom) | 3.06 GiB (2.89–3.32) | 22592.9 ms (22579.7–22616.5) | 28765.5 ms (28681.3–28968.0) |
| `wide-wide-75000-ra64-8g-0ms` | `main` | 3 (3 ok, 0 oom) | 7.16 GiB (6.93–7.43) | 3656.0 ms (3537.5–3851.4) | 33981.8 ms (33811.7–33989.7) |
| `wide-wide-75000-ra64-8g-0ms` | `pr-a` | 3 (3 ok, 0 oom) | 5.75 GiB (5.17–5.80) | 6023.5 ms (6022.2–6596.9) | 31526.1 ms (31509.6–31537.7) |
| `wide-wide-75000-ra64-8g-0ms` | `pr-ab` | 3 (3 ok, 0 oom) | 3.47 GiB (3.42–3.57) | 5420.4 ms (5393.8–5439.7) | 30130.6 ms (30021.6–30147.1) |
| `wide-wide-unique-1p-bs1024-8g-0ms` | `main` | 3 (3 ok, 0 oom) | 5.73 GiB (5.73–5.73) | 2919.5 ms (2901.5–2940.7) | 14938.1 ms (14654.1–14943.4) |
| `wide-wide-unique-1p-bs1024-8g-0ms` | `pr-a` | 3 (3 ok, 0 oom) | 3.67 GiB (3.67–3.67) | 4167.7 ms (4119.3–4199.4) | 13714.7 ms (13664.6–14058.9) |
| `wide-wide-unique-1p-bs1024-8g-0ms` | `pr-ab` | 3 (3 ok, 0 oom) | 3.67 GiB (3.67–3.67) | 2906.2 ms (2868.6–2909.6) | 12742.6 ms (12243.9–12801.0) |
| `wide-wide-unique-139p-bs1024-8g-0ms` | `main` | 3 (3 ok, 0 oom) | 3.72 GiB (3.40–3.78) | 1542.9 ms (1432.8–1557.5) | 11754.9 ms (11527.3–12120.3) |
| `wide-wide-unique-139p-bs1024-8g-0ms` | `pr-a` | 3 (3 ok, 0 oom) | 3.03 GiB (2.95–3.10) | 2361.7 ms (2341.5–2489.1) | 10976.1 ms (10815.5–11114.4) |
| `wide-wide-unique-139p-bs1024-8g-0ms` | `pr-ab` | 3 (3 ok, 0 oom) | 2.33 GiB (2.28–2.36) | 2212.9 ms (2194.8–2294.7) | 10565.2 ms (10560.4–10719.3) |
| `fragments-wide-75000-4frag-fd-rad-8g-50ms` | `main` | 3 (1 ok, 2 oom) | 8.00 GiB (7.49–8.00) | 5775.5 ms (5775.5–5775.5) | 32931.6 ms (32931.6–32931.6) |
| `fragments-wide-75000-4frag-fd-rad-8g-50ms` | `pr-a` | 3 (3 ok, 0 oom) | 5.90 GiB (5.59–5.98) | 6040.4 ms (5999.8–6048.5) | 31378.0 ms (31179.1–31610.5) |
| `fragments-wide-75000-4frag-fd-rad-8g-50ms` | `pr-ab` | 3 (3 ok, 0 oom) | 4.24 GiB (4.19–4.28) | 5974.8 ms (5971.3–5994.6) | 30744.1 ms (30557.5–31474.4) |
| `fragments-wide-75000-4frag-fd-auto-8g-0ms` | `main` | 3 (0 ok, 3 oom) | 8.00 GiB (8.00–8.00) | N/A | N/A |
| `fragments-wide-75000-4frag-fd-auto-8g-0ms` | `pr-a` | 3 (1 ok, 2 oom) | 8.00 GiB (7.46–8.00) | 24254.8 ms (24254.8–24254.8) | 33135.9 ms (33135.9–33135.9) |
| `fragments-wide-75000-4frag-fd-auto-8g-0ms` | `pr-ab` | 3 (3 ok, 0 oom) | 6.20 GiB (5.95–6.44) | 22196.5 ms (22159.4–22264.0) | 31691.6 ms (31081.2–31963.7) |
| `byte-geometry-wide-75000-bytes128m-ra8-8g-0ms` | `main` | 3 (3 ok, 0 oom) | 5.12 GiB (5.07–5.28) | 3720.4 ms (3714.4–3728.6) | 30516.1 ms (30411.7–30961.4) |
| `byte-geometry-wide-75000-bytes128m-ra8-8g-0ms` | `pr-a` | 3 (3 ok, 0 oom) | 3.79 GiB (3.56–3.87) | 22100.8 ms (22070.4–22311.9) | 27929.9 ms (27800.2–28037.0) |
| `byte-geometry-wide-75000-bytes128m-ra8-8g-0ms` | `pr-ab` | 3 (3 ok, 0 oom) | 3.61 GiB (3.18–3.66) | 21192.0 ms (21143.0–21228.2) | 27289.4 ms (27122.1–27327.6) |
| `vector-vec-1536d-bsauto-ra32-8g-0ms` | `main` | 3 (3 ok, 0 oom) | 1.08 GiB (1.00–1.12) | 105.3 ms (103.6–109.9) | 1150.2 ms (1090.7–1342.4) |
| `vector-vec-1536d-bsauto-ra32-8g-0ms` | `pr-a` | 3 (3 ok, 0 oom) | 1.10 GiB (1.02–1.18) | 127.1 ms (125.2–149.6) | 1397.7 ms (1290.7–1510.1) |
| `vector-vec-1536d-bsauto-ra32-8g-0ms` | `pr-ab` | 3 (3 ok, 0 oom) | 1.08 GiB (1.03–1.15) | 139.1 ms (134.2–143.7) | 1346.2 ms (1332.1–1391.7) |
| `narrow-narrow-mixed-bs1024-8g-0ms` | `main` | 3 (3 ok, 0 oom) | 0.12 GiB (0.12–0.12) | 22.9 ms (22.7–23.2) | 76.3 ms (74.8–79.9) |
| `narrow-narrow-mixed-bs1024-8g-0ms` | `pr-a` | 3 (3 ok, 0 oom) | 0.12 GiB (0.12–0.12) | 23.0 ms (22.1–23.0) | 96.7 ms (83.3–106.2) |
| `narrow-narrow-mixed-bs1024-8g-0ms` | `pr-ab` | 3 (3 ok, 0 oom) | 0.12 GiB (0.11–0.12) | 22.6 ms (21.8–23.6) | 85.3 ms (84.9–126.4) |
| `small-v2.2-4kb-zstd-bs1024-8g-0ms` | `main` | 3 (3 ok, 0 oom) | 0.12 GiB (0.12–0.12) | 10.6 ms (10.6–11.8) | 27.4 ms (27.3–29.8) |
| `small-v2.2-4kb-zstd-bs1024-8g-0ms` | `pr-a` | 3 (3 ok, 0 oom) | 0.12 GiB (0.12–0.12) | 15.2 ms (15.1–15.5) | 26.1 ms (25.8–26.5) |
| `small-v2.2-4kb-zstd-bs1024-8g-0ms` | `pr-ab` | 3 (3 ok, 0 oom) | 0.12 GiB (0.12–0.12) | 14.7 ms (14.4–14.9) | 25.3 ms (24.7–25.7) |
| `off-wide-75000-bs1024-8g-0ms` (`LANCE_DECODE_READAHEAD_BYTES=0`) | `main` | 3 (3 ok, 0 oom) | 7.29 GiB (6.95–7.31) | 3676.7 ms (3617.9–3761.6) | 33621.4 ms (33582.0–33772.6) |
| `off-wide-75000-bs1024-8g-0ms` (`LANCE_DECODE_READAHEAD_BYTES=0`) | `pr-a` | 3 (3 ok, 0 oom) | 7.20 GiB (7.11–7.30) | 3940.0 ms (3745.2–3976.3) | 33794.0 ms (33353.1–33958.1) |
| `off-wide-75000-bs1024-8g-0ms` (`LANCE_DECODE_READAHEAD_BYTES=0`) | `pr-ab` | 3 (0 ok, 3 oom) | 8.00 GiB (8.00–8.00) | N/A | N/A |
| `off-wide-75000-auto-16g-0ms` (`LANCE_DECODE_READAHEAD_BYTES=0`) | `main` | 3 (3 ok, 0 oom) | 14.17 GiB (13.99–15.24) | 5046.8 ms (4515.9–7050.4) | 35143.9 ms (34935.3–35624.7) |
| `off-wide-75000-auto-16g-0ms` (`LANCE_DECODE_READAHEAD_BYTES=0`) | `pr-a` | 3 (3 ok, 0 oom) | 13.42 GiB (11.88–15.45) | 6325.8 ms (4654.5–6593.8) | 35119.6 ms (35083.3–35256.8) |
| `off-wide-75000-auto-16g-0ms` (`LANCE_DECODE_READAHEAD_BYTES=0`) | `pr-ab` | 3 (0 ok, 3 oom) | 16.00 GiB (16.00–16.00) | N/A | N/A |

### Single-batch RSS check on `wide-75000` (1 run per configuration, unconstrained host process)

Raw data: [results/main_ra1_rss_check.txt](results/main_ra1_rss_check.txt). Single run (not a multi-run benchmark); recorded as an observation alongside the cgroup trials above.

| Configuration | Build | Batches | Wall time | `ru_maxrss` |
| --- | --- | ---: | ---: | ---: |
| `batch_size=8192, batch_readahead=1` | `main` (`d5977c42f`) | 10 | 23.73 s | 8.35 GiB |
| `options={}` (default `1 GiB` budget) | `pr-a` (pre-fix12 `8bc680ab`) | 10 | 23.73 s | 7.70 GiB |
| `options={}` (default `1 GiB` budget) | `pr-ab` (pre-fix12 `8bc680ab` + `pr2_compact_full.patch`) | 10 | 22.24 s | 6.34 GiB |

## Deviations from the handoff

- The initial Route A brief in `handoff.md` scoped changes primarily to `filtered_read.rs` plus a lightweight byte budget and mentioned using `file_size_bytes / physical_rows` to skip cold-start probing on small variable-width datasets. Across adversarial review rounds R1–R5, the implementation expanded to 19 files across 5 crates (`lance`, `lance-table-runtime`, `lance-table`, `lance-file`, `lance-encoding`, plus `lance-arrow`) and always probes unmeasured variable-width projections regardless of file size.
- After Run 25/27 user approval to slim scope, R4/R5 additions (`replay.rs` Arrow IPC disk spill, `gather.rs` result reclamation, `partitions.rs` volatile filter checkpoint replay, and `rust/lance-arrow/src/deepcopy.rs`) were removed, returning to 15 files across 5 crates (`lance`, `lance-table-runtime`, `lance-table`, `lance-file`, `lance-encoding`). The removed `deepcopy.rs` diff is preserved at `results/standalone_fix_deepcopy.patch`.
- Commit `a1a06db5b` modified `read_progress.rs`, `decode_budget.rs`, and `filtered_read.rs` after the 5,014-trial `verify_3arm.py` run completed. Only an 11-case targeted 3-repeat cgroup-v2 comparison (`main` vs `pr-a`) was run on `a1a06db5b`; the full 5,014-trial matrix and `pr-ab` wheel were not rerun on `a1a06db5b`.

## Anomalies (observed, not explained)

- In `results/targeted_fix12_raw.json`:
  - `wide-75000:bs1024` (`main` repeat 1–3): wall times spanned `3482.4 ms` to `29810.8 ms` with peak memory `7.41 GiB` to `8.00 GiB`; `pr-a` spanned `5748.4 ms` to `17788.8 ms` with peak memory `5.22 GiB` to `7.34 GiB`.
  - `vec-1536d:bsauto-rad` (`main`): one repeat took `2285.4 ms` (peak `1.39 GiB`) vs `106.1 ms` and `108.0 ms` on the other two repeats.
  - `narrow-mixed:bs1024` (`main`): one repeat took `44.1 ms` vs `23.9 ms` and `24.7 ms`.
  - `v2.2-32b-zstd:bs1024` (`main`): one repeat took `21.7 ms` vs `10.5 ms` and `10.9 ms`.
- In `results/main_ra1_rss_check.txt`: on `wide-75000` with `batch_size=8192, batch_readahead=1`, `ru_maxrss` increased monotonically across batches (`b=1: 2.88 GiB`, `b=2: 4.72 GiB`, `b=5: 5.94 GiB`, `b=7: 7.20 GiB`, `b=8: 7.93 GiB`, `b=9: 8.35 GiB`).
- In `results/verify_3arm_release.json`: on `off-wide-75000-bs1024-8g-0ms` and `off-wide-75000-auto-16g-0ms` (`LANCE_DECODE_READAHEAD_BYTES=0`), `pr-ab` recorded `0/3` ok (`3/3` `oom_kill`), while `main` and `pr-a` recorded `3/3` ok.

## Not done

- Full 5,014-trial `verify_3arm.py` rerun on current implementation commit `a1a06db5b`.
- Rebuilding frozen `pr_ab_cand` wheel with `a1a06db5b` + `pr2_compact_full.patch`.
- Re-running the 10x concurrency stress suite (`LANCE_CPU_THREADS=1` and default pool) and doctests on `a1a06db5b` (last run on pre-fix12 `8bc680ab`).
- Creating a pure PR branch, pushing any branch to `origin`, or opening any upstream PR.
- Creating a branch or PR for `results/standalone_fix_deepcopy.patch`.

## Files

| Path | Purpose | sha256 |
| --- | --- | --- |
| `review/issue-10526/README.md` | Execution record for this round | — |
| `review/issue-10526/handoff.md` | Verbatim thread scope/decisions and archived ECS dev prompt | `21ca0086f3c2025eed1647d17161a57e2cc2a327de7a20dd3f4b3ea5fafb3e31` |
| `review/issue-10526/results/environment.txt` | `lance-ecs` hardware, OS, toolchain, `.so` and patch sha256 receipts | `dce45aa4a6b525f3cddaf0fccd6e52aa98043de3c599f8d09cc7a43c798cfb57` |
| `review/issue-10526/results/rust-checks.txt` | Raw `cargo fmt`/`test`/`clippy` outputs from `verify_fix12.log` and `verify_slim.log` | `42a1fc0b655ed39e7f1e9cc6a9e195241693724eb71aac53ec3e4ead9140b669` |
| `review/issue-10526/results/patch_evolution.txt` | Patch size/file progression (V0–R5–slim–current) and per-file prod/test line breakdown | `98640f4616d04a9e618753a4bedf0a8512b33985775f0ef78197f079a2fd20b6` |
| `review/issue-10526/results/targeted_fix12_raw.json` | Raw 66-trial JSON (`spec`, `cgroup`, `result`) for 11-case targeted cgroup-v2 run on `a1a06db5b` | `e262286c018b350fdcf70dbe0647214f6e3b5592945b5342e79d25c3f17d4e1c` |
| `review/issue-10526/results/verify_3arm_plan.json` | Full `verify_3arm.py` plan, fixtures, arms, and script sha256 provenance | `73c81ced699f3148453f97db93b696b5aa5ad44d73778727216f2cab683f4ab5` |
| `review/issue-10526/results/verify_3arm_release.json` | Raw 5,014-trial `verify_3arm.py` summary JSON for pre-fix12 slim patch `8bc680ab` | `7d0069cf935bff07037e17271301088d37b4eb3a9d3ea75b06069368a4d3d7ab` |
| `review/issue-10526/results/main_ra1_rss_check.txt` | Single-run per-batch `ru_maxrss` log on `wide-75000` (`main bs=8192 ra=1`, `pr-a`, `pr-ab`) | `82c020402689839d6610ba3616f52373554313a6c9b485aad7f5781727dea04f` |
| `review/issue-10526/results/standalone_fix_deepcopy.patch` | Detached 292-line `rust/lance-arrow/src/deepcopy.rs` patch excluded from `a1a06db5b` | `9777119d894c3813cc3a21124f024823413ddb628c195cb63a11c4fb66f307e9` |
