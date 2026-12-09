//! The sky pass (ADR 0028): a compute pass that, on a frame with a sky,
//! rebuilds the atmosphere's transmittance, multiple-scattering and sky-view
//! tables and integrates the sky's and the sun's illuminance at the ground,
//! then copies them into the light uniform's ambient and the sun's
//! intensity. The lit pass draws the sky from the sky-view table where it
//! drew no surface.

use crate::render::bind_groups::{SKY_TABLES, compute_pipeline, pipeline_layout};
use crate::render::readback::FrameTimestamps;
use crate::render::renderer::SharedBuffers;
use crate::render::shaders;
use crate::render::uniforms::{LightData, LightUniform};
use crate::stats::{Counted, GpuMemory, GpuMemoryKind};

/// The sky pass's label, and its name in frame stats.
pub(crate) const SKY_PASS: &str = "sky_pass";

/// Earth's atmosphere as Hillaire's reference code sets it, in kilometres
/// [ref:hillaire-2020-earth-atmosphere].
pub const PLANET_RADIUS_KM: f32 = 6360.0;
pub const TOP_RADIUS_KM: f32 = 6460.0;
pub const RAYLEIGH_SCATTERING_PER_KM: [f32; 3] = [5.802e-3, 13.558e-3, 33.1e-3];
pub const RAYLEIGH_SCALE_HEIGHT_KM: f32 = 8.0;
pub const MIE_SCATTERING_PER_KM: f32 = 3.996e-3;
pub const MIE_EXTINCTION_PER_KM: f32 = 4.44e-3;
pub const MIE_SCALE_HEIGHT_KM: f32 = 1.2;
pub const MIE_ASYMMETRY: f32 = 0.8;
pub const OZONE_ABSORPTION_PER_KM: [f32; 3] = [0.650e-3, 1.881e-3, 0.085e-3];
pub const OZONE_CENTRE_KM: f32 = 25.0;
pub const OZONE_HALF_WIDTH_KM: f32 = 15.0;
/// The sky prototype's, at which ADR 0028's figures were taken: Hillaire's
/// code sets 0.
pub const GROUND_ALBEDO: f32 = 0.3;

/// The sun's illuminance at the top of the atmosphere, lux, white: the
/// luminous solar constant's yearly average
/// [ref:kittler-darula-2014-luminous-solar-constant].
pub const TOP_OF_ATMOSPHERE_ILLUMINANCE: f32 = 133_800.0;

/// Half the sun's apparent diameter from Earth, 1919″, in radians
/// [ref:nasa-sun-apparent-diameter].
pub const SUN_ANGULAR_RADIUS: f32 = 1919.0 / 2.0 / 3600.0 * std::f32::consts::PI / 180.0;

pub const TRANSMITTANCE_SIZE: [u32; 2] = [256, 64];
pub const MULTIPLE_SCATTERING_SIZE: [u32; 2] = [32, 32];
pub const SKY_VIEW_SIZE: [u32; 2] = [192, 108];
/// Steps along a ray of the transmittance table.
pub const TRANSMITTANCE_SAMPLES: u32 = 64;
/// The side of a workgroup's square of texels in the transmittance and
/// sky-view stages.
pub const SKY_TABLE_TILE_SIZE: u32 = 8;

const TABLE_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;

/// What the sky's shaders read each frame, as `sky_lookup.wgsl` declares it.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct SkyUniform {
    /// Clip space to camera-relative space.
    pub inverse_view_projection: [[f32; 4]; 4],
    pub toward_sun: [f32; 3],
    pub camera_altitude_km: f32,
}

