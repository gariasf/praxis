//! The sky prototype's tables, never merged: each frame, before culling,
//! compute passes, one a stage, fill the sky view, the aerial-perspective
//! volume and the sky's light at the ground for the sky model the
//! `PRAXIS_SKY` variable names, which the lit pass's sky draw and lookup and
//! the Probe update's misses read. `s1` rebuilds Hillaire 2020's tables each
//! frame; `s2` and `s3` fill the same tables from Bruneton 2017's
//! precomputed tables and the Prague fitted model. `PRAXIS_SKY_PARTS` lists
//! which readers run: `draw`, `aerial`, `probes`, all three unset;
//! `PRAXIS_SKY_REPEATS` runs each that runs that many times;
//! `PRAXIS_SKY_REBUILD`, `1` or `whole`, rebuilds Bruneton's tables a slice
//! a frame without end, or whole every frame. The frame then copies the
//! sky's irradiance into the light uniform's ambient and the sun's
//! illuminance at the ground into the first directional light.

use crate::render::bruneton::BrunetonTables;
use crate::render::prague::PragueSky;
use crate::render::readback::FrameTimestamps;
use crate::render::shaders;
use crate::render::uniforms::{CameraUniform, LightData, LightUniform};
use crate::stats::{Counted, GpuMemory, GpuMemoryKind};

/// The sky tables' compute passes, one a stage, each its label and its name
/// in frame stats, in the order a frame records them.
pub(crate) const SKY_TRANSMITTANCE_PASS: &str = "sky_transmittance";
pub(crate) const SKY_MULTIPLE_SCATTERING_PASS: &str = "sky_multiple_scattering";
pub(crate) const SKY_VIEW_PASS: &str = "sky_view";
pub(crate) const SKY_AERIAL_PERSPECTIVE_PASS: &str = "sky_aerial_perspective";
pub(crate) const SKY_LIGHTING_PASS: &str = "sky_lighting";

/// The Bruneton tables' time-sliced rebuild's label, and its name in frame
/// stats.
pub(crate) const SKY_REBUILD_PASS: &str = "sky_rebuild";

/// The sun's illuminance at the top of the atmosphere, white, lux: the
/// prototype's, for every model and the Cycles reference alike.
pub const TOP_OF_ATMOSPHERE_ILLUMINANCE: f32 = 128_000.0;

/// The sun disc's angular radius, half of 0.545°.
pub const SUN_ANGULAR_RADIUS: f32 = 0.545 * std::f32::consts::PI / 360.0;

/// The aerial-perspective volume's range, km.
const AERIAL_PERSPECTIVE_RANGE_KM: f32 = 32.0;

pub const TRANSMITTANCE_SIZE: [u32; 2] = [256, 64];
const MULTIPLE_SCATTERING_SIZE: [u32; 2] = [32, 32];
pub const SKY_VIEW_SIZE: [u32; 2] = [192, 108];
pub const AERIAL_PERSPECTIVE_SIZE: [u32; 3] = [32, 32, 32];
pub const SKY_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;

/// Which sky model the prototype runs.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SkyModel {
    /// S1: Hillaire 2020's tables rebuilt each frame.
    Hillaire,
    /// S2: Bruneton 2017's precomputed tables, rebuilt time-sliced.
    Bruneton,
    /// S3: the Prague fitted model.
    Prague,
}

/// The prototype's switches, from the environment.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SkySwitches {
    pub model: Option<SkyModel>,
    /// Whether the lit pass draws the sky where nothing else is drawn.
    pub draw: bool,
    /// Whether the lit pass applies aerial perspective (A1).
    pub aerial: bool,
    /// Whether a Probe ray that misses reads the sky view (P1).
    pub probes: bool,
    /// With Bruneton's tables, how they are rebuilt.
    pub rebuild: SkyRebuild,
    /// How many times the frame runs each reader that runs: the sky draw,
    /// A1's lookup and P1's, so a reader's cost is a measurable multiple.
    pub repeats: u32,
}

