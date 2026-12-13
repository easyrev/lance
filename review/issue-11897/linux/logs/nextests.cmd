set -euo pipefail; cd /data/workspaces/wide; export PATH="$HOME/.cargo/bin:$HOME/.local/bin:$PATH"; date -u +%FT%TZ; ( set -e; mkdir -p ci-sandbox logs/ci
cp write.patch read.patch ci-sandbox/
sed -e 's/CARGO_BUILD_JOBS=24/CARGO_BUILD_JOBS=10/' -e 's/--test-threads 10/--test-threads 6/' linux.sh >ci-sandbox/linux.sh
ln -s ../logs/ci ci-sandbox/logs
git -C repo worktree add -q --detach "$PWD/ci-sandbox/repo" 4b90340970d88fe350d812c5fc41d05cad321a51
cd ci-sandbox
sha256sum read.patch write.patch linux.sh
nice -n 14 bash linux.sh test write read ); date -u +%FT%TZ
