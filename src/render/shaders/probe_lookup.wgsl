const_assert PROBE_FADE_IN_UPDATES <= PROBE_RELOCATION_ITERATIONS;

// The cage of `cascade` a surface at `position`, from the camera, is read at, `bias` spacings off it.
fn probe_cage_about(cascade: u32, position: vec3<f32>, bias: vec3<f32>) -> ProbeCage {
    let from_first = position - probe_cascades[cascade].first_from_camera;
    return probe_cage(
        from_first / probe_cascades[cascade].spacing_metres + bias,
        probe_cascades[cascade].lookup_first,
        probe_cascades[cascade].lookup_last
    );
}

fn interior_blend(position: vec3<f32>) -> BelongingBlend {
    let belonging = interior_belonging(position);
    var blend = BelongingBlend(belonging, belonging, 0.0);
    for (var index = 0u; index < INTERIOR_OPENING_CAPACITY; index++) {
        if interior_openings[index].first_belonging == interior_openings[index].second_belonging {
            break;
        }
        blend = blend_at_opening(blend, interior_openings[index], position);
    }
    return blend;
}

// The illuminance a surface at `position`, from the camera, facing `normal` and seen from along
// `view_direction`, a unit vector, has from the Probes of its own belonging and, near an Opening, of the one
// past it: those of the finest Cascade that holds it, giving way to the next near its edge and where its cage has
// no usable Probe, and past the last to `outside`.
fn cascades_illuminance(
    position: vec3<f32>,
    normal: vec3<f32>,
    view_direction: vec3<f32>,
    outside: vec3<f32>
) -> vec3<f32> {
    let bias = probe_sample_bias(normal, view_direction);
    let belongings = interior_blend(position);
    // The bias, under a quarter of a spacing long, can bring the point into a Cascade that much nearer.
    let reached = abs(position) / (LOOKUP_REACH_SPACINGS + 0.25);
    let narrowest_metres = max(reached.x, max(reached.y, reached.z));
    var blend = CascadeBlend(vec3<f32>(0.0), 1.0, 1.0);
    for (var cascade = 0u; cascade < CASCADE_COUNT; cascade++) {
        if probe_cascades[cascade].spacing_metres <= narrowest_metres {
            continue;
        }
        let cage = probe_cage_about(cascade, position, bias);
        if cage.share > 0.0 {
            blend = blend_cascade(blend, cage.share, probe_illuminance(cascade, cage, belongings, normal));
            if blend.remaining == 0.0 {
                return blend.illuminance;
            }
        }
    }
    return blend_outside(blend, outside);
}

// What a surface facing `normal` takes from the Probes of `cage`, of `cascade`, by their belonging, each Probe's
// light as the module's `probe_irradiance_along` reads it.
fn probe_illuminance(cascade: u32, cage: ProbeCage, belongings: BelongingBlend, normal: vec3<f32>) -> CageLight {
    let words = array<u32, 8>(
        probe_word_of_corner(cascade, cage, 0u),
        probe_word_of_corner(cascade, cage, 1u),
        probe_word_of_corner(cascade, cage, 2u),
        probe_word_of_corner(cascade, cage, 3u),
        probe_word_of_corner(cascade, cage, 4u),
        probe_word_of_corner(cascade, cage, 5u),
        probe_word_of_corner(cascade, cage, 6u),
        probe_word_of_corner(cascade, cage, 7u)
    );
    let moved = array<vec3<f32>, 8>(
        probe_moved_by(words[0]),
        probe_moved_by(words[1]),
        probe_moved_by(words[2]),
        probe_moved_by(words[3]),
        probe_moved_by(words[4]),
        probe_moved_by(words[5]),
        probe_moved_by(words[6]),
        probe_moved_by(words[7])
    );
    let stored = array<vec4<f32>, 8>(
        probe_irradiance_along(cascade, cage, 0u, normal, moved[0]),
        probe_irradiance_along(cascade, cage, 1u, normal, moved[1]),
        probe_irradiance_along(cascade, cage, 2u, normal, moved[2]),
        probe_irradiance_along(cascade, cage, 3u, normal, moved[3]),
        probe_irradiance_along(cascade, cage, 4u, normal, moved[4]),
        probe_irradiance_along(cascade, cage, 5u, normal, moved[5]),
        probe_irradiance_along(cascade, cage, 6u, normal, moved[6]),
        probe_irradiance_along(cascade, cage, 7u, normal, moved[7])
    );
    let moments = array<vec2<f32>, 8>(
        probe_moments_toward(cascade, cage, 0u, moved[0]),
        probe_moments_toward(cascade, cage, 1u, moved[1]),
        probe_moments_toward(cascade, cage, 2u, moved[2]),
        probe_moments_toward(cascade, cage, 3u, moved[3]),
        probe_moments_toward(cascade, cage, 4u, moved[4]),
        probe_moments_toward(cascade, cage, 5u, moved[5]),
        probe_moments_toward(cascade, cage, 6u, moved[6]),
        probe_moments_toward(cascade, cage, 7u, moved[7])
    );
    let held = array<u32, 8>(
        u32(round(stored[0].a)),
        u32(round(stored[1].a)),
        u32(round(stored[2].a)),
        u32(round(stored[3].a)),
        u32(round(stored[4].a)),
        u32(round(stored[5].a)),
        u32(round(stored[6].a)),
        u32(round(stored[7].a))
    );
    var shares = array<f32, 8>(
        belonging_share(belongings, held[0]),
        belonging_share(belongings, held[1]),
        belonging_share(belongings, held[2]),
        belonging_share(belongings, held[3]),
        belonging_share(belongings, held[4]),
        belonging_share(belongings, held[5]),
        belonging_share(belongings, held[6]),
        belonging_share(belongings, held[7])
    );
    let irradiance = array<vec3<f32>, 8>(
        stored[0].rgb, stored[1].rgb, stored[2].rgb, stored[3].rgb,
        stored[4].rgb, stored[5].rgb, stored[6].rgb, stored[7].rgb
    );
    var share = usable_share(belongings, held, moments);
    if PROBE_HAND_OFF_UNFILLED {
        share *= filled_share(cascade, cage);
    }
    if PROBE_FADE_IN_UPDATES != 0u {
        var faded_in_share = 0.0;
        for (var corner = 0u; corner < 8u; corner++) {
            let faded_in = probe_faded_in(words[corner]);
            shares[corner] *= faded_in;
            faded_in_share += probe_corner_trilinear(cage, corner) * faded_in;
        }
        share *= saturate(faded_in_share);
    }
    return CageLight(probe_blend(cage.from_first, normal, moments, shares, irradiance, moved) / PROBE_LIGHT_SCALE, share);
}

