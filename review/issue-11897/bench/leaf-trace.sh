#!/usr/bin/env bash
# Retain the same raw writer and baseline observations and verify identical fixture digests.
set -euo pipefail
(cd .. && sha256sum -c logs/leaf/fixtures.sha256)
bash linux.sh trace-build read
sha256sum -c logs/trace-read.sha256
for format in 2.2 2.3;do
    for shape in list mixed;do
        for op in first scan ranges;do
            file="$PWD/tmp/trace-$format-$shape.lance"
            log="logs/trace-read-$op-$format-$shape.log"
            bin/trace-read "$op" "$file" "$format" "$shape" 1000 >"$log" 2>&1 || { tail -15 "$log";exit 1; }
            tail -1 "$log"
        done
    done
done
(cd .. && sha256sum -c logs/leaf/fixtures.sha256)
