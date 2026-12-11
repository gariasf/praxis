struct ProbeTexel {
    first_ray: u32,
    direction: vec3<f32>,
    // The share of what the texel holds that the update replaces.
    replaced: f32,
}

struct ProbeMapVertex {
    @builtin(position) position: vec4<f32>,
    @location(0) @interpolate(flat) first_ray: u32,
    @location(1) @interpolate(flat) state: u32,
    @location(2) @interpolate(flat) belonging: u32,
}

@vertex
fn vs_probe_map(@builtin(vertex_index) vertex: u32, @builtin(instance_index) slot: u32) -> ProbeMapVertex {
    let index = probe_slots[slot / 4u][slot % 4u];
    let probe = probe_at(index);
    // Corners (0,0) (1,0) (1,1) then (0,0) (1,1) (0,1), a bit each in 0x16 and 0x34.
    let corner = vec2<u32>((0x16u >> vertex) & 1u, (0x34u >> vertex) & 1u);
    let map = vec2<f32>(probe_map_place(probe) + corner);
    let maps = vec2<f32>(PROBE_MAP_GRID);
    let cascade = index / PROBE_COUNT;
    let position = camera_relative_position(
        probe_cascades[cascade].anchor,
        probe_cascades[cascade].offset,
        camera.anchor,
        camera.offset,
        probe_offset(probe_stored_at(probe, probe_cascades[cascade].scroll)) * probe_cascades[cascade].spacing_metres
    );
    let clip = (map / maps * 2.0 - 1.0) * vec2<f32>(1.0, -1.0);
    return ProbeMapVertex(vec4<f32>(clip, 0.0, 1.0), slot * PROBE_RAYS, probe_states[index], interior_belonging(position));
}

// A gutter texel blends as the texel it duplicates, so it holds the same bits.
fn probe_texel(in: ProbeMapVertex, side_texels: u32) -> ProbeTexel {
    let map_texel = vec2<i32>(vec2<u32>(in.position.xy) % (side_texels + 2u)) - 1;
    return ProbeTexel(
        in.first_ray,
        probe_map_direction(vec2<u32>(probe_map_folded(map_texel, i32(side_texels))), side_texels),
        select(1.0, 1.0 - PROBE_HYSTERESIS_PER_UPDATE, in.state == PROBE_FILLED)
    );
}

struct BlendedIrradiance {
    @location(0) irradiance: vec4<f32>,
    // Its change per spacing moved along the texel's direction.
    @location(1) gradient: vec4<f32>,
}

// How the irradiance along `direction` changes per spacing the Probe moves along it, from `rays`, the ray of
// each side of each edge: each border between two rays' cells moves, as the Probe does, at the rate the nearer of
// their two hits sets, and the cell it moves into takes the other's radiance over the border's projected length
// [ref:ward-heckbert-1992-translational-gradient]. A uniform field gives none.
fn translational_gradient(direction: vec3<f32>, first_ray: u32) -> vec3<f32> {
    var gradient = vec3<f32>(0.0);
    for (var index = 0u; index < arrayLength(&probe_ray_edges); index++) {
        let edge = probe_ray_edges[index];
        let facing = dot(direction, edge.midpoint);
        let first = probe_rays[first_ray + (edge.rays & 0xffffu)];
        let second = probe_rays[first_ray + (edge.rays >> 16u)];
        if facing <= 0.0 || first.w == NO_SAMPLE || second.w == NO_SAMPLE {
            continue;
        }
        let nearer = max(min(abs(first.w), abs(second.w)), 1e-3);
        gradient += (first.rgb - second.rgb) * (edge.length * -dot(direction, edge.across) * facing / nearer);
    }
    return gradient;
}

// Each ray weighs by its cosine to the texel's direction [ref:majercik-2019-ddgi-probe-update].
@fragment
fn blend_irradiance(in: ProbeMapVertex) -> BlendedIrradiance {
    if in.state == PROBE_DISABLED {
        return BlendedIrradiance(vec4<f32>(0.0, 0.0, 0.0, 1.0), vec4<f32>(0.0, 0.0, 0.0, 1.0));
    }
    let texel = probe_texel(in, PROBE_IRRADIANCE_SIDE_TEXELS);
    var weighted = vec3<f32>(0.0);
    var weight_sum = 0.0;
    for (var ray = 0u; ray < PROBE_RAYS; ray++) {
        let found = probe_rays[texel.first_ray + ray];
        let weight = select(max(dot(texel.direction, probe_ray_directions[ray].xyz), 0.0), 0.0, found.w == NO_SAMPLE);
        weighted += weight * found.rgb;
        weight_sum += weight;
    }
    // A texel no sampled ray reaches keeps what earlier updates left its Probe, or holds none.
    if weight_sum == 0.0 && texel.replaced < 1.0 {
        discard;
    }
    let irradiance = PI * PROBE_LIGHT_SCALE * weighted / max(weight_sum, 1e-30);
    let gradient = PROBE_LIGHT_SCALE * translational_gradient(texel.direction, texel.first_ray);
    return BlendedIrradiance(
        vec4<f32>(min(irradiance, vec3<f32>(LARGEST_HALF)), texel.replaced),
        vec4<f32>(clamp(gradient, vec3<f32>(-LARGEST_HALF), vec3<f32>(LARGEST_HALF)), texel.replaced)
    );
}

@fragment
fn blend_depth_moments(in: ProbeMapVertex) -> @location(0) vec4<f32> {
    if in.state == PROBE_DISABLED {
        return vec4<f32>(DISABLED_PROBE_DEPTH, 0.0, 0.0, 1.0);
    }
    let texel = probe_texel(in, PROBE_DEPTH_MOMENTS_SIDE_TEXELS);
    var moments = vec2<f32>(0.0);
    var weight_sum = 0.0;
    for (var ray = 0u; ray < PROBE_RAYS; ray++) {
        // cos¹⁶ falls to half 16.8° off the texel's direction, about the 18° between neighbouring rays.
        let facing = max(dot(texel.direction, probe_ray_directions[ray].xyz), 0.0);
        let squared = facing * facing;
        let fourth = squared * squared;
        let distance = abs(probe_rays[texel.first_ray + ray].w);
        let weight = select(fourth * fourth * fourth * fourth, 0.0, distance == NO_SAMPLE);
        moments += weight * vec2<f32>(distance, distance * distance);
        weight_sum += weight;
    }
    if weight_sum == 0.0 && texel.replaced < 1.0 {
        discard;
    }
    return vec4<f32>(moments / max(weight_sum, 1e-30), 0.0, texel.replaced);
}

// Into the irradiance's alpha, which the lookup's sample of it brings.
@fragment
fn write_belonging(in: ProbeMapVertex) -> @location(0) vec4<f32> {
    return vec4<f32>(0.0, 0.0, 0.0, f32(in.belonging));
}
