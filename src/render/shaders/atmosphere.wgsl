// The atmosphere (ADR 0028), in kilometres from the planet's centre: its
// medium, its phase functions, a ray's path through it, and its tables'
// coordinates. Adapted from Bruneton's precomputed_atmospheric_scattering at
// 34f14e7 (BSD-3-Clause, Copyright (c) 2017 Eric Bruneton)
// [ref:bruneton-2017-reference-code-licence] and Hillaire's
// UnrealEngineSkyAtmosphere at 183ead5 (MIT, Copyright (c) 2020 Epic Games)
// [ref:hillaire-2020-reference-code-licence]. The constants are declared
// from Rust's (src/render/sky_pass.rs).

struct SkyMedium {
    rayleigh_scattering: vec3<f32>,
    mie_scattering: f32,
    extinction: vec3<f32>,
}

fn sky_medium(radius: f32) -> SkyMedium {
    let altitude = max(radius - SKY_PLANET_RADIUS_KM, 0.0);
    let rayleigh = SKY_RAYLEIGH_SCATTERING_PER_KM * exp(-altitude / SKY_RAYLEIGH_SCALE_HEIGHT_KM);
    let mie_density = exp(-altitude / SKY_MIE_SCALE_HEIGHT_KM);
    let ozone_density = max(0.0, 1.0 - abs(altitude - SKY_OZONE_CENTRE_KM) / SKY_OZONE_HALF_WIDTH_KM);
    return SkyMedium(
        rayleigh,
        SKY_MIE_SCATTERING_PER_KM * mie_density,
        rayleigh + vec3<f32>(SKY_MIE_EXTINCTION_PER_KM * mie_density) + SKY_OZONE_ABSORPTION_PER_KM * ozone_density
    );
}

fn sky_rayleigh_phase(angle_cosine: f32) -> f32 {
    return 3.0 / (16.0 * PI) * (1.0 + angle_cosine * angle_cosine);
}

// Cornette and Shanks's, as Bruneton's code takes it.
fn sky_mie_phase(angle_cosine: f32) -> f32 {
    let asymmetry_squared = SKY_MIE_ASYMMETRY * SKY_MIE_ASYMMETRY;
    let scale = 3.0 / (8.0 * PI) * (1.0 - asymmetry_squared) / (2.0 + asymmetry_squared);
    let denominator = 1.0 + asymmetry_squared - 2.0 * SKY_MIE_ASYMMETRY * angle_cosine;
    return scale * (1.0 + angle_cosine * angle_cosine) / (denominator * sqrt(denominator));
}

// Along a ray from `radius` at `zenith_cosine`, the discriminant of its
// crossing with the sphere of `sphere_radius`.
fn sky_sphere_discriminant(radius: f32, zenith_cosine: f32, sphere_radius: f32) -> f32 {
    return radius * radius * (zenith_cosine * zenith_cosine - 1.0) + sphere_radius * sphere_radius;
}

// Along a ray from `radius` at `zenith_cosine`, inside the atmosphere.
fn sky_distance_to_top(radius: f32, zenith_cosine: f32) -> f32 {
    let discriminant = sky_sphere_discriminant(radius, zenith_cosine, SKY_TOP_RADIUS_KM);
    return max(-radius * zenith_cosine + sqrt(max(discriminant, 0.0)), 0.0);
}

fn sky_distance_to_ground(radius: f32, zenith_cosine: f32) -> f32 {
    let discriminant = sky_sphere_discriminant(radius, zenith_cosine, SKY_PLANET_RADIUS_KM);
    return max(-radius * zenith_cosine - sqrt(max(discriminant, 0.0)), 0.0);
}

fn sky_ray_meets_ground(radius: f32, zenith_cosine: f32) -> bool {
    return zenith_cosine < 0.0 && sky_sphere_discriminant(radius, zenith_cosine, SKY_PLANET_RADIUS_KM) >= 0.0;
}

fn sky_distance_in_atmosphere(radius: f32, zenith_cosine: f32) -> f32 {
    return select(
        sky_distance_to_top(radius, zenith_cosine),
        sky_distance_to_ground(radius, zenith_cosine),
        sky_ray_meets_ground(radius, zenith_cosine)
    );
}

