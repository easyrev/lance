#!/usr/bin/env bash
# CI on the final single read branch and pair. Same build directory, sequential runs.
set -euo pipefail
umask 077
root="$(pwd -P)"
export RUSTUP_TOOLCHAIN=1.98.1 CARGO_BUILD_JOBS=10 CARGO_TERM_COLOR=never CARGO_TERM_PROGRESS_WHEN=never
unset RUSTFLAGS CARGO_ENCODED_RUSTFLAGS
( cd ci-sandbox; sha256sum write.patch read.patch linux.sh; nice -n 8 bash linux.sh test read )
b=$(find ci-sandbox/target/ci/deps -maxdepth 1 -type f -executable -name 'lance_encoding-*')
test -x "$b"
sha256sum "$b" |tee logs/ci/encoding-binary.sha256
"$b" --list --ignored |tee logs/ci/ignored-encoding.log
"$b" --exact --ignored array_encoding::physical::fixed_size_list::tests::test_simple_wide_fsl >logs/ci/extra-fsl.log 2>&1
grep 'test result: ok. 1 passed' logs/ci/extra-fsl.log
CHECK_LOGS="$root/logs/final" bash check_final.sh repo final-check . ci-sandbox/target both
bash shared-build.sh
sha256sum -c logs/shared.sha256
python3 -u shared_run.py shared2
bash contend.sh
