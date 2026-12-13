#!/usr/bin/env bash
# Check the pair together against the public Dataset budget and scheduler tests.
# TREE is the detached verification copy produced by check_both.sh.
set -euo pipefail
umask 077
tree="$(cd "${1:?give the combined test tree}" && pwd -P)"
logs="${2:?give a fresh log directory}"
mkdir "$logs"
logs="$(cd "$logs" && pwd -P)"
patches="$(cd "${3:?give the directory with the final patches}" && pwd -P)"
cd "$tree"
export RUSTUP_TOOLCHAIN=1.98.1 CARGO_BUILD_JOBS=4 CARGO_TERM_COLOR=never CARGO_TERM_PROGRESS_WHEN=never
unset RUSTFLAGS CARGO_ENCODED_RUSTFLAGS
test "$(git rev-parse HEAD)" = 4b90340970d88fe350d812c5fc41d05cad321a51
for patch in "$patches/write.patch" "$patches/read.patch"; do
  git apply -R --check "$patch"
  shasum -a 256 "$patch"
done
git diff --check
git diff --exit-code -- Cargo.lock
date -u +%FT%TZ
cargo nextest --version
cmd=(cargo nextest run --cargo-profile ci --locked -p lance --no-default-features --lib --test scan_scheduler_deadlock --test-threads 3 --no-fail-fast -E 'test(dataset_read_budget::) | binary(=scan_scheduler_deadlock)')
printf '%q ' "${cmd[@]}"
printf '\n'
(time nice -n 8 "${cmd[@]}") > "$logs/nextest.log" 2>&1 || { tail -26 "$logs/nextest.log"; exit 1; }
grep -q 'dataset_read_budget::' "$logs/nextest.log"
grep -q 'scan_scheduler_deadlock ' "$logs/nextest.log"
tail -7 "$logs/nextest.log"
date -u +%FT%TZ
git diff --exit-code -- Cargo.lock
shasum -a 256 Cargo.lock
