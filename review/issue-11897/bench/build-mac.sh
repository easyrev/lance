#!/usr/bin/env bash
# Run inside the clean directory created by prepare_replay.py, from a Mac with Rust 1.98.1.
set -euo pipefail
umask 077
ROOT="$(pwd -P)"
SHA=4b90340970d88fe350d812c5fc41d05cad321a51
test ! -e repo
test -f read.patch && test -f write.patch
mkdir -p bin logs results tmp
git init -q repo
git -C repo -c credential.helper= fetch --depth=1 --no-tags "${1:-https://github.com/lance-format/lance.git}" "$SHA"
git -C repo checkout -q --detach FETCH_HEAD
export RUSTUP_TOOLCHAIN=1.98.1 CARGO_TARGET_DIR="$ROOT/target" CARGO_BUILD_JOBS=5 CARGO_TERM_COLOR=never CARGO_TERM_PROGRESS_WHEN=never
export CARGO_PROFILE_RELEASE_NO_LTO_DEBUG=0
unset RUSTFLAGS CARGO_ENCODED_RUSTFLAGS
cd repo
for v in base write read;do
    test "$(git rev-parse HEAD)" = "$SHA"
    git diff --exit-code --stat
    if [[ $v != base ]]; then git apply "$ROOT/$v.patch"; fi
    cp ../wide_probe.rs ../lengths.txt rust/lance/examples/
    (time nice -n 8 cargo build --profile release-no-lto --locked --no-default-features -p lance --example wide_probe) >"$ROOT/logs/$v-probe.log" 2>&1 || { tail -24 "$ROOT/logs/$v-probe.log"; exit 1; }
    cp "$CARGO_TARGET_DIR/release-no-lto/examples/wide_probe" "$ROOT/bin/$v"
    shasum -a 256 "$ROOT/bin/$v" | tee "$ROOT/logs/$v.sha256"
    git diff --exit-code -- Cargo.lock
    if [[ $v != base ]];then git apply -R "$ROOT/$v.patch"; fi
done
test "$(shasum -a 256 "$ROOT"/bin/{base,read,write} |cut -c1-64 |sort -u |wc -l |tr -d ' ')" = 3
git diff --exit-code --stat
cd "$ROOT"
python3 -u matrix.py pilot --reps 0 --bin bin --work tmp --out results/pilot.jsonl |tee logs/pilot.log