/// How the prototype rebuilds Bruneton's tables.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SkyRebuild {
    /// Once, a slice a frame from the first.
    Once,
    /// A slice a frame, starting again whenever a rebuild ends.
    Sliced,
    /// Every slice, every frame, in one pass: the whole rebuild's cost.
    Whole,
}

impl SkySwitches {
    pub fn from_environment() -> Self {
        let model = match std::env::var("PRAXIS_SKY").ok().as_deref() {
            Some("s1") => Some(SkyModel::Hillaire),
            Some("s2") => Some(SkyModel::Bruneton),
            Some("s3") => Some(SkyModel::Prague),
            _ => None,
        };
        let parts =
            std::env::var("PRAXIS_SKY_PARTS").unwrap_or_else(|_| "draw,aerial,probes".to_owned());
        let has = |name: &str| model.is_some() && parts.split(',').any(|part| part.trim() == name);
        SkySwitches {
            model,
            draw: has("draw"),
            aerial: has("aerial"),
            probes: has("probes"),
            rebuild: match std::env::var("PRAXIS_SKY_REBUILD").ok().as_deref() {
                Some("1") => SkyRebuild::Sliced,
                Some("whole") => SkyRebuild::Whole,
                _ => SkyRebuild::Once,
            },
            repeats: std::env::var("PRAXIS_SKY_REPEATS")
                .ok()
                .and_then(|value| value.parse().ok())
                .unwrap_or(1)
                .max(1),
        }
    }

    /// Whether Hillaire's transmittance and multiple-scattering tables are
    /// built each frame: S1's own, and S3's for A1's volume.
    fn hillaire_tables(self) -> bool {
        matches!(self.model, Some(SkyModel::Hillaire | SkyModel::Prague))
    }

    /// Whether a frame with a sun runs `pass`: every pass not the sky's.
    pub(crate) fn runs(self, pass: &str) -> bool {
        match pass {
            SKY_REBUILD_PASS => self.model == Some(SkyModel::Bruneton),
            SKY_TRANSMITTANCE_PASS | SKY_MULTIPLE_SCATTERING_PASS => self.hillaire_tables(),
            SKY_VIEW_PASS | SKY_AERIAL_PERSPECTIVE_PASS | SKY_LIGHTING_PASS => self.model.is_some(),
            _ => true,
        }
    }

    fn model_flag(self) -> u32 {
        match self.model {
            None => 0,
            Some(SkyModel::Hillaire) => 1,
            Some(SkyModel::Bruneton) => 2,
            Some(SkyModel::Prague) => 3,
        }
    }
}

/// What the sky's shaders read each frame, as `sky_atmosphere.wgsl`
/// declares it.
#[repr(C)]
#[derive(Copy, Clone, Default, bytemuck::Pod, bytemuck::Zeroable)]
pub struct SkyUniform {
    pub inverse_view_projection: [[f32; 4]; 4],
    pub sun_direction: [f32; 4],
    pub sun_illuminance: [f32; 4],
    pub camera: [f32; 4],
    pub viewport: [f32; 4],
    pub flags: [u32; 4],
    pub sun_at_ground: [f32; 4],
}

/// A compute pipeline, its bind group and its workgroup counts.
pub(crate) struct Stage {
    pipeline: wgpu::ComputePipeline,
    bind_group: wgpu::BindGroup,
    workgroups: [u32; 3],
}

impl Stage {
    pub(crate) fn record(&self, pass: &mut wgpu::ComputePass<'_>) {
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &self.bind_group, &[]);
        let [x, y, z] = self.workgroups;
        pass.dispatch_workgroups(x, y, z);
    }
}

/// One binding of a stage's group 0: its index, its type and its resource.
pub(crate) type StageBinding<'a> = (u32, wgpu::BindingType, wgpu::BindingResource<'a>);

