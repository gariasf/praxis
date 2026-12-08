// The sky prototype's reads in the lit pass: the sky drawn where nothing
// else is, and aerial perspective applied to every fragment (A1).

// Whether `lit` applies aerial perspective, which the lit pipelines set.
override SKY_AERIAL: bool = false;

// The camera-relative view ray through the pixel at `position`.
fn sky_pixel_ray(position: vec2<f32>) -> vec3<f32> {
    let uv = position / sky.viewport.xy;
    let clip = vec4<f32>(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0, 1.0, 1.0);
    let near = sky.inverse_view_projection * clip;
    return normalize(near.xyz / near.w);
}

// The sun disc's luminance toward `direction`, cd/m²: its top-of-atmosphere
// illuminance over its solid angle times the transmittance along the view,
// or the model's own illuminance at the ground over it; none past the disc or
// under the horizon.
fn sky_sun_disc(direction: vec3<f32>) -> vec3<f32> {
    let sun = sky.sun_direction.xyz;
    let radius = sky_camera_radius(sky.camera.x);
    if dot(direction, sun) < sky.sun_direction.w || sky_ray_meets_ground(radius, direction.y) {
        return vec3<f32>(0.0);
    }
    var illuminance = sky.sun_illuminance.rgb * sky_sample_transmittance(radius, direction.y);
    if sky.flags.z == 1u {
        illuminance = sky.sun_at_ground.rgb;
    }
    return illuminance / sky.sun_illuminance.w;
}

// (−1, −1), (3, −1) and (−1, 3) at depth 0, where depth was cleared to and
// stays wherever nothing was drawn (ADR 0015).
@vertex
fn vs_sky(@builtin(vertex_index) vertex_index: u32) -> @builtin(position) vec4<f32> {
    let corner = vec2<f32>(f32((vertex_index << 1u) & 2u), f32(vertex_index & 2u));
    return vec4<f32>(corner * 2.0 - 1.0, 0.0, 1.0);
}

@fragment
fn fs_sky(@builtin(position) position: vec4<f32>) -> @location(0) vec4<f32> {
    let direction = sky_pixel_ray(position.xy);
    var luminance: vec3<f32>;
    // Bruneton's table per pixel once its first rebuild has ended.
    if sky.flags.x == 2u && sky.flags.w == 1u {
        luminance = bruneton_sky_luminance(direction);
    } else {
        luminance = sky_view_luminance(direction);
    }
    luminance += sky_sun_disc(direction);
    let exposed = min(luminance * camera.exposure, vec3<f32>(LARGEST_HALF));
    return vec4<f32>(resolve_weighted(exposed), 1.0);
}

// `luminance` leaving a surface at `camera_relative` seen through the
// atmosphere between it and the camera, from the aerial-perspective volume
// at its pixel, `position`, and its distance.
fn sky_aerial_perspective(position: vec2<f32>, camera_relative: vec3<f32>, luminance: vec3<f32>) -> vec3<f32> {
    let distance = length(camera_relative) * 0.001;
    let slice = sky_aerial_slice(distance, sky.camera.y);
    let w = max(slice - 0.5, 0.5) / SKY_AERIAL_SLICES;
    let uv = position / sky.viewport.xy;
    let held = textureSampleLevel(aerial_perspective, sky_sampler, vec3<f32>(uv, w), 0.0);
    // Within the first slice, toward none at the camera.
    let fade = clamp(slice, 0.0, 1.0);
    let in_scattered = held.rgb * fade * sky.sun_illuminance.rgb;
    let transmittance = mix(1.0, held.a, fade);
    return luminance * transmittance + in_scattered;
}
