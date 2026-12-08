//! A prototype of three sky models, never merged: small tables rebuilt
//! every frame, precomputed tables, and a fitted model's baked table. Each
//! draws the sky behind the lit pass, fills the volume the lit pass reads
//! aerial perspective from, and fills the sky-view table Probe rays that
//! miss read. `PRAXIS_SKY` picks the model (`s1`, `s2`, `s3`); unset, the
//! engine binds and draws nothing of it.

mod atmosphere;
mod bruneton;

use std::path::PathBuf;
use std::sync::OnceLock;

use glam::{DVec3, Vec3};

use crate::render::FrameData;
use crate::render::instance::ANCHOR_CELL_SIZE;
use crate::render::targets::{self, LUMINANCE_COEFFICIENTS};
use crate::stats::{Counted, GpuMemory, GpuMemoryKind};

/// The sun's illuminance above the atmosphere, in lux.
const SUN_ILLUMINANCE_LUX: f64 = 128_000.0;

/// The sun's colour above the atmosphere, of relative luminance 1: what
/// Blender's Sky Texture gives its sun disc at 100 km.
const SUN_COLOUR: DVec3 = DVec3::new(1.0763, 0.9873, 0.9010);

const TRANSMITTANCE_SIZE: [u32; 2] = [256, 64];
const MULTIPLE_SCATTERING_SIZE: [u32; 2] = [32, 32];
const SKY_VIEW_SIZE: [u32; 2] = [200, 100];
const AERIAL_SIZE: u32 = 32;
/// How far the aerial perspective volume reaches: `world`'s View distance.
const AERIAL_RANGE_KM: f64 = 2.0;
const TABLE_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;

/// The steps the precomputed tables' transmittance integrates over, against
/// the small tables' 40.
const PRECOMPUTED_TRANSMITTANCE_STEPS: f64 = 500.0;
const SMALL_TRANSMITTANCE_STEPS: f64 = 40.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SkyModel {
    Hillaire,
    Bruneton,
    Fitted,
}

/// What the environment asks of the sky: `PRAXIS_SKY` the model,
/// `PRAXIS_SKY_SUN_ELEVATION` the sun's elevation in degrees at the scene's
/// own azimuth, `PRAXIS_SKY_EV100` the exposure, `PRAXIS_SKY_PARTS` which of
/// `draw`, `aerial` and `miss` read the tables, all three by default, and
/// `PRAXIS_SKY_TABLE` the fitted model's baked table.
#[derive(Debug)]
pub struct SkyConfig {
    pub model: SkyModel,
    sun_elevation_degrees: Option<f64>,
    pub ev100: Option<f32>,
    draws: bool,
    aerial_perspective: bool,
    probe_miss: bool,
    fitted_table: Option<PathBuf>,
}

pub fn config() -> Option<&'static SkyConfig> {
    static CONFIG: OnceLock<Option<SkyConfig>> = OnceLock::new();
    CONFIG
        .get_or_init(|| {
            let model = match std::env::var("PRAXIS_SKY").ok()?.as_str() {
                "s1" => SkyModel::Hillaire,
                "s2" => SkyModel::Bruneton,
                "s3" => SkyModel::Fitted,
                other => panic!("PRAXIS_SKY is s1, s2 or s3, not `{other}`"),
            };
            let number = |name: &str| {
                std::env::var(name).ok().map(|value| {
                    value
                        .parse::<f64>()
                        .unwrap_or_else(|_| panic!("{name} is a number, not `{value}`"))
                })
            };
            let parts = std::env::var("PRAXIS_SKY_PARTS")
                .unwrap_or_else(|_| "draw,aerial,miss".to_string());
            let has = |part: &str| parts.split(',').any(|named| named == part);
            Some(SkyConfig {
                model,
                sun_elevation_degrees: number("PRAXIS_SKY_SUN_ELEVATION"),
                ev100: number("PRAXIS_SKY_EV100").map(|ev100| ev100 as f32),
                draws: has("draw"),
                aerial_perspective: has("aerial"),
                probe_miss: has("miss"),
                fitted_table: std::env::var_os("PRAXIS_SKY_TABLE").map(PathBuf::from),
            })
        })
        .as_ref()
}

