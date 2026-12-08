#!/usr/bin/env bash
# The RTX 2070 SUPER's rounds under Vulkan, from this branch's checkout with
# `town` and `world` cooked and nothing else loading the machine:
# `bash scripts/static-tlas-groups/rounds.sh`. Three rounds of a bench of town
# and world and a probed traversal for each split, each round starting one
# split later, into target/static-tlas-groups/.
set -eu
output=target/static-tlas-groups
splits=(none 2x2:132360:1024 3x1:90000:1024 3x2:132360:1024 3x1:90000:1024+off)
mkdir -p "$output"
cargo build --release
binary=target/release/praxis
"$binary" preflight | tee "$output/preflight.txt"
python=$(command -v python3 || command -v python)

run() {
  local split=$1 round=$2 name bounds=on shape
  name=$(echo "$split" | tr ':+' '--')
  shape=${split%+off}
  [ "$shape" = "$split" ] || bounds=off
  echo "$(date -u +%H:%M:%S) $name round $round" | tee -a "$output/turn.log"
  (
    export RUST_LOG=praxis=warn PRAXIS_STATIC_TLAS_BOUNDS=$bounds
    [ "$shape" = none ] || export PRAXIS_STATIC_TLAS_SPLIT=$shape
    PRAXIS_PROBE_FRAMES="$output/bench-$name-$round" "$binary" bench "$output/bench-$name-$round" --skip-aliasing --no-publish town world \
      > "$output/bench-$name-$round.txt" 2> "$output/bench-$name-$round.log"
    [ "$bounds" = on ] || exit 0
    PRAXIS_PROBE_TRAVERSE="$output/traverse-$name-$round.csv" "$binary" traverse \
      > "$output/traverse-$name-$round.txt" 2> "$output/traverse-$name-$round.log"
  )
}

count=${#splits[@]}
for round in 1 2 3; do
  for step in $(seq 0 $((count - 1))); do
    run "${splits[$(((step + round - 1) % count))]}" "$round"
  done
done

"$python" scripts/static-tlas-groups/bench_tables.py "$output" | tee "$output/tables.md"
for round in 1 2 3; do
  echo "#### traversal, round $round"
  "$python" scripts/static-tlas-groups/tables.py \
    "none=$output/traverse-none-$round.csv" \
    "2x2=$output/traverse-2x2-132360-1024-$round.csv" \
    "3x1=$output/traverse-3x1-90000-1024-$round.csv" \
    "3x2=$output/traverse-3x2-132360-1024-$round.csv"
done | tee -a "$output/tables.md"
grep -H "PROBE static_tlas" "$output"/traverse-*-1.log | sort -u | tee -a "$output/tables.md"
echo "$(date -u +%H:%M:%S) done: post $output/tables.md" | tee -a "$output/turn.log"
