#!/usr/bin/env bash
# Run from the local experiment root with the instrumented binaries in bin/.
set -euo pipefail
mkdir -p tmp logs/trace-final
shasum -a 256 bin/final-trace-{base,write,read} >logs/trace-final/binaries.sha256
test "$(cut -c1-64 logs/trace-final/binaries.sha256 | sort -u | wc -l | tr -d ' ')" = 3
for format in 2.2 2.3; do
  for shape in list mixed; do
    for action in base-write base-scan base-ranges read-first read-scan read-ranges write-write base-scan-new; do
      program=${action%%-*}; op=${action#*-}; op=${op%%-*}
      file="$PWD/tmp/trace-final-$format-$shape.lance"
      if [[ $action == write-write || $action == base-scan-new ]]; then file="$PWD/tmp/trace-final-new-$format-$shape.lance"; fi
      log="logs/trace-final/trace-$action-$format-$shape.log"
      echo "$action $format $shape"
      nice -n 10 "bin/final-trace-$program" "$op" "$file" "$format" "$shape" 320 >"$log" 2>&1 || { tail -15 "$log"; exit 1; }
      tail -1 "$log"
    done
  done
done
