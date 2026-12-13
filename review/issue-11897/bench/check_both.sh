#!/usr/bin/env bash
# Integration check only. Starts from a fresh, detached worktree at the pinned SHA.
# Usage: bash check_both.sh BASE_REPO NEW_DIR PATCH_DIR LOG_DIR
set -euo pipefail
umask 077
BASE=4b90340970d88fe350d812c5fc41d05cad321a51
repo=$1
tree=$2
patches=$(cd "$3" && pwd -P)
mkdir -p "$4"
logs=$(cd "$4" && pwd -P)
test ! -e "$tree"
git -C "$repo" worktree add --detach "$tree" "$BASE"
cd "$tree"
test "$(git rev-parse HEAD)" = "$BASE"
export RUSTUP_TOOLCHAIN=1.98.1 CARGO_BUILD_JOBS=5 CARGO_TERM_COLOR=never CARGO_TERM_PROGRESS_WHEN=never
unset RUSTFLAGS CARGO_ENCODED_RUSTFLAGS
for v in write read; do
    shasum -a 256 "$patches/$v.patch"
    git apply --check "$patches/$v.patch"
    git apply "$patches/$v.patch"
done
git status -sb
git diff --stat -- ':(exclude,top,glob)**/*lock*'
git diff --check
git diff --exit-code -- Cargo.lock
(time nice -n 8 cargo nextest run --cargo-profile ci -p lance-file -p lance-encoding --lib --locked --test-threads 6 --no-fail-fast) > "$logs/both-suite.log" 2>&1 || { tail -20 "$logs/both-suite.log";exit 1; }
tail -3 "$logs/both-suite.log"
git diff --exit-code -- Cargo.lock
echo "both patches on $BASE verified"
