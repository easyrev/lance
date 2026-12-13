#!/usr/bin/env bash
# Incremental replay on the same disposable node. Historical controls are immutable.
set -euo pipefail
umask 077
old="$(pwd -P)"
base=4b90340970d88fe350d812c5fc41d05cad321a51
test ! -e leaf && test ! -e logs/leaf && test ! -e results/leaf
test "$(git -C repo rev-parse HEAD)" = "$base"
test "$(df --output=avail -B1 .|tail -1)" -gt 35000000000
mkdir -p leaf/{bin,tmp,defaults/{bin,tmp},ci-sandbox} logs/leaf/{ci,defaults,wire,quick,nested,many,fault} results/leaf/defaults
ln -s ../logs/leaf leaf/logs
ln -s ../results/leaf leaf/results
ln -s ../tune-target leaf/target
ln -s ../logs/defaults leaf/defaults/logs
ln -s ../results/defaults leaf/defaults/results
ln -s ../../target leaf/defaults/target
ln -s ../logs/ci leaf/ci-sandbox/logs
ln -s ../../ci-sandbox/target leaf/ci-sandbox/target
git -C repo worktree add -q --detach "$old/leaf/repo" "$base"
git -C repo worktree add -q --detach "$old/leaf/defaults/repo" "$base"
git -C repo worktree add -q --detach "$old/leaf/ci-sandbox/repo" "$base"
cp linux.sh wide_probe.rs lengths.txt matrix.py trace_probe.rs trace_inject.py pressure-linux.sh pressure_probe.rs budget_sweep.py shared-build.sh shared_run.py shared_check.rs small-groups.sh read-before.patch leaf/
cp check_final.sh jumbo-linux.sh tiny_values.py contend.sh contend.py layout_queries.py leaf/
cp wire*.py wire.rs quick*.py failure_probe.rs many_lists.rs many_run.py nested_fsl.rs nested_run.py leaf/
cp leaf-*.sh leaf/
cp read-leaf.patch cancellation-test.patch leaf/
cp read-stable.patch leaf/read.patch
cp write-stable.patch leaf/write.patch
cp read-stable.patch leaf/read-safe.patch
cp write-stable.patch leaf/write-fast.patch
cp leaf/{read,write}.patch leaf/ci-sandbox/
cp defaults/{wide_probe.rs,lengths.txt,matrix.py,defaults_run.py,linux.sh} leaf/defaults/
cp window_scan.py leaf/defaults/
cp leaf/read.patch leaf/defaults/
sed -e 's/CARGO_BUILD_JOBS=24/CARGO_BUILD_JOBS=9/' -e 's/--test-threads 10/--test-threads 6/' linux.sh >leaf/ci-sandbox/linux.sh
# Baseline, writer, and superseded controls were compiled before the leaf eligibility fix.
# The only change from write-fast.patch to write-stable.patch is in the test module.
git -C leaf/repo apply --check "$old/leaf/read.patch" "$old/leaf/write.patch"
cmp adaptive/write.patch write-fast.patch
git -C leaf/repo apply "$old/write-fast.patch"
git -C leaf/repo apply "$old/cancellation-test.patch"
git -C leaf/repo add -N -- rust/lance-file/src/writer/structural/wide_list.rs
git -C leaf/repo diff --stat -- ':(exclude,top,glob)**/*lock*'
git -C leaf/repo diff --binary --full-index -- |cmp - leaf/write.patch
git -C leaf/repo restore --staged -- rust/lance-file/src/writer/structural/wide_list.rs
git -C leaf/repo apply -R "$old/leaf/write.patch"
git -C leaf/repo diff --exit-code --stat
link_binary() {
    local src=$1 dest=$2 record=$3 check=$4
    test "$(sha256sum "$src" |cut -c1-64)" = "$(cut -c1-64 "$record")"
    ln -s "$old/$src" "$dest"
    sha256sum "$old/$dest" > "$check"
}
for b in base write trace-base trace-write;do
    link_binary "adaptive/bin/$b" "leaf/bin/$b" "logs/adaptive/$b.sha256" "logs/leaf/$b.sha256"
done
for b in base write;do
    link_binary "defaults/bin/$b" "leaf/defaults/bin/$b" "logs/defaults/$b.sha256" "logs/leaf/defaults/$b.sha256"
done
for b in wire-base wire-read wire-simvar quick-base many-base many-write-fast nested-base nested-read fault-base;do
    dir=${b%%-*}
    link_binary "bin/$b" "leaf/bin/$b" "logs/$dir/${b#*-}.sha256" "logs/leaf/$dir/${b#*-}.sha256"
done
for file in adaptive/tmp/trace-*.lance; do
    test -f "$file"
    ln -s "$old/$file" "leaf/tmp/${file##*/}"
done
test "$(find leaf/tmp -name 'trace-*.lance' |wc -l)" = 8
sha256sum leaf/tmp/trace-*.lance > logs/leaf/fixtures.sha256
cp logs/adaptive/trace-{base-write,base-scan,base-ranges,write-write,base-scan-new}-*.log logs/leaf/
cp -a --reflink=auto target leaf/tune-target
cd leaf
sha256sum wide_probe.rs lengths.txt matrix.py trace_probe.rs trace_inject.py linux.sh write.patch read.patch |tee logs/inputs.sha256
sha256sum *.sh *.py *.rs *.patch lengths.txt > logs/scripts.sha256
cd defaults
sha256sum linux.sh lengths.txt matrix.py defaults_run.py read.patch wide_probe.rs window_scan.py > logs/inputs.sha256
cd ..
df -h . |tail -1
