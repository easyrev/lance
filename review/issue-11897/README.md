# Issue 11897: miniblock-fsl-sharding — execution record

Handoff: [handoff.md](handoff.md) (verbatim, GCP identifiers redacted). This record states facts only; reviewers judge them.

## Branches and commits

| Role | Ref | Commit |
| --- | --- | --- |
| Pure PR | `perf/11897-miniblock-fsl-sharding` | `bc80296629c0f1e9671d007ba9ed7cf8632ab170` (tree `8e531e2b5f29beb39b3d81bae9c80601a7625f46`, identical to Linux-tested commit `9578b01a6ebf519b8be18a9b866f3716810f6559`) |
| Review | `review/11897-miniblock-fsl-sharding` | this commit (`git rev-parse HEAD`) |
| Upstream baseline | `upstream/main` | `4dfe9c6093fc95b0ac140b3397a4b5ea696132ef` |
| Upstream PR | pending creation | — |

Sibling approaches (if any): `review/11897-miniblock-stream`, `review/11897-wide-list-groups`

## Environment

- Linux verification VM: GCP Compute Engine Spot `n2-standard-64` (`us-central1-a`, 64 vCPUs, 251 GiB RAM, Ubuntu `24.04.5 LTS` `x86_64`, Linux `7.0.0-1022-gcp`), `rustc 1.98.1 (48a229cea 2026-09-01)`.
- FileReader paired measurement host (earlier round on identical `enable_sharding_for` positive-dimension `FixedSizeList` unwrapping): Apple M1 Pro, 10 CPUs, 32 GiB RAM, macOS `27.3.1` (`aarch64-apple-darwin`), `rustc 1.98.1`, `--profile release-with-debug --locked`.

## Commands run

```bash
cargo fmt --all -- --check
cargo clippy --all --tests --benches -- -D warnings
cargo nextest run --workspace -E 'package(lance-encoding)'
python3 -B review/issue-11897/verify.py
```

## Results

| Metric | Build | Tested commit | Runs | Median | Min–max | Handoff criterion | Raw data |
| --- | --- | --- | --- | --- | --- | --- | --- |
| `cargo fmt --all -- --check` | candidate | `9578b01a6e` | 1 | exit 0 | — | Formatting check | `fmt.log` |
| `cargo clippy --all --tests --benches -- -D warnings` | candidate | `9578b01a6e` | 1 | exit 0 (0 diagnostics) | — | Workspace-wide Clippy check | `clippy.log` |
| `cargo nextest run --workspace -E 'package(lance-encoding)'` | candidate | `9578b01a6e` | 1 | 9,653/9,653 exit 0 (3 skipped) | — | `lance-encoding` test suite including `ListShape::FixedSizeList` and `Int32×0` / `Boolean×3` / `Utf8×3` unsharded guards | `nextest.log` |
| `2.2` `dense` (`300 MiB` `List<FixedSizeList<f32, 3>>`, 1 page) `first`-batch bytes / `read_iops` | baseline vs candidate | `d4f3257175` vs `ee6d7031b6` | 3 + 3 | `317,235,200` (`21` IOPS) → `34,572,032` (`4` IOPS) | `317,235,200–317,235,200` → `34,572,032–34,572,032` | Early-stop first-batch bytes read and IOPS (`2.2`) | `measurements.csv` |
| `2.2` `dense` `full`-scan peak RSS (MiB) | baseline vs candidate | `d4f3257175` vs `ee6d7031b6` | 3 + 3 | `332.81` → `112.14` | `332.42–333.03` → `111.84–112.31` | Full-scan peak RSS (`2.2`) | `measurements.csv` |
| `2.3` `dense` (`300 MiB` `List<FixedSizeList<f32, 3>>`, 1 page) `first`-batch bytes / `read_iops` | baseline vs candidate | `d4f3257175` vs `ee6d7031b6` | 3 + 3 | `316,033,189` (`21` IOPS) → `33,713,285` (`4` IOPS) | `316,033,189–316,033,189` → `33,713,285–33,713,285` | Early-stop first-batch bytes read and IOPS (`2.3`) | `measurements.csv` |
| `2.3` `dense` `full`-scan peak RSS (MiB) | baseline vs candidate | `d4f3257175` vs `ee6d7031b6` | 3 + 3 | `332.33` → `144.56` | `332.17–334.56` → `144.33–145.16` | Full-scan peak RSS (`2.3`) | `measurements.csv` |
| Paired row-digest SHA-256 parity | baseline vs candidate | `d4f3257175` vs `ee6d7031b6` | 80 | 80/80 identical digests | 80–80 | Row-by-row digest parity | `measurements.csv`, `digests/`, `verify.py` |

