#!/usr/bin/env bash
# Fresh detached worktrees, sequential builds in a target directory not used by any other job.
set -euo pipefail
umask 077
here="$(cd "$(dirname "$0")" && pwd -P)"
repo="$(cd "$1" && pwd -P)"
mkdir "$2" "$4"
tmp="$(cd "$2" && pwd -P)"
patches="$(cd "$3" && pwd -P)"
logs="$(cd "$4" && pwd -P)"
: "${CARGO_TARGET_DIR:?set CARGO_TARGET_DIR}"
export RUSTUP_TOOLCHAIN=1.98.1 CARGO_BUILD_JOBS=4 CARGO_TERM_COLOR=never CARGO_TERM_PROGRESS_WHEN=never
unset RUSTFLAGS CARGO_ENCODED_RUSTFLAGS
date -u +%FT%TZ
base=4b90340970d88fe350d812c5fc41d05cad321a51
git -C "$repo" worktree add -q --detach "$tmp/single" "$base"
cd "$tmp/single"
shasum -a 256 "$patches/read.patch" Cargo.lock
git apply "$patches/read.patch"
git apply --check -R "$patches/read.patch"
git diff --check
git diff --stat -- ':(exclude,top,glob)**/*lock*'
args=(-p lance-encoding -p lance-file)
cargo fmt --check "${args[@]}" >"$logs/format.log" 2>&1
(time nice -n 9 cargo nextest run --cargo-profile ci --locked "${args[@]}" --lib --test-threads 5 --no-fail-fast) > "$logs/nextest-read.log" 2>&1 || { tail -15 "$logs/nextest-read.log";exit 1; }
grep -E 'Summary|test_miniblock_keeps_variable_width_leaves' "$logs/nextest-read.log"
(time nice -n 9 cargo clippy --profile ci --locked "${args[@]}" --lib --tests -- -D warnings) >"$logs/clippy.log" 2>&1 || { tail -22 "$logs/clippy.log";exit 1; }
git diff --exit-code -- Cargo.lock
cd "$tmp"
CHECK_LOGS="$logs/final" bash "$here/check_final.sh" "$repo" "$tmp/combine" "$patches" "$CARGO_TARGET_DIR" both
bash "$here/check_dataset.sh" "$tmp/combine/both" "$logs/dataset" "$patches" >"$logs/integration-run.log" 2>&1 || { tail -18 "$logs/integration-run.log";exit 1; }
tail -7 "$logs/integration-run.log"
date -u +%FT%TZ
