// Each edge's term, for the Probe of the workgroup's slot, at the scale its irradiance is stored at, as
// `packed_half3` packs it.
var<workgroup> edge_terms: array<vec2<u32>, PROBE_RAY_EDGES>;

// Each irradiance texel's translational gradient: its change per spacing moved along its direction, summed over
// the borders of the rays' cells [ref:ward-heckbert-1992-translational-gradient]. A workgroup per slot, an
// invocation per texel of its Probe's map, gutters left out.
@compute @workgroup_size(PROBE_IRRADIANCE_TEXELS)
fn sum_texel_gradients(@builtin(workgroup_id) workgroup: vec3<u32>, @builtin(local_invocation_index) texel: u32) {
    let first_ray = workgroup.x * PROBE_RAYS;
    for (var edge = texel; edge < PROBE_RAY_EDGES; edge += PROBE_IRRADIANCE_TEXELS) {
        let rays = probe_ray_edges[edge].rays;
        edge_terms[edge] = packed_half3(PROBE_LIGHT_SCALE * probe_edge_term(
            probe_rays[first_ray + (rays & 0xffffu)],
            probe_rays[first_ray + (rays >> 16u)],
            probe_ray_edges[edge].length
        ));
    }
    workgroupBarrier();
    var gradient = vec3<f32>(0.0);
    for (var entry = 0u; entry < PROBE_TEXEL_EDGES; entry++) {
        // Reads what `packed_texel_edge` packs.
        let texel_edge = probe_texel_edges[entry * PROBE_IRRADIANCE_TEXELS + texel];
        gradient += unpack2x16snorm(texel_edge).y * unpacked_half3(edge_terms[texel_edge & 0xffffu]);
    }
    probe_texel_gradients[workgroup.x * PROBE_IRRADIANCE_TEXELS + texel] = vec4<f32>(gradient, 0.0);
}