// The optical depth from `radius` at `zenith_cosine` to the top of the
// atmosphere, by the midpoint rule over SKY_TRANSMITTANCE_SAMPLES steps.
fn sky_optical_depth(radius: f32, zenith_cosine: f32) -> vec3<f32> {
    let step_length = sky_distance_to_top(radius, zenith_cosine) / f32(SKY_TRANSMITTANCE_SAMPLES);
    var optical_depth = vec3<f32>(0.0);
    for (var step_index = 0u; step_index < SKY_TRANSMITTANCE_SAMPLES; step_index++) {
        let distance = (f32(step_index) + 0.5) * step_length;
        let sample_radius = sqrt(distance * distance + 2.0 * radius * zenith_cosine * distance + radius * radius);
        optical_depth += sky_medium(sample_radius).extinction * step_length;
    }
    return optical_depth;
}

fn sky_texture_coordinate(unit: f32, size: f32) -> f32 {
    return 0.5 / size + unit * (1.0 - 1.0 / size);
}

fn sky_unit_coordinate(texture_coordinate: f32, size: f32) -> f32 {
    return (texture_coordinate - 0.5 / size) / (1.0 - 1.0 / size);
}

// From `radius`, the distance to the horizon, where a ray grazes the ground.
// Factored: near 4e7 km² an f32 steps by 4 km², too coarse near the ground.
fn sky_horizon_distance(radius: f32) -> f32 {
    return sqrt(max((radius - SKY_PLANET_RADIUS_KM) * (radius + SKY_PLANET_RADIUS_KM), 0.0));
}

// Bruneton's transmittance table coordinates of a ray from `radius` at
// `zenith_cosine`.
fn sky_transmittance_uv(radius: f32, zenith_cosine: f32) -> vec2<f32> {
    let top_horizon_distance = sky_horizon_distance(SKY_TOP_RADIUS_KM);
    let horizon_distance = sky_horizon_distance(radius);
    let distance_min = SKY_TOP_RADIUS_KM - radius;
    let distance_max = horizon_distance + top_horizon_distance;
    let unit_distance = (sky_distance_to_top(radius, zenith_cosine) - distance_min) / (distance_max - distance_min);
    return vec2<f32>(
        sky_texture_coordinate(unit_distance, f32(SKY_TRANSMITTANCE_SIZE.x)),
        sky_texture_coordinate(horizon_distance / top_horizon_distance, f32(SKY_TRANSMITTANCE_SIZE.y))
    );
}

// The radius and zenith cosine `sky_transmittance_uv` gives `uv` for.
fn sky_transmittance_radius_and_zenith_cosine(uv: vec2<f32>) -> vec2<f32> {
    let unit_distance = sky_unit_coordinate(uv.x, f32(SKY_TRANSMITTANCE_SIZE.x));
    let unit_radius = sky_unit_coordinate(uv.y, f32(SKY_TRANSMITTANCE_SIZE.y));
    let top_horizon_distance = sky_horizon_distance(SKY_TOP_RADIUS_KM);
    let horizon_distance = top_horizon_distance * unit_radius;
    let radius = sqrt(horizon_distance * horizon_distance + SKY_PLANET_RADIUS_KM * SKY_PLANET_RADIUS_KM);
    let distance_min = SKY_TOP_RADIUS_KM - radius;
    let distance = distance_min + unit_distance * (horizon_distance + top_horizon_distance - distance_min);
    let zenith_cosine = select(
        1.0,
        (top_horizon_distance * top_horizon_distance - horizon_distance * horizon_distance - distance * distance)
            / (2.0 * radius * distance),
        distance > 0.0
    );
    return vec2<f32>(radius, clamp(zenith_cosine, -1.0, 1.0));
}

// From `radius`, the zenith angle of the horizon, and how far it dips below
// level.
fn sky_horizon_zenith_and_dip(radius: f32) -> vec2<f32> {
    let horizon_dip = acos(clamp(sky_horizon_distance(radius) / radius, -1.0, 1.0));
    return vec2<f32>(PI - horizon_dip, horizon_dip);
}

// The sky-view table coordinates of a direction at `zenith_cosine` whose
// azimuth from the sun's has cosine `azimuth_cosine`, seen from `radius`:
// Hillaire's parameterisation, the horizon at v = 0.5 and rows crowded
// toward it, at Bruneton's texel centres.
fn sky_view_uv(radius: f32, zenith_cosine: f32, azimuth_cosine: f32) -> vec2<f32> {
    let horizon = sky_horizon_zenith_and_dip(radius);
    let zenith = acos(clamp(zenith_cosine, -1.0, 1.0));
    let above = 0.5 * (1.0 - sqrt(max(1.0 - zenith / horizon.x, 0.0)));
    let below = 0.5 * sqrt(max((zenith - horizon.x) / max(horizon.y, 1e-6), 0.0)) + 0.5;
    let unit_v = select(below, above, zenith < horizon.x);
    let unit_u = sqrt(clamp(0.5 - 0.5 * azimuth_cosine, 0.0, 1.0));
    return vec2<f32>(
        sky_texture_coordinate(unit_u, f32(SKY_VIEW_SIZE.x)),
        sky_texture_coordinate(unit_v, f32(SKY_VIEW_SIZE.y))
    );
}

