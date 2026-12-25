//! The sky pass (ADR 0028): a compute pass that, on a frame with a sky,
//! rebuilds the atmosphere's transmittance, multiple-scattering and sky-view
//! tables and its aerial perspective volume, and integrates the sky's and the
//! sun's illuminance at the ground, then copies them into the light uniform's
//! ambient and the sun's intensity. The lit pass draws the sky from the
//! sky-view table where it drew no surface, and hazes each surface from the
//! aerial perspective volume.

use crate::render::bind_groups::{SKY_TABLES, compute_pipeline, pipeline_layout};
use crate::render::readback::FrameTimestamps;
use crate::render::renderer::SharedBuffers;
use crate::render::shaders;
use crate::render::uniforms::{LightData, LightUniform};
use crate::stats::{Counted, GpuMemory, GpuMemoryKind};

/// The sky pass's label, and its name in frame stats.
pub(crate) const SKY_PASS: &str = "sky_pass";

/// Earth's atmosphere as Hillaire's reference code sets it, in kilometres
/// [ref:hillaire-2020-earth-atmosphere], but for its aerosols' density.
pub const PLANET_RADIUS_KM: f32 = 6360.0;
pub const TOP_RADIUS_KM: f32 = 6460.0;
pub const RAYLEIGH_SCATTERING_PER_KM: [f32; 3] = [5.802e-3, 13.558e-3, 33.1e-3];
pub const RAYLEIGH_SCALE_HEIGHT_KM: f32 = 8.0;
/// The aerosols' optical depth straight up from the ground: the most a
/// crystal clear sky holds [ref:nasa-earth-observatory-aerosol-optical-depth].
pub const MIE_OPTICAL_DEPTH: f32 = 0.1;
/// The share of the aerosols' extinction that scatters, the rest absorbed.
pub const MIE_SINGLE_SCATTERING_ALBEDO: f32 = 0.9;
/// Extinction at the ground falling off by the scale height sums to the
/// optical depth, as Bruneton's code builds the aerosols, with its albedo
/// [ref:bruneton-2017-34f14e7-mie-from-optical-depth].
pub const MIE_EXTINCTION_PER_KM: f32 = MIE_OPTICAL_DEPTH / MIE_SCALE_HEIGHT_KM;
pub const MIE_SCATTERING_PER_KM: f32 = MIE_SINGLE_SCATTERING_ALBEDO * MIE_EXTINCTION_PER_KM;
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
/// The aerial perspective volume: texels across the view, by slices of
/// distance from the camera, the paper's
/// [ref:hillaire-2020-aerial-perspective-volume].
pub const AERIAL_PERSPECTIVE_SIZE: [u32; 3] = [32, 32, 32];
/// The distance from the camera at which the aerial perspective volume's last
/// slice ends, the paper's; its slices are finer near the camera, by the
/// square of their index, as Hillaire's code spaces them over 128 km.
pub const AERIAL_PERSPECTIVE_RANGE_KM: f32 = 32.0;
/// Steps along a ray of the transmittance table: the midpoint rule undercounts
/// the aerosols' optical depth straight up by about (step / scale height)²/24.
pub const TRANSMITTANCE_SAMPLES: u32 = 256;
/// The side of a workgroup's square of texels in the transmittance and
/// sky-view stages.
pub const SKY_TABLE_TILE_SIZE: u32 = 8;

const TABLE_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;

/// What the sky's shaders read each frame, as `common.wgsl` declares it.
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
    _aerial_perspective: Counted<wgpu::Texture>,
    aerial_perspective_view: wgpu::TextureView,
    sampler: wgpu::Sampler,
    /// Each stage's pipeline, group and workgroups, in the order they run.
    stages: [(wgpu::ComputePipeline, wgpu::BindGroup, [u32; 3]); 5],
}

