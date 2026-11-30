const LIGHTS_PER_WORD: u32 = 32u;
const LIGHT_GRID_BLOCK_CELLS: u32 = LIGHT_GRID_BLOCK_SIDE * LIGHT_GRID_BLOCK_SIDE * LIGHT_GRID_BLOCK_SIDE;
const LIGHTS_PER_BATCH: u32 = LIGHTS_PER_WORD * LIGHT_GRID_BLOCK_CELLS;

// A bit per light of the batch, set where the light reaches into the block
// [ref:sousa-2025-idtech8-cascaded-light-grid].
var<workgroup> block_lights: array<u32, LIGHT_GRID_BLOCK_CELLS>;

fn reaches_box(point: LightData, corner: vec3<f32>, side: f32) -> bool {
    let centre = point_light_position(point, camera.anchor, camera.offset);
    let to_box = clamp(centre, corner, corner + side) - centre;
    return dot(to_box, to_box) < point.range * point.range;
}

@compute @workgroup_size(LIGHT_GRID_BLOCK_SIDE, LIGHT_GRID_BLOCK_SIDE, LIGHT_GRID_BLOCK_SIDE)
fn fill_light_grid(
    @builtin(workgroup_id) workgroup: vec3<u32>,
    @builtin(local_invocation_id) cell_of_block: vec3<u32>,
    @builtin(local_invocation_index) invocation: u32
) {
    let blocks_deep = LIGHT_GRID_COUNTS.z / LIGHT_GRID_BLOCK_SIDE;
    let cascade = workgroup.z / blocks_deep;
    let block = vec3<u32>(workgroup.xy, workgroup.z % blocks_deep) * LIGHT_GRID_BLOCK_SIDE;
    let cell = block + cell_of_block;
    let spacing_metres = probe_cascades[cascade].spacing_metres;
    let first_from_camera = probe_cascades[cascade].first_from_camera;
    let block_corner = first_from_camera + light_grid_cell_corner(block, spacing_metres);
    let cell_corner = first_from_camera + light_grid_cell_corner(cell, spacing_metres);
    let cell_side = f32(LIGHT_GRID_CELL_SPACINGS) * spacing_metres;

    let cell_index = light_grid_cell_index(cascade, cell);
    var count = 0u;
    let end = light.directional_light_count + light.point_light_count;
    for (var batch = light.directional_light_count; batch < end; batch += LIGHTS_PER_BATCH) {
        var word = 0u;
        for (var bit = 0u; bit < LIGHTS_PER_WORD; bit++) {
            let index = batch + invocation * LIGHTS_PER_WORD + bit;
            if index < end
                && lights[index].bounces != 0u
                && reaches_box(lights[index], block_corner, f32(LIGHT_GRID_BLOCK_SIDE) * cell_side) {
                word |= 1u << bit;
            }
        }
        block_lights[invocation] = word;
        workgroupBarrier();
        for (var word_index = 0u; word_index < LIGHT_GRID_BLOCK_CELLS; word_index++) {
            for (var remaining = block_lights[word_index]; remaining != 0u; remaining &= remaining - 1u) {
                let index = batch + word_index * LIGHTS_PER_WORD + firstTrailingBit(remaining);
                if reaches_box(lights[index], cell_corner, cell_side) {
                    if count < LIGHT_GRID_CELL_LIGHTS {
                        light_grid[cell_index].lights[count] = index;
                    }
                    count++;
                }
            }
        }
        workgroupBarrier();
    }
    light_grid[cell_index].light_count = min(count, LIGHT_GRID_CELL_LIGHTS);
    if count > LIGHT_GRID_CELL_LIGHTS {
        atomicAdd(&probe_update_counts.light_grid_lights_overflowed, count - LIGHT_GRID_CELL_LIGHTS);
    }
}
