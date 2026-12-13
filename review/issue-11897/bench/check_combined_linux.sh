#!/usr/bin/env bash
# One detached worktree only. Both change sets are checked together, never timed together.
set -euo pipefail
root="$(pwd -P)"
umask 077
export RUSTUP_TOOLCHAIN=1.98.1 CARGO_TARGET_DIR="$root/ci-sandbox/target"
export CARGO_BUILD_JOBS=8 CARGO_TERM_COLOR=never CARGO_TERM_PROGRESS_WHEN=never
unset RUSTFLAGS CARGO_ENCODED_RUSTFLAGS
dest="$root/logs/combined"
mkdir -p "$dest"
bash check_both.sh "$root/repo" "$root/combined-check" "${1:-$root/adaptive}" "$dest" >"$dest/both-run.log" 2>&1 || { tail -18 "$dest/both-run.log"; exit 1; }
cd "$root/combined-check"
git status -sb
git diff --check
git diff --exit-code -- Cargo.lock
cargo fmt --check -p lance-encoding -p lance-file > "$dest/format.log" 2>&1 || { tail -20 "$dest/format.log"; exit 1; }
(time nice -n 12 cargo clippy --profile ci --locked -p lance-encoding -p lance-file --lib --tests -- -D warnings) > "$dest/clippy.log" 2>&1 || { tail -25 "$dest/clippy.log"; exit 1; }
git diff --exit-code -- Cargo.lock
tail -5 "$dest/both-suite.log"
tail -5 "$dest/clippy.log"
shasum -a 256 Cargo.lock