impl SkyPass {
    pub fn new(device: &wgpu::Device, memory: &GpuMemory) -> SkyPass {
        let table = |label: &str, [width, height, depth]: [u32; 3]| {
            let texture = memory.create_texture(
                device,
                GpuMemoryKind::SceneAndPassBuffers,
                &wgpu::TextureDescriptor {
                    label: Some(label),
                    size: wgpu::Extent3d {
                        width,
                        height,
                        depth_or_array_layers: depth,
                    },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: if depth > 1 {
                        wgpu::TextureDimension::D3
                    } else {
                        wgpu::TextureDimension::D2
                    },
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
        let one_layer = |[width, height]: [u32; 2]| [width, height, 1];
        let (transmittance, transmittance_view) =
            table("Sky Transmittance", one_layer(TRANSMITTANCE_SIZE));
        let (multiple_scattering, multiple_scattering_view) = table(
            "Sky Multiple Scattering",
            one_layer(MULTIPLE_SCATTERING_SIZE),
        );
        let (sky_view, sky_view_texture_view) = table("Sky View", one_layer(SKY_VIEW_SIZE));
        let (aerial_perspective, aerial_perspective_view) =
            table("Sky Aerial Perspective", AERIAL_PERSPECTIVE_SIZE);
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
                "build_aerial_perspective",
                vec![
                    ("sky", uniform.as_entire_binding()),
                    sampler_binding(),
                    ("sky_transmittance", view(&transmittance_view)),
                    ("multiple_scattering", view(&multiple_scattering_view)),
                    ("aerial_perspective_out", view(&aerial_perspective_view)),
                ],
                {
                    let [width, height, depth] = AERIAL_PERSPECTIVE_SIZE;
                    let [columns, rows, _] = tiles([width, height]);
                    [columns, rows, depth]
                },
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
            _aerial_perspective: aerial_perspective,
            aerial_perspective_view,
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

    pub fn aerial_perspective(&self) -> &wgpu::TextureView {
        &self.aerial_perspective_view
    }

    pub fn sampler(&self) -> &wgpu::Sampler {
        &self.sampler
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::assets::pools::tests::read_storage;
    use crate::gpu::GpuContext;
    use crate::render::shader_function_tests::{gpu_context, optical_depth, sky_extinction};
    use crate::scenes::ReferenceScene;

    /// Under `town`'s sun, 33.3° up, the sky pass gives the sun's
    /// illuminance at the ground as the luminous solar constant through the
    /// atmosphere, about 88,600 lx of luminance: f64's transmittance over
    /// 20,000 steps, within 1% for the table's 256 steps, its interpolation
    /// and fp16. Under a sun 2° below the horizon the sun gives none. Both
    /// land in the first light's intensity, and the sky's in the light
    /// uniform's ambient, a bluer light than the sun's on level ground, within
    /// 4% of the sky-view table's texels summed in f64, each times its cell's
    /// exact ∫ cos θ dω over the upper hemisphere: the stage's 256 directions
    /// take less of the haze's peak about the sun, red the most, 2.8% under
    /// on the M4 Pro; the rest of both buffers stays as written.
    #[test]
    fn the_sun_at_towns_33_degrees_reaches_the_ground_through_the_atmosphere() {
        let Some(context) = gpu_context() else {
            return;
        };
        let (device, queue) = (&context.device, &context.queue);
        let memory = GpuMemory::new(false, 0.25);
        let pass = SkyPass::new(device, &memory);
        let shared_buffers = shared_buffers(device, &memory);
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
                assert!((luminance(expected) / 88_600.0 - 1.0).abs() < 1e-3);
                let [red, green, blue, _] = light.ambient_illuminance.map(f64::from);
                let sky = [red, green, blue];
                assert!(
                    sky[2] > sky[0] && sky[2] / sky[0] > sun[2] / sun[0],
                    "{sky:?}"
                );
                let from_table = sky_view_illuminance(&context, &pass);
                for channel in 0..3 {
                    assert!(
                        (sky[channel] / from_table[channel] - 1.0).abs() < 0.04,
                        "{sky:?}, the sky-view table's {from_table:?}"
                    );
                }
            }
            assert_eq!(
                (light.directional_light_count, light.point_light_count),
                (1, 1)
            );
            assert_eq!((lights[0].bounces, lights[0]._pad_intensity), (1, 7));
            assert_eq!(lights[1].intensity, [-2.0; 3]);
        }
    }

    /// The shared buffers, with room for two lights, for a pass that runs
    /// without a Renderer.
    pub(crate) fn shared_buffers(device: &wgpu::Device, memory: &GpuMemory) -> SharedBuffers {
        let buffer = |label, size| {
            memory.create_buffer(
                device,
                GpuMemoryKind::SceneAndPassBuffers,
                &wgpu::BufferDescriptor {
                    label: Some(label),
                    size,
                    usage: wgpu::BufferUsages::STORAGE
                        | wgpu::BufferUsages::UNIFORM
                        | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                },
            )
        };
        SharedBuffers {
            camera: buffer("Camera", 256),
            light: buffer("Light", size_of::<LightUniform>() as u64),
            lights: buffer("Lights", 2 * size_of::<LightData>() as u64),
            instances: buffer("Instances", 256),
        }
    }

    /// From a camera 2 km up, along the view ray through the volume's middle
    /// texels, a hair under level, the aerial perspective volume keeps the
    /// mean over its channels of the transmittance from the camera to each
    /// slice's far end, 2 km at slice 7 and 32 km at slice 31: f64's
    /// midpoint rule over 20,000 steps, within 1e-3, fp16's step near 1 and
    /// the stage's 16 and 64 steps. The air it scatters toward the camera is
    /// bluer than red and grows with the distance.
    #[test]
    fn the_aerial_perspective_volume_keeps_the_airs_transmittance_to_each_slice() {
        let Some(context) = gpu_context() else {
            return;
        };
        let (device, queue) = (&context.device, &context.queue);
        let memory = GpuMemory::new(false, 0.25);
        let pass = SkyPass::new(device, &memory);
        let camera_altitude_km = 2.0;
        let uniform = SkyUniform {
            inverse_view_projection: glam::Mat4::IDENTITY.to_cols_array_2d(),
            toward_sun: glam::vec3(0.6, 0.8, 0.0).to_array(),
            camera_altitude_km,
        };
        queue.write_buffer(pass.uniform(), 0, bytemuck::bytes_of(&uniform));
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        pass.record(&mut encoder, &mut None, &shared_buffers(device, &memory));
        queue.submit([encoder.finish()]);
        let texels = table_texels(&context, pass.aerial_perspective(), AERIAL_PERSPECTIVE_SIZE);

        let [width, height, slices] = AERIAL_PERSPECTIVE_SIZE;
        let (column, row) = (width / 2, height / 2);
        let clip = |index: u32, size: u32| 2.0 * (f64::from(index) + 0.5) / f64::from(size) - 1.0;
        let direction = glam::dvec3(clip(column, width), -clip(row, height), 1.0).normalize();
        let camera = glam::dvec3(0.0, f64::from(PLANET_RADIUS_KM + camera_altitude_km), 0.0);
        let texel = |slice: u32| texels[((slice * height + row) * width + column) as usize];
        for slice in [7, 31] {
            let slice_end = f64::from(slice + 1) / f64::from(slices);
            let length = f64::from(AERIAL_PERSPECTIVE_RANGE_KM) * slice_end * slice_end;
            let steps = 20_000;
            let step_length = length / f64::from(steps);
            let depth = (0..steps).fold([0.0; 3], |sum, step| {
                let point = camera + direction * ((f64::from(step) + 0.5) * step_length);
                let extinction = sky_extinction(point.length() - f64::from(PLANET_RADIUS_KM));
                std::array::from_fn(|channel| sum[channel] + extinction[channel] * step_length)
            });
            let expected = depth.iter().map(|depth| (-depth).exp()).sum::<f64>() / 3.0;
            let air = texel(slice);
            assert!(
                (f64::from(air[3]) - expected).abs() < 1e-3,
                "slice {slice}, {length} km: {air:?}, expected {expected}"
            );
            assert!(air[2] > air[0], "slice {slice}: {air:?}");
        }
        let (near, far) = (texel(7), texel(31));
        assert!(
            (0..3).all(|channel| far[channel] > near[channel]),
            "{near:?}, {far:?}"
        );
    }

    /// Every texel of `table`, of `[width, height, depth]`, row by row and
    /// slice by slice.
    pub(crate) fn table_texels(
        context: &GpuContext,
        table: &wgpu::TextureView,
        [width, height, depth]: [u32; 3],
    ) -> Vec<[f32; 4]> {
        let device = &context.device;
        let dimension = if depth > 1 { "3d" } else { "2d" };
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Sky Table Read-back"),
            source: wgpu::ShaderSource::Wgsl(
                format!(
                    "@group(0) @binding(0) var table: texture_{dimension}<f32>;
                    @group(0) @binding(1) var<storage, read_write> texels: array<vec4<f32>>;
                    @compute @workgroup_size(8, 8)
                    fn copy_texels(@builtin(global_invocation_id) texel: vec3<u32>) {{
                        if all(texel < vec3<u32>({width}u, {height}u, {depth}u)) {{
                            texels[(texel.z * {height}u + texel.y) * {width}u + texel.x] =
                                {load};
                        }}
                    }}",
                    load = if depth > 1 {
                        "textureLoad(table, texel, 0)"
                    } else {
                        "textureLoad(table, texel.xy, 0)"
                    }
                )
                .into(),
            ),
        });
        let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("Sky Table Read-back"),
            layout: None,
            module: &module,
            entry_point: Some("copy_texels"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            cache: None,
        });
        let texels = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Sky Table Texels"),
            size: u64::from(width * height * depth) * size_of::<[f32; 4]>() as u64,
            usage: wgpu::BufferUsages::STORAGE,
            mapped_at_creation: false,
        });
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Sky Table Read-back"),
            layout: &pipeline.get_bind_group_layout(0),
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(table),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: texels.as_entire_binding(),
                },
            ],
        });
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        {
            let mut compute = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor::default());
            compute.set_pipeline(&pipeline);
            compute.set_bind_group(0, &bind_group, &[]);
            compute.dispatch_workgroups(width.div_ceil(8), height.div_ceil(8), depth);
        }
        context.queue.submit([encoder.finish()]);
        read_storage(context, &texels, (width * height * depth) as usize)
    }

    /// The illuminance on level ground at the camera of the sky-view table
    /// `pass` holds, each texel above the horizon taken as constant over its
    /// cell between the texel centres' midpoints, in f64.
    fn sky_view_illuminance(context: &GpuContext, pass: &SkyPass) -> [f64; 3] {
        let [width, height] = SKY_VIEW_SIZE;
        let texels = table_texels(context, pass.sky_view(), [width, height, 1]);

        let ground = f64::from(PLANET_RADIUS_KM) + 0.001;
        let horizon_distance = (ground.powi(2) - f64::from(PLANET_RADIUS_KM).powi(2)).sqrt();
        let horizon_zenith = std::f64::consts::PI - (horizon_distance / ground).acos();
        let zenith = |unit_v: f64| {
            let unit_v = unit_v.clamp(0.0, 0.5);
            (horizon_zenith * (1.0 - (1.0 - 2.0 * unit_v).powi(2))).min(std::f64::consts::FRAC_PI_2)
        };
        let azimuth = |unit_u: f64| (1.0 - 2.0 * unit_u.clamp(0.0, 1.0).powi(2)).acos();
        let cell = |index: u32, size: u32| {
            let last = f64::from(size - 1);
            [
                (f64::from(index) - 0.5) / last,
                (f64::from(index) + 0.5) / last,
            ]
        };
        let mut illuminance = [0.0; 3];
        for row in 0..height {
            let [top, bottom] = cell(row, height).map(zenith);
            let cosine_weighted_span = bottom.sin().powi(2) - top.sin().powi(2);
            for column in 0..width {
                let [near, far] = cell(column, width).map(azimuth);
                let texel = texels[(row * width + column) as usize];
                for channel in 0..3 {
                    illuminance[channel] +=
                        f64::from(texel[channel]) * (far - near) * cosine_weighted_span;
                }
            }
        }
        illuminance.map(|relative| relative * f64::from(TOP_OF_ATMOSPHERE_ILLUMINANCE))
    }
}
