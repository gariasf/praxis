// The cage of `cascade` a surface at `position`, from the camera, is read at, `bias` spacings off it.
fn probe_cage_about(cascade: u32, position: vec3<f32>, bias: vec3<f32>) -> ProbeCage {
    let from_first = position - probe_cascades[cascade].first_from_camera;
    return probe_cage(
        from_first / probe_cascades[cascade].spacing_metres + bias,
        probe_cascades[cascade].lookup_first,
        probe_cascades[cascade].lookup_last
    );
}

// The illuminance a surface at `position`, from the camera, facing `normal` and seen from along
// `view_direction`, a unit vector, has from the Probes: those of the finest Cascade that holds it, giving
// way near its edge to the next, and past the last to `outside`.
fn cascades_illuminance(
    position: vec3<f32>,
    normal: vec3<f32>,
    view_direction: vec3<f32>,
    outside: vec3<f32>
) -> vec3<f32> {
    let bias = probe_sample_bias(normal, view_direction);
    // The bias, under a quarter of a spacing long, can bring the point into a Cascade that much nearer.
    let reached = abs(position) / (LOOKUP_REACH_SPACINGS + 0.25);
    let narrowest_metres = max(reached.x, max(reached.y, reached.z));
    var blend = CascadeBlend(vec3<f32>(0.0), 1.0);
    for (var cascade = 0u; cascade < CASCADE_COUNT; cascade++) {
        if probe_cascades[cascade].spacing_metres <= narrowest_metres {
            continue;
        }
        let cage = probe_cage_about(cascade, position, bias);
        if cage.share > 0.0 {
            blend = blend_cascade(blend, cage.share, probe_illuminance(cascade, cage, normal));
            if blend.remaining == 0.0 {
                return blend.illuminance;
            }
        }
    }
    return blend_cascade(blend, 1.0, outside).illuminance;
}

// The illuminance a surface facing `normal` takes from the Probes of `cage`, of `cascade`.
fn probe_illuminance(cascade: u32, cage: ProbeCage, normal: vec3<f32>) -> vec3<f32> {
    let moments = array<vec2<f32>, 8>(
        probe_moments_toward(cascade, cage, 0u),
        probe_moments_toward(cascade, cage, 1u),
        probe_moments_toward(cascade, cage, 2u),
        probe_moments_toward(cascade, cage, 3u),
        probe_moments_toward(cascade, cage, 4u),
        probe_moments_toward(cascade, cage, 5u),
        probe_moments_toward(cascade, cage, 6u),
        probe_moments_toward(cascade, cage, 7u)
    );
    let irradiance = array<vec3<f32>, 8>(
        probe_irradiance_along(cascade, cage, 0u, normal),
        probe_irradiance_along(cascade, cage, 1u, normal),
        probe_irradiance_along(cascade, cage, 2u, normal),
        probe_irradiance_along(cascade, cage, 3u, normal),
        probe_irradiance_along(cascade, cage, 4u, normal),
        probe_irradiance_along(cascade, cage, 5u, normal),
        probe_irradiance_along(cascade, cage, 6u, normal),
        probe_irradiance_along(cascade, cage, 7u, normal)
    );
    return probe_blend(cage.from_first, normal, moments, irradiance) / PROBE_LIGHT_SCALE;
}

// At the Probe itself the point lies within any depth, so any texel serves.
fn probe_moments_toward(cascade: u32, cage: ProbeCage, corner: u32) -> vec2<f32> {
    let from_probe = cage.from_first - vec3<f32>(probe_cage_corner(corner));
    let length_squared = dot(from_probe, from_probe);
    let direction = select(vec3<f32>(0.0, 0.0, 1.0), from_probe * inverseSqrt(length_squared), length_squared > 0.0);
    let stored = stored_probe(cage.first + probe_cage_corner(corner), probe_cascades[cascade].scroll);
    let coordinates = probe_map_coordinates(stored, direction, PROBE_DEPTH_MOMENTS_SIDE_TEXELS);
    return textureSampleLevel(probe_depth_moments, probe_sampler, coordinates, cascade, 0.0).rg;
}

fn probe_irradiance_along(cascade: u32, cage: ProbeCage, corner: u32, normal: vec3<f32>) -> vec3<f32> {
    let stored = stored_probe(cage.first + probe_cage_corner(corner), probe_cascades[cascade].scroll);
    let coordinates = probe_map_coordinates(stored, normal, PROBE_IRRADIANCE_SIDE_TEXELS);
    return textureSampleLevel(probe_irradiance, probe_sampler, coordinates, cascade, 0.0).rgb;
}
