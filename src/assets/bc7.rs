/// Each BC7 mode's subsets; the bits of its partition, its rotation and its
/// index selector; those of an endpoint's colours and alpha; its P-bits a
/// subset; and the bits of its indices and of its second indices
/// [ref:khronos-dfs-bc7].
const MODES: [[u32; 9]; 8] = [
    [3, 4, 0, 0, 4, 0, 2, 3, 0],
    [2, 6, 0, 0, 6, 0, 1, 3, 0],
    [3, 6, 0, 0, 5, 0, 0, 2, 0],
    [2, 6, 0, 0, 7, 0, 2, 2, 0],
    [1, 0, 2, 1, 5, 6, 0, 2, 3],
    [1, 0, 2, 0, 7, 8, 0, 2, 2],
    [1, 0, 0, 0, 7, 7, 2, 4, 0],
    [2, 6, 0, 0, 5, 5, 2, 2, 0],
];

/// The first texel of a BC7 `block`, as hardware decodes it. It lies in the
/// first subset of every partition, so no partition table is read, and its
/// index drops its top bit.
pub(crate) fn first_texel(block: [u8; 16]) -> [u8; 4] {
    let mut bits = u128::from_le_bytes(block);
    let mut take = |count: u32| {
        let taken = (bits & ((1 << count) - 1)) as u32;
        bits >>= count;
        taken
    };
    let Some(mode) = MODES.into_iter().find(|_| take(1) == 1) else {
        return [0; 4];
    };
    let [subsets, partition, rotation, selector, ..] = mode;
    let [.., colour, alpha, p_bits, index_bits, second_index_bits] = mode;
    take(partition);
    let (rotation, selector) = (take(rotation), take(selector));
    let precisions = [colour, colour, colour, alpha];
    let mut endpoints = [[0; 4]; 2];
    for (component, precision) in precisions.into_iter().enumerate() {
        for endpoint in &mut endpoints {
            endpoint[component] = take(precision);
        }
        take((2 * subsets - 2) * precision);
    }
    let p_bit_count = p_bits.min(1);
    let first_p_bit = take(p_bit_count);
    let second_p_bit = if p_bits == 2 { take(1) } else { first_p_bit };
    take((subsets - 1) * p_bits);
    for (endpoint, p_bit) in endpoints.iter_mut().zip([first_p_bit, second_p_bit]) {
        for (value, precision) in endpoint.iter_mut().zip(precisions) {
            if precision == 0 {
                *value = 255;
                continue;
            }
            let precision = precision + p_bit_count;
            *value = ((*value << p_bit_count) | p_bit) << (8 - precision);
            *value |= *value >> precision;
        }
    }
    let first_weight = weight(take(index_bits - 1), index_bits);
    take(15 * index_bits - (subsets - 1));
    let second_weight = match second_index_bits {
        0 => first_weight,
        count => weight(take(count - 1), count),
    };
    let (colour_weight, alpha_weight) = match selector {
        0 => (first_weight, second_weight),
        _ => (second_weight, first_weight),
    };
    let weights = [colour_weight, colour_weight, colour_weight, alpha_weight];
    let mut texel: [u8; 4] = std::array::from_fn(|component| {
        let weight = weights[component];
        let [from, to] = endpoints.map(|endpoint| endpoint[component]);
        (((64 - weight) * from + weight * to + 32) >> 6) as u8
    });
    if rotation > 0 {
        texel.swap(rotation as usize - 1, 3);
    }
    texel
}

fn weight(index: u32, index_bits: u32) -> u32 {
    let weights: &[u32] = match index_bits {
        2 => &[0, 21, 43, 64],
        3 => &[0, 9, 18, 27, 37, 46, 55, 64],
        _ => &[0, 4, 9, 13, 17, 21, 26, 30, 34, 38, 43, 47, 51, 55, 60, 64],
    };
    weights[index as usize]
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

    /// 512 blocks of each mode, their other bits random, against the GPU's
    /// own decoding.
    #[test]
    fn the_first_texel_of_a_block_of_every_mode_is_the_gpus() {
        let Some(context) = gpu_context() else {
            return;
        };
        let mut state = 0x9e37_79b9_7f4a_7c15_u64;
        let mut random = || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            u128::from(state)
        };
        let blocks: Vec<[u8; 16]> = (0..4096)
            .map(|block| {
                let mode = block % 8;
                let bits = (random() << 64) | random();
                ((bits << (mode + 1)) | (1 << mode)).to_le_bytes()
            })
            .collect();
        let texture = context.device.create_texture_with_data(
            &context.queue,
            &wgpu::TextureDescriptor {
                label: Some("BC7 Blocks"),
                size: wgpu::Extent3d {
                    width: 256,
                    height: 256,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Bc7RgbaUnorm,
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

        let mut differing = [0; 8];
        for (index, (block, decoded)) in blocks.iter().zip(decoded).enumerate() {
            let decoded = decoded.map(|value| (value * 255.0).round() as u8);
            differing[index % 8] += u32::from(first_texel(*block) != decoded);
        }
        assert_eq!(differing, [0; 8], "blocks of each mode that differ");
    }
}
