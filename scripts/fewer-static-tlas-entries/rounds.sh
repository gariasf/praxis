#!/usr/bin/env bash
# The RTX 2070 SUPER's rounds under Vulkan, from this branch's checkout with
# `town` and `world` cooked and nothing else loading the machine:
# `bash scripts/fewer-static-tlas-entries/rounds.sh`. Three rounds, each a
# bench of town and world and a probed traversal for each form, each round
# starting one form later, into target/fewer-static-tlas-entries/.
set -eu
output=target/fewer-static-tlas-entries
forms=(none merge=2:1000 cull=0.01)
mkdir -p "$output"
cargo build --release
binary=target/release/praxis
"$binary" preflight | tee "$output/preflight.txt"
python=$(command -v python3 || command -v python)

run() {
  local form=$1 round=$2 name
  name=$(echo "$form" | tr '=:.' '---')
  echo "$(date -u +%H:%M:%S) $name round $round" | tee -a "$output/turn.log"
  (
    export RUST_LOG=praxis=warn
    case "$form" in
      merge=*) export PRAXIS_STATIC_TLAS_MERGE=${form#merge=} ;;
      cull=*) export PRAXIS_STATIC_TLAS_CULL=${form#cull=} ;;
    esac
    PRAXIS_PROBE_FRAMES="$output/bench-$name-$round" "$binary" bench "$output/bench-$name-$round" --skip-aliasing --no-publish town world \
      > "$output/bench-$name-$round.txt" 2> "$output/bench-$name-$round.log"
    PRAXIS_PROBE_TRAVERSE="$output/traverse-$name-$round.csv" "$binary" traverse \
      > "$output/traverse-$name-$round.txt" 2> "$output/traverse-$name-$round.log"
  )
}

count=${#forms[@]}
for round in 1 2 3; do
  for step in $(seq 0 $((count - 1))); do
    run "${forms[$(((step + round - 1) % count))]}" "$round"
  done
done

"$python" scripts/fewer-static-tlas-entries/bench_tables.py "$output" | tee "$output/tables.md"
for round in 1 2 3; do
  echo "#### traversal, round $round"
  "$python" scripts/fewer-static-tlas-entries/tables.py \
    "none=$output/traverse-none-$round.csv" \
    "merge=$output/traverse-merge-2-1000-$round.csv" \
    "cull=$output/traverse-cull-0-01-$round.csv"
done | tee -a "$output/tables.md"
grep -H "PROBE static_tlas" "$output"/traverse-*-1.log "$output"/bench-*-1.log | sort -u | tee -a "$output/tables.md"
echo "$(date -u +%H:%M:%S) done: post $output/tables.md" | tee -a "$output/turn.log"
