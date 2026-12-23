#!/bin/bash
set -euxo pipefail
source ~/.cargo/env
mkdir -p ~/out/{a1,a3} ~/src
cd ~/src
git init -q
git index-pack --stdin < ~/tree.pack
base=$(cat ~/base)
test "$(git hash-object -w -t commit ~/base.commit)" = "$base"
echo "$base" > .git/shallow
git checkout --detach "$base"
git config user.name "Lance Benchmark"
git config user.email "benchmark@localhost"
git worktree add --detach ../bench "$base"
cd ../bench
mkdir -p rust/lance-file/src/bin
cp ~/a1.rs rust/lance-file/src/bin/a1.rs
export CARGO_BUILD_JOBS=40
cargo build --profile release-with-debug --locked -p lance-file --bin a1 >~/out/a1/build-main.log 2>&1
cp target/release-with-debug/a1 ~/main
git apply ~/a1.patch
sed -i 's/\.min(MAX_IN_FLIGHT_PAGES)/.clamp(1, std::env::var("A1_WINDOW").map_or(MAX_IN_FLIGHT_PAGES, |s| s.parse().unwrap()))/' rust/lance-file/src/writer/structural.rs
grep A1_WINDOW rust/lance-file/src/writer/structural.rs
git diff > ~/out/a1/benchmark-only.diff
cargo build --profile release-with-debug --locked -p lance-file --bin a1 >~/out/a1/build-window.log 2>&1
cp target/release-with-debug/a1 ~/window
sha256sum ~/main ~/window
touch ~/built
