#!/usr/bin/env bash
# Invoke in the prepared Mac probe directory with no other local benchmarks.
set -euo pipefail
umask 077
export PYTHONDONTWRITEBYTECODE=1
test ! -e results/mixed-repeat.jsonl
for k in base write; do shasum -a 256 -c "logs/$k.sha256"; done
shasum -a 256 mixed_repeat.py matrix.py > logs/repeat.sha256
save_snapshot() {
  date -u +%FT%TZ
  vm_stat | grep -E 'page size|Pages free|Swap(in|out)s|Pages occupied by compressor'
  sysctl vm.swapusage
}
save_snapshot >logs/mixed-repeat-before.txt
python3 -u mixed_repeat.py >logs/mixed-repeat.log 2>&1
save_snapshot >logs/mixed-repeat-after.txt
grep 'Swapouts' logs/mixed-repeat-*.txt
cmp <(grep 'Swapouts' logs/mixed-repeat-before.txt) <(grep 'Swapouts' logs/mixed-repeat-after.txt)
test "$(tail -1 logs/mixed-repeat.log)" = "verified 52 operations"
tail -1 logs/mixed-repeat.log
