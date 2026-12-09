//! The sky pass (ADR 0028): a compute pass that, on a frame with a sky,
//! rebuilds the atmosphere's transmittance, multiple-scattering and sky-view
//! tables. The lit pass draws the sky from the sky-view table where it drew
//! no surface.

use crate::render::bind_groups::{SKY_TABLES, compute_pipeline, pipeline_layout};
use crate::render::readback::FrameTimestamps;
use crate::render::shaders;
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
    _transmittance: Counted<wgpu::Texture>,
    transmittance_view: wgpu::TextureView,
    _multiple_scattering: Counted<wgpu::Texture>,
    _sky_view: Counted<wgpu::Texture>,
    sky_view_texture_view: wgpu::TextureView,
    sampler: wgpu::Sampler,
    /// Each stage's pipeline, group and workgroups, in the order they run.
    stages: [(wgpu::ComputePipeline, wgpu::BindGroup, [u32; 3]); 3],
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
        let [transmittance_width, transmittance_height] = TRANSMITTANCE_SIZE;
        let [scattering_width, scattering_height] = MULTIPLE_SCATTERING_SIZE;
        let [view_width, view_height] = SKY_VIEW_SIZE;
        let stages = [
            stage(
                "build_transmittance",
                vec![("transmittance_out", view(&transmittance_view))],
                [
                    transmittance_width.div_ceil(SKY_TABLE_TILE_SIZE),
                    transmittance_height.div_ceil(SKY_TABLE_TILE_SIZE),
                    1,
                ],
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
                [scattering_width, scattering_height, 1],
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
                [
                    view_width.div_ceil(SKY_TABLE_TILE_SIZE),
                    view_height.div_ceil(SKY_TABLE_TILE_SIZE),
                    1,
                ],
            ),
        ];
        SkyPass {
            uniform,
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
    /// frame's uniform as uploaded.
    pub fn record(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        timestamps: &mut Option<FrameTimestamps<'_>>,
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
