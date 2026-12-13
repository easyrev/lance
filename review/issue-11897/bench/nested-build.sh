#!/usr/bin/env bash
# Existing Linux bench root. Use base, read, and read-safe (or another independent reader patch name).
set -euo pipefail
umask 077
ROOT="$(pwd -P)"
SHA=4b90340970d88fe350d812c5fc41d05cad321a51
export RUSTUP_TOOLCHAIN=1.98.1 CARGO_BUILD_JOBS=12 CARGO_TERM_COLOR=never CARGO_TERM_PROGRESS_WHEN=never
export CARGO_PROFILE_RELEASE_NO_LTO_DEBUG=0 CARGO_TARGET_DIR=${CARGO_TARGET_DIR:-"$ROOT/target"}
unset RUSTFLAGS CARGO_ENCODED_RUSTFLAGS
mkdir -p bin logs/nested
for name in "$@";do
    cd "$ROOT"
    if [[ ! -d "nested-$name" ]];then
        git -C repo worktree add -q --detach "$ROOT/nested-$name" "$SHA"
        if [[ $name != base ]]; then git -C "nested-$name" apply "$ROOT/$name.patch"; fi
    fi
    cd "nested-$name"
    if [[ "$name" == base ]]; then
        git diff --exit-code --stat
    else
        git apply -R --check "$ROOT/$name.patch"
        shasum -a 256 "$ROOT/$name.patch"
    fi
    test "$(git rev-parse HEAD)" = "$SHA"
    git diff --exit-code -- Cargo.lock
    mkdir -p rust/lance-file/examples
    cp "$ROOT/nested_fsl.rs" rust/lance-file/examples/
    shasum -a 256 rust/lance-file/examples/nested_fsl.rs Cargo.lock
    touch rust/lance-encoding/src/lib.rs rust/lance-file/examples/nested_fsl.rs
    (time nice -n 11 cargo build --profile release-no-lto --locked -p lance-file --example nested_fsl) > "$ROOT/logs/nested/build-$name.log" 2>&1 || { tail -26 "$ROOT/logs/nested/build-$name.log"; exit 1; }
    cp "$CARGO_TARGET_DIR/release-no-lto/examples/nested_fsl" "$ROOT/bin/nested-$name"
    cd "$ROOT"
    shasum -a 256 "bin/nested-$name" |tee "logs/nested/$name.sha256"
done