/// The sky's tables, its stages and their groups, and what the lit pass
/// reads of them.
pub struct SkyPass {
    uniform: Counted<wgpu::Buffer>,
    /// The sky's illuminance at the ground, then the sun's, each a `vec4`.
    lighting: Counted<wgpu::Buffer>,
    _transmittance: Counted<wgpu::Texture>,
    transmittance_view: wgpu::TextureView,
    _multiple_scattering: Counted<wgpu::Texture>,
    _sky_view: Counted<wgpu::Texture>,
    sky_view_texture_view: wgpu::TextureView,
    sampler: wgpu::Sampler,
    /// Each stage's pipeline, group and workgroups, in the order they run.
    stages: [(wgpu::ComputePipeline, wgpu::BindGroup, [u32; 3]); 4],
}

impl SkyPass {
    pub fn new(device: &wgpu::Device, memory: &GpuMemory) -> SkyPass {
        let table = |label: &str, [width, height]: [u32; 2]| {
            let texture = memory.create_texture(
                device,
                GpuMemoryKind::SceneAndPassBuffers,
                &wgpu::TextureDescriptor {
                    label: Some(label),
                    size: wgpu::Extent3d {
                        width,
                        height,
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: TABLE_FORMAT,
                    usage: wgpu::TextureUsages::STORAGE_BINDING
                        | wgpu::TextureUsages::TEXTURE_BINDING,
                    view_formats: &[],
                    texture_binding_view_dimension: None,
                },
            );
            let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
            (texture, view)
        };
        let (transmittance, transmittance_view) = table("Sky Transmittance", TRANSMITTANCE_SIZE);
        let (multiple_scattering, multiple_scattering_view) =
            table("Sky Multiple Scattering", MULTIPLE_SCATTERING_SIZE);
        let (sky_view, sky_view_texture_view) = table("Sky View", SKY_VIEW_SIZE);
        let uniform = memory.create_buffer(
            device,
            GpuMemoryKind::SceneAndPassBuffers,
            &wgpu::BufferDescriptor {
                label: Some("Sky Uniform"),
                size: size_of::<SkyUniform>() as u64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            },
        );
        let lighting = memory.create_buffer(
            device,
            GpuMemoryKind::SceneAndPassBuffers,
            &wgpu::BufferDescriptor {
                label: Some("Sky Lighting"),
                size: 2 * size_of::<[f32; 4]>() as u64,
                usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
                mapped_at_creation: false,
            },
        );
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("Sky Sampler"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..wgpu::SamplerDescriptor::default()
        });
        let module = device.create_shader_module(shaders::SKY.descriptor());
        let view = wgpu::BindingResource::TextureView;
        let stage = |entry_point: &str,
                     resources: Vec<(&'static str, wgpu::BindingResource<'_>)>,
                     workgroups: [u32; 3]| {
            let names: Vec<&str> = resources.iter().map(|(name, _)| *name).collect();
            let layout = SKY_TABLES.layout_of(device, &names);
            let bind_group = SKY_TABLES.bind_group(device, &layout, resources);
            let groups = [(&SKY_TABLES, &layout)];
            let pipeline_layout = pipeline_layout(device, entry_point, &groups);
            let pipeline = compute_pipeline(device, &pipeline_layout, &module, entry_point, &[]);
            (pipeline, bind_group, workgroups)
        };
        let sampler_binding = || ("sky_sampler", wgpu::BindingResource::Sampler(&sampler));
        let tiles = |[width, height]: [u32; 2]| {
            [
                width.div_ceil(SKY_TABLE_TILE_SIZE),
                height.div_ceil(SKY_TABLE_TILE_SIZE),
                1,
            ]
        };
        let stages = [
            stage(
                "build_transmittance",
                vec![("transmittance_out", view(&transmittance_view))],
                tiles(TRANSMITTANCE_SIZE),
            ),
            stage(
                "build_multiple_scattering",
                vec![
                    sampler_binding(),
                    ("sky_transmittance", view(&transmittance_view)),
                    // Unread with `isotropic`; a group cannot bind the table it writes.
                    ("multiple_scattering", view(&transmittance_view)),
                    ("multiple_scattering_out", view(&multiple_scattering_view)),
                ],
                [MULTIPLE_SCATTERING_SIZE[0], MULTIPLE_SCATTERING_SIZE[1], 1],
            ),
            stage(
                "build_sky_view",
                vec![
                    ("sky", uniform.as_entire_binding()),
                    sampler_binding(),
                    ("sky_transmittance", view(&transmittance_view)),
                    ("multiple_scattering", view(&multiple_scattering_view)),
                    ("sky_view_out", view(&sky_view_texture_view)),
                ],
                tiles(SKY_VIEW_SIZE),
            ),
            stage(
                "build_sky_lighting",
                vec![
                    ("sky", uniform.as_entire_binding()),
                    sampler_binding(),
                    ("sky_transmittance", view(&transmittance_view)),
                    ("multiple_scattering", view(&multiple_scattering_view)),
                    ("sky_lighting_out", lighting.as_entire_binding()),
                ],
                [1, 1, 1],
            ),
        ];
        SkyPass {
            uniform,
            lighting,
            _transmittance: transmittance,
            transmittance_view,
            _multiple_scattering: multiple_scattering,
            _sky_view: sky_view,
            sky_view_texture_view,
            sampler,
            stages,
        }
    }

