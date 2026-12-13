#!/usr/bin/env bash
# Build an independent policy sweep binary. Only the corresponding experiment uses it.
set -euo pipefail
umask 077
ROOT="$(cd "$(dirname "$0")" && pwd -P)"
cd "$ROOT"
export RUSTUP_TOOLCHAIN=1.98.1 CARGO_BUILD_JOBS=14 CARGO_TERM_COLOR=never CARGO_TERM_PROGRESS_WHEN=never
export CARGO_PROFILE_RELEASE_NO_LTO_DEBUG=0 CARGO_TARGET_DIR="$ROOT/tune-target"
export GIT_TERMINAL_PROMPT=0 CARGO_NET_RETRY=5
unset RUSTFLAGS CARGO_ENCODED_RUSTFLAGS
test ! -d tune-tree
git -C repo worktree add -q --detach "$ROOT/tune-tree" 4b90340970d88fe350d812c5fc41d05cad321a51
cd tune-tree
git apply "$ROOT/write.patch"
python3 "$ROOT/tune_writer.py"
rustfmt --edition 2024 --config skip_children=true rust/lance-file/src/writer/structural.rs
cp "$ROOT/wide_probe.rs" "$ROOT/lengths.txt" rust/lance/examples/
git diff --check
git diff --exit-code -- Cargo.lock
sha256sum "$ROOT/write.patch" "$ROOT/tune_writer.py" "$ROOT/build-tune.sh" Cargo.lock rust/lance-file/src/writer/structural.rs
(time nice -n 12 cargo build --profile release-no-lto --locked --no-default-features -p lance --example wide_probe) > "$ROOT/logs/build-tune.log" 2>&1 || { tail -30 "$ROOT/logs/build-tune.log"; exit 1; }
cp "$CARGO_TARGET_DIR/release-no-lto/examples/wide_probe" "$ROOT/bin/tune"
sha256sum "$ROOT/bin/tune" | tee "$ROOT/logs/tune.sha256"
