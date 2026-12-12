struct ProbeSphereVertex {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) normal: vec3<f32>,
    @location(1) @interpolate(flat) stored: vec3<u32>,
    @location(2) @interpolate(flat) disabled: u32,
}

@vertex
fn vs_probe_sphere(
    @builtin(vertex_index) vertex: u32,
    @builtin(instance_index) probe_index: u32
) -> ProbeSphereVertex {
    let corner = vertex % 6u;
    let quad = vertex / 6u;
    // Corners (0,0) (1,0) (1,1) then (0,0) (1,1) (0,1), a bit each in 0x16 and 0x34: counter-clockwise
    // seen from outside, as back-face culling needs.
    let segment = quad % PROBE_SPHERE_SEGMENTS + ((0x16u >> corner) & 1u);
    let ring = quad / PROBE_SPHERE_SEGMENTS + ((0x34u >> corner) & 1u);
    let polar = f32(ring) / f32(PROBE_SPHERE_RINGS) * PI;
    let azimuth = f32(segment) / f32(PROBE_SPHERE_SEGMENTS) * 2.0 * PI;
    let normal = vec3<f32>(sin(polar) * cos(azimuth), cos(polar), sin(polar) * sin(azimuth));
    let stored = probe_at(probe_index);
    let probe = probe_stored_at(stored, probe_cascades[0].scroll);
    let word = probe_states[probe_index];
    let position = camera_relative_position(
        probe_cascades[0].anchor,
        probe_cascades[0].offset,
        camera.anchor,
        camera.offset,
        (probe_offset(probe) + probe_moved_by(word)) * probe_cascades[0].spacing_metres + PROBE_SPHERE_RADIUS_METRES * normal
    );
    let disabled = u32(probe_state_of(word) == PROBE_DISABLED);
    let filled = probe_filled(probe, probe_cascades[0].filled_first, probe_cascades[0].filled_end);
    let clip_position = select(vec4<f32>(0.0), camera.view_proj * vec4<f32>(position, 1.0), filled);
    return ProbeSphereVertex(clip_position, normal, stored, disabled);
}

// A white Lambertian surface, lit by the irradiance its Probe holds from the direction it faces;
// a disabled Probe's, magenta whatever the exposure.
@fragment
fn fs_probe_sphere(in: ProbeSphereVertex) -> @location(0) vec4<f32> {
    if in.disabled != 0u {
        return vec4<f32>(resolve_weighted(vec3<f32>(1.0, 0.0, 1.0)), 1.0);
    }
    let texel = probe_texel_facing(in.stored, normalize(in.normal), PROBE_IRRADIANCE_SIDE_TEXELS);
    let irradiance = textureLoad(probe_irradiance, texel, 0, 0).rgb / PROBE_LIGHT_SCALE;
    let exposed = min(irradiance / PI * camera.exposure, vec3<f32>(LARGEST_HALF));
    return vec4<f32>(resolve_weighted(exposed), 1.0);
}
