#!/usr/bin/env bash
# One shard of CI's software Vulkan tests; `others` is every test no other shard names.
# Usage: scripts/ci-test-shard.sh <shard> [<libtest argument>...]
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

shard="${1:?a shard: goldens-world, goldens-others, world, frame-stats or others}"
shift
case "$shard" in
  goldens-world)
    export PRAXIS_GOLDENS_SCENES=world
    tests=("${goldens[@]}")
    ;;
  goldens-others)
    export PRAXIS_GOLDENS_SCENES='!world'
    tests=("${goldens[@]}")
    ;;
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
exec cargo test -- "${tests[@]}" "$@"
