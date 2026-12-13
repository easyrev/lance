#!/usr/bin/env bash
# Run a new reader with the identical grouped writer and baseline artifacts.
set -euo pipefail
umask 077
ROOT="$(pwd -P)"
SHA=4b90340970d88fe350d812c5fc41d05cad321a51
case "$1" in
 prepare)
    test ! -d adaptive
    mkdir -p logs/adaptive results/adaptive adaptive/{bin,tmp}
    cp linux.sh wide_probe.rs lengths.txt matrix.py trace_probe.rs trace_inject.py pressure-linux.sh pressure_probe.rs budget_sweep.py shared-build.sh shared_run.py shared_check.rs small-groups.sh read-before.patch adaptive/
    cp grouped/write.patch adaptive/
    cp read-safe.patch adaptive/read.patch
    ln -s ../logs/adaptive adaptive/logs
    ln -s ../results/adaptive adaptive/results
    ln -s ../tune-target adaptive/target
    for n in base trace-base; do
        sha256sum -c "logs/$n.sha256"
        ln -s "../../bin/$n" "adaptive/bin/$n"
        (cd adaptive && sha256sum "$PWD/bin/$n" > "logs/$n.sha256")
    done
    git -C repo worktree add -q --detach "$ROOT/adaptive/repo" "$SHA"
    cd adaptive
    sha256sum wide_probe.rs lengths.txt matrix.py trace_probe.rs trace_inject.py linux.sh write.patch read.patch |tee logs/inputs.sha256
    git -C repo apply --check "$PWD/read.patch"
    mkdir -p ci-sandbox logs/ci
    cp read.patch write.patch ci-sandbox/
    sed -e 's/CARGO_BUILD_JOBS=24/CARGO_BUILD_JOBS=10/' -e 's/--test-threads 10/--test-threads 6/' linux.sh >ci-sandbox/linux.sh
    ln -s ../logs/ci ci-sandbox/logs
    ln -s ../../ci-sandbox/target ci-sandbox/target
    git -C repo worktree add -q --detach "$PWD/ci-sandbox/repo" "$SHA"
    ;;
 attach)
    cmp grouped/write.patch adaptive/write.patch
    for n in write trace-write;do
        sha256sum -c "logs/grouped/$n.sha256"
        ln -s "../../grouped/bin/$n" "adaptive/bin/$n"
        (cd adaptive && sha256sum "$PWD/bin/$n" > "logs/$n.sha256")
    done
    ;;
 *) exit 2;;
esac
