// The sample of a pixel of the depth target that shows its nearest surface.
struct NearestSample {
    depth: f32,
    sample: u32,
}

fn nearest_sample(pixel: vec2<i32>) -> NearestSample {
    let depths = vec4<f32>(
        textureLoad(depth_target, pixel, 0),
        textureLoad(depth_target, pixel, 1),
        textureLoad(depth_target, pixel, 2),
        textureLoad(depth_target, pixel, 3)
    );
    let depth = max(max(depths.x, depths.y), max(depths.z, depths.w));
    let sample = select(
        select(select(3u, 2u, depths.z == depth), 1u, depths.y == depth),
        0u,
        depths.x == depth
    );
    return NearestSample(depth, sample);
}
