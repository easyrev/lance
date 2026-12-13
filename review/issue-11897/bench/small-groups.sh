#!/usr/bin/env bash
# Sensitivity run on a diagnostic checkout. The 512-byte target cannot be used for performance claims.
set -euo pipefail
umask 077
ROOT="$(pwd -P)"
LABEL=${1:-tiny}
SHA=4b90340970d88fe350d812c5fc41d05cad321a51
export RUSTUP_TOOLCHAIN=1.98.1 CARGO_BUILD_JOBS=10 CARGO_TERM_COLOR=never CARGO_TERM_PROGRESS_WHEN=never
export CARGO_TARGET_DIR="$ROOT/ci-sandbox/target"
unset RUSTFLAGS CARGO_ENCODED_RUSTFLAGS
git -C repo worktree add -q --detach "$ROOT/$LABEL-tree" "$SHA"
mkdir -p logs/ci
cd "$LABEL-tree"
git apply "$ROOT/read.patch"
f=rust/lance-encoding/src/encodings/logical/primitive/miniblock_decode.rs
# Preserve large-page tests, including the 96 MiB fake page. Force small
# fixture pages through the same code to exercise normally tiny test inputs.
python3 - "$f" <<'PY'
from pathlib import Path
import sys
p=Path(sys.argv[1])
s=p.read_text()
key="        let mut boundary = None;\n        if self.allow_sharding"
assert s.count(key)==1 and s.count("super::LARGE_PAGE_LOAD_BYTES")==2
s=s.replace("super::LARGE_PAGE_LOAD_BYTES","test_size")
s=s.replace(key,"""        let test_size = if self.buffers.chunk_data.1 <= 2 * super::LARGE_PAGE_LOAD_BYTES {
            512
        } else {super::LARGE_PAGE_LOAD_BYTES};
"""+key)
p.write_text(s)
PY
sha256sum "$ROOT/read.patch" Cargo.lock "$f"
git diff --check
git diff --exit-code -- Cargo.lock
dest="$ROOT/logs/ci/$LABEL.log"
test ! -e "$dest"
(time nice -n 10 cargo nextest run --cargo-profile ci -p lance-encoding -p lance-file --locked --lib --test-threads 10 --no-fail-fast) >"$dest" 2>&1 || { tail -20 "$dest" |cut -c1-170; exit 1; }
tail -5 "$dest"
