#!/usr/bin/env bash
# In a fresh experiment directory with a pinned base repository, on Linux or macOS.
set -euo pipefail
umask 077
ROOT="$(pwd -P)"
SHA=4b90340970d88fe350d812c5fc41d05cad321a51
export RUSTUP_TOOLCHAIN=1.98.1 CARGO_BUILD_JOBS=${CARGO_BUILD_JOBS:-12} CARGO_TERM_COLOR=never CARGO_TERM_PROGRESS_WHEN=never
export CARGO_PROFILE_RELEASE_NO_LTO_DEBUG=0 CARGO_TARGET_DIR=${CARGO_TARGET_DIR:-"$ROOT/tune-target"}
unset RUSTFLAGS CARGO_ENCODED_RUSTFLAGS
mkdir -p bin logs/quick
for name in "$@";do
    cd "$ROOT"
    if [[ ! -d "quick-tree-$name" ]];then
        git -C repo worktree add -q --detach "$ROOT/quick-tree-$name" "$SHA"
        if [[ $name != base ]]; then git -C "quick-tree-$name" apply "$ROOT/$name.patch"; fi
    fi
    cd "quick-tree-$name"
    if [[ "$name" == base ]]; then
        git diff --exit-code --stat
    else
        git apply -R --check "$ROOT/$name.patch"
        shasum -a 256 "$ROOT/$name.patch"
    fi
    test "$(git rev-parse HEAD)" = "$SHA"
    git diff --exit-code -- Cargo.lock
    mkdir -p rust/lance-file/examples
    cp "$ROOT/lengths.txt" rust/lance-file/examples/
    python3 "$ROOT/quick_consumer.py" rust/lance-file/examples/quick_consumer.rs
    rustfmt --edition 2024 rust/lance-file/examples/quick_consumer.rs
    shasum -a 256 rust/lance-file/examples/quick_consumer.rs Cargo.lock
    touch rust/lance-encoding/src/lib.rs rust/lance-file/examples/quick_consumer.rs
    (time nice -n 10 cargo build --profile release-no-lto --locked -p lance-file --example quick_consumer) > "$ROOT/logs/quick/build-$name.log" 2>&1 || { tail -32 "$ROOT/logs/quick/build-$name.log"; exit 1; }
    cp "$CARGO_TARGET_DIR/release-no-lto/examples/quick_consumer" "$ROOT/bin/quick-$name"
    cd "$ROOT"
    shasum -a 256 "bin/quick-$name" |tee "logs/quick/$name.sha256"
done
if [[ -f bin/quick-base && -f bin/quick-read ]]; then ! cmp -s bin/quick-base bin/quick-read || exit 55; fi
