#!/usr/bin/env bash
# Compare a second writer against the *same* previously built baseline and reader.
set -euo pipefail
umask 077
ROOT="$(pwd -P)"
SHA=4b90340970d88fe350d812c5fc41d05cad321a51
test ! -d grouped
mkdir -p logs/grouped results/grouped grouped/{bin,tmp}
cp linux.sh wide_probe.rs lengths.txt matrix.py trace_probe.rs trace_inject.py read.patch grouped/
cp "${1:-write-fast.patch}" grouped/write.patch
ln -s ../logs/grouped grouped/logs
ln -s ../results/grouped grouped/results
ln -s ../target grouped/target
for n in base read trace-base trace-read; do
    sha256sum -c "logs/$n.sha256"
    ln -s "../../bin/$n" "grouped/bin/$n"
    (cd grouped && sha256sum "$PWD/bin/$n" > "logs/$n.sha256")
done
git -C repo worktree add -q --detach "$ROOT/grouped/repo" "$SHA"
cd grouped
sha256sum wide_probe.rs lengths.txt matrix.py trace_probe.rs trace_inject.py linux.sh write.patch read.patch |tee logs/inputs.sha256
git -C repo apply --check "$PWD/write.patch"
mkdir -p ci-sandbox logs/ci
cp read.patch write.patch ci-sandbox/
sed -e 's/CARGO_BUILD_JOBS=24/CARGO_BUILD_JOBS=10/' -e 's/--test-threads 10/--test-threads 6/' linux.sh >ci-sandbox/linux.sh
ln -s ../logs/ci ci-sandbox/logs
if [[ -d "$ROOT/ci-sandbox/target" ]]; then ln -s ../../ci-sandbox/target ci-sandbox/target; fi
git -C repo worktree add -q --detach "$PWD/ci-sandbox/repo" "$SHA"
