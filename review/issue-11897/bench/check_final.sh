#!/usr/bin/env bash
# Final check in fresh detached worktrees. Does not modify the source checkout.
# bash check_final.sh REPO NEW_ROOT PATCH_DIR TARGET [write|both|all] [BASE_SHA]
set -euo pipefail
umask 077
repo=$(cd "$1" && pwd -P)
mkdir "$2"
root=$(cd "$2" && pwd -P)
patches=$(cd "$3" && pwd -P)
mkdir -p "$4"
export CARGO_TARGET_DIR="$(cd "$4" && pwd -P)"
export RUSTUP_TOOLCHAIN=1.98.1 CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-5}" CARGO_TERM_COLOR=never CARGO_TERM_PROGRESS_WHEN=never
unset RUSTFLAGS CARGO_ENCODED_RUSTFLAGS
base=${6:-4b90340970d88fe350d812c5fc41d05cad321a51}
since=${5:-all}
test "$since" = all || test "$since" = write || test "$since" = both
logs=${CHECK_LOGS:-$root/logs}
mkdir "$logs"
logs="$(cd "$logs" && pwd -P)"
exec > >(tee "$logs/run.log") 2>&1
run() {
    local name=$1
    shift
    printf '%q ' "$@"
    printf '\n'
    (time nice -n 8 "$@") > "$logs/$name.log" 2>&1 || { tail -22 "$logs/$name.log"; return 1; }
    tail -6 "$logs/$name.log"
}
date -u +%FT%TZ
rustc --version
cargo nextest --version
for stage in write both; do
    [[ "$stage" == "$since" || "$since" == all ]] || continue
    git -C "$repo" worktree add --detach "$root/$stage" "$base"
    cd "$root/$stage"
    test "$(git rev-parse HEAD)" = "$base"
    names=(write)
    pkgs=(-p lance-file)
    if [[ "$stage" = both ]]; then names+=(read); pkgs+=(-p lance-encoding);fi
    for name in "${names[@]}"; do
        shasum -a 256 "$patches/$name.patch"
        git apply --check "$patches/$name.patch"
        git apply "$patches/$name.patch"
        git apply --check -R "$patches/$name.patch"
    done
    git status -sb
    git diff --stat -- ':(exclude,top,glob)**/*lock*'
    git diff --check
    git diff --exit-code -- Cargo.lock
    run "$stage-format" cargo fmt --check "${pkgs[@]}"
    run "$stage-suite" cargo nextest run --cargo-profile ci --locked "${pkgs[@]}" --lib --test-threads 6 --no-fail-fast
    run "$stage-stress" cargo nextest run --cargo-profile ci --locked "${pkgs[@]}" --lib --test-threads 2 --no-fail-fast --stress-count 128 -E 'test(test_wide_list_partial_write_cannot_finish)'
    run "$stage-clippy" cargo clippy --profile ci --locked "${pkgs[@]}" --lib --tests -- -D warnings
    git diff --exit-code -- Cargo.lock
    shasum -a 256 Cargo.lock
    date -u +%FT%TZ
done
