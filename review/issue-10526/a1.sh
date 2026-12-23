#!/bin/bash
set -euxo pipefail
source ~/.cargo/env
cd ~/src
base=$(cat ~/base)
export CARGO_BUILD_JOBS=56
out=$HOME/out/a1
check() {
    local log=$out/$1.log
    shift
    echo "$*" >"$log"
    "$@" >>"$log" 2>&1
    echo "exit 0" >>"$log"
}
test "$(git rev-parse HEAD)" = "$base"
test -z "$(git status --porcelain)"
git apply ~/a1.patch
p=rust/lance-file/src/writer/structural.rs
sed -i 's/\.min(MAX_IN_FLIGHT_PAGES)/.clamp(1, MAX_IN_FLIGHT_PAGES)/' "$p"
case "$1" in
  8) ;;
  16) sed -i 's/MAX_IN_FLIGHT_PAGES: usize = 8;/MAX_IN_FLIGHT_PAGES: usize = 16;/;s/about 256 MiB at the default/about 512 MiB at the default/' "$p" ;;
  *) exit 2 ;;
esac
grep 'clamp(1, MAX_IN_FLIGHT_PAGES)' "$p"
git diff --check
check fmt cargo fmt --all -- --check
check clippy cargo clippy --all --tests --benches -- -D warnings
check nextest cargo nextest run -p lance-file -p lance-encoding
git diff --exit-code Cargo.lock
git diff --binary > "$out/verified.diff"
git status -sb
touch ~/finished
