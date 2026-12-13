#!/usr/bin/env bash
# Build independent clients on the leaf-restricted reader. No timing in this script.
set -euo pipefail
umask 077
root="$(pwd -P)"
base=4b90340970d88fe350d812c5fc41d05cad321a51
export RUSTUP_TOOLCHAIN=1.98.1 CARGO_BUILD_JOBS=10 CARGO_TERM_COLOR=never CARGO_TERM_PROGRESS_WHEN=never
export CARGO_PROFILE_RELEASE_NO_LTO_DEBUG=0 CARGO_TARGET_DIR="$root/tune-target"
unset RUSTFLAGS CARGO_ENCODED_RUSTFLAGS
git -C repo worktree add -q --detach "$root/auxiliary" "$base"
cd auxiliary
git apply --check "$root/read.patch"
git apply "$root/read.patch"
git apply --check -R "$root/read.patch"
git diff --exit-code -- Cargo.lock
mkdir -p rust/lance-file/examples
examples=rust/lance-file/examples
cp "$root"/{many_lists,nested_fsl,failure_probe,pressure_probe}.rs "$root/lengths.txt" "$examples"
python3 "$root/wire_probe.py" "$examples/wire_probe.rs"
python3 "$root/quick_consumer.py" "$examples/quick_consumer.rs"
rustfmt --edition 2024 "$examples"/{wire_probe,quick_consumer}.rs
sha256sum "$root/read.patch" Cargo.lock "$examples"/{many_lists,nested_fsl,failure_probe,pressure_probe,wire_probe,quick_consumer}.rs
touch rust/lance-encoding/src/lib.rs rust/lance-file/src/lib.rs
(time nice -n 10 cargo build --profile release-no-lto --locked -p lance-file --example wire_probe --example quick_consumer --example many_lists --example nested_fsl --example failure_probe --example pressure_probe) > "$root/logs/build-clients.log" 2>&1 || { tail -25 "$root/logs/build-clients.log"; exit 1; }
git diff --exit-code -- Cargo.lock
cd "$root"
copy() {
    local name=$1 example=$2
    cp "$CARGO_TARGET_DIR/release-no-lto/examples/$example" "bin/$name-read-safe"
    sha256sum "bin/$name-read-safe"|tee "logs/$name/read-safe.sha256"
    ! cmp -s "bin/$name-read-safe" "bin/$name-base" || exit 55
}
copy wire wire_probe
copy quick quick_consumer
copy many many_lists
copy nested nested_fsl
copy fault failure_probe
cp "$CARGO_TARGET_DIR/release-no-lto/examples/pressure_probe" bin/pressure-v2
sha256sum bin/pressure-v2 > logs/pressure-v2.sha256
mkdir -p logs/pressure
cd ..
sha256sum -c logs/leaf/fixtures.sha256
cd leaf
for rep in 1 2;do
    for format in 2.2 2.3;do
        for queue in standard lite;do
            log="logs/pressure/rep$rep-v2-$queue-$format.log"
            cp "../logs/adaptive/pressure/rep$rep-v1-$queue-$format.log" logs/pressure/
            timeout 60 bin/pressure-v2 "$PWD/tmp/trace-$format-list.lance" "$queue" progress >"$log" 2>&1 || { tail -10 "$log"; exit 1; }
            grep PRESSURE "$log"
        done
    done
done
sha256sum -c logs/nested/read-safe.sha256
python3 -u nested_run.py --tag final > logs/nested/final.log 2>&1 || { tail -12 logs/nested/final.log; exit 1; }
tail -1 logs/nested/final.log
for ver in 2.2 2.3;do
    for q in standard lite;do
        for v in base read-safe; do
            sha256sum -c "logs/fault/$v.sha256"
            f="logs/fault/$ver-$q-$v.log"
            timeout -k 15 120 "bin/fault-$v" "$PWD/tmp/trace-$ver-list.lance" "$q" "$v" >"$f" 2>&1 || { tail -12 "$f";exit 1; }
            grep FAULT "$f"
        done
    done
done
