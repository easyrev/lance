# Issue 7168: add-columns-blob-descriptors — execution record

Handoff: [handoff.md](handoff.md) (verbatim). This record states facts only; reviewers judge them.

## Branches and commits

| Role | Ref | Commit |
| --- | --- | --- |
| Pure PR | `fix/7168-add-columns-blob-descriptors` | `6c3cf03997cfc6c25d2edf2b43bb0e9a6e07370f` (tree `507ada24d7dc681adc392d91cc66cdb56ec86b90`, identical to tested commit `ec50f1657f823db1a07ae9a6e4f83ab6eae0a890`) |
| Tested commit | unpublished worktree commit | `ec50f1657f823db1a07ae9a6e4f83ab6eae0a890` (tree `507ada24d7dc681adc392d91cc66cdb56ec86b90`) |
| Review | `review/7168-add-columns-blob-descriptors` | this commit (`git rev-parse HEAD`) |
| Upstream baseline | `upstream/main` | `d4f3257175a0e796cfe5eaf402d01bb2f60548b9` |
| Upstream PR | not opened | — |

Sibling approaches (if any): none

## Environment

- Host: Apple M1 Pro, 10 logical CPUs, 32 GiB RAM (`34,359,738,368` bytes), macOS `27.3.1` (`BuildVersion 26C91`, `aarch64-apple-darwin`).
- Rust toolchain: `rustc 1.98.1 (48a229cea 2026-09-01)`, `cargo 1.98.1 (797e8a9bc 2026-08-05)`, LLVM `22.1.8`.
- Python environment (`python/.venv` via `uv`): Python `3.13.13`, `pytest 8.4.2`, `pytest-xdist 3.8.0`, `anyio 4.14.2`, `maturin` development extension `python/python/lance/lance.abi3.so`.
- Lockfile diff across `Cargo.lock`, `python/Cargo.lock`, and `java/lance-jni/Cargo.lock`: `0` bytes changed.

## Commands run

```bash
cargo nextest run -p lance schema_evolution
cargo nextest run -p lance blob
cargo nextest run -p lance test_add_columns_sql_copy_keeps_extension_type
cargo fmt --all -- --check
cargo clippy -p lance -p lance-table-runtime --tests -- -D warnings
cd python && make install
cd python && uv run pytest python/tests/test_blob.py -k "add_columns"
cd python && uv run make build
cd python && uv run pytest python/tests/test_blob.py
cd python && uv run pytest python/tests/test_schema_evolution.py -k "checkpoint or cache"
cd python && uv run make lint
```

## Results

| Metric | Build | Tested commit | Runs | Median | Min–max | Handoff criterion | Raw data |
| --- | --- | --- | --- | --- | --- | --- | --- |
| `cargo nextest run -p lance schema_evolution` | candidate | `ec50f1657f` | 1 | 324/324 exit 0 (19,509 skipped, 7.018 s) | — | Rust `schema_evolution` suite (`BatchUDF`, `SqlExpressions`, `read_columns=None`, nested descriptors, extension metadata) | `logs/lance7168-base.log` |
| `cargo nextest run -p lance blob` | candidate | `ec50f1657f` | 1 | 928/928 exit 0 (18,905 skipped, 15.512 s) | — | Rust `blob` suite (all storage kinds, v2.0/v2.1 binary blob metadata, hybrid UDTF, managed blobs) | `logs/lance7168-blob.log` |
| `cargo nextest run -p lance test_add_columns_sql_copy_keeps_extension_type` | candidate | `ec50f1657f` | 1 | 1/1 exit 0 (0.051 s) | — | Extension-type metadata preservation for UUID/JSON vs stripping `lance.blob.v2` on unloaded descriptor copies | `logs/lance7168-extension.log` |
| `cargo fmt --all -- --check` | candidate | `ec50f1657f` | 1 | exit 0 (0 lines output) | — | Rust formatting check | `logs/lance7168-fmt.log` |
| `cargo clippy -p lance -p lance-table-runtime --tests -- -D warnings` | candidate | `ec50f1657f` | 1 | exit 0 (0 Clippy diagnostics) | — | Rust lint check | `logs/lance7168-clippy.log` |
| `cd python && uv run pytest python/tests/test_blob.py` (release + dev extension builds) | candidate | `ec50f1657f` | 2 | 464/464 exit 0 (23.31 s on dev build) | 464–464 | Python `test_blob.py` including 4-kind (`inline`, `packed`, `dedicated`, `external` `initial_bases`), `read_columns=None`, SQL expressions, and `UDFCheckpointStore` resume | `logs/lance7168-release-tests.log`, `logs/lance7168-pytest.log`, `logs/lance7168-targeted2.log` |
| `cd python && uv run pytest python/tests/test_schema_evolution.py -k "checkpoint or cache"` | candidate | `ec50f1657f` | 1 | 49/49 exit 0 (63 deselected) | — | Python `UDFCheckpointStore` compatibility | `logs/lance7168-py-checkpoints.log` |
| `cd python && uv run make lint` | candidate | `ec50f1657f` | 1 | exit 0 | — | Python lint (`ruff`, `mypy`, and Rust binding check via `make lint`) | `logs/lance7168-python-lint.log`, `logs/lance7168-ruff.log`, `logs/lance7168-commit.log` |