/// What the sky gives a scene's lights.
pub struct SkyLighting {
    /// The direction the sun shines along.
    pub sun_travel_direction: Vec3,
    /// The sun's illuminance at the ground, facing it, in lux.
    pub sun_illuminance: Vec3,
    /// The sky's illuminance on level ground, in lux.
    pub sky_illuminance: Vec3,
}

/// The sky's lighting for a scene whose own sun shines along
/// `scene_travel_direction`, with a sky model on. The first scene asked for
/// is the process's.
static LIGHTING: OnceLock<SkyLighting> = OnceLock::new();

pub fn lighting(scene_travel_direction: Vec3) -> Option<&'static SkyLighting> {
    let config = config()?;
    Some(LIGHTING.get_or_init(|| {
        let toward_scene_sun = -scene_travel_direction.as_dvec3().normalize();
        let toward_sun = match config.sun_elevation_degrees {
            Some(degrees) => {
                let horizontal =
                    DVec3::new(toward_scene_sun.x, 0.0, toward_scene_sun.z).normalize();
                let (sine, cosine) = degrees.to_radians().sin_cos();
                horizontal * cosine + DVec3::Y * sine
            }
            None => toward_scene_sun,
        };
        let radius = atmosphere::GROUND_RADIUS_KM + 0.001;
        let disc_above_horizon = ((toward_sun.y + atmosphere::SUN_ANGULAR_RADIUS)
            / (2.0 * atmosphere::SUN_ANGULAR_RADIUS))
            .clamp(0.0, 1.0);
        let top_illuminance = SUN_COLOUR * SUN_ILLUMINANCE_LUX;
        let sun_illuminance = top_illuminance
            * atmosphere::sun_transmittance(radius, toward_sun.y.max(0.0))
            * disc_above_horizon;
        let sky_illuminance = top_illuminance * atmosphere::sky_illuminance(radius, toward_sun);
        let (sun_illuminance, sky_illuminance) =
            fitted_lighting(config).unwrap_or((sun_illuminance, sky_illuminance));
        tracing::info!(
            sun_elevation_degrees = toward_sun.y.asin().to_degrees(),
            %sun_illuminance,
            %sky_illuminance,
            "sky lighting"
        );
        SkyLighting {
            sun_travel_direction: (-toward_sun).as_vec3(),
            sun_illuminance: sun_illuminance.as_vec3(),
            sky_illuminance: sky_illuminance.as_vec3(),
        }
    }))
}

/// The fitted model's sun and sky illuminance, in lux, from the file its
/// bake writes beside its table, where there is one.
fn fitted_lighting(config: &SkyConfig) -> Option<(DVec3, DVec3)> {
    let path = config.fitted_table.as_ref()?.with_extension("lighting");
    let text = std::fs::read_to_string(&path).ok()?;
    let values: Vec<f64> = text
        .split_whitespace()
        .map(|value| {
            value
                .parse()
                .unwrap_or_else(|error| panic!("{}: {error}", path.display()))
        })
        .collect();
    let [sun_red, sun_green, sun_blue, sky_red, sky_green, sky_blue] = values[..] else {
        panic!("{}: not six numbers", path.display());
    };
    Some((
        DVec3::new(sun_red, sun_green, sun_blue) * SUN_ILLUMINANCE_LUX,
        DVec3::new(sky_red, sky_green, sky_blue) * SUN_ILLUMINANCE_LUX,
    ))
}

const SKY_UNIFORM_WGSL: &str = "struct SkyUniform {
    clip_to_direction: mat4x4<f32>,
    sun_direction: vec3<f32>,
    camera_radius_km: f32,
    exposed_sun_illuminance: vec3<f32>,
}
";

/// What turns a pixel into the direction it looks along, the direction
/// toward the sun, the camera's distance from the planet's centre, and the
/// sun's illuminance above the atmosphere, exposed as the lit pass exposes.
#[repr(C)]
#[derive(Copy, Clone, bytemuck::Pod, bytemuck::Zeroable)]
struct SkyUniform {
    clip_to_direction: [[f32; 4]; 4],
    sun_direction: [f32; 3],
    camera_radius_km: f32,
    exposed_sun_illuminance: [f32; 3],
    _pad: f32,
}

