use crate::stats::{Counted, GpuMemory, GpuMemoryKind};

/// Probes along X, Y and Z of a Cascade.
pub(crate) const PROBE_COUNTS: [u32; 3] = [32, 16, 32];

pub(crate) const PROBE_SPACING_METRES: f32 = 1.0;

/// Texels along a side of a Probe's octahedral map of irradiance, and of its
/// depth moments [ref:majercik-2019-ddgi-probe-encoding].
pub(crate) const IRRADIANCE_SIDE_TEXELS: u32 = 8;
pub(crate) const DEPTH_MOMENTS_SIDE_TEXELS: u32 = 16;

/// What a Probe's irradiance, in lux, is stored at (ADR 0023).
pub(crate) const PROBE_LIGHT_SCALE: f32 = 0.0625;

/// Blendable; the Capability floor gives neither read-write storage
/// [ref:wgpu-types-30-guaranteed-format-features].
const IRRADIANCE_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;
const DEPTH_MOMENTS_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rg16Float;

/// Bytes of a Cascade's irradiance, rows unpadded.
pub(crate) const IRRADIANCE_BYTES: usize = (PROBE_COUNTS[0]
    * PROBE_COUNTS[1]
    * PROBE_COUNTS[2]
    * IRRADIANCE_SIDE_TEXELS
    * IRRADIANCE_SIDE_TEXELS) as usize
    * 8;

/// One Cascade's Probes (ADR 0020). Each texture is one layer: a Probe's map
/// lies at its Z down the texture and its X across it, the levels along Y
/// side by side. A Probe's word of state, at its index by X within Z within
/// Y, counts the cycles of updates in a row, from the first, that left one of
/// its rays without a sample: an update replaces what the Probe holds whole
/// until that run ends.
pub(crate) struct Cascade {
    irradiance: Counted<wgpu::Texture>,
    depth_moments: Counted<wgpu::Texture>,
    states: Counted<wgpu::Buffer>,
}