## Deviations from the handoff

- Commit `ec50f1657f823db1a07ae9a6e4f83ab6eae0a890` originally contained an issue reference trailer in its commit message; before pushing to the fork, the commit message was reworded to `6c3cf03997cfc6c25d2edf2b43bb0e9a6e07370f` to remove the GitHub issue reference per branch commit-ref rules. Both `ec50f1657f823db1a07ae9a6e4f83ab6eae0a890` and `6c3cf03997cfc6c25d2edf2b43bb0e9a6e07370f` have identical Git tree `507ada24d7dc681adc392d91cc66cdb56ec86b90` (`git diff ec50f1657f823db1a07ae9a6e4f83ab6eae0a890 6c3cf03997cfc6c25d2edf2b43bb0e9a6e07370f` is empty); tests were not rerun after the message-only commit rewrite.
- On the first targeted Python test run (`logs/lance7168-targeted.log`, exit code 1, `4` of `6` selected cases exiting non-zero), the new four-kind test fixture used default table options (`lance.blob.managed=true`), under which packed and dedicated blobs emitted managed descriptor kind `4` (`[0, 4, 4, 3, None, 0]`) instead of raw kinds `1` and `2` (`[0, 1, 2, 3, None, 0]`). Setting `lance.blob.managed=false` on the four-kind fixture exercised kinds `0, 1, 2, 3` (`logs/lance7168-targeted2.log`, `6/6` exit 0), and managed kind `4` was also exercised under default settings.
- All builds and tests ran locally on macOS `arm64`; no Linux VM run was executed.

## Anomalies (observed, not explained)

- Cargo builds on macOS `arm64` emitted `lance-linalg` build-script notices that optional `FP16`/`BF16` SIMD kernels were skipped, and `ld` emitted `warning: linker stderr: ld: __eh_frame section too large (max 16MB) to encode dwarf unwind offsets in compact unwind table` when linking debug `liblance.dylib` (`logs/lance7168-build.log`, `logs/lance7168-base.log`). Zero Rust compiler, Clippy, or pytest warnings were emitted.

## Not done

- Throughput or memory benchmarks were not requested by the handoff and were not measured.
- Linux `x86_64` verification was not measured.
- No upstream PR or issue comment was created.

## Files

| Path | Purpose | sha256 |
| --- | --- | --- |
| `handoff.md` | Verbatim task prompt | `a6f240f51a9be5fe933af7d7d4458eeb0d168905c48513c1b042c56fe8fe031f` |
| `logs/lance7168-base.log` | Raw command output log | `30522701ae4aa5f9e8190b75f27959e2e8b34be89a91dc544f5eb1d53e2d71f1` |
| `logs/lance7168-blob.log` | Raw command output log | `41204cc66c21635cff55ba044366f847c7ab7469198096cee4a0c3f493f5039d` |
| `logs/lance7168-build.log` | Raw command output log | `0b6f3d0a00588d5b3491425f3d2e6dd2f2689faa81419d90032cd1be2db2c401` |
| `logs/lance7168-clippy.log` | Raw command output log | `3d7bfa687d7d58ae9f95b8107bf4819460c7d62d8038ddf1ce7d6f657b98335f` |
| `logs/lance7168-commit.log` | Raw command output log | `489076655c8004a80218b07333bcce5207668b8c2efdddea63438d84c87b1580` |
| `logs/lance7168-extension.log` | Raw command output log | `c5420e2ebe228572ef8557e6abfa1e62b45ca6110b30ab637aabf009fef9d994` |
| `logs/lance7168-fmt.log` | Raw command output log | `e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855` |
| `logs/lance7168-install.log` | Raw command output log | `1e4a3b64af0cab2dcfc4f142c390d7a454cc1bbe66039f6aa166daa72bef3b7f` |
| `logs/lance7168-py-checkpoints.log` | Raw command output log | `fe209f8f0b070a00a8f71f196261c5f0d16db48f1c4f25ae627bdf4016c700ef` |
| `logs/lance7168-pytest.log` | Raw command output log | `f1573236d16bcb2a5ccbe59f88fff972e61fd8209cd93d6898823c805d23eaa6` |
| `logs/lance7168-python-lint.log` | Raw command output log | `3811afe076b4c19c6dd6346f6c1c7fa7c2bf2ab0373de76be42b52791fcd8202` |
| `logs/lance7168-release-tests.log` | Raw command output log | `e3468fb0691e730f5b96d8ca0e9682628e4e0d2461de28defbd79bf382f33904` |
| `logs/lance7168-ruff.log` | Raw command output log | `413a709001976657cb743636fd34e48fc41d8d302d665460d3f874b3313da127` |
| `logs/lance7168-targeted.log` | Raw command output log | `88ae5a2ed140f40d53d181e353b07dd5dd890d61d7e0ea601d0738b688d9d190` |
| `logs/lance7168-targeted2.log` | Raw command output log | `c47d34a4335c9060da2e3b4cf4ffee459a760ba8cdcf57f9bddda26b9775d5fc` |
| `SHA256SUMS` | SHA-256 manifest of all files in `review/issue-7168/` | — |
