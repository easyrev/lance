# Issue 7168: add-columns-blob-descriptors — execution record

Handoff: [handoff.md](handoff.md) (verbatim, GCP identifiers redacted). This record states facts only; reviewers judge them.

## Branches and commits

| Role | Ref | Commit |
| --- | --- | --- |
| Pure PR | `fix/7168-add-columns-blob-descriptors` | `79430609b587bedad9c716a393337705fd4e11a1` (2 commits off `d4f3257175`: `6c3cf03997`, `79430609b5`) |
| Review | `review/7168-add-columns-blob-descriptors` | this commit (`git rev-parse HEAD`) |
| Upstream baseline | `upstream/main` | `d4f3257175a0e796cfe5eaf402d01bb2f60548b9` |
| Upstream PR | `https://github.com/lance-format/lance/pull/13574` | — |

Sibling approaches (if any): none

## Environment

- Linux verification VM: GCP Compute Engine Spot `n2-standard-64` (`us-central1-a`, `<gcp-project>`, 64 vCPUs, Ubuntu `24.04.5 LTS` `x86_64`), `rustc 1.98.1` (`linux-mixed-blob/environment.log`).
- Round-1 Python & macOS test host: Apple M1 Pro, 10 CPUs, 32 GiB RAM, macOS `27.3.1`, Python `3.13.13`, `pytest 8.4.2`.

## Commands run

```bash
cargo nextest run -p lance mixed_blob_inputs
cargo nextest run -p lance schema_evolution
cargo nextest run -p lance blob
cargo fmt --all -- --check
cargo clippy --all --tests --benches -- -D warnings
```

## Results

| Metric | Build | Tested commit | Runs | Median | Min–max | Handoff criterion | Raw data |
| --- | --- | --- | --- | --- | --- | --- | --- |
| Mixed-blob cases before `SomeBlobsBinary` change | pre-fix (`6c3cf03997` + new tests) | `6c3cf03997` | 1 | 6/6 non-zero exit | — | Differential check on mixed legacy + v2 blob cases | `linux-mixed-blob/before-fix.log` |
| `cargo nextest run -p lance schema_evolution` | candidate | `79430609b5` | 1 | 330/330 exit 0 | — | Rust `schema_evolution` suite including 6 mixed legacy + v2 top-level and nested SQL/UDF cases | `linux-mixed-blob/schema_evolution.log` |
| `cargo nextest run -p lance blob` | candidate | `79430609b5` | 1 | 934/934 exit 0 | — | Rust `blob` suite | `linux-mixed-blob/blob.log` |
| `cargo fmt --all -- --check` | candidate | `79430609b5` | 1 | exit 0 | — | Formatting check | `linux-mixed-blob/fmt.log` |
| `cargo clippy --all --tests --benches -- -D warnings` | candidate | `79430609b5` | 1 | exit 0 (0 diagnostics) | — | Workspace-wide Clippy check | `linux-mixed-blob/clippy.log` |
| GCP VM & disk teardown audit | host audit | — | 1 | 0 temporary VMs/disks remaining; 2 pre-existing VMs `TERMINATED` | — | GCP teardown verification | `linux-mixed-blob/cleanup.log`, `linux-mixed-blob/after.log` |

## Deviations from the handoff

- GCP project ID, pre-existing VM names, and IP addresses in `handoff.md` and `linux-mixed-blob/*.log` were replaced with placeholders.

## Anomalies (observed, not explained)

- None observed in the Linux verification run.

## Not done

- Throughput benchmarks were not requested and were not measured.

## Files

| Path | Purpose | sha256 |
| --- | --- | --- |
| `handoff.md` | Verbatim task prompt (GCP identifiers redacted) | `58c40a27ba294f014ddf1c49d707fdc87c0394353474d3b42c023ad3ec83c506` |
| `linux-mixed-blob/after.log` | Linux x86_64 verification or cleanup log | `b139704eb16c076a218b3f150b7d0b0351d4d5ccfc94fbf15ae63a172ed2d8d8` |
| `linux-mixed-blob/before-fix.log` | Linux x86_64 verification or cleanup log | `866fbe57f2290cc63959049b1585b1af95d97bade37b3b16a6c7d753d2ae366a` |
| `linux-mixed-blob/before.log` | Linux x86_64 verification or cleanup log | `2fc99b14b00d3505167490971b780911f3b05b0de3682050452a0991b58f5ca5` |
| `linux-mixed-blob/blob.log` | Linux x86_64 verification or cleanup log | `23c6f5eb87308d9354818064c221cadafb3c72c0169b8235e8b31becdf4430b8` |
| `linux-mixed-blob/cleanup.log` | Linux x86_64 verification or cleanup log | `d30fc668ff6314aad6b53264c88cad854fba760d50ea562cff398aec8e7e9361` |
| `linux-mixed-blob/clippy.log` | Linux x86_64 verification or cleanup log | `3ca67cc3d4a68b4637eb8f1280564c87346ff98b338eab8884c662dbf4716cfa` |
| `linux-mixed-blob/create.log` | Linux x86_64 verification or cleanup log | `696e9c366725de0729a7941b1ff911d58b78b8284d8a69ec6a900763d1eda002` |
| `linux-mixed-blob/delete.log` | Linux x86_64 verification or cleanup log | `52a61f6259043b4a429dda50b1f76c4c0cd7737d0bfc8c1a57f333ef302b2e93` |
| `linux-mixed-blob/environment.log` | Linux x86_64 verification or cleanup log | `dfe47c19efeb44b6e8fab11a4ef58d8ad20b9a97568ac4d89debb616b0e98f24` |
| `linux-mixed-blob/fmt.log` | Linux x86_64 verification or cleanup log | `e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855` |
| `linux-mixed-blob/lint.log` | Linux x86_64 verification or cleanup log | `db09094e9d8c7eab17df1f10a35e1f0ddd15a4b4e90235595a71dc0843ea105d` |
| `linux-mixed-blob/results.txt` | Linux x86_64 verification or cleanup log | `027169574c6b226ad571830d73afba35f4e9b1904a8880f2eb1cf3650bc9679a` |
| `linux-mixed-blob/running.log` | Linux x86_64 verification or cleanup log | `f3820d87665bec7f7f7a61529c0bf62f13e7a52de6a43925babe9688613760cd` |
| `linux-mixed-blob/schema_evolution.log` | Linux x86_64 verification or cleanup log | `96c40c736be2be1660a1e8dfd2c96b6a99dab1d21764350635b5d225cfb79be4` |
| `linux-mixed-blob/verify.log` | Linux x86_64 verification or cleanup log | `3b706c79b8a1616d3e34244b686e74daa1c7f269146b00a3992d213f4901ef6f` |
| `logs/*.log` | Round-1 macOS Python and Rust verification logs | see `SHA256SUMS` |
| `SHA256SUMS` | SHA-256 manifest of all files in `review/issue-7168/` | — |
