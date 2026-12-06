#!/usr/bin/env bash
# One shard of CI's software Vulkan tests; `others` is every test no other shard names.
# Usage: scripts/ci-test-shard.sh <shard> [--selection | <cargo test argument>...]
set -euo pipefail

cd "$(dirname "$0")/.."

goldens=(
  reference_scenes_match_their_goldens
)
world=(
  scenes::world::tests::the_densest_view_fits_the_capacities_the_budgets_give
  state::tests::a_far_proxy_casts_and_takes_its_chunks_shadows_and_a_swap_is_traced_within_ten_frames
  state::tests::a_far_proxy_draws_exactly_while_its_chunk_does_not
  state::tests::a_hit_on_a_far_proxy_bounces_its_colour
  state::tests::a_street_250_m_off_takes_less_light_than_open_ground_and_one_past_the_cascades_the_skys
  state::tests::the_far_field_draws_alike_at_the_origin_and_at_the_worlds_far_corner
)
frame_stats=(
  capture::tests::a_golden_frame_of_house_alone_equals_it_after_the_frames_before_it
  each_reference_scene_draws_its_closed_form_instances_and_triangles
  render::probe_update_pass::tests::house_held_still_keeps_every_pixel_within_one_step_of_its_median_over_64_frames
)

targets=()
goldens_shard() {
  export PRAXIS_GOLDENS_SCENES="$1"
  targets=(--test goldens)
  tests=("${goldens[@]}")
}

shard="${1:?a shard: goldens-1 to goldens-6, world, frame-stats or others}"
shift
case "$shard" in
  goldens-1) goldens_shard 'world@599,texture-wall' ;;
  goldens-2) goldens_shard 'world@300,far-coplanar' ;;
  goldens-3) goldens_shard 'world@59,normal-tangent,shadows' ;;
  goldens-4) goldens_shard 'town,crowd' ;;
  goldens-5) goldens_shard 'house,minification' ;;
  goldens-6) goldens_shard 'world@1500,pbr-sweep,orrery,uv-grid,helmet' ;;
  world) tests=("${world[@]}") ;;
  frame-stats) tests=("${frame_stats[@]}") ;;
  others)
    tests=()
    for test in "${goldens[@]}" "${world[@]}" "${frame_stats[@]}"; do
      tests+=(--skip "$test")
    done
    ;;
  *)
    echo "no shard $shard" >&2
    exit 1
    ;;
esac
if [ "${1:-}" = --selection ]; then
  echo "${PRAXIS_GOLDENS_SCENES:-}"
  exit
fi
exec cargo test ${targets[@]+"${targets[@]}"} "$@" -- "${tests[@]}"
