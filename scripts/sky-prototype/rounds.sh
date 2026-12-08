#!/bin/bash
# Interleaved bench rounds of world under each sky model and each of its
# parts alone, against the same binary with the sky off, and after each
# round each model's tables alone, timed as one submission of 200 repeats:
# [ROUNDS=3] [VARIANTS="off s1 ...", by default every one] [PRAXIS_SKY_TABLE=<the fitted model's baked table>]
# [QUIET_WAIT_SECONDS=600] scripts/sky-prototype/rounds.sh <results directory>
# Runs as it is on the M4 Pro (Metal) and the RTX 2070 SUPER (Vulkan, Git
# Bash). Without PRAXIS_SKY_TABLE the fitted model reads a table of zeros,
# which costs what a baked one does.
set -u

results=${1:?results directory}
mkdir -p "$results"
results=$(cd "$results" && pwd)
checkout=$(cd "$(dirname "$0")/../.." && pwd)
rounds=${ROUNDS:-3}
quiet_wait_seconds=${QUIET_WAIT_SECONDS:-600}
executable=praxis
[ -f "$checkout/target/release/praxis.exe" ] && executable=praxis.exe
binary=$checkout/target/release/$executable
(cd "$checkout" && cargo build --release && "$binary" cook world) || exit 1

fitted_table=${PRAXIS_SKY_TABLE:-$results/zero-table.bin}
[ -f "$fitted_table" ] || head -c 160000 /dev/zero > "$fitted_table"

read -r -a variants <<< "${VARIANTS:-off s1 s1-tables s1-draw s1-aerial s1-miss s2 s3}"

run_variant() {
    local name=$1 output=$2
    local environment=("RUST_LOG=praxis=info" NO_COLOR=1)
    case $name in
        off) ;;
        s1) environment+=(PRAXIS_SKY=s1) ;;
        s1-tables) environment+=(PRAXIS_SKY=s1 PRAXIS_SKY_PARTS=none) ;;
        s1-draw) environment+=(PRAXIS_SKY=s1 PRAXIS_SKY_PARTS=draw) ;;
        s1-aerial) environment+=(PRAXIS_SKY=s1 PRAXIS_SKY_PARTS=aerial) ;;
        s1-miss) environment+=(PRAXIS_SKY=s1 PRAXIS_SKY_PARTS=miss) ;;
        s2) environment+=(PRAXIS_SKY=s2) ;;
        s2-tables) environment+=(PRAXIS_SKY=s2 PRAXIS_SKY_PARTS=none) ;;
        s3) environment+=(PRAXIS_SKY=s3 "PRAXIS_SKY_TABLE=$fitted_table") ;;
        *) echo "unknown variant $name"; exit 1 ;;
    esac
    mkdir -p "$output"
    (cd "$checkout" && env "${environment[@]}" "$binary" bench "$output" --skip-aliasing --no-publish world) > "$output/log.txt" 2>&1
    grep -E "^world " "$output/log.txt" | grep -oE "gpu_us median=[0-9.]+|gate_us median=[0-9.]+|lit_pass=[0-9.]+|probe_update=[0-9.]+" | tr "\n" " "
    grep -oE "precompute_ms=[0-9.]+" "$output/log.txt" | tr "\n" " "
    echo
}

time_tables() {
    local model=$1 output=$2
    local environment=("RUST_LOG=praxis=info" NO_COLOR=1 "PRAXIS_SKY=$model" "PRAXIS_SKY_TABLE=$fitted_table" PRAXIS_SKY_TIME_TABLES=200)
    (cd "$checkout" && env "${environment[@]}" "$binary" capture world "$output.png" 640x360 --frame 1) 2>&1 |
        grep -oE "sky tables? (timed|precomputed).*" > "$output.txt"
    rm -f "$output.png"
    tr "\n" ";" < "$output.txt"
    echo
}

wait_for_quiet_machine() {
    local waited_seconds=0
    while true; do
        if command -v pmset >/dev/null && ! pmset -g batt | grep -q "AC Power"; then
            echo "$(date +%T) on battery: stopped"
            exit 1
        fi
        if ! "$binary" preflight 2>/dev/null | grep -Eq "^warn +(gpu load|cpu load|processes)"; then
            return
        fi
        if [ "$waited_seconds" -ge "$quiet_wait_seconds" ]; then
            echo "$(date +%T) machine still not quiet after ${waited_seconds}s: running anyway"
            return
        fi
        sleep 10
        waited_seconds=$((waited_seconds + 10))
    done
}

count=${#variants[@]}
for round in $(seq 1 "$rounds"); do
    for position in $(seq 0 $((count - 1))); do
        if [ $((round % 2)) -eq 0 ]; then
            index=$(((count - 1 - position + round) % count))
        else
            index=$(((position + round - 1) % count))
        fi
        name=${variants[$index]}
        wait_for_quiet_machine
        echo -n "$(date +%T) round $round $name: "
        run_variant "$name" "$results/round-$round/$name"
    done
    for model in s1 s2 s3; do
        wait_for_quiet_machine
        echo -n "$(date +%T) round $round tables $model: "
        time_tables "$model" "$results/round-$round/tables-$model"
    done
done
echo "$(date +%T) rounds done"
