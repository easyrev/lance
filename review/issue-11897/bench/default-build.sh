#!/usr/bin/env bash
# No changes to Lance except the named read candidate. The writer is reused.
set -euo pipefail
umask 077
root="$(pwd -P)"
src="$(cd "${1:-adaptive}" && pwd -P)"
test ! -e defaults
mkdir -p defaults/{bin,tmp} logs/defaults results/defaults
cp linux.sh lengths.txt matrix.py defaults_run.py defaults/
cp "$src/read.patch" defaults/
python3 default_probe.py defaults/wide_probe.rs
rustfmt --edition 2024 defaults/wide_probe.rs
sha256sum -c "$src/logs/write.sha256"
ln -s "$src/bin/write" defaults/bin/write
ln -s ../logs/defaults defaults/logs
ln -s ../results/defaults defaults/results
ln -s ../target defaults/target
git -C repo worktree add -q --detach "$root/defaults/repo" 4b90340970d88fe350d812c5fc41d05cad321a51
cd defaults
sha256sum "$PWD/bin/write" > logs/write.sha256
sha256sum linux.sh lengths.txt matrix.py defaults_run.py read.patch wide_probe.rs > logs/inputs.sha256
bash linux.sh build base read
for role in base read write; do sha256sum -c "logs/$role.sha256"; done
