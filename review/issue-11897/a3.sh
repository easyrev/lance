#!/bin/bash
set -euxo pipefail
source ~/.cargo/env
cd ~/src
base=$(cat ~/base)
export CARGO_BUILD_JOBS=28
out=$HOME/out/a3
check() {
    local log=$out/$1.log
    shift
    echo "$*" >"$log"
    "$@" >>"$log" 2>&1
    echo "exit 0" >>"$log"
}
test "$(git rev-parse HEAD)" = "$base"
test -z "$(git status --porcelain)"
git apply ~/a3.patch
leaf=rust/lance-encoding/src/encodings/logical/primitive/miniblock_decode
sed -i 's/while let arrow_schema::DataType::FixedSizeList(item, _) = leaf/while let arrow_schema::DataType::FixedSizeList(item, 1..) = leaf/' "$leaf/scheduler.rs"
sed -i '/DataType::new_fixed_size_list(DataType::Boolean, 3, true),/a\            DataType::new_fixed_size_list(DataType::Int32, 0, true),' "$leaf/load.rs"
git diff --check
git diff --stat
check fmt cargo fmt --all -- --check
check clippy cargo clippy --all --tests --benches -- -D warnings
check nextest cargo nextest run --workspace -E 'package(lance-encoding)'
git diff --exit-code Cargo.lock
git add "$leaf/scheduler.rs" "$leaf/load.rs"
git commit -m "perf(encoding): shard MiniBlock reads for fixed-size lists of primitives" -m "Follow positive list dimensions to the physical leaf when deciding whether to split a page. Keep zero dimensions and variable-width leaves together."
git format-patch -1 --stdout >"$out/a3_slim.patch"
git checkout --detach "$base"
test -z "$(git status --porcelain)"
sed -i '/^\[dev-dependencies\]$/a tokio = { workspace = true, features = ["time"] }' rust/lance-encoding/Cargo.toml
git diff > "$out/tokio.diff"
check tokio-test-compile cargo test -p lance-encoding --no-run
check tokio-clippy cargo clippy --all --tests --benches -- -D warnings
git diff --exit-code Cargo.lock
git restore rust/lance-encoding/Cargo.toml
test -z "$(git status --porcelain)"
touch ~/checked
