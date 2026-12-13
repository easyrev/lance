#!/usr/bin/env bash
# Correctness only. Same dataset, session, projection and dataset hash as shared_run.py.
# A short pause models consumers temporarily retaining their first batches.
set -euo pipefail
umask 077
ROOT="$(pwd -P)"
export RUSTUP_TOOLCHAIN=1.98.1 CARGO_BUILD_JOBS=10 CARGO_TERM_COLOR=never CARGO_TERM_PROGRESS_WHEN=never
export CARGO_TARGET_DIR="$ROOT/ci-sandbox/target"
unset RUSTFLAGS CARGO_ENCODED_RUSTFLAGS
test -f shared-tree/rust/lance/examples/shared_probe.rs
git -C shared-tree apply -R --check "$ROOT/read.patch"
python3 - <<'PY'
from pathlib import Path
p=Path("shared-tree/rust/lance/examples")
s=(p/"shared_probe.rs").read_text()
i=s.index("async fn shared_check(")
main=s[:i]
s=s[i:]
for before,after in [
    ("Barrier::new(4)", "Barrier::new(24)"),
    ("for job in 0..4 {","for job in 0..24 {"),
    ("assert_eq!(completed.len(), 4);", "assert_eq!(completed.len(), 24);"),
    ('"shared":4,','"shared":24,'),
    ("                rows = end;", """                if rows == 0 {
                    tokio::time::sleep(Duration::from_millis(100)).await;
                }
                rows = end;""")]:
    assert s.count(before)==1,before
    s=s.replace(before,after)
(p/"contend.rs").write_text(main+s)
PY
cd shared-tree
sha256sum "$ROOT/read.patch" rust/lance/examples/contend.rs Cargo.lock
(time nice -n 12 cargo build --profile ci --locked --no-default-features -p lance --example contend) >"$ROOT/logs/build-contend.log" 2>&1 || { tail -16 "$ROOT/logs/build-contend.log"; exit 1; }
cp "$CARGO_TARGET_DIR/ci/examples/contend" "$ROOT/bin/contend"
cd "$ROOT"
sha256sum bin/contend |tee logs/contend.sha256
python3 -u contend.py
