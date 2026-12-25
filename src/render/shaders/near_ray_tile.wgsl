// A tile's rays leave one pixel of it, moved within it by the tile's place in an R2 sequence.
fn near_ray_pixel(tile: vec2<i32>, size: vec2<i32>) -> vec2<i32> {
    let index = f32((u32(tile.x) % 8u) + 8u * (u32(tile.y) % 8u));
    let place = fract(0.5 + index * vec2<f32>(0.75487766624669276, 0.56984029099805327));
    return min(tile * i32(NEAR_RAY_TILE) + vec2<i32>(place * f32(NEAR_RAY_TILE)), size - 1);
}
