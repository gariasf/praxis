// How many lights the cell lists, then their indices in the light buffer, in light order.
struct LightGridCell {
    light_count: u32,
    lights: array<u32, LIGHT_GRID_CELL_LIGHTS>,
}

const LIGHT_GRID_COUNTS: vec3<u32> = PROBE_COUNTS / LIGHT_GRID_CELL_SPACINGS;

const NO_LIGHT_GRID_CELL: u32 = 0xffffffffu;

fn light_grid_cell_index(cascade: u32, cell: vec3<u32>) -> u32 {
    return ((cascade * LIGHT_GRID_COUNTS.z + cell.z) * LIGHT_GRID_COUNTS.y + cell.y) * LIGHT_GRID_COUNTS.x + cell.x;
}

// The lowest corner of `cell`, from its Cascade's lowest Probe, which stands half a spacing inside the first.
fn light_grid_cell_corner(cell: vec3<u32>, spacing_metres: f32) -> vec3<f32> {
    return (vec3<f32>(cell * LIGHT_GRID_CELL_SPACINGS) - 0.5) * spacing_metres;
}

// The index of the cell of `cascade` that holds a point `from_first` from its lowest Probe.
fn light_grid_cell(cascade: u32, from_first: vec3<f32>, spacing_metres: f32) -> u32 {
    let cell = floor((from_first / spacing_metres + 0.5) / f32(LIGHT_GRID_CELL_SPACINGS));
    if any(cell < vec3<f32>(0.0)) || any(cell >= vec3<f32>(LIGHT_GRID_COUNTS)) {
        return NO_LIGHT_GRID_CELL;
    }
    return light_grid_cell_index(cascade, vec3<u32>(cell));
}
