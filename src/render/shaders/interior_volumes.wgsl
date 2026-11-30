// The belonging of a point outside every Interior volume.
const NO_INTERIOR: u32 = 0u;

// One of an Interior volume's boxes, turned any way: `to_box` takes an offset from its centre, in metres, to
// where its faces lie at ±1.
struct InteriorBox {
    to_box: mat3x3<f32>,
    from_camera: vec3<f32>,
    identity: u32,
}

// The belonging of a point at `position`, relative to the camera, which the boxes before `box` give
// `belonging`: the lowest identity whose boxes hold it.
fn belonging_with(belonging: u32, box: InteriorBox, position: vec3<f32>) -> u32 {
    let in_box = all(abs(box.to_box * (position - box.from_camera)) <= vec3<f32>(1.0));
    let precedes = belonging == NO_INTERIOR || box.identity < belonging;
    return select(belonging, box.identity, in_box && precedes);
}

struct InteriorOpeningData {
    to_opening: mat3x3<f32>,
    from_camera: vec3<f32>,
    first_belonging: u32,
    half_extents: vec2<f32>,
    second_belonging: u32,
    // Past it in metres, squared, from the rectangle's centre, the blend takes nothing.
    reached_squared: f32,
}

// A point's belonging, and the share it takes of the Probes of the one past an Opening.
struct BelongingBlend {
    belonging: u32,
    beyond_belonging: u32,
    beyond_share: f32,
}

// A quarter of the reach past the rectangle's edges, so the blend keeps off the closed wall beside it.
const OPENING_EDGE_STEEPNESS: f32 = 4.0;

// Half of each side's at the rectangle, so a point takes no step through it.
fn blend_at_opening(blend: BelongingBlend, opening: InteriorOpeningData, position: vec3<f32>) -> BelongingBlend {
    let from_centre = position - opening.from_camera;
    if dot(from_centre, from_centre) > opening.reached_squared {
        return blend;
    }
    let offset = opening.to_opening * from_centre;
    let past_edge = OPENING_EDGE_STEEPNESS * max(abs(offset.xy) - opening.half_extents, vec2<f32>(0.0));
    let share = 1.0 - smoothstep(-1.0, 1.0, length(vec3<f32>(past_edge, offset.z)));
    let on_a_side = blend.belonging == opening.first_belonging || blend.belonging == opening.second_belonging;
    let beyond = select(opening.first_belonging, opening.second_belonging, blend.belonging == opening.first_belonging);
    if on_a_side && share > blend.beyond_share {
        return BelongingBlend(blend.belonging, beyond, share);
    }
    return blend;
}

// [ref:patry-2021-got-interior-mask-blend]
fn belonging_share(blend: BelongingBlend, held: u32) -> f32 {
    let beyond_share = select(0.0, blend.beyond_share, held == blend.beyond_belonging);
    return select(beyond_share, 1.0 - blend.beyond_share, held == blend.belonging);
}