fn wgsl_constants() -> String {
    let vector = |value: DVec3| format!("vec3<f32>({:?}, {:?}, {:?})", value.x, value.y, value.z);
    let size = |[width, height]: [u32; 2]| format!("vec2<u32>({width}u, {height}u)");
    [
        "const SKY_PI: f32 = 3.14159265;".to_string(),
        format!(
            "const GROUND_RADIUS_KM: f32 = {:?};",
            atmosphere::GROUND_RADIUS_KM
        ),
        format!(
            "const TOP_RADIUS_KM: f32 = {:?};",
            atmosphere::TOP_RADIUS_KM
        ),
        format!(
            "const RAYLEIGH_SCATTERING: vec3<f32> = {};",
            vector(atmosphere::RAYLEIGH_SCATTERING_PER_KM)
        ),
        format!(
            "const RAYLEIGH_SCALE_HEIGHT_KM: f32 = {:?};",
            atmosphere::RAYLEIGH_SCALE_HEIGHT_KM
        ),
        format!(
            "const MIE_SCATTERING: f32 = {:?};",
            atmosphere::MIE_SCATTERING_PER_KM
        ),
        format!(
            "const MIE_EXTINCTION: f32 = {:?};",
            atmosphere::MIE_EXTINCTION_PER_KM
        ),
        format!(
            "const MIE_SCALE_HEIGHT_KM: f32 = {:?};",
            atmosphere::MIE_SCALE_HEIGHT_KM
        ),
        format!(
            "const MIE_ASYMMETRY: f32 = {:?};",
            atmosphere::MIE_ASYMMETRY
        ),
        format!(
            "const OZONE_ABSORPTION: vec3<f32> = {};",
            vector(atmosphere::OZONE_ABSORPTION_PER_KM)
        ),
        format!(
            "const OZONE_CENTRE_KM: f32 = {:?};",
            atmosphere::OZONE_CENTRE_KM
        ),
        format!(
            "const OZONE_HALF_WIDTH_KM: f32 = {:?};",
            atmosphere::OZONE_HALF_WIDTH_KM
        ),
        format!(
            "const GROUND_ALBEDO: f32 = {:?};",
            atmosphere::GROUND_ALBEDO
        ),
        format!(
            "const SUN_ANGULAR_RADIUS: f32 = {:?};",
            atmosphere::SUN_ANGULAR_RADIUS
        ),
        format!(
            "const TRANSMITTANCE_SIZE: vec2<u32> = {};",
            size(TRANSMITTANCE_SIZE)
        ),
        format!(
            "const MULTIPLE_SCATTERING_SIZE: vec2<u32> = {};",
            size(MULTIPLE_SCATTERING_SIZE)
        ),
        format!("const SKY_VIEW_SIZE: vec2<u32> = {};", size(SKY_VIEW_SIZE)),
        format!("const AERIAL_SIZE: u32 = {AERIAL_SIZE}u;"),
        format!("const AERIAL_RANGE_KM: f32 = {AERIAL_RANGE_KM:?};"),
        format!(
            "const SKY_LUMINANCE_COEFFICIENTS: vec3<f32> = vec3<f32>({:?}, {:?}, {:?});",
            LUMINANCE_COEFFICIENTS[0], LUMINANCE_COEFFICIENTS[1], LUMINANCE_COEFFICIENTS[2]
        ),
        String::new(),
    ]
    .join("\n")
}

/// What the module named `module` gains after its parts: the lit pass's
/// aerial perspective, the Probe trace's miss, each reading the sky's tables
/// only with its part on.
pub fn appended_wgsl(module: &str) -> String {
    let config = config();
    match module {
        "main" | "main_with_probes" => {
            if config.is_some_and(|config| config.aerial_perspective) {
                wgsl_constants() + include_str!("aerial_lookup.wgsl")
            } else {
                "fn aerial_perspective(exposed: vec3<f32>, camera_relative_position: vec3<f32>) -> vec3<f32> {
    return exposed;
}
"
                .to_string()
            }
        }
        "probe_trace" => {
            if config.is_some_and(|config| config.probe_miss) {
                wgsl_constants()
                    + SKY_UNIFORM_WGSL
                    + include_str!("atmosphere.wgsl")
                    + include_str!("miss_lookup.wgsl")
            } else {
                SKY_UNIFORM_WGSL.to_string()
                    + "fn sky_miss_luminance(direction: vec3<f32>) -> vec3<f32> {
    return light.ambient_illuminance.rgb / PI;
}
"
            }
        }
        _ => String::new(),
    }
}