// The zenith cosine and azimuth cosine `sky_view_uv` gives `uv` for.
fn sky_view_zenith_and_azimuth_cosines(radius: f32, uv: vec2<f32>) -> vec2<f32> {
    let unit_u = sky_unit_coordinate(uv.x, f32(SKY_VIEW_SIZE.x));
    let unit_v = sky_unit_coordinate(uv.y, f32(SKY_VIEW_SIZE.y));
    let horizon = sky_horizon_zenith_and_dip(radius);
    let from_zenith = 1.0 - 2.0 * unit_v;
    let from_horizon = 2.0 * unit_v - 1.0;
    let zenith = select(
        horizon.x + horizon.y * from_horizon * from_horizon,
        horizon.x * (1.0 - from_zenith * from_zenith),
        unit_v < 0.5
    );
    return vec2<f32>(cos(zenith), 1.0 - 2.0 * unit_u * unit_u);
}

// The cosine of the azimuth between `direction` and `sun` about +Y, 1 where
// either is vertical.
fn sky_azimuth_cosine(direction: vec3<f32>, sun: vec3<f32>) -> f32 {
    let lengths = length(direction.xz) * length(sun.xz);
    return select(1.0, dot(direction.xz, sun.xz) / lengths, lengths > 1e-8);
}

// The sun disc's luminance above the atmosphere, cd/m², along a ray from
// `radius` at `zenith_cosine` and cosine `cosine_to_sun` from the disc's
// centre: the illuminance at the top of the atmosphere over the disc's solid
// angle inside it, none outside or where the ground hides it.
fn sky_sun_disc_luminance(cosine_to_sun: f32, radius: f32, zenith_cosine: f32) -> f32 {
    // 2π(1 − cos θ) as 4π sin²(θ/2): 1 − cos θ in f32 keeps two digits.
    let half_sine = sin(0.5 * SKY_SUN_ANGULAR_RADIUS);
    let solid_angle = 4.0 * PI * half_sine * half_sine;
    let visible = cosine_to_sun >= cos(SKY_SUN_ANGULAR_RADIUS) && !sky_ray_meets_ground(radius, zenith_cosine);
    return select(0.0, SKY_TOP_OF_ATMOSPHERE_ILLUMINANCE / solid_angle, visible);
}

// The camera's distance from the planet's centre, held a metre above the
// ground.
fn sky_camera_radius(altitude_km: f32) -> f32 {
    return SKY_PLANET_RADIUS_KM + max(altitude_km, 0.001);
}

// The distance from the camera, km, at which slice `slice` of the aerial
// perspective volume ends, which its texels hold.
fn sky_aerial_perspective_slice_distance(slice: u32) -> f32 {
    let slice_end = f32(slice + 1u) / f32(SKY_AERIAL_PERSPECTIVE_SIZE.z);
    return SKY_AERIAL_PERSPECTIVE_RANGE_KM * slice_end * slice_end;
}

// The screen coordinates of clip-space point `clip`, 0 to 1 from the top
// left, at which the aerial perspective volume holds its view ray.
fn sky_screen_uv(clip: vec4<f32>) -> vec2<f32> {
    return vec2<f32>(0.5, -0.5) * clip.xy / clip.w + 0.5;
}

// For a point `distance_km` from the camera, the aerial perspective volume's
// depth coordinate, clamped to its first and last texels' centres, and the
// share of the first slice's air it takes, in proportion to its distance.
fn sky_aerial_perspective_depth_and_weight(distance_km: f32) -> vec2<f32> {
    let slices = f32(SKY_AERIAL_PERSPECTIVE_SIZE.z);
    let slice = slices * sqrt(clamp(distance_km / SKY_AERIAL_PERSPECTIVE_RANGE_KM, 0.0, 1.0));
    return vec2<f32>(max(slice - 0.5, 0.5) / slices, min(slice * slice, 1.0));
}

// `luminance` seen through `air`, a texel of the aerial perspective volume:
// the luminance it scatters relative to the sun's above the atmosphere and
// its mean transmittance, of which it takes the share `weight`.
fn sky_through_air(luminance: vec3<f32>, air: vec4<f32>, weight: f32) -> vec3<f32> {
    return luminance * mix(1.0, air.a, weight) + air.rgb * (weight * SKY_TOP_OF_ATMOSPHERE_ILLUMINANCE);
}
