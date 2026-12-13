#!/usr/bin/env bash
# Exercise upstream's explicit overflow tests on the pure read change. Synthetic inputs only.
set -euo pipefail
umask 077
ROOT="$(cd "$(dirname "$0")" && pwd -P)"
cd "$ROOT"
export RUSTUP_TOOLCHAIN=1.98.1 CARGO_BUILD_JOBS=12 CARGO_TERM_COLOR=never CARGO_TERM_PROGRESS_WHEN=never
export CARGO_PROFILE_RELEASE_NO_LTO_DEBUG=0 CARGO_TARGET_DIR="$ROOT/tune-target"
unset RUSTFLAGS CARGO_ENCODED_RUSTFLAGS
mkdir -p logs/ci
if [[ $1 == build ]]; then
    git -C repo worktree add -q --detach "$ROOT/jumbo-tree" 4b90340970d88fe350d812c5fc41d05cad321a51
    cd jumbo-tree
    git apply "$ROOT/read.patch"
    sha256sum "$ROOT/read.patch" Cargo.lock
    touch rust/lance-encoding/src/lib.rs
    # Extract the exact executable emitted for this build so the 64 GiB boundary applies only to that process.
    (time nice -n 14 cargo test --no-run --profile release-no-lto --locked -p lance-encoding --lib --message-format=json >"$ROOT/tmp/jumbo-build.jsonl") >"$ROOT/logs/ci/build-jumbo.log" 2>&1 || { tail -20 "$ROOT/logs/ci/build-jumbo.log"; exit 1; }
    python3 - "$ROOT" <<'PY'
from pathlib import Path
import json,shutil,sys
root=Path(sys.argv[1])
bins=[r['executable'] for r in map(json.loads,open(root/'tmp/jumbo-build.jsonl'))
      if r.get('executable') and r['profile']['test'] and r['target']['name']=='lance_encoding']
assert len(bins)==1,bins
shutil.copy(bins[0],root/'bin/encoding-opt')
PY
    cd "$ROOT"
    sha256sum bin/encoding-opt | tee logs/ci/opt-encoding.sha256
    bin/encoding-opt --list --ignored | grep jumbo
elif [[ $1 == run ]]; then
    sha256sum -c logs/ci/opt-encoding.sha256
    rc=0
    for t in encodings::logical::list::tests::test_jumbo_list encodings::physical::binary::tests::test_jumbo_string; do
        dst="logs/ci/opt-${t##*::}.log"
        test ! -e "$dst"
        date -u +%FT%TZ
        echo "$t"
        if ! sudo -n systemd-run --quiet --pipe --wait --collect --uid="$(id -u)" --gid="$(id -g)" -p MemoryMax=64G -p MemorySwapMax=0 -p RuntimeMaxSec=900 -p Nice=17 "$PWD/bin/encoding-opt" --ignored --exact "$t" >"$dst" 2>&1; then rc=1; fi
        grep -q 'test result: ok. 1 passed' "$dst" || rc=1
        tail -6 "$dst" | cut -c1-210
    done
    exit "$rc"
else
    exit 2
fi