struct Table {
    _texture: Counted<wgpu::Texture>,
    view: wgpu::TextureView,
}

fn table(device: &wgpu::Device, memory: &GpuMemory, label: &str, size: [u32; 3]) -> Table {
    let [width, height, depth] = size;
    let texture = memory.create_texture(
        device,
        GpuMemoryKind::RenderTargets,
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
            usage: wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::STORAGE_BINDING
                | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
            texture_binding_view_dimension: None,
        },
    );
    let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
    Table {
        _texture: texture,
        view,
    }
}

fn module(device: &wgpu::Device, label: &str, source: &str) -> wgpu::ShaderModule {
    let source = wgsl_constants() + SKY_UNIFORM_WGSL + include_str!("atmosphere.wgsl") + source;
    device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some(label),
        source: wgpu::ShaderSource::Wgsl(source.into()),
    })
}

/// A compute dispatch over a table, with the bind group its entry point
/// reads.
struct Build {
    entry_point: String,
    pipeline: wgpu::ComputePipeline,
    bind_group: wgpu::BindGroup,
    workgroups: [u32; 3],
}

impl Build {
    fn new(
        device: &wgpu::Device,
        module: &wgpu::ShaderModule,
        entry_point: &str,
        constants: &[(&str, f64)],
        workgroups: [u32; 3],
        resources: &[(u32, wgpu::BindingResource<'_>)],
    ) -> Build {
        let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some(entry_point),
            layout: None,
            module,
            entry_point: Some(entry_point),
            compilation_options: wgpu::PipelineCompilationOptions {
                constants,
                ..wgpu::PipelineCompilationOptions::default()
            },
            cache: None,
        });
        let bind_group = bind_group(device, &pipeline.get_bind_group_layout(0), resources);
        Build {
            entry_point: entry_point.to_string(),
            pipeline,
            bind_group,
            workgroups,
        }
    }

    fn record(&self, pass: &mut wgpu::ComputePass<'_>) {
        let [across, down, deep] = self.workgroups;
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &self.bind_group, &[]);
        pass.dispatch_workgroups(across, down, deep);
    }
}

fn view(view: &wgpu::TextureView) -> wgpu::BindingResource<'_> {
    wgpu::BindingResource::TextureView(view)
}

fn bind_group(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    resources: &[(u32, wgpu::BindingResource<'_>)],
) -> wgpu::BindGroup {
    let entries: Vec<wgpu::BindGroupEntry<'_>> = resources
        .iter()
        .map(|(binding, resource)| wgpu::BindGroupEntry {
            binding: *binding,
            resource: resource.clone(),
        })
        .collect();
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: None,
        layout,
        entries: &entries,
    })
}

/// The sky's tables, the dispatches that fill them each frame, and the draw
/// that lays the sky behind the lit pass.
pub struct SkyPass {
    config: &'static SkyConfig,
    uniform: Counted<wgpu::Buffer>,
    sampler: wgpu::Sampler,
    sky_view: Table,
    aerial: Table,
    _tables: Vec<Table>,
    builds: Vec<Build>,
    draw_pipeline: wgpu::RenderPipeline,
    draw_bind_group: wgpu::BindGroup,
}

