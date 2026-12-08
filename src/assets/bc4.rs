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
    use crate::render::acceleration_structures::NVIDIA_VENDOR;
    use crate::render::depth_pyramid_pass::tests::read_texture;

    const KERNEL: &str = "
        @group(0) @binding(0) var source: texture_2d<f32>;
        @group(0) @binding(1) var<storage, read_write> values: array<vec4<f32>>;

        @compute @workgroup_size(1)
        fn copy(@builtin(global_invocation_id) block: vec3<u32>) {
            values[block.y * 64u + block.x] = textureLoad(source, 4u * block.xy, 0);
        }
    ";

    /// The larger of two GPUs' largest differences from Table 108: the M4
    /// Pro's, 375/224 / 255, about 1.674 / 255, at the first block below,
    /// whose code 4 it weighs as 37/64 of red₀ with no rounding to 8 bits,
    /// 144.53125 / 255 against 1000/7 / 255; lavapipe's is 1.6 / 255, at a
    /// code Table 108's fifths put at 201.6 / 255 and it at 200 / 255.
    const LARGEST_DIFFERENCE: f32 = 375.0 / 224.0 / 255.0;

    /// Direct3D's bound on the first texel of `block`
    /// [ref:d3d11.3-bc4-error-tolerance]: 1/65535 plus 3% of the distance
    /// between its endpoints, and 1/65535 alone, a UNORM16 step, where it
    /// decodes to an endpoint, 0 or 1, which Direct3D has exact. An NVIDIA GPU
    /// is held to it on either backend, as the same hardware decodes under
    /// both: the RTX 2070 SUPER weighs red₁ about 0.37354 at code 3 of the
    /// fifths and 0.62646 at code 4, where Table 108 gives 0.4 and 0.6, 0.02646
    /// of that distance off, about 6.75 / 255 at the widest.
    fn direct3d_tolerance(block: [u8; 8]) -> f32 {
        let exact = matches!(
            (block[0] > block[1], block[2] & 7),
            (_, 0 | 1) | (false, 6 | 7)
        );
        let distance = if exact {
            0
        } else {
            block[0].abs_diff(block[1])
        };
        1.0 / 65535.0 + 0.03 * f32::from(distance) / 255.0
    }

    /// 4,096 blocks, half with the first endpoint above the second, the first
    /// of them `fa 00 04 00 00 00 00 00` and the rest random, against the
    /// GPU's own decoding, within `direct3d_tolerance` on an NVIDIA GPU and
    /// `LARGEST_DIFFERENCE` on any other.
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
        let mut blocks: Vec<[u8; 8]> = (0..4096)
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
        // Red₀ 250 and red₁ 0 at code 4, Table 108's 1000/7, where BC7's
        // weight of 27/64 [ref:khronos-dfs-bc7] gives 144.53125 unrounded and
        // 145 rounded to 8 bits, 1.67 / 255 and 2.14 / 255 off.
        blocks[0] = [0xfa, 0x00, 0x04, 0x00, 0x00, 0x00, 0x00, 0x00];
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

        let tolerance = |block: [u8; 8]| {
            if context.vendor() == NVIDIA_VENDOR {
                direct3d_tolerance(block)
            } else {
                LARGEST_DIFFERENCE
            }
        };
        let excess = |&(block, gpu_texel): &([u8; 8], f32)| {
            (first_texel(block) - gpu_texel).abs() - tolerance(block)
        };
        let (block, gpu_texel) = blocks
            .iter()
            .zip(decoded)
            .map(|(&block, texel)| (block, texel[0]))
            .max_by(|first, second| excess(first).total_cmp(&excess(second)))
            .expect("4,096 blocks");
        assert!(
            excess(&(block, gpu_texel)) <= 0.0,
            "{block:02x?} decodes to {} / 255, Table 108's {} / 255, past {} / 255",
            gpu_texel * 255.0,
            first_texel(block) * 255.0,
            tolerance(block) * 255.0
        );
    }
}
