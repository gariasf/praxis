#!/usr/bin/env bash
# The M4 Pro's quiet turn, from the checkout under `caffeinate -dims`:
# `turn.sh <output directory> <rounds> <kind> <split>...`, kind `traverse` or
# `bench`, a split `none` or a PRAXIS_STATIC_TLAS_SPLIT value, with `+off`
# appended to trace every TLAS whatever the ray. Each round runs every split
# once, starting one split later than the round before. Each run waits until
# no process holds half a core.
set -eu
output=$1
rounds=$2
kind=$3
shift 3
splits=("$@")
binary=${PRAXIS_BINARY:-target/release/praxis}
mkdir -p "$output"
stamp() { echo "$(date -u +%H:%M:%S) $*" | tee -a "$output/turn.log"; }
machine() { { pmset -g batt | head -1; uptime; ps -Ao pcpu,comm -r | head -4; } >> "$output/turn.log" || true; }
calm() {
  for attempt in $(seq 1 20); do
    busiest=$(ps -Ao pcpu -r | sed -n 2p | cut -d. -f1 | tr -d ' ')
    [ "${busiest:-0}" -lt 50 ] && return 0
    sleep 30
  done
  stamp "a process held half a core for 10 minutes: no run"; exit 1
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
  local split=$1 round=$2 name bounds=on shape
  name=$(echo "$split" | tr ':+' '--')
  shape=${split%+off}
  [ "$shape" = "$split" ] || bounds=off
  calm; machine; stamp "$kind $name round $round"
  (
    export RUST_LOG=praxis=warn PRAXIS_STATIC_TLAS_BOUNDS=$bounds
    [ "$shape" = none ] || export PRAXIS_STATIC_TLAS_SPLIT=$shape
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

count=${#splits[@]}
for round in $(seq 1 "$rounds"); do
  for step in $(seq 0 $((count - 1))); do
    run "${splits[$(((step + round - 1) % count))]}" "$round"
  done
done
stamp "turn done"
pmset -g log | grep -E "Using (AC|Batt)|Sleep" | tail -5 >> "$output/turn.log" || true
touch "$output/done"
