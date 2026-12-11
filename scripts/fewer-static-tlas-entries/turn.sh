#!/usr/bin/env bash
# A quiet turn on the M4 Pro, from the branch's checkout under
# `caffeinate -dims`: `turn.sh <output directory> <rounds> <kind> <form>...`,
# kind `traverse` or `bench`, a form `none`, `merge=<radius>:<triangles>` or
# `cull=<radius per metre>[:<slack>]`. Each round runs every form once,
# starting one form later than the round before. Each run waits until no
# process holds half a core and no Docker container runs.
set -eu
output=$1
rounds=$2
kind=$3
shift 3
forms=("$@")
binary=target/release/praxis
mkdir -p "$output"
stamp() { echo "$(date -u +%H:%M:%S) $*" | tee -a "$output/turn.log"; }
machine() { { pmset -g batt | head -1; uptime; ps -Ao pcpu,comm -r | head -4; } >> "$output/turn.log" || true; }
calm() {
  for attempt in $(seq 1 20); do
    busiest=$(ps -Ao pcpu -r | sed -n 2p | cut -d. -f1 | tr -d ' ')
    containers=$(docker ps -q 2>/dev/null | wc -l | tr -d ' ' || true)
    [ "${busiest:-0}" -lt 50 ] && [ "${containers:-0}" -eq 0 ] && return 0
    sleep 30
  done
  stamp "a process held half a core, or a container ran, for 10 minutes: no run"; exit 1
}

clean=0
for attempt in $(seq 1 30); do
  lines=$("$binary" preflight 2>&1 | grep -E "^(warn|FAIL)" || true)
  if [ -z "$lines" ]; then clean=$((clean + 1)); else clean=0; echo "$lines" >> "$output/turn.log"; fi
  [ "$clean" -ge 3 ] && break
  sleep 60
done
stamp "preflight read quiet $clean times in a row"
[ "$clean" -ge 3 ] || { stamp "machine never quiet: no run"; exit 1; }

run() {
  local form=$1 round=$2 name
  name=$(echo "$form" | tr '=:.' '---')
  calm; machine; stamp "$kind $name round $round"
  (
    export RUST_LOG=praxis=warn
    case "$form" in
      merge=*) export PRAXIS_STATIC_TLAS_MERGE=${form#merge=} ;;
      cull=*) export PRAXIS_STATIC_TLAS_CULL=${form#cull=} ;;
    esac
    if [ "$kind" = traverse ]; then
      PRAXIS_PROBE_TRAVERSE="$output/traverse-$name-$round.csv" "$binary" traverse \
        > "$output/traverse-$name-$round.txt" 2> "$output/traverse-$name-$round.log"
    else
      PRAXIS_PROBE_FRAMES="$output/bench-$name-$round" "$binary" bench "$output/bench-$name-$round" --skip-aliasing --no-publish town world \
        > "$output/bench-$name-$round.txt" 2> "$output/bench-$name-$round.log"
    fi
  )
  machine
}

count=${#forms[@]}
for round in $(seq 1 "$rounds"); do
  for step in $(seq 0 $((count - 1))); do
    run "${forms[$(((step + round - 1) % count))]}" "$round"
  done
done
stamp "turn done"
pmset -g log | grep -E "Using (AC|Batt)|Sleep" | tail -5 >> "$output/turn.log" || true
touch "$output/done"