impl Cascade {
    pub(crate) fn new(device: &wgpu::Device, memory: &GpuMemory) -> Cascade {
        let [across, levels, deep] = PROBE_COUNTS;
        let texture = |label, side_texels, format, usage| {
            memory.create_texture(
                device,
                GpuMemoryKind::Probes,
                &wgpu::TextureDescriptor {
                    label: Some(label),
                    size: wgpu::Extent3d {
                        width: across * levels * side_texels,
                        height: deep * side_texels,
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format,
                    usage,
                    view_formats: &[],
                },
            )
        };
        let blended = wgpu::TextureUsages::TEXTURE_BINDING
            | wgpu::TextureUsages::RENDER_ATTACHMENT
            | wgpu::TextureUsages::COPY_SRC;
        Cascade {
            irradiance: texture(
                "Probe Irradiance",
                IRRADIANCE_SIDE_TEXELS,
                IRRADIANCE_FORMAT,
                blended,
            ),
            depth_moments: texture(
                "Probe Depth Moments",
                DEPTH_MOMENTS_SIDE_TEXELS,
                DEPTH_MOMENTS_FORMAT,
                blended,
            ),
            states: memory.create_buffer(
                device,
                GpuMemoryKind::Probes,
                &wgpu::BufferDescriptor {
                    label: Some("Probe States"),
                    size: u64::from(across * levels * deep) * size_of::<u32>() as u64,
                    usage: wgpu::BufferUsages::STORAGE,
                    mapped_at_creation: false,
                },
            ),
        }
    }

    pub(crate) fn irradiance(&self) -> &wgpu::Texture {
        &self.irradiance
    }

    pub(crate) fn depth_moments(&self) -> &wgpu::Texture {
        &self.depth_moments
    }

    pub(crate) fn states(&self) -> &wgpu::Buffer {
        &self.states
    }
}

/// The irradiance each Probe holds, in lux: linear RGB at each texel of its
/// map, row by row, the Probes ordered by X within Z within Y. `texels` is a
/// Cascade's irradiance, rows top first without padding.
pub(crate) fn irradiance_by_probe(texels: &[u8]) -> Vec<Vec<[f32; 3]>> {
    texels_by_probe::<8, 3>(texels, IRRADIANCE_SIDE_TEXELS)
        .into_iter()
        .map(|probe| {
            let unscaled = |texel: [f32; 3]| texel.map(|value| value / PROBE_LIGHT_SCALE);
            probe.into_iter().map(unscaled).collect()
        })
        .collect()
}

/// The depth moments each Probe holds, in metres and square metres, laid out
/// as `irradiance_by_probe` lays out irradiance.
pub(crate) fn depth_moments_by_probe(texels: &[u8]) -> Vec<Vec<[f32; 2]>> {
    texels_by_probe::<4, 2>(texels, DEPTH_MOMENTS_SIDE_TEXELS)
}

/// The first `CHANNELS` fp16 values of each texel of `BYTES`, by Probe, of a
/// map `side_texels` wide.
fn texels_by_probe<const BYTES: usize, const CHANNELS: usize>(
    texels: &[u8],
    side_texels: u32,
) -> Vec<Vec<[f32; CHANNELS]>> {
    let [across, levels, deep] = PROBE_COUNTS.map(|count| count as usize);
    let side = side_texels as usize;
    let (texels, _) = texels.as_chunks::<BYTES>();
    assert_eq!(texels.len(), across * levels * deep * side * side);
    let probe = |probe_index: usize| {
        let (level, row, column) = (
            probe_index / (across * deep),
            probe_index / across % deep,
            probe_index % across,
        );
        let texel = |texel_index: usize| {
            let (texel_row, texel_column) = (texel_index / side, texel_index % side);
            let texture_row = row * side + texel_row;
            let texture_column = (level * across + column) * side + texel_column;
            let channels = texels[texture_row * across * levels * side + texture_column];
            std::array::from_fn(|channel| {
                fp16_value(u16::from_le_bytes([
                    channels[2 * channel],
                    channels[2 * channel + 1],
                ]))
            })
        };
        (0..side * side).map(texel).collect()
    };
    (0..across * levels * deep).map(probe).collect()
}

/// The value of an IEEE 754 binary16's bits.
fn fp16_value(bits: u16) -> f32 {
    let (exponent, fraction) = (i32::from(bits >> 10 & 0x1f), bits & 0x3ff);
    let magnitude = match exponent {
        0 => f32::from(fraction) * 2f32.powi(-24),
        31 if fraction == 0 => f32::INFINITY,
        31 => f32::NAN,
        _ => (1.0 + f32::from(fraction) / 1024.0) * 2f32.powi(exponent - 15),
    };
    if bits >> 15 == 0 {
        magnitude
    } else {
        -magnitude
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fp16_bits_read_as_their_values() {
        assert_eq!(fp16_value(0x0000), 0.0);
        assert_eq!(fp16_value(0x0001), 5.960_464_5e-8);
        assert_eq!(fp16_value(0x3c00), 1.0);
        assert_eq!(fp16_value(0xc000), -2.0);
        assert_eq!(fp16_value(0x7bff), 65504.0);
        assert_eq!(fp16_value(0xfc00), f32::NEG_INFINITY);
        assert!(fp16_value(0x7e00).is_nan());
    }

    /// One texel lit: in the second level's Probe 3 along X and 1 along Z,
    /// at the third row and sixth column of its map.
    #[test]
    fn a_texel_of_the_irradiance_reads_back_in_its_probe() {
        let (width, height) = (32 * 16 * 8, 32 * 8);
        let mut texels = vec![0; width * height * 8];
        let lit_texel = (8 + 2) * width + (32 + 3) * 8 + 5;
        texels[lit_texel * 8..][..6].copy_from_slice(&[0x00, 0x3c, 0x00, 0x40, 0x00, 0x42]);

        let irradiance = irradiance_by_probe(&texels);

        assert_eq!(irradiance.len(), 32 * 16 * 32);
        assert!(irradiance.iter().all(|probe| probe.len() == 8 * 8));
        assert_eq!(irradiance[32 * 32 + 32 + 3][2 * 8 + 5], [16.0, 32.0, 48.0]);
        let lit_texels = irradiance
            .iter()
            .flatten()
            .filter(|&&texel| texel != [0.0; 3]);
        assert_eq!(lit_texels.count(), 1);
    }
}