/// A stage running `entry_point` of `module` with group 0 holding
/// `bindings` alone.
pub(crate) fn stage(
    device: &wgpu::Device,
    module: &wgpu::ShaderModule,
    entry_point: &str,
    bindings: Vec<StageBinding<'_>>,
    workgroups: [u32; 3],
) -> Stage {
    let layout_entries: Vec<wgpu::BindGroupLayoutEntry> = bindings
        .iter()
        .map(|(binding, ty, _)| wgpu::BindGroupLayoutEntry {
            binding: *binding,
            visibility: wgpu::ShaderStages::COMPUTE,
            ty: *ty,
            count: None,
        })
        .collect();
    let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some(entry_point),
        entries: &layout_entries,
    });
    let entries: Vec<wgpu::BindGroupEntry> = bindings
        .into_iter()
        .map(|(binding, _, resource)| wgpu::BindGroupEntry { binding, resource })
        .collect();
    let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some(entry_point),
        layout: &layout,
        entries: &entries,
    });
    let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some(entry_point),
        bind_group_layouts: &[Some(&layout)],
        immediate_size: 0,
    });
    let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
        label: Some(entry_point),
        layout: Some(&pipeline_layout),
        module,
        entry_point: Some(entry_point),
        compilation_options: wgpu::PipelineCompilationOptions::default(),
        cache: None,
    });
    Stage {
        pipeline,
        bind_group,
        workgroups,
    }
}

pub(crate) const UNIFORM: wgpu::BindingType = wgpu::BindingType::Buffer {
    ty: wgpu::BufferBindingType::Uniform,
    has_dynamic_offset: false,
    min_binding_size: None,
};
pub(crate) const STORAGE: wgpu::BindingType = wgpu::BindingType::Buffer {
    ty: wgpu::BufferBindingType::Storage { read_only: false },
    has_dynamic_offset: false,
    min_binding_size: None,
};
pub(crate) const READ_ONLY_STORAGE: wgpu::BindingType = wgpu::BindingType::Buffer {
    ty: wgpu::BufferBindingType::Storage { read_only: true },
    has_dynamic_offset: false,
    min_binding_size: None,
};
pub(crate) const SAMPLER: wgpu::BindingType =
    wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering);

pub(crate) const fn sampled(dimension: wgpu::TextureViewDimension) -> wgpu::BindingType {
    wgpu::BindingType::Texture {
        sample_type: wgpu::TextureSampleType::Float { filterable: true },
        view_dimension: dimension,
        multisampled: false,
    }
}

pub(crate) const fn written(dimension: wgpu::TextureViewDimension) -> wgpu::BindingType {
    wgpu::BindingType::StorageTexture {
        access: wgpu::StorageTextureAccess::WriteOnly,
        format: SKY_FORMAT,
        view_dimension: dimension,
    }
}

pub(crate) const D2: wgpu::TextureViewDimension = wgpu::TextureViewDimension::D2;
pub(crate) const D3: wgpu::TextureViewDimension = wgpu::TextureViewDimension::D3;

