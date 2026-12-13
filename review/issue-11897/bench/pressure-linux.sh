#!/usr/bin/env bash
# Private reproduction for real byte backpressure, after the lifecycle trace.
# read-before.patch is the superseded local prototype. No timing claims.
set -euo pipefail
umask 077
ROOT="$(cd "$(dirname "$0")" && pwd -P)"
cd "$ROOT"
export RUSTUP_TOOLCHAIN=1.98.1 CARGO_BUILD_JOBS=24 CARGO_TERM_COLOR=never CARGO_TERM_PROGRESS_WHEN=never
export CARGO_PROFILE_RELEASE_NO_LTO_DEBUG=0 CARGO_TARGET_DIR="$ROOT/target"
unset RUSTFLAGS CARGO_ENCODED_RUSTFLAGS
mkdir -p logs/pressure
for v in v1 v2; do
  variant=read
  if [[ "$v" = v1 ]]; then variant=read-before; fi
  source_dir="$ROOT/trace-$variant"
  test -f "$source_dir/rust/lance-encoding/src/encodings/logical/primitive/miniblock_decode/load.rs"
  test "$(git -C "$source_dir" rev-parse HEAD)" = 4b90340970d88fe350d812c5fc41d05cad321a51
  cd "$source_dir"
  # load.rs is uninstrumented and can be checked against the exact postimage.
  path=rust/lance-encoding/src/encodings/logical/primitive/miniblock_decode/load.rs
  git apply -R --check --include="$path" "$ROOT/$variant.patch"
  cp "$ROOT/pressure_probe.rs" rust/lance-file/examples/
  touch rust/lance-encoding/src/lib.rs rust/lance-file/src/writer/structural.rs rust/lance-file/examples/pressure_probe.rs
  (time cargo build --profile release-no-lto --locked -p lance-file --example pressure_probe) > "$ROOT/logs/pressure-build-$v.log" 2>&1 || { tail -30 "$ROOT/logs/pressure-build-$v.log"; exit 1; }
  cp "$CARGO_TARGET_DIR/release-no-lto/examples/pressure_probe" "$ROOT/bin/pressure-$v"
  sha256sum "$ROOT/bin/pressure-$v" | tee "$ROOT/logs/pressure-$v.sha256"
done
cd "$ROOT"
if cmp -s bin/pressure-v1 bin/pressure-v2; then echo "Duplicate build" >&2; exit 55; fi
for rep in 1 2; do
  for format in 2.2 2.3; do
    for queue in standard lite; do
      for v in v1 v2; do
        log="logs/pressure/rep$rep-$v-$queue-$format.log"
        args=("$PWD/tmp/trace-$format-list.lance" "$queue")
        if [[ "$v" == v2 ]]; then args+=(progress); fi
        "bin/pressure-$v" "${args[@]}" >"$log" 2>&1 || { tail -10 "$log"; exit 1; }
        printf "%s " "$rep-$v-$format"
        grep PRESSURE "$log"
      done
    done
  done
done
