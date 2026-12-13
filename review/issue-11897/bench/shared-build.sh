#!/usr/bin/env bash
set -euo pipefail
umask 077
ROOT="$(cd "$(dirname "$0")" && pwd -P)"
cd "$ROOT"
export RUSTUP_TOOLCHAIN=1.98.1 CARGO_BUILD_JOBS=8 CARGO_TERM_COLOR=never CARGO_TERM_PROGRESS_WHEN=never
export CARGO_TARGET_DIR="$ROOT/ci-sandbox/target"
unset RUSTFLAGS CARGO_ENCODED_RUSTFLAGS
if [[ ! -d shared-tree ]]; then
    git -C repo worktree add -q --detach "$ROOT/shared-tree" 4b90340970d88fe350d812c5fc41d05cad321a51
    git -C shared-tree apply "$ROOT/read.patch"
fi
cd shared-tree
test "$(git rev-parse HEAD)" = "4b90340970d88fe350d812c5fc41d05cad321a51"
git apply -R --check "$ROOT/read.patch"
git diff --exit-code -- Cargo.lock
cp "$ROOT/lengths.txt" rust/lance/examples/
python3 - "$ROOT" <<'PY'
from pathlib import Path
import sys
root=Path(sys.argv[1])
s=(root/"wide_probe.rs").read_text()
key="async fn main() {"
assert s.count(key)==1
s=s.replace(key,key+'''
    let cli=std::env::args().collect::<Vec<_>>();
    if cli[1]=="shared" {return shared_check(&cli).await;}''')
Path("rust/lance/examples/shared_probe.rs").write_text(s+"\n"+(root/"shared_check.rs").read_text())
PY
sha256sum "$ROOT/read.patch" "$ROOT/wide_probe.rs" "$ROOT/shared_check.rs" rust/lance/examples/shared_probe.rs Cargo.lock
(time nice -n 15 cargo build --profile ci --locked --no-default-features -p lance --example shared_probe) >"$ROOT/logs/build-shared.log" 2>&1 || { tail -32 "$ROOT/logs/build-shared.log"; exit 1; }
cp "$CARGO_TARGET_DIR/ci/examples/shared_probe" "$ROOT/bin/shared"
sha256sum "$ROOT/bin/shared" | tee "$ROOT/logs/shared.sha256"
