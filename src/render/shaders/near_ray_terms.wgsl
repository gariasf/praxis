// The near rays' terms that read no binding: the pixel of a tile they leave, their directions, how far they reach and
// what their filter weighs a tile by.

fn near_ray_cell(tile: vec2<i32>) -> u32 {
    let place = vec2<u32>(tile) % NEAR_RAY_WINDOW;
    return place.x + NEAR_RAY_WINDOW * place.y;
}

// The pixel of a target of `size` that a tile's rays leave, moved about the tile from one to the next.
fn near_ray_pixel(tile: vec2<i32>, size: vec2<i32>) -> vec2<i32> {
    let place = fract(0.5 + f32(near_ray_cell(tile)) * R2_STEP);
    return min(tile * i32(NEAR_RAY_TILE) + vec2<i32>(place * f32(NEAR_RAY_TILE)), size - 1);
}

// What turns a tile's rays, distinct over a window and the same every frame: a stratum of the share of the light
// closest to the normal, and a turn about it. An odd stride takes a window's tiles once each and keeps neighbours apart.
fn near_ray_noise(tile: vec2<i32>) -> vec2<f32> {
    let tiles = NEAR_RAY_WINDOW * NEAR_RAY_WINDOW;
    let turn = f32(5u * near_ray_cell(tile) % tiles);
    return vec2<f32>((turn + 0.5) / f32(tiles), fract(turn * R2_STEP.x));
}

// A tile's `ray`, cosine-weighted about `normal`, as a disc's even points are once raised to the hemisphere, turned by
// `noise`.
fn near_ray_direction(ray: u32, noise: vec2<f32>, normal: vec3<f32>) -> vec3<f32> {
    let share = (f32(ray) + noise.x) / f32(NEAR_RAYS);
    let angle = 2.0 * PI * fract(f32(ray) * 0.61803398875 + noise.y);
    let across = select(vec3<f32>(1.0, 0.0, 0.0), vec3<f32>(0.0, 0.0, 1.0), abs(normal.z) < 0.7);
    let tangent = normalize(cross(across, normal));
    let on_disc = cos(angle) * tangent + sin(angle) * cross(normal, tangent);
    return normalize(sqrt(share) * on_disc + sqrt(1.0 - share) * normal);
}

// The spacing of the Cascades that light a point, each of `spacings_metres` with its share of `shares`, blended as
// their light is where every Probe about it is usable, and past them the last one's.
fn blended_spacing(shares: array<f32, CASCADE_COUNT>, spacings_metres: array<f32, CASCADE_COUNT>) -> f32 {
    var blend = CascadeBlend(vec3<f32>(0.0), 1.0, 1.0);
    for (var cascade = 0u; cascade < CASCADE_COUNT; cascade++) {
        blend = blend_cascade(blend, shares[cascade], CageLight(vec3<f32>(spacings_metres[cascade]), 1.0));
    }
    return blend_outside(blend, vec3<f32>(spacings_metres[CASCADE_COUNT - 1u])).x;
}

// A share of the centre's view depth, 4 times the contact filter's, as a tile's neighbours stand 4 times as far apart
// as the contact term's.
const NEAR_RAY_PLANE_TOLERANCE: f32 = 0.044;

// The weight of a tile `to_tap` from the centre of the filter, which faces `normal` at `view_depth`.
fn near_ray_tap_weight(to_tap: vec3<f32>, normal: vec3<f32>, tap_normal: vec3<f32>, view_depth: f32) -> f32 {
    return contact_tap_weight(abs(dot(normal, to_tap)), NEAR_RAY_PLANE_TOLERANCE * view_depth, dot(normal, tap_normal));
}