    /// Records the pass into `encoder`, timed into `timestamps`, for the
    /// frame's uniform as uploaded, then copies the sky's illuminance at the
    /// ground into the light uniform's ambient and the sun's into the
    /// intensity of the first light, the sun, in `shared_buffers`.
    pub fn record(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        timestamps: &mut Option<FrameTimestamps<'_>>,
        shared_buffers: &SharedBuffers,
    ) {
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some(SKY_PASS),
            timestamp_writes: timestamps
                .as_mut()
                .map(|timestamps| timestamps.pass(SKY_PASS).compute()),
        });
        for (pipeline, bind_group, [columns, rows, layers]) in &self.stages {
            pass.set_pipeline(pipeline);
            pass.set_bind_group(SKY_TABLES.index, bind_group, &[]);
            pass.dispatch_workgroups(*columns, *rows, *layers);
        }
        drop(pass);
        let vec4_bytes = size_of::<[f32; 4]>() as u64;
        encoder.copy_buffer_to_buffer(
            &self.lighting,
            0,
            &shared_buffers.light,
            std::mem::offset_of!(LightUniform, ambient_illuminance) as u64,
            vec4_bytes,
        );
        encoder.copy_buffer_to_buffer(
            &self.lighting,
            vec4_bytes,
            &shared_buffers.lights,
            std::mem::offset_of!(LightData, intensity) as u64,
            size_of::<[f32; 3]>() as u64,
        );
    }

    /// The frame's `SkyUniform`, which the CPU writes.
    pub fn uniform(&self) -> &wgpu::Buffer {
        &self.uniform
    }

    pub fn transmittance(&self) -> &wgpu::TextureView {
        &self.transmittance_view
    }

    pub fn sky_view(&self) -> &wgpu::TextureView {
        &self.sky_view_texture_view
    }

    pub fn sampler(&self) -> &wgpu::Sampler {
        &self.sampler
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::assets::pools::tests::read_storage;
    use crate::render::shader_function_tests::{gpu_context, optical_depth};
    use crate::scenes::ReferenceScene;

    /// Under `town`'s sun, 33.3° up, the sky pass gives the sun's
    /// illuminance at the ground as the luminous solar constant through the
    /// atmosphere, about 105,300 lx of luminance: f64's transmittance over
    /// 20,000 steps, within 1% for the table's 64 steps, its interpolation
    /// and fp16. Under a sun 2° below the horizon the sun gives none. Both
    /// land in the first light's intensity, and the sky's in the light
    /// uniform's ambient, a bluer light than the sun's on level ground; the
    /// rest of both buffers stays as written.
    #[test]
    fn the_sun_at_towns_33_degrees_reaches_the_ground_through_the_atmosphere() {
        let Some(context) = gpu_context() else {
            return;
        };
        let (device, queue) = (&context.device, &context.queue);
        let memory = GpuMemory::new(false, 0.25);
        let pass = SkyPass::new(device, &memory);
        let buffer = |label, size| {
            memory.create_buffer(
                device,
                GpuMemoryKind::SceneAndPassBuffers,
                &wgpu::BufferDescriptor {
                    label: Some(label),
                    size,
                    usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                },
            )
        };
        let shared_buffers = SharedBuffers {
            camera: buffer("Camera", 256),
            light: buffer("Light", size_of::<LightUniform>() as u64),
            lights: buffer("Lights", 2 * size_of::<LightData>() as u64),
            instances: buffer("Instances", 256),
        };
        let written_light = LightUniform {
            directional_light_count: 1,
            point_light_count: 1,
            ..LightUniform::default()
        };
        let written_lights = [
            LightData {
                bounces: 1,
                intensity: [-1.0; 3],
                _pad_intensity: 7,
                ..LightData::default()
            },
            LightData {
                range: 20.0,
                intensity: [-2.0; 3],
                ..LightData::default()
            },
        ];
        let (sun_transform, _) = ReferenceScene::Town.sun();
        let towns_sun = -(sun_transform.rotation * glam::Vec3::NEG_Z);
        let below_horizon = glam::vec3(
            (2.0f32).to_radians().cos(),
            -(2.0f32).to_radians().sin(),
            0.0,
        );
        let ground = f64::from(PLANET_RADIUS_KM) + 0.001;
        let luminance = |rgb: [f64; 3]| {
            (0..3)
                .map(|channel| {
                    rgb[channel]
                        * f64::from(crate::render::targets::LUMINANCE_COEFFICIENTS[channel])
                })
                .sum::<f64>()
        };
        for toward_sun in [towns_sun, below_horizon] {
            let uniform = SkyUniform {
                toward_sun: toward_sun.to_array(),
                camera_altitude_km: 0.0,
                ..SkyUniform::default()
            };
            queue.write_buffer(pass.uniform(), 0, bytemuck::bytes_of(&uniform));
            queue.write_buffer(&shared_buffers.light, 0, bytemuck::bytes_of(&written_light));
            queue.write_buffer(
                &shared_buffers.lights,
                0,
                bytemuck::cast_slice(&written_lights),
            );
            let mut encoder =
                device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
            pass.record(&mut encoder, &mut None, &shared_buffers);
            queue.submit([encoder.finish()]);
            let light: LightUniform = read_storage(&context, &shared_buffers.light, 1)[0];
            let lights: Vec<LightData> = read_storage(&context, &shared_buffers.lights, 2);
            let sun = lights[0].intensity.map(f64::from);
            let expected = if toward_sun.y > 0.0 {
                optical_depth(ground, f64::from(toward_sun.y), 20_000)
                    .map(|depth| f64::from(TOP_OF_ATMOSPHERE_ILLUMINANCE) * (-depth).exp())
            } else {
                [0.0; 3]
            };
            for channel in 0..3 {
                assert!(
                    (sun[channel] - expected[channel]).abs() <= 0.01 * expected[channel],
                    "toward {toward_sun}: {sun:?}, expected {expected:?}"
                );
            }
            if toward_sun == towns_sun {
                assert!((luminance(expected) / 105_300.0 - 1.0).abs() < 1e-3);
                let [red, green, blue, _] = light.ambient_illuminance.map(f64::from);
                let sky = [red, green, blue];
                assert!(
                    sky[2] > sky[0] && sky[2] / sky[0] > sun[2] / sun[0],
                    "{sky:?}"
                );
            }
            assert_eq!(
                (light.directional_light_count, light.point_light_count),
                (1, 1)
            );
            assert_eq!((lights[0].bounces, lights[0]._pad_intensity), (1, 7));
            assert_eq!(lights[1].intensity, [-2.0; 3]);
        }
    }
}
