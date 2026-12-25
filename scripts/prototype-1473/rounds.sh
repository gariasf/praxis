#!/bin/bash
# What each occlusion form adds to the GPU frame on town, world and house: interleaved rounds of `praxis bench`, the
# order turned every round, from three release builds of this branch's one engine source, the Cascades' two layouts being
# cargo features. Run it in a checkout of this branch after `praxis fetch` and `praxis cook world`, on mains power, with
# nothing else on the GPU. It works in Git Bash.
# Usage: [ROUNDS=3] [BACKENDS="vulkan dx12"] [SCENES="town world house"] [PUBLISH=1] [QUIET_WAIT_SECONDS=300]
#        scripts/prototype-1473/rounds.sh <results directory> [<variant> | <name>=<PRAXIS_OCCLUSION options>...]
# It builds once for each commit; BUILD_ONLY=1 stops there. DRY_RUN=1 lists the runs. PUBLISH=1 publishes each run as the Experiment `1473-<variant>`.
set -u

results=${1:?results directory}
shift
rounds=${ROUNDS:-3}
backends=${BACKENDS:-default}
scenes=${SCENES:-town world house}
quiet_wait_seconds=${QUIET_WAIT_SECONDS:-300}

# <variant>|<cargo feature or default>|<PRAXIS_OCCLUSION options>
all_variants='
main|default|
reach-4|default|reach=4
a|default|spacings=2
b|default|rays=2,window=8,ray_spacings=3,lamps=off
ab|default|rays=2,window=8,ray_spacings=3,lamps=off,spacings=1.5
ab-1|default|rays=2,window=8,ray_spacings=3,lamps=off,spacings=1
c-wide|wide-finest-cascade|
c-half|half-metre-cascade|spacings=1,cap=1
'
variants=("$@")
if [ ${#variants[@]} -eq 0 ]; then
    for line in $all_variants; do variants+=("${line%%|*}"); done
fi

line_of() {
    local line
    case "$1" in *=*) echo "${1%%=*}|default|${1#*=}"; return ;; esac
    for line in $all_variants; do
        [ "${line%%|*}" = "$1" ] && { echo "$line"; return; }
    done
    echo "no variant $1" >&2
    return 1
}

mkdir -p "$results"
for variant in "${variants[@]}"; do line_of "$variant" >/dev/null || exit 1; done
commit=$(git rev-parse HEAD)
suffix=
[ "${OS:-}" = Windows_NT ] && suffix=.exe
if [ "$(cat "$results/commit.txt" 2>/dev/null)" != "$commit" ]; then
    if ls "$results"/*/*.md >/dev/null 2>&1; then
        echo "$results holds another commit's reports: name a new directory" >&2
        exit 1
    fi
    for feature in default wide-finest-cascade half-metre-cascade; do
        features=()
        [ "$feature" = default ] || features=(--features "$feature")
        cargo build --release ${features[@]+"${features[@]}"} || exit 1
        cp "target/release/praxis$suffix" "$results/praxis-$feature$suffix"
    done
    echo "$commit" > "$results/commit.txt"
fi
[ "${BUILD_ONLY:-0}" = 1 ] && exit 0

wait_for_quiet_machine() {
    local waited_seconds=0
    while "$results/praxis-default$suffix" preflight 2>/dev/null |
        grep -Eq "^(warn|FAIL) +(gpu load|cpu load|processes|power)"; do
        if [ "$waited_seconds" -ge "$quiet_wait_seconds" ]; then
            echo "$(date +%T) machine still not quiet after ${waited_seconds}s"
            return
        fi
        sleep 5
        waited_seconds=$((waited_seconds + 5))
    done
}

for backend in $backends; do
    mkdir -p "$results/$backend"
    for round in $(seq 1 "$rounds"); do
        count=${#variants[@]}
        for index in $(seq 0 $((count - 1))); do
            place=$(((index + round - 1) % count))
            [ $((round % 2)) -eq 0 ] && place=$((count - 1 - place))
            line=$(line_of "${variants[$place]}") || exit 1
            IFS='|' read -r variant feature options <<< "$line"
            environment=(RUST_LOG=praxis=info "PRAXIS_OCCLUSION=$options")
            [ "$backend" = default ] || environment+=("WGPU_BACKEND=$backend")
            publishing=(--no-publish)
            [ "${PUBLISH:-0}" = 1 ] && publishing=(--experiment "1473-$variant")
            output="$results/$backend/$variant-$round"
            if [ "${DRY_RUN:-0}" = 1 ]; then
                echo "round $round $variant: praxis-$feature, options '$options'"
                continue
            fi
            wait_for_quiet_machine
            echo "$(date +%T) $backend round $round $variant"
            # shellcheck disable=SC2086
            rm -rf "$output" "$output.md"
            if env "${environment[@]}" "$results/praxis-$feature$suffix" bench "$output" "${publishing[@]}" \
                --skip-aliasing $scenes > "$output.log" 2>&1; then
                "$results/praxis-$feature$suffix" report "$output" > "$output.md" 2>&1
            else
                echo "$(date +%T) failed: $output.log"
            fi
        done
    done
done
python3 scripts/prototype-1473/costs.py "$results" || python scripts/prototype-1473/costs.py "$results"
echo "$(date +%T) done: paste the table above, and $results/commit.txt, on the ticket"
