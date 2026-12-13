#!/usr/bin/env bash
# Run only on the private diagnostic copies, using trace_probe output files.
# v1 means the first private prototype. v2 is the revised reader.
set -euo pipefail
mkdir -p logs/pressure
for rep in 1 2; do
  for format in 2.2 2.3; do
    for queue in standard lite; do
      for v in v1 v2; do
        log="logs/pressure/rep$rep-$v-$queue-$format.log"
        args=("$PWD/tmp/trace-final-$format-list.lance" "$queue")
        if [[ "$v" == v2 ]]; then args+=(progress); fi
        nice -n 8 "bin/pressure-$v" "${args[@]}" >"$log" 2>&1 || { tail -10 "$log"; exit 1; }
        printf "%s " "$rep-$v-$format"
        grep PRESSURE "$log"
      done
    done
  done
done