impl SkyPass {
    /// The pass, with a sky model on. The precomputed tables are filled
    /// here, before any frame.
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue, memory: &GpuMemory) -> Option<SkyPass> {
        let config = config()?;
        let uniform = memory.create_buffer(
            device,
            GpuMemoryKind::SceneAndPassBuffers,
            &wgpu::BufferDescriptor {
                label: Some("Sky Uniform"),
                size: size_of::<SkyUniform>() as wgpu::BufferAddress,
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
        let [transmittance_width, transmittance_height] = TRANSMITTANCE_SIZE;
        let [sky_view_width, sky_view_height] = SKY_VIEW_SIZE;
        let transmittance = table(
            device,
            memory,
            "Sky Transmittance",
            [transmittance_width, transmittance_height, 1],
        );
        let sky_view = table(
            device,
            memory,
            "Sky View",
            [sky_view_width, sky_view_height, 1],
        );
        let aerial = table(device, memory, "Sky Aerial", [AERIAL_SIZE; 3]);
        let filtered = wgpu::BindingResource::Sampler(&sampler);
        let tables_module = module(device, "sky_tables", include_str!("tables.wgsl"));
        let draw_module = module(device, "sky_draw", include_str!("draw.wgsl"));
        let transmittance_steps = match config.model {
            SkyModel::Bruneton => PRECOMPUTED_TRANSMITTANCE_STEPS,
            SkyModel::Hillaire | SkyModel::Fitted => SMALL_TRANSMITTANCE_STEPS,
        };
        let transmittance_build = Build::new(
            device,
            &tables_module,
            "build_transmittance",
            &[("TRANSMITTANCE_STEPS", transmittance_steps)],
            [transmittance_width / 8, transmittance_height / 8, 1],
            &[(4, view(&transmittance.view))],
        );
        let sky_view_workgroups = [sky_view_width.div_ceil(8), sky_view_height.div_ceil(8), 1];
        let aerial_workgroups = [AERIAL_SIZE / 4; 3];
        let draw = |fragment_module: &wgpu::ShaderModule,
                    fragment_entry_point: &str,
                    resources: &[(u32, wgpu::BindingResource<'_>)]| {
            let draw_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("Sky Pipeline"),
                layout: None,
                vertex: wgpu::VertexState {
                    module: &draw_module,
                    entry_point: Some("vs_sky"),
                    buffers: &[],
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                },
                fragment: Some(wgpu::FragmentState {
                    module: fragment_module,
                    entry_point: Some(fragment_entry_point),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: targets::HDR_FORMAT,
                        blend: Some(wgpu::BlendState::REPLACE),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                }),
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: Some(targets::depth_equal_state()),
                multisample: wgpu::MultisampleState {
                    count: targets::SAMPLE_COUNT,
                    mask: !0,
                    alpha_to_coverage_enabled: false,
                },
                multiview_mask: None,
                cache: None,
            });
            let draw_bind_group =
                bind_group(device, &draw_pipeline.get_bind_group_layout(0), resources);
            (draw_pipeline, draw_bind_group)
        };
        let mut tables = Vec::new();
        let bruneton_module;
        let builds;
        let drawn;
        if config.model == SkyModel::Bruneton {
            bruneton_module = module(device, "sky_bruneton", include_str!("bruneton.wgsl"));
            let scattering = bruneton::precompute(
                device,
                queue,
                memory,
                &bruneton_module,
                &sampler,
                &transmittance,
                &transmittance_build,
            );
            builds = vec![
                Build::new(
                    device,
                    &bruneton_module,
                    "fill_sky_view",
                    &[],
                    sky_view_workgroups,
                    &[
                        (0, uniform.as_entire_binding()),
                        (1, filtered.clone()),
                        (8, view(&scattering.view)),
                        (16, view(&sky_view.view)),
                    ],
                ),
                Build::new(
                    device,
                    &bruneton_module,
                    "fill_aerial",
                    &[],
                    aerial_workgroups,
                    &[
                        (0, uniform.as_entire_binding()),
                        (1, filtered.clone()),
                        (2, view(&transmittance.view)),
                        (8, view(&scattering.view)),
                        (17, view(&aerial.view)),
                    ],
                ),
            ];
            drawn = draw(
                &bruneton_module,
                "fs_sky_bruneton",
                &[
                    (0, uniform.as_entire_binding()),
                    (1, filtered.clone()),
                    (8, view(&scattering.view)),
                ],
            );
            tables.push(scattering);
        } else {
            let [multiple_width, multiple_height] = MULTIPLE_SCATTERING_SIZE;
            let multiple_scattering = table(
                device,
                memory,
                "Sky Multiple Scattering",
                [multiple_width, multiple_height, 1],
            );
            let multiple_scattering_build = Build::new(
                device,
                &tables_module,
                "build_multiple_scattering",
                &[],
                [multiple_width / 8, multiple_height / 8, 1],
                &[
                    (1, filtered.clone()),
                    (2, view(&transmittance.view)),
                    (5, view(&multiple_scattering.view)),
                ],
            );
            let sky_view_build = if config.model == SkyModel::Fitted {
                let fitted = fitted_table(device, queue, memory, config);
                let build = Build::new(
                    device,
                    &tables_module,
                    "build_sky_view_fitted",
                    &[],
                    sky_view_workgroups,
                    &[
                        (0, uniform.as_entire_binding()),
                        (6, view(&sky_view.view)),
                        (8, view(&fitted.view)),
                    ],
                );
                tables.push(fitted);
                build
            } else {
                Build::new(
                    device,
                    &tables_module,
                    "build_sky_view",
                    &[],
                    sky_view_workgroups,
                    &[
                        (0, uniform.as_entire_binding()),
                        (1, filtered.clone()),
                        (2, view(&transmittance.view)),
                        (3, view(&multiple_scattering.view)),
                        (6, view(&sky_view.view)),
                    ],
                )
            };
            let aerial_build = Build::new(
                device,
                &tables_module,
                "build_aerial",
                &[],
                aerial_workgroups,
                &[
                    (0, uniform.as_entire_binding()),
                    (1, filtered.clone()),
                    (2, view(&transmittance.view)),
                    (3, view(&multiple_scattering.view)),
                    (7, view(&aerial.view)),
                ],
            );
            builds = vec![
                transmittance_build,
                multiple_scattering_build,
                sky_view_build,
                aerial_build,
            ];
            drawn = draw(
                &draw_module,
                "fs_sky",
                &[
                    (0, uniform.as_entire_binding()),
                    (1, filtered.clone()),
                    (2, view(&sky_view.view)),
                ],
            );
            tables.push(multiple_scattering);
        }
        let (draw_pipeline, draw_bind_group) = drawn;
        tables.push(transmittance);
        let pass = SkyPass {
            config,
            uniform,
            sampler,
            sky_view,
            aerial,
            _tables: tables,
            builds,
            draw_pipeline,
            draw_bind_group,
        };
        pass.time_tables(device, queue);
        Some(pass)
    }

    /// With `PRAXIS_SKY_TIME_TABLES` a count of repeats, logs what a frame's
    /// tables cost: one submission of that many repeats, timed whole, for a
    /// camera 60 m up under a sun 30 degrees high.
    fn time_tables(&self, device: &wgpu::Device, queue: &wgpu::Queue) {
        let Some(repeats) = std::env::var("PRAXIS_SKY_TIME_TABLES").ok().map(|value| {
            value
                .parse::<u32>()
                .expect("PRAXIS_SKY_TIME_TABLES is a count")
        }) else {
            return;
        };
        let uniform = SkyUniform {
            clip_to_direction: glam::Mat4::IDENTITY.to_cols_array_2d(),
            sun_direction: [0.0, 0.5, 0.866_025_4],
            camera_radius_km: (atmosphere::GROUND_RADIUS_KM + 0.06) as f32,
            exposed_sun_illuminance: [1.0; 3],
            _pad: 0.0,
        };
        queue.write_buffer(&self.uniform, 0, bytemuck::bytes_of(&uniform));
        let submit = |builds: &[Build]| {
            let mut encoder =
                device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
            for _ in 0..repeats {
                let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor::default());
                for build in builds {
                    build.record(&mut pass);
                }
            }
            let started = std::time::Instant::now();
            queue.submit([encoder.finish()]);
            if let Err(error) = device.poll(wgpu::PollType::wait_indefinitely()) {
                tracing::error!(%error, "waiting for the sky's tables failed");
            }
            started.elapsed().as_secs_f64() * 1e6 / f64::from(repeats)
        };
        let median_of_five = |builds: &[Build]| {
            submit(builds);
            let mut rounds: Vec<f64> = (0..5).map(|_| submit(builds)).collect();
            rounds.sort_by(f64::total_cmp);
            rounds[2]
        };
        for build in &self.builds {
            tracing::info!(
                table = build.entry_point,
                microseconds = median_of_five(std::slice::from_ref(build)),
                "sky table timed"
            );
        }
        let rounds = median_of_five(&self.builds);
        let sun_dependent = &self.builds[self.builds.len() - 2..];
        tracing::info!(
            microseconds = median_of_five(sun_dependent),
            "sky tables timed, the sky view and the aerial volume alone"
        );
        tracing::info!(
            repeats,
            microseconds = rounds,
            "sky tables timed, a frame's"
        );
    }

    /// The volume and the sampler the lit pass reads aerial perspective
    /// with, with that part on.
    pub fn aerial_inputs(&self) -> Option<(&wgpu::TextureView, &wgpu::Sampler)> {
        (self.config.aerial_perspective).then_some((&self.aerial.view, &self.sampler))
    }

    /// The uniform, the sky-view table and the sampler a Probe ray that
    /// misses reads the sky with, with that part on.
    pub fn miss_inputs(&self) -> Option<(&wgpu::Buffer, &wgpu::TextureView, &wgpu::Sampler)> {
        (self.config.probe_miss).then_some((&*self.uniform, &self.sky_view.view, &self.sampler))
    }

    /// Writes `frame`'s camera, sun and exposure for the frame's tables.
    pub fn upload(&self, queue: &wgpu::Queue, frame: &FrameData) {
        let view_proj = glam::Mat4::from_cols_array_2d(&frame.camera.view_proj);
        let camera_height_metres = f64::from(frame.camera.anchor[1]) * ANCHOR_CELL_SIZE
            + f64::from(frame.camera.offset[1]);
        let camera_radius_km =
            atmosphere::GROUND_RADIUS_KM + camera_height_metres.max(1.0) / 1000.0;
        let toward_sun = LIGHTING.get().map_or(Vec3::Y, |lighting| {
            -lighting.sun_travel_direction.normalize()
        });
        let exposed_sun_illuminance =
            SUN_COLOUR * SUN_ILLUMINANCE_LUX * f64::from(frame.camera.exposure);
        let uniform = SkyUniform {
            clip_to_direction: view_proj.as_dmat4().inverse().as_mat4().to_cols_array_2d(),
            sun_direction: toward_sun.to_array(),
            camera_radius_km: camera_radius_km as f32,
            exposed_sun_illuminance: exposed_sun_illuminance.as_vec3().to_array(),
            _pad: 0.0,
        };
        queue.write_buffer(&self.uniform, 0, bytemuck::bytes_of(&uniform));
    }

    /// Records the dispatches that fill the frame's tables.
    pub fn record_tables(&self, encoder: &mut wgpu::CommandEncoder) {
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("Sky Tables"),
            timestamp_writes: None,
        });
        for build in &self.builds {
            build.record(&mut pass);
        }
    }

    /// Draws the sky into the lit pass, where no surface was drawn.
    pub fn record_draw(&self, lit_pass: &mut wgpu::RenderPass<'_>) {
        if !self.config.draws {
            return;
        }
        lit_pass.set_pipeline(&self.draw_pipeline);
        lit_pass.set_bind_group(0, &self.draw_bind_group, &[]);
        lit_pass.draw(0..3, 0..1);
    }
}

/// The fitted model's baked table: `PRAXIS_SKY_TABLE`'s file, the sky-view
/// table's texels as little-endian half floats, luminance per unit of the
/// sun's illuminance above the atmosphere.
fn fitted_table(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    memory: &GpuMemory,
    config: &SkyConfig,
) -> Table {
    let path = config
        .fitted_table
        .as_ref()
        .expect("PRAXIS_SKY=s3 reads PRAXIS_SKY_TABLE");
    let bytes = std::fs::read(path).unwrap_or_else(|error| panic!("{}: {error}", path.display()));
    let [width, height] = SKY_VIEW_SIZE;
    assert_eq!(
        bytes.len() as u32,
        width * height * 8,
        "{}: not a {width}x{height} table of four half floats a texel",
        path.display()
    );
    let fitted = table(device, memory, "Sky Fitted Table", [width, height, 1]);
    queue.write_texture(
        fitted._texture.as_image_copy(),
        &bytes,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(width * 8),
            rows_per_image: Some(height),
        },
        wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
    );
    fitted
}
