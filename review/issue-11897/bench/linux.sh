#!/usr/bin/env bash
# One-shot commands, only in the disposable Linux bench directory.
set -euo pipefail
umask 077
ROOT="$(cd "$(dirname "$0")" && pwd -P)"
BASE=4b90340970d88fe350d812c5fc41d05cad321a51
cd "$ROOT"
mkdir -p bin logs results tmp
export RUSTUP_TOOLCHAIN=1.98.1 CARGO_BUILD_JOBS=24 CARGO_TERM_COLOR=never CARGO_TERM_PROGRESS_WHEN=never
export CARGO_PROFILE_RELEASE_NO_LTO_DEBUG=0 CARGO_TARGET_DIR="$ROOT/target"
export GIT_TERMINAL_PROMPT=0 CARGO_NET_RETRY=5
unset RUSTFLAGS CARGO_ENCODED_RUSTFLAGS
check_base() {
  test "$(git rev-parse HEAD)" = "$BASE"
  git diff --exit-code -- Cargo.lock
}
prepare() {
  {
    date -u +%FT%TZ
    uname -smr
    lscpu | grep -E 'CPU\(s\):|Model name|Thread|Core|Socket'
    free -b
    df -B1 .
    findmnt -n -o FSTYPE -T .
    rustc --version --verbose
    cargo --version
    cargo nextest --version
    python3 --version
    command -v protoc
    sha256sum *.rs *.patch *.sh *.py lengths.txt
  } | tee logs/env.log
  test "$(nproc)" -eq 32
  test ! -d repo
  git init -q repo
  cd repo
  git -c credential.helper= fetch --no-tags --depth=1 https://github.com/lance-format/lance.git "$BASE"
  git checkout -q --detach FETCH_HEAD
  check_base
  git apply --check "$ROOT/write.patch" "$ROOT/read.patch"
  git status -sb
  sha256sum Cargo.lock | tee "$ROOT/logs/lock.sha256"
  cp "$ROOT/wide_probe.rs" "$ROOT/lengths.txt" rust/lance/examples/
}
check_cached() {
  test -f "$ROOT/bin/$1"
  sha256sum -c "$ROOT/logs/$1.sha256"
}
variant() {
  local name=$1
  cd "$ROOT/repo"
  check_base
  git diff --quiet && git diff --cached --quiet || { echo "Uncommitted tracked edits" >&2; exit 1; }
  case "$name" in
    base) ;;
    write|read) git apply --check "$ROOT/$name.patch"; git apply "$ROOT/$name.patch";;
    *) exit 2;;
  esac
  cp "$ROOT/wide_probe.rs" "$ROOT/lengths.txt" rust/lance/examples/
  git status -sb
  date -u +%FT%TZ
  (time cargo build --profile release-no-lto --locked --no-default-features -p lance --example wide_probe) > "$ROOT/logs/build-$name.log" 2>&1 || { tail -45 "$ROOT/logs/build-$name.log"; exit 1; }
  cp "$CARGO_TARGET_DIR/release-no-lto/examples/wide_probe" "$ROOT/bin/$name"
  if [[ $name != base ]] && cmp -s "$ROOT/bin/$name" "$ROOT/bin/base"; then echo "Duplicate optimized binaries" >&2; exit 55; fi
  sha256sum "$ROOT/bin/$name" | tee "$ROOT/logs/$name.sha256"
  tail -6 "$ROOT/logs/build-$name.log"
  check_base
  if [[ $name != base ]]; then
    git apply --check -R "$ROOT/$name.patch"
    git apply -R "$ROOT/$name.patch"
    git diff --exit-code --stat
  fi
}
test_variant() {
  local name=$1
  cd "$ROOT/repo"
  check_base
  git diff --quiet && git diff --cached --quiet || exit 1
  local -a packages=(-p lance-file)
  if [[ $name == read ]]; then packages+=(-p lance-encoding); elif [[ $name != write ]]; then exit 2; fi
  git apply --check "$ROOT/$name.patch"
  git apply "$ROOT/$name.patch"
  (time cargo nextest run --cargo-profile ci --locked "${packages[@]}" --lib --test-threads 10 --no-fail-fast) > "$ROOT/logs/nextest-$name.log" 2>&1 || { tail -25 "$ROOT/logs/nextest-$name.log"; exit 1; }
  tail -4 "$ROOT/logs/nextest-$name.log"
  git apply -R "$ROOT/$name.patch"
  git diff --exit-code --stat
}
matrix(){
  local suite=$1 reps=$2 label=$3 formats=${4:-2.2,2.3}
  for name in base write read; do check_cached "$name"; done
  test "$(df --output=avail -B1 . | tail -1)" -gt 24000000000
  date -u +%FT%TZ
  python3 -u matrix.py "$suite" --bin "$ROOT/bin" --work "$ROOT/tmp" --out "$ROOT/results/$label.jsonl" --reps "$reps" --formats "$formats" >"$ROOT/logs/$label.log" 2>&1 || { tail -5 "$ROOT/logs/$label.log"; exit 1; }
  tail -1 "$ROOT/logs/$label.log"
  date -u +%FT%TZ
}
trace_variant(){
  local name=$1
  cd "$ROOT/repo"
  check_base
  git worktree add -q --detach "$ROOT/trace-$name" "$BASE"
  cd "$ROOT/trace-$name"
  if [[ $name != base ]]; then git apply "$ROOT/$name.patch"; fi
  python3 "$ROOT/trace_inject.py"
  mkdir -p rust/lance-file/examples
  cp "$ROOT/trace_probe.rs" "$ROOT/lengths.txt" rust/lance-file/examples/
  # Worktrees can share Cargo fingerprints. Force the instrumented crates and the probe to rebuild.
  touch rust/lance-encoding/src/lib.rs rust/lance-file/src/writer/structural.rs rust/lance-file/examples/trace_probe.rs
  (time cargo build --profile release-no-lto --locked -p lance-file --example trace_probe) > "$ROOT/logs/trace-build-$name.log" 2>&1 || { tail -30 "$ROOT/logs/trace-build-$name.log"; exit 1; }
  cp "$CARGO_TARGET_DIR/release-no-lto/examples/trace_probe" "$ROOT/bin/trace-$name"
  if [[ $name != base ]] && cmp -s "$ROOT/bin/trace-$name" "$ROOT/bin/trace-base"; then echo "Duplicate trace binaries" >&2; exit 55; fi
  sha256sum "$ROOT/bin/trace-$name" | tee "$ROOT/logs/trace-$name.sha256"
}
trace_run(){
  for name in base write read; do check_cached "trace-$name"; done
  for format in 2.2 2.3; do
    for shape in list mixed; do
      for action in base-write base-scan base-ranges read-first read-scan read-ranges write-write base-scan-new; do
        local program=${action%%-*} op=${action#*-}
        op=${op%%-*}
        local file="$ROOT/tmp/trace-$format-$shape.lance"
        if [[ $action == write-write || $action == base-scan-new ]]; then file="$ROOT/tmp/trace-new-$format-$shape.lance"; fi
        "$ROOT/bin/trace-$program" "$op" "$file" "$format" "$shape" 1000 > "$ROOT/logs/trace-$action-$format-$shape.log" 2>&1
        tail -1 "$ROOT/logs/trace-$action-$format-$shape.log"
      done
    done
  done
}
case "$1" in
 prepare) prepare ;;
 build) shift; for v in "$@"; do variant "$v"; done ;;
 test) shift; for v in "$@"; do test_variant "$v"; done ;;
 matrix) shift; matrix "$@" ;;
 trace-build) shift; for v in "$@"; do trace_variant "$v"; done ;;
 trace-run) trace_run ;;
 *) exit 2;;
esac
