// How far the Cascades that light a surface at `position`, from the camera, let a term reach: their spacings,
// blended as the lookup blends them, times `spacings`.
fn lighting_reach(position: vec3<f32>, spacings: f32) -> f32 {
    var remaining = 1.0;
    var reach = 0.0;
    for (var cascade = 0u; cascade < CASCADE_COUNT; cascade++) {
        let spacing_metres = probe_cascades[cascade].spacing_metres;
        let grid = (position - probe_cascades[cascade].first_from_camera) / spacing_metres;
        let share = probe_cage(grid, probe_cascades[cascade].lookup_first, probe_cascades[cascade].lookup_last).share;
        reach += remaining * share * spacing_metres;
        remaining *= 1.0 - share;
    }
    return spacings * (reach + remaining * probe_cascades[CASCADE_COUNT - 1u].spacing_metres);
}
