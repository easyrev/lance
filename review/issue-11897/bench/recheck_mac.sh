#!/usr/bin/env bash
# Run from a fresh directory prepared by prepare_replay.py, using archived build controls.
# CI must use a different target. Commands: build REPO MEASURED_BIN_DIR, check, bounded, threshold.
set -euo pipefail
umask 077
root="$(pwd -P)"
export RUSTUP_TOOLCHAIN=1.98.1 CARGO_TARGET_DIR="$root/target" CARGO_BUILD_JOBS=3 CARGO_TERM_COLOR=never CARGO_TERM_PROGRESS_WHEN=never
export CARGO_PROFILE_RELEASE_NO_LTO_DEBUG=0
unset RUSTFLAGS CARGO_ENCODED_RUSTFLAGS
base=4b90340970d88fe350d812c5fc41d05cad321a51
case "$1" in
build)
    repo="$(cd "$2" && pwd -P)"
    controls="$(cd "$3" && pwd -P)"
    mkdir bin logs tmp results
    for k in base write;do
        test "$(shasum -a 256 "$controls/bin/$k"|cut -c1-64)" = "$(cut -c1-64 "$controls/logs/$k.sha256")"
        ln -s "$controls/bin/$k" "bin/$k"
        shasum -a 256 "bin/$k" >"logs/$k.sha256"
    done
    git -C "$repo" worktree add -q --detach "$root/repo" "$base"
    shasum -a 256 read.patch write.patch wide_probe.rs lengths.txt matrix.py threshold.py >logs/inputs.sha256
    cd repo
    git apply "$root/read.patch"
    cp ../wide_probe.rs ../lengths.txt rust/lance/examples/
    git status -sb
    git diff --check
    git apply --check -R "$root/read.patch"
    touch rust/lance-encoding/src/lib.rs rust/lance/examples/wide_probe.rs
    date -u +%FT%TZ
    (time nice -n 12 cargo build --profile release-no-lto --locked --no-default-features -p lance --example wide_probe) >"$root/logs/read-probe.log" 2>&1 || { tail -22 "$root/logs/read-probe.log";exit 1; }
    git diff --exit-code -- Cargo.lock
    shasum -a 256 Cargo.lock
    cd "$root"
    cp target/release-no-lto/examples/wide_probe bin/read
    shasum -a 256 bin/read >logs/read.sha256
    test "$(cut -c1-64 logs/{base,read,write}.sha256|sort -u|wc -l|tr -d ' ')" = 3
    date -u +%FT%TZ
    ;;
pilot|bounded|threshold)
    for k in base read write;do shasum -a 256 -c "logs/$k.sha256";done
    tag="$1"
    test ! -e "results/$tag.jsonl"
    swap() {
        date -u +%FT%TZ
        vm_stat |grep -E 'page size|Pages free|Swap(in|out)s|Pages occupied by compressor'
        sysctl vm.swapusage
    }
    swap >"logs/$tag-before.txt"
    if [ "$tag" = threshold ];then
        python3 -u threshold.py >logs/threshold.log 2>&1
    else
        reps=0
        if [ "$tag" = bounded ];then reps=5;fi
        python3 -u matrix.py "$tag" --bin bin --work tmp --reps "$reps" --out "results/$tag.jsonl" >"logs/$tag.log" 2>&1
    fi
    swap >"logs/$tag-after.txt"
    grep 'Swapouts' "logs/$tag-before.txt" "logs/$tag-after.txt"
    tail -1 "logs/$tag.log"
    ;;
*) exit 2;;
esac