## Deviations from the handoff

- The standalone `rust/lance-encoding/Cargo.toml` `tokio` `time` dev-dependency edit was split out into its own branch (`test/encoding-standalone-tokio-time`) and excluded from `perf/11897-miniblock-fsl-sharding`.
- Commit author metadata on `a3_slim.patch` (`Lance Benchmark <benchmark@localhost>` on the temporary VM, commit `9578b01a6ebf519b8be18a9b866f3716810f6559`) was rewritten to `easyrev <easyrev@outlook.com>` (`bc80296629c0f1e9671d007ba9ed7cf8632ab170`), preserving identical Git tree `8e531e2b5f29beb39b3d81bae9c80601a7625f46`.
- GCP project ID and pre-existing VM names in `handoff.md` were replaced with placeholders.

## Anomalies (observed, not explained)

- Under format `2.3`, outer-null `List<FixedSizeList<f32, 3>>` defaults to `Sparse` layout (`1` page, `308,885,284` bytes read on `first` batch of `28` rows in both baseline and candidate).

## Not done

- Full-scan wall-clock latency on high-RTT remote object storage was not measured.
- `Sparse Planar` page sharding in format `2.3` was not modified.

## Files

| Path | Purpose | sha256 |
| --- | --- | --- |
| `handoff.md` | Raw script, log, patch, or measurement | `6f677646194587b00db3cd38ead7313f22a97f2fc2ec0c622aeb30d4d8a1b558` |
| `a3_slim.patch` | Raw script, log, patch, or measurement | `dfb713a6f330eebe6d7246a0386ca502188e4fa3cf4f27deb3551041322fb915` |
| `a3.sh` | Raw script, log, patch, or measurement | `433b4626731398e45fad1949b1feea595fc51ce6ec59c228899808682eb79b24` |
| `fmt.log` | Raw script, log, patch, or measurement | `937ed138211fcfe2607cc25fa4c0da31f249413a292db30573c518858c5a3916` |
| `clippy.log` | Raw script, log, patch, or measurement | `6f9ecde5955cc1f60c90857f223c0e9cec8174b2c0f54fa043d3988fad76dfc1` |
| `nextest.log` | Raw script, log, patch, or measurement | `f42e929ad261b2ca81ad0130cf5c2809ec33558bb53d34dcdbfd595f348acf15` |
| `steps.log` | Raw script, log, patch, or measurement | `be3968eb990b4945931d52fae2dbdde0acc29b72439dff790fdfea815544601a` |
| `measurements.csv` | Raw script, log, patch, or measurement | `fcbb6c0addc91fb39e484b3c5255e7de30070a6a206c47173cccc82b46de4a45` |
| `matrix.log` | Raw script, log, patch, or measurement | `cb6622214fce190b87c2982e58ccd1c72dc918e4c7002e54bc42f8dc7658734c` |
| `verify.py` | Raw script, log, patch, or measurement | `d14e20683ab35a5c22d5003403300a21ab7687844ae7abafb77eac5a93b3bdca` |
| `digests/*` | 40 binary 8-byte-per-row digest files | see `SHA256SUMS` |
| `SHA256SUMS` | SHA-256 manifest of all files in `review/issue-11897/` | — |