/// A sky table of `size`, 3D if `dimension` is, in `SKY_FORMAT`.
pub(crate) fn table(
    device: &wgpu::Device,
    memory: &GpuMemory,
    label: &str,
    size: [u32; 3],
    dimension: wgpu::TextureViewDimension,
) -> (Counted<wgpu::Texture>, wgpu::TextureView) {
    let texture = memory.create_texture(
        device,
        GpuMemoryKind::SceneAndPassBuffers,
        &wgpu::TextureDescriptor {
            label: Some(label),
            size: wgpu::Extent3d {
                width: size[0],
                height: size[1],
                depth_or_array_layers: size[2],
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: if dimension == D3 {
                wgpu::TextureDimension::D3
            } else {
                wgpu::TextureDimension::D2
            },
            format: SKY_FORMAT,
            usage: wgpu::TextureUsages::STORAGE_BINDING | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        },
    );
    let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
    (texture, view)
}

/// The sky's tables, the stages that fill them each frame, and what the lit
/// pass and the Probe update read of them.
pub struct SkyPass {
    switches: SkySwitches,
    uniform: Counted<wgpu::Buffer>,
    _transmittance: Counted<wgpu::Texture>,
    transmittance_view: wgpu::TextureView,
    _multiple_scattering: Counted<wgpu::Texture>,
    _sky_view: Counted<wgpu::Texture>,
    sky_view_view: wgpu::TextureView,
    _aerial_perspective: Counted<wgpu::Texture>,
    aerial_perspective_view: wgpu::TextureView,
    /// The sky's irradiance at the ground, then the sun's illuminance there.
    lighting: Counted<wgpu::Buffer>,
    sampler: wgpu::Sampler,
    /// The frame's stages, in order.
    stages: Vec<(&'static str, Stage)>,
    bruneton: Option<BrunetonTables>,
    prague: Option<PragueSky>,
    /// A 1³ stand-in for Bruneton's scattering table where it is absent.
    _no_scattering: Counted<wgpu::Texture>,
    no_scattering_view: wgpu::TextureView,
    /// Whether the frame has a sun, its first light, for the sky to light.
    has_sun: bool,
}

impl SkyPass {
    pub fn new(device: &wgpu::Device, memory: &GpuMemory, switches: SkySwitches) -> SkyPass {
        let on = switches.model.is_some();
        let sized = |size: [u32; 3]| if on { size } else { [1, 1, 1] };
        let [transmittance_width, transmittance_height] = TRANSMITTANCE_SIZE;
        let [scattering_width, scattering_height] = MULTIPLE_SCATTERING_SIZE;
        let [view_width, view_height] = SKY_VIEW_SIZE;
        let (transmittance, transmittance_view) = table(
            device,
            memory,
            "Sky Transmittance",
            sized([transmittance_width, transmittance_height, 1]),
            D2,
        );
        let (multiple_scattering, multiple_scattering_view) = table(
            device,
            memory,
            "Sky Multiple Scattering",
            sized([scattering_width, scattering_height, 1]),
            D2,
        );
        let (sky_view, sky_view_view) = table(
            device,
            memory,
            "Sky View",
            sized([view_width, view_height, 1]),
            D2,
        );
        let (aerial_perspective, aerial_perspective_view) = table(
            device,
            memory,
            "Aerial Perspective",
            sized(AERIAL_PERSPECTIVE_SIZE),
            D3,
        );
        let (no_scattering, no_scattering_view) =
            table(device, memory, "No Bruneton Scattering", [1, 1, 1], D3);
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
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..wgpu::SamplerDescriptor::default()
        });
        let bruneton = (switches.model == Some(SkyModel::Bruneton))
            .then(|| BrunetonTables::new(device, memory, &uniform, &transmittance_view, &sampler));
        let prague = (switches.model == Some(SkyModel::Prague))
            .then(|| PragueSky::new(device, memory, &uniform, &sky_view_view));
        let mut stages = Vec::new();
        if on {
            let module = device.create_shader_module(shaders::SKY_TABLES.descriptor());
            let uniform_binding = || (0, UNIFORM, uniform.as_entire_binding());
            let sampler_binding = || (1, SAMPLER, wgpu::BindingResource::Sampler(&sampler));
            let view = wgpu::BindingResource::TextureView;
            let transmittance_read = || (2, sampled(D2), view(&transmittance_view));
            let multiple_scattering_read = || (3, sampled(D2), view(&multiple_scattering_view));
            if switches.hillaire_tables() {
                stages.push((
                    SKY_TRANSMITTANCE_PASS,
                    stage(
                        device,
                        &module,
                        "build_transmittance",
                        vec![
                            uniform_binding(),
                            (5, written(D2), view(&transmittance_view)),
                        ],
                        [
                            transmittance_width.div_ceil(8),
                            transmittance_height.div_ceil(8),
                            1,
                        ],
                    ),
                ));
                stages.push((
                    SKY_MULTIPLE_SCATTERING_PASS,
                    stage(
                        device,
                        &module,
                        "build_multiple_scattering",
                        vec![
                            uniform_binding(),
                            sampler_binding(),
                            transmittance_read(),
                            // Never read with the isotropic phase this table
                            // takes, but named by the integration it shares.
                            (3, sampled(D2), view(&transmittance_view)),
                            (6, written(D2), view(&multiple_scattering_view)),
                        ],
                        [scattering_width, scattering_height, 1],
                    ),
                ));
            }
            match switches.model {
                Some(SkyModel::Hillaire) => stages.push((
                    SKY_VIEW_PASS,
                    stage(
                        device,
                        &module,
                        "build_sky_view",
                        vec![
                            uniform_binding(),
                            sampler_binding(),
                            transmittance_read(),
                            multiple_scattering_read(),
                            (7, written(D2), view(&sky_view_view)),
                        ],
                        [view_width.div_ceil(8), view_height.div_ceil(8), 1],
                    ),
                )),
                Some(SkyModel::Bruneton) => {
                    if let Some(bruneton) = &bruneton {
                        stages.push((
                            SKY_VIEW_PASS,
                            bruneton.sky_view_stage(device, &sky_view_view),
                        ));
                    }
                }
                Some(SkyModel::Prague) => {
                    if let Some(prague) = &prague {
                        stages.push((SKY_VIEW_PASS, prague.sky_view_stage(device)));
                    }
                }
                None => {}
            }
            let [volume_width, volume_height, volume_depth] = AERIAL_PERSPECTIVE_SIZE;
            if switches.hillaire_tables() {
                stages.push((
                    SKY_AERIAL_PERSPECTIVE_PASS,
                    stage(
                        device,
                        &module,
                        "build_aerial_perspective",
                        vec![
                            uniform_binding(),
                            sampler_binding(),
                            transmittance_read(),
                            multiple_scattering_read(),
                            (8, written(D3), view(&aerial_perspective_view)),
                        ],
                        [
                            volume_width.div_ceil(8),
                            volume_height.div_ceil(8),
                            volume_depth,
                        ],
                    ),
                ));
            } else if let Some(bruneton) = &bruneton {
                stages.push((
                    SKY_AERIAL_PERSPECTIVE_PASS,
                    bruneton.aerial_perspective_stage(device, &aerial_perspective_view),
                ));
            }
            stages.push((
                SKY_LIGHTING_PASS,
                stage(
                    device,
                    &module,
                    "build_sky_lighting",
                    vec![
                        uniform_binding(),
                        sampler_binding(),
                        transmittance_read(),
                        (4, sampled(D2), view(&sky_view_view)),
                        (9, STORAGE, lighting.as_entire_binding()),
                    ],
                    [1, 1, 1],
                ),
            ));
        }
        SkyPass {
            switches,
            uniform,
            _transmittance: transmittance,
            transmittance_view,
            _multiple_scattering: multiple_scattering,
            _sky_view: sky_view,
            sky_view_view,
            _aerial_perspective: aerial_perspective,
            aerial_perspective_view,
            lighting,
            sampler,
            stages,
            bruneton,
            prague,
            _no_scattering: no_scattering,
            no_scattering_view,
            has_sun: false,
        }
    }

    pub fn switches(&self) -> SkySwitches {
        self.switches
    }

    pub fn uniform(&self) -> &wgpu::Buffer {
        &self.uniform
    }

    pub fn sky_view(&self) -> &wgpu::TextureView {
        &self.sky_view_view
    }

    pub fn transmittance(&self) -> &wgpu::TextureView {
        &self.transmittance_view
    }

    pub fn aerial_perspective(&self) -> &wgpu::TextureView {
        &self.aerial_perspective_view
    }

    /// Bruneton's scattering table, or a stand-in.
    pub fn scattering(&self) -> &wgpu::TextureView {
        self.bruneton
            .as_ref()
            .map_or(&self.no_scattering_view, BrunetonTables::scattering)
    }

    pub fn sampler(&self) -> &wgpu::Sampler {
        &self.sampler
    }

    /// The frame's uniform: its camera and its first directional light's
    /// direction, as the sun's, on a target of `size`; none without a sky
    /// model or a directional light.
    pub fn frame_uniform(
        &mut self,
        queue: &wgpu::Queue,
        camera: &CameraUniform,
        light: &LightUniform,
        lights: &[LightData],
        size: [u32; 2],
    ) -> Option<SkyUniform> {
        self.has_sun = false;
        self.switches.model?;
        let sun = lights
            .first()
            .filter(|_| light.directional_light_count > 0)?;
        self.has_sun = true;
        let toward_sun = -glam::Vec3::from_array(sun.offset).normalize();
        let view_projection = glam::Mat4::from_cols_array_2d(&camera.view_proj);
        let altitude_metres = f64::from(camera.anchor[1])
            * crate::render::instance::ANCHOR_CELL_SIZE
            + f64::from(camera.offset[1]);
        let solid_angle = 2.0 * std::f32::consts::PI * (1.0 - SUN_ANGULAR_RADIUS.cos());
        let sun_at_ground = self
            .prague
            .as_ref()
            .map(|prague| prague.sun_at_ground(toward_sun));
        if let Some(prague) = &mut self.prague {
            prague.update(queue, toward_sun);
        }
        let bruneton_whole = self.bruneton.as_ref().is_some_and(BrunetonTables::whole);
        let uniform = SkyUniform {
            inverse_view_projection: view_projection.inverse().to_cols_array_2d(),
            sun_direction: toward_sun.extend(SUN_ANGULAR_RADIUS.cos()).to_array(),
            sun_illuminance: [
                TOP_OF_ATMOSPHERE_ILLUMINANCE,
                TOP_OF_ATMOSPHERE_ILLUMINANCE,
                TOP_OF_ATMOSPHERE_ILLUMINANCE,
                solid_angle,
            ],
            camera: [
                (altitude_metres / 1000.0) as f32,
                AERIAL_PERSPECTIVE_RANGE_KM,
                camera.exposure,
                0.0,
            ],
            viewport: [size[0] as f32, size[1] as f32, 0.0, 0.0],
            flags: [
                self.switches.model_flag(),
                u32::from(self.switches.probes),
                u32::from(sun_at_ground.is_some()),
                u32::from(bruneton_whole),
            ],
            sun_at_ground: sun_at_ground.map_or([0.0; 4], |sun| sun.extend(0.0).to_array()),
        };
        Some(uniform)
    }

    /// Records the frame's slice of Bruneton's rebuild, if one runs, then its
    /// stages, timed into `timestamps`, then copies the sky's irradiance
    /// into `light`'s ambient and the sun's illuminance at the ground into
    /// the first light of `lights`.
    pub fn record(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        timestamps: &mut Option<FrameTimestamps<'_>>,
        light: &wgpu::Buffer,
        lights: &wgpu::Buffer,
    ) {
        if !self.has_sun {
            return;
        }
        if let Some(bruneton) = &mut self.bruneton {
            bruneton.record_rebuild(encoder, timestamps, self.switches.rebuild);
        }
        for &(name, ref stage) in &self.stages {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some(name),
                timestamp_writes: timestamps
                    .as_mut()
                    .map(|timestamps| timestamps.pass(name).compute()),
            });
            stage.record(&mut pass);
        }
        let vec4 = size_of::<[f32; 4]>() as u64;
        encoder.copy_buffer_to_buffer(&self.lighting, 0, light, 0, vec4);
        let intensity_offset = std::mem::offset_of!(LightData, intensity) as u64;
        encoder.copy_buffer_to_buffer(
            &self.lighting,
            vec4,
            lights,
            intensity_offset,
            size_of::<[f32; 3]>() as u64,
        );
    }
}
