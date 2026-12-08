/// The first texel of a BC4 unsigned `block`, from 0 to 1: the block's lowest
/// three index bits pick it from its two endpoints by Table 108
/// [ref:khronos-dfs-bc4].
pub(crate) fn first_texel(block: [u8; 8]) -> f32 {
    let [first, second] = [block[0], block[1]].map(|endpoint| f32::from(endpoint) / 255.0);
    let code = block[2] & 7;
    let weight = f32::from(code) - 1.0;
    match (block[0] > block[1], code) {
        (_, 0) => first,
        (_, 1) => second,
        (true, _) => ((7.0 - weight) * first + weight * second) / 7.0,
        (false, 6) => 0.0,
        (false, 7) => 1.0,
        (false, _) => ((5.0 - weight) * first + weight * second) / 5.0,
    }
}

#[cfg(test)]
mod tests {
    use wgpu::util::DeviceExt;

    use super::*;
    use crate::assets::pools::tests::gpu_context;
    use crate::render::depth_pyramid_pass::tests::read_texture;

    const KERNEL: &str = "
        @group(0) @binding(0) var source: texture_2d<f32>;
        @group(0) @binding(1) var<storage, read_write> values: array<vec4<f32>>;

        @compute @workgroup_size(1)
        fn copy(@builtin(global_invocation_id) block: vec3<u32>) {
            values[block.y * 64u + block.x] = textureLoad(source, 4u * block.xy, 0);
        }
    ";

    /// 4,096 random blocks, half with the first endpoint above the second,
    /// against the GPU's own decoding, within 2 / 255: the M4 Pro weighs the
    /// endpoints in BC7's 64ths [ref:khronos-dfs-bc7], up to 1.7 / 255 off
    /// Table 108's sevenths and fifths.
    #[test]
    fn the_first_texel_of_a_block_is_the_gpus() {
        let Some(context) = gpu_context() else {
            return;
        };
        let mut state = 0x9e37_79b9_7f4a_7c15_u64;
        let mut random = || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state
        };
        let blocks: Vec<[u8; 8]> = (0..4096)
            .map(|block| {
                let mut bytes = random().to_le_bytes();
                let (low, high) = (bytes[0].min(bytes[1]), bytes[0].max(bytes[1]));
                [bytes[0], bytes[1]] = if block % 2 == 0 {
                    [high, low]
                } else {
                    [low, high]
                };
                bytes
            })
            .collect();
        let texture = context.device.create_texture_with_data(
            &context.queue,
            &wgpu::TextureDescriptor {
                label: Some("BC4 Blocks"),
                size: wgpu::Extent3d {
                    width: 256,
                    height: 256,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Bc4RUnorm,
                usage: wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
                texture_binding_view_dimension: None,
            },
            wgpu::util::TextureDataOrder::LayerMajor,
            blocks.as_flattened(),
        );
        let view = texture.create_view(&Default::default());
        let decoded = read_texture(&context, KERNEL, &view, [64, 64], 4);
        let decoded = decoded.as_chunks::<4>().0;

        let largest_difference = blocks
            .iter()
            .zip(decoded)
            .map(|(block, decoded)| (first_texel(*block) - decoded[0]).abs())
            .fold(0.0, f32::max);
        assert!(
            largest_difference <= 2.0 / 255.0,
            "largest difference {largest_difference}"
        );
    }
}
