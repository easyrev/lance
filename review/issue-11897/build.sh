#!/bin/bash
# Run from the worktree. Build both versions from exported tracked files.
set -euo pipefail
evidence=$(cd "$(dirname "$0")" && pwd)
base=d4f3257175a0e796cfe5eaf402d01bb2f60548b9
tmp=$(mktemp -d /tmp/a3-replay.XXXXXXXX)
export CARGO_TARGET_DIR="$tmp/target"
repo=$(pwd)
mkdir "$tmp/src"
for variant in main branch; do
    rev="$base"
    if [ "$variant" = branch ]; then rev=$(git rev-parse HEAD); fi
    git -C "$repo" archive "$rev" | tar -xf - -C "$tmp/src"
    bench=reader.rs
    if [ "$variant" = main ]; then bench=main-reader.rs; fi
    cp "$evidence/$bench" "$tmp/src/rust/lance-file/benches/reader.rs"
    (cd "$tmp/src" && cargo build --locked --profile release-with-debug -p lance-file --bench reader --message-format=json > "$tmp/$variant.json")
    exe=$(python3 -c 'import sys,json; print(next(o["executable"] for o in map(json.loads,open(sys.argv[1])) if o.get("executable") and o["target"]["name"]=="reader"))' "$tmp/$variant.json")
    cp "$exe" "$tmp/$variant"
done
python3 "$evidence/run.py" "$tmp/main" "$tmp/branch" "$tmp/files"