// Whether a corner's Probe has been filled where it stands.
fn probe_corner_filled(cascade: u32, cage: ProbeCage, corner: u32) -> bool {
    let probe = cage.first + probe_cage_corner(corner);
    return probe_filled(probe, probe_cascades[cascade].filled_first, probe_cascades[cascade].filled_end);
}

fn probe_corner_trilinear(cage: ProbeCage, corner: u32) -> f32 {
    let axis_weights = 1.0 - abs(vec3<f32>(probe_cage_corner(corner)) - cage.from_first);
    return saturate(axis_weights.x * axis_weights.y * axis_weights.z);
}

// The trilinear share of a cage its filled Probes hold; the rest goes to the next coarser Cascade.
fn filled_share(cascade: u32, cage: ProbeCage) -> f32 {
    var share = 0.0;
    for (var corner = 0u; corner < 8u; corner++) {
        share += select(0.0, probe_corner_trilinear(cage, corner), probe_corner_filled(cascade, cage, corner));
    }
    return saturate(share);
}

// The part of its weight a Probe of `word` has: the updates since it entered over PROBE_FADE_IN_UPDATES, up to
// all of it; a disabled Probe's is all, as the usable share already leaves it out.
fn probe_faded_in(word: u32) -> f32 {
    let updates = min(probe_iterations_of(word), PROBE_FADE_IN_UPDATES);
    return select(f32(updates) / f32(PROBE_FADE_IN_UPDATES), 1.0, probe_state_of(word) == PROBE_DISABLED);
}

fn probe_word_of_corner(cascade: u32, cage: ProbeCage, corner: u32) -> u32 {
    let stored = stored_probe(cage.first + probe_cage_corner(corner), probe_cascades[cascade].scroll);
    return probe_states[probe_index_of(cascade, stored)];
}

// At the Probe itself the point lies within any depth, so any texel serves.
fn probe_moments_toward(cascade: u32, cage: ProbeCage, corner: u32, moved: vec3<f32>) -> vec2<f32> {
    let from_probe = cage.from_first - vec3<f32>(probe_cage_corner(corner)) - moved;
    let length_squared = dot(from_probe, from_probe);
    let direction = select(vec3<f32>(0.0, 0.0, 1.0), from_probe * inverseSqrt(length_squared), length_squared > 0.0);
    let stored = stored_probe(cage.first + probe_cage_corner(corner), probe_cascades[cascade].scroll);
    let coordinates = probe_map_coordinates(stored, direction, PROBE_DEPTH_MOMENTS_SIDE_TEXELS);
    let moments = textureSampleLevel(probe_depth_moments, probe_sampler, coordinates, cascade, 0.0).rg;
    if PROBE_HAND_OFF_UNFILLED && !probe_corner_filled(cascade, cage, corner) {
        return vec2<f32>(DISABLED_PROBE_DEPTH, 0.0);
    }
    return moments;
}
