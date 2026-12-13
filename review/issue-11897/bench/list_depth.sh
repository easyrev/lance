#!/usr/bin/env bash
# Run a nested List<List<Int32>> regression in two private, fresh worktrees.
set -euo pipefail
umask 077
here="$(cd "$(dirname "$0")" && pwd -P)"
repo="$(cd "$1" && pwd -P)"
mkdir "$2" "$4"
tmp="$(cd "$2" && pwd -P)"
patches="$(cd "$3" && pwd -P)"
logs="$(cd "$4" && pwd -P)"
export RUSTUP_TOOLCHAIN=1.98.1 CARGO_BUILD_JOBS=4 CARGO_TERM_COLOR=never CARGO_TERM_PROGRESS_WHEN=never
unset RUSTFLAGS CARGO_ENCODED_RUSTFLAGS
: "${CARGO_TARGET_DIR:?set CARGO_TARGET_DIR to an absolute directory}"
date -u +%FT%TZ
shasum -a 256 "$here/list_depth.rs" "$here/list_depth.sh" "$patches/read.patch"
for variant in base read;do
    git -C "$repo" worktree add -q --detach "$tmp/$variant" 4b90340970d88fe350d812c5fc41d05cad321a51
    cd "$tmp/$variant"
    if [ "$variant" = read ];then git apply "$patches/read.patch";fi
    python3 - "$here/list_depth.rs" <<'PY'
import sys
from pathlib import Path
p=Path("rust/lance-file/src/reader.rs")
s=p.read_text()
q=s.index("    #[tokio::test]\n    async fn test_read_batches_page_reads_into_one_request()")
p.write_text(s[:q]+Path(sys.argv[1]).read_text()+"\n"+s[q:])
PY
    git diff --stat -- ':(exclude,top,glob)**/*lock*'
    git diff --check
    shasum -a 256 Cargo.lock rust/lance-file/src/reader.rs rust/lance-encoding/src/encodings/logical/primitive/miniblock_decode.rs
    cmd=(cargo nextest run --cargo-profile ci --locked -p lance-file --lib --test-threads 1 --no-fail-fast --success-output final -E 'test(test_list_depth_real_threshold)')
    printf '%q ' "${cmd[@]}"
    printf '\n'
    (time nice -n 12 "${cmd[@]}") >"$logs/$variant.log" 2>&1 || { tail -19 "$logs/$variant.log" | cut -c1-164; exit 1; }
    grep -E 'LIST_DEPTH |DEPTH_LAYOUT ' "$logs/$variant.log"
    git diff --exit-code -- Cargo.lock
    date -u +%FT%TZ
done
