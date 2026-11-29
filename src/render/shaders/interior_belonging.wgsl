// The belonging of a point at `position`, relative to the camera.
fn interior_belonging(position: vec3<f32>) -> u32 {
    var belonging = NO_INTERIOR;
    for (var index = 0u; index < INTERIOR_BOX_CAPACITY; index++) {
        if interior_boxes[index].identity == NO_INTERIOR {
            break;
        }
        belonging = belonging_with(belonging, interior_boxes[index], position);
    }
    return belonging;
}
