#!/usr/bin/env bash
# Runs one check and logs how long it took: tasks/check.sh <who> <task> <command...>
# Example: tasks/check.sh builder HB-060 cargo test -j 6 --workspace
# Appends date,who,task,check,seconds,exit,load to tasks/checklog.csv; `tasks/checklog.py` sums it.
set -u
who=$1 task=$2; shift 2
log="$(git rev-parse --show-toplevel)/tasks/checklog.csv"
[ -s "$log" ] || echo "date,who,task,check,seconds,exit,load" > "$log"
load=$(cut -d' ' -f1 /proc/loadavg)
start=$(date +%s)
"$@"
code=$?
echo "$(date -u +%FT%TZ),$who,$task,\"$*\",$(( $(date +%s) - start )),$code,$load" >> "$log"
exit $code
