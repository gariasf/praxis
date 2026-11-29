// The cage of `cascade` a surface at `position` is read at, facing `normal` and seen from along
// `view_direction`, a unit vector. `position` is relative to a point `frame_offset` from the corner of
// `frame_anchor`.
fn probe_cage_about(
    cascade: u32,
    position: vec3<f32>,
    frame_anchor: vec3<i32>,
    frame_offset: vec3<f32>,
    normal: vec3<f32>,
    view_direction: vec3<f32>
) -> ProbeCage {
    let centre = camera_relative_position(
        probe_cascades[cascade].anchor,
        probe_cascades[cascade].offset,
        frame_anchor,
        frame_offset,
        vec3<f32>(0.0)
    );
    let spacing_metres = probe_cascades[cascade].spacing_metres;
    return probe_cage(
        (position + probe_sample_bias(normal, view_direction) * spacing_metres - centre) / spacing_metres,
        probe_cascades[cascade].filled_first,
        probe_cascades[cascade].filled_end
    );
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
