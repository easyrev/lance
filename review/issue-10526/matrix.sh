#!/bin/bash
set -euxo pipefail
source ~/.cargo/env
cd ~/out/a1
test -f ~/checked && test -f ~/built || exit 1
cp ~/run.py ~/verify.py ~/a1.rs ~/base .
{
date -u
cat /etc/os-release
uname -smr
lscpu
stat -fc %T /sys/fs/cgroup
cat /sys/fs/cgroup/cgroup.controllers
findmnt /mnt/a1
free -h
rustc -Vv
cargo -V
cargo nextest --version
sha256sum ../../main ../../window a1.rs
} > host.txt
sudo python3 run.py
python3 verify.py > validation.txt
touch ~/measured
