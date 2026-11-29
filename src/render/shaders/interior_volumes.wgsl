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
