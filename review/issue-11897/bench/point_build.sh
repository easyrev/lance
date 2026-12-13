#!/usr/bin/env bash
# Usage: bash point_build.sh REPO NEW_DIR CARGO_TARGET_DIR
set -euo pipefail
umask 077
here="$(cd "$(dirname "$0")" && pwd -P)"
repo="$(cd "$1" && pwd -P)"
mkdir "$2"
home="$(cd "$2" && pwd -P)"
mkdir -p "$3" "$home"/{bin,logs}
export RUSTUP_TOOLCHAIN=1.98.1 CARGO_TARGET_DIR="$(cd "$3" && pwd -P)" CARGO_BUILD_JOBS=4 CARGO_TERM_COLOR=never CARGO_TERM_PROGRESS_WHEN=never
export CARGO_PROFILE_RELEASE_NO_LTO_DEBUG=0
unset RUSTFLAGS CARGO_ENCODED_RUSTFLAGS
sha=4b90340970d88fe350d812c5fc41d05cad321a51
(cd "$here" && shasum -a 256 point_build.sh point_transport.py wire.rs wide_probe.rs lengths.txt) >"$home/logs/sources.sha256"
git -C "$repo" worktree add --detach -q "$home/repo" "$sha"
cd "$home/repo"
test "$(git rev-parse HEAD)" = "$sha"
date -u +%FT%TZ
git rev-parse HEAD
rustc --version
git diff --exit-code --stat
python3 "$here/point_transport.py" rust/lance/examples/point_transport.rs
cp "$here/lengths.txt" rust/lance/examples/
rustfmt --edition 2024 rust/lance/examples/point_transport.rs
shasum -a 256 Cargo.lock rust/lance/examples/point_transport.rs
git status -sb
(time nice -n 12 cargo build --profile release-no-lto --locked --no-default-features -p lance --example point_transport) >"$home/logs/build.log" 2>&1 || { tail -32 "$home/logs/build.log";exit 1; }
git diff --exit-code --stat
cp "$CARGO_TARGET_DIR/release-no-lto/examples/point_transport" "$home/bin/point"
cd "$home"
shasum -a 256 bin/point > logs/point.sha256
date -u +%FT%TZ
bin/point calibrate
