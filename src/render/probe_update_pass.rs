use crate::assets::{MaterialPool, MeshPool};
use crate::render::FrameData;
use crate::render::bind_groups::{
    PROBE_BLEND_INPUTS, PROBE_GRADIENT_INPUTS, PROBE_SCHEDULE_INPUTS, PROBE_TRACE_INPUTS,
    RAY_SCENE, compute_pipeline, pipeline_layout,
};
use crate::render::instance::anchor_and_offset;
use crate::render::interior_volumes::{
    INTERIOR_BOX_CAPACITY, INTERIOR_OPENING_CAPACITY, InteriorBox, InteriorOpeningData,
};
use crate::render::light_grid::LightGrid;
use crate::render::probes::{
    CASCADE_COUNT, CASCADE_SPACINGS_METRES, CascadePlace, Cascades, IRRADIANCE_SIDE_TEXELS,
    PROBE_COUNT,
};
use crate::render::ray_scene::RayScene;
use crate::render::readback::FrameTimestamps;
use crate::render::renderer::SharedBuffers;
use crate::render::shaders;
use crate::render::sky_pass::SkyPass;
use crate::stats::{Counted, FrameRecorder, GpuMemory, GpuMemoryKind};

/// The Probe update's Timed pass, from the start of its schedule to the end
/// of its last blend.
pub(crate) const PROBE_UPDATE_PASS: &str = "probe_update";

pub(crate) const PROBE_RAYS: u32 = 128;

/// The most borders the rays' cells can have on the sphere.
pub(crate) const PROBE_RAY_EDGES: u32 = 3 * PROBE_RAYS - 6;

/// The most edges with a weight in one irradiance texel's gradient: those
/// whose middle faces its direction.
pub(crate) const PROBE_TEXEL_EDGES: u32 = PROBE_RAY_EDGES / 2 + 8;

pub(crate) const PROBES_PER_FRAME: u32 = 2_048;

pub(crate) const PROBE_TRACE_WORKGROUP_SIZE: u32 = 64;

/// The share of what a Probe held that an update keeps, in every Cascade
/// [ref:majercik-2019-ddgi-hysteresis]: with the finest's share of the frames,
/// low enough that a room's bounces converge in 0.5 s (ADR 0020; measured:
/// `docs/performance.md`, Measurements behind the code).
pub(crate) const PROBE_HYSTERESIS_PER_UPDATE: f32 = 0.1;

/// The updates of each Cascade that end a Settled frame's hold, at least 8 of
/// each Probe not disabled in it: enough to leave `house`'s Golden frames well
/// within the Golden tolerance of where a longer one leaves them
/// (measured: `docs/performance.md`, Measurements behind the code).
pub(crate) const SETTLED_UPDATES: u32 = 64;

const PROBE_RAYS_PER_FRAME: u32 = PROBES_PER_FRAME * PROBE_RAYS;

/// Updates of a Cascade, one a frame, that update every Probe of it that is
/// not disabled, and so fill every one that enters.
const UPDATES_PER_CYCLE: u64 = PROBE_COUNT.div_ceil(PROBES_PER_FRAME) as u64;

const _: () = assert!(PROBES_PER_FRAME.is_multiple_of(PROBE_TRACE_WORKGROUP_SIZE));
const _: () = assert!(PROBE_RAYS.is_multiple_of(PROBE_TRACE_WORKGROUP_SIZE));

const SLOTS_BYTES: u64 = PROBES_PER_FRAME as u64 * size_of::<u32>() as u64;

/// A `vec4<f32>` for each texel of each slot's irradiance map, gutters left
/// out.
const TEXEL_GRADIENTS_BYTES: u64 = PROBES_PER_FRAME as u64
    * (IRRADIANCE_SIDE_TEXELS * IRRADIANCE_SIDE_TEXELS) as u64
    * size_of::<[f32; 4]>() as u64;

/// A Cascade's place, the Anchor and offset of its centre (ADR 0014), its
/// spacing, and where its textures store its lowest Probe; the
/// Probes that have been updated where they stand, from `filled_first` to
/// short of `filled_end` along each axis; the lowest Probe, in metres from the
/// camera; and the box of them the lookup reads, in Probe indices.
#[repr(C)]
#[derive(Copy, Clone, Default, bytemuck::Pod, bytemuck::Zeroable)]
pub struct ProbeCascade {
    pub anchor: [i32; 3],
    pub spacing_metres: f32,
    pub offset: [f32; 3],
    pub _pad_offset: u32,
    pub scroll: [u32; 3],
    pub _pad_scroll: u32,
    pub filled_first: [u32; 3],
    pub _pad_filled_first: u32,
    pub filled_end: [u32; 3],
    pub _pad_filled_end: u32,
    pub first_from_camera: [f32; 3],
    pub _pad_first_from_camera: u32,
    pub lookup_first: [f32; 3],
    pub _pad_lookup_first: u32,
    pub lookup_last: [f32; 3],
    pub _pad_lookup_last: u32,
}

/// The Cascade the frame updates, and the cycles of updates it had before.
#[repr(C)]
#[derive(Copy, Clone, Default, bytemuck::Pod, bytemuck::Zeroable)]
pub struct ProbeUpdateUniform {
    pub updated_cascade: u32,
    pub cycle: u32,
    /// Non-zero where the schedule gives the Probes not filled the first
    /// slots, which then take every one of them.
    pub entering_first: u32,
    /// Non-zero where the filled Probes with fewer than
    /// `PROBE_YOUNG_UPDATES` take the slots after those.
    pub young_first: u32,
}

/// What the update counts on the GPU: its hits whose fetched triangle misses
/// their point, the Probes of its Cascade it found disabled as it started, the
/// lights the Light grid's cells and its hits had no room for, and the Probes
/// of its Cascade it found moved off their grid points as it started.
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub(crate) struct ProbeUpdateCounts {
    pub(crate) hits_off_their_triangle: u32,
    pub(crate) probes_disabled: u32,
    pub(crate) light_grid_lights_overflowed: u32,
    pub(crate) hit_lights_overflowed: u32,
    pub(crate) probes_moved: u32,
}

/// The remedies for the steps Probes entering a Cascade make, each switched
/// on by its environment variable being set.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct EntrySwitches {
    /// `PRAXIS_PROBE_ENTERING_FIRST`: the schedule updates the Probes that
    /// entered by a step before any other, as Snowdrop does
    /// [ref:kuenlin-2024-snowdrop-probe-cascades].
    pub(crate) entering_first: bool,
    /// `PRAXIS_PROBE_WARM_START`: a Probe not yet filled starts from the
    /// coarser Cascade's light, which the lookup reads at the shaded point,
    /// so the lookup reads the Cascade out to its reach.
    pub(crate) warm_start: bool,
    /// `PRAXIS_PROBE_TRACKING_WINDOW`: the lookup's region stops short of the
    /// planes a driving-speed camera leaves unfilled
    /// [ref:majercik-2021-ddgi-tracking-window].
    pub(crate) tracking_window: bool,
    /// `PRAXIS_PROBE_FORWARD_PULL`: each Cascade stands ahead of the camera by
    /// the distance it covered over the Cascade's cycle of updates
    /// [ref:kuenlin-2024-snowdrop-cascade-placement].
    pub(crate) forward_pull: bool,
    /// `PRAXIS_PROBE_SPEED_WINDOW`: the tracking window, sized by the
    /// distance the camera covered over each Cascade's cycle of updates.
    pub(crate) speed_window: bool,
    /// `PRAXIS_PROBE_YOUNG_FIRST`: after the Probes not filled, those filled
    /// that have had few updates since entering go before the rest.
    pub(crate) young_first: bool,
    /// `PRAXIS_PROBE_SHARES_FOLLOW_REACH`: a Cascade's share of the frames
    /// shrinks with the part of it the speed window lets the lookup read.
    pub(crate) shares_follow_reach: bool,
    /// `PRAXIS_PROBE_SPEED_WINDOW_REGROWTH`: spacings a frame the speed
    /// window's reach grows back by, `SPEED_WINDOW_REGROWTH_SPACINGS` unset.
    pub(crate) speed_window_regrowth_spacings: f32,
    /// `PRAXIS_PROBE_CENTRE_SHIFT=x,y,z`: metres the Cascades and their lookup
    /// box stand off the camera, which still draws from where it is.
    pub(crate) probe_centre_shift: [f64; 3],
    /// `PRAXIS_PROBE_CENTRE_SHIFT_ONLY=place|lookup`: the shift moves only the
    /// Cascades or only their lookup box; unset, both.
    pub(crate) probe_centre_shift_place: bool,
    pub(crate) probe_centre_shift_lookup: bool,
    /// `PRAXIS_PROBE_SPEED_WINDOW_DEAD_ZONE`: the speed window takes off the
    /// reach only the spacings a cycle crossed past the first, unrounded.
    pub(crate) speed_window_dead_zone: bool,
    /// `PRAXIS_PROBE_FADE_IN=updates`: a Probe's weight in the lookup grows
    /// over its first updates since entering, the rest going to the next
    /// coarser Cascade; unset, zero, which leaves it whole.
    pub(crate) fade_in_updates: u32,
}

impl EntrySwitches {
    pub(crate) fn from_environment() -> EntrySwitches {
        let set = |name| std::env::var_os(name).is_some();
        EntrySwitches {
            entering_first: set("PRAXIS_PROBE_ENTERING_FIRST"),
            warm_start: set("PRAXIS_PROBE_WARM_START"),
            tracking_window: set("PRAXIS_PROBE_TRACKING_WINDOW"),
            forward_pull: set("PRAXIS_PROBE_FORWARD_PULL"),
            speed_window: set("PRAXIS_PROBE_SPEED_WINDOW"),
            young_first: set("PRAXIS_PROBE_YOUNG_FIRST"),
            shares_follow_reach: set("PRAXIS_PROBE_SHARES_FOLLOW_REACH"),
            speed_window_regrowth_spacings: std::env::var("PRAXIS_PROBE_SPEED_WINDOW_REGROWTH")
                .ok()
                .and_then(|value| value.parse().ok())
                .unwrap_or(SPEED_WINDOW_REGROWTH_SPACINGS),
            probe_centre_shift: std::env::var("PRAXIS_PROBE_CENTRE_SHIFT")
                .ok()
                .and_then(|value| {
                    let metres: Vec<f64> = value
                        .split(',')
                        .filter_map(|part| part.parse().ok())
                        .collect();
                    <[f64; 3]>::try_from(metres).ok()
                })
                .unwrap_or_default(),
            speed_window_dead_zone: set("PRAXIS_PROBE_SPEED_WINDOW_DEAD_ZONE"),
            fade_in_updates: std::env::var("PRAXIS_PROBE_FADE_IN")
                .ok()
                .and_then(|value| value.parse().ok())
                .unwrap_or(0),
            probe_centre_shift_place: std::env::var("PRAXIS_PROBE_CENTRE_SHIFT_ONLY")
                .map_or(true, |part| part == "place"),
            probe_centre_shift_lookup: std::env::var("PRAXIS_PROBE_CENTRE_SHIFT_ONLY")
                .map_or(true, |part| part == "lookup"),
        }
    }
}

/// Frames of a cycle of each Cascade's updates at `cascade_in_turn`'s shares.
const CYCLE_FRAMES: [usize; CASCADE_COUNT] = [11, 64, 128, 128];

/// Spacings the tracking window takes off the lookup's reach along X and Z:
/// the planes a camera at the stability measure's speed leaves unfilled over a cycle.
const TRACKING_WINDOW_SPACINGS: [f32; CASCADE_COUNT] = [3.0, 6.0, 4.0, 2.0];

/// Spacings a frame the speed window's reach grows back by: the lookup's
/// edge fades over `CASCADE_FADE_SPACINGS`, so a point's share moves slowly.
const SPEED_WINDOW_REGROWTH_SPACINGS: f32 = 1.0 / 16.0;

/// `target`, where it is shorter than `previous`, else `previous` grown by
/// `regrowth_spacings` up to it.
fn regrown_reach(previous: [f32; 3], target: [f32; 3], regrowth_spacings: f32) -> [f32; 3] {
    glam::Vec3::from(target)
        .min(glam::Vec3::from(previous) + regrowth_spacings)
        .to_array()
}

/// Each Cascade's share of the frames at `cascade_in_turn`'s.
const CASCADE_SHARES: [f32; CASCADE_COUNT] = [0.75, 0.125, 0.0625, 0.0625];

/// The least part of its share a Cascade the lookup reads none of keeps.
const SHARE_FLOOR: f32 = 0.125;

/// Each Cascade's share scaled by the part of its full lookup box `reaches`
/// read, down to `SHARE_FLOOR` of it.
fn weights_by_reach(reaches: [[f32; 3]; CASCADE_COUNT]) -> [f32; CASCADE_COUNT] {
    let full = glam::Vec3::from(crate::render::probes::LOOKUP_REACH_SPACINGS);
    std::array::from_fn(|cascade| {
        let read = (glam::Vec3::from(reaches[cascade]) / full).element_product();
        CASCADE_SHARES[cascade] * read.max(SHARE_FLOOR)
    })
}

/// The Cascade the frame updates: each gains its weight's part of the
/// weights' sum in `credits`, and the one with the most spends one.
fn cascade_by_credit(credits: &mut [f32; CASCADE_COUNT], weights: [f32; CASCADE_COUNT]) -> usize {
    let total: f32 = weights.iter().sum();
    for (credit, weight) in credits.iter_mut().zip(weights) {
        *credit += weight / total;
    }
    let chosen = (0..CASCADE_COUNT)
        .max_by(|&first, &second| {
            credits[first]
                .total_cmp(&credits[second])
                .then(second.cmp(&first))
        })
        .unwrap_or(0);
    credits[chosen] -= 1.0;
    chosen
}

/// The lookup's reach along each axis, in spacings of `spacing_metres`, less
/// the planes a camera that moved `travel` over a cycle left behind its updates;
/// with `dead_zone`, less the spacings it moved past the first.
fn speed_window_reach(travel: glam::DVec3, spacing_metres: f32, dead_zone: bool) -> [f32; 3] {
    let spacings = travel.abs() / f64::from(spacing_metres);
    let window = if dead_zone {
        (spacings - 1.0).max(glam::DVec3::ZERO).as_vec3()
    } else {
        spacings.ceil().as_vec3()
    };
    (glam::Vec3::from(crate::render::probes::LOOKUP_REACH_SPACINGS) - window)
        .max(glam::Vec3::ZERO)
        .to_array()
}

/// A Cascade's place in the frame and its updates so far.
#[derive(Clone, Copy)]
struct CascadeUpdates {
    place: CascadePlace,
    /// Those of the last cycle's updates, each at its update's count modulo
    /// the cycle, `None` where it filled no Probe.
    cycle_places: [Option<CascadePlace>; UPDATES_PER_CYCLE as usize],
    count: u64,
    /// With entering first, the place of its last update, which filled every
    /// Probe of it.
    filled_place: Option<CascadePlace>,
}

/// The Cascades it updates, its pipelines and the buffers its groups bind.
pub struct ProbeUpdatePass {
    cascades: Cascades,
    light_grid: LightGrid,
    schedule_pipeline: wgpu::ComputePipeline,
    trace_pipeline: wgpu::ComputePipeline,
    classify_pipeline: wgpu::ComputePipeline,
    gradient_pipeline: wgpu::ComputePipeline,
    irradiance_pipeline: wgpu::RenderPipeline,
    belonging_pipeline: wgpu::RenderPipeline,
    depth_moments_pipeline: wgpu::RenderPipeline,
    schedule_bind_group: wgpu::BindGroup,
    trace_bind_group: wgpu::BindGroup,
    gradient_bind_group: wgpu::BindGroup,
    blend_bind_group: wgpu::BindGroup,
    uniform_buffer: Counted<wgpu::Buffer>,
    cascades_buffer: Counted<wgpu::Buffer>,
    interior_boxes: Counted<wgpu::Buffer>,
    interior_openings: Counted<wgpu::Buffer>,
    /// A `ProbeUpdateCounts`, which the GPU stats read back.
    counts: Counted<wgpu::Buffer>,
    /// What each ray found, `PROBE_RAYS` per slot, counted while the groups
    /// bind it.
    #[cfg_attr(not(test), expect(dead_code))]
    rays: Counted<wgpu::Buffer>,
    /// Counted while the groups bind them.
    _buffers: [Counted<wgpu::Buffer>; 5],
    /// Each Cascade's irradiance, its gradient and depth moments.
    layer_views: [[wgpu::TextureView; 3]; CASCADE_COUNT],
    uniform: ProbeUpdateUniform,
    cascade_uniforms: [ProbeCascade; CASCADE_COUNT],
    cascade_updates: [CascadeUpdates; CASCADE_COUNT],
    /// The frame's.
    updated_cascade: usize,
    /// In a hold, each Cascade's updates since it began.
    held_updates: Option<[u32; CASCADE_COUNT]>,
    /// After a reset, the Frame data whose static Instances rays trace before
    /// an update fills a Probe.
    arrival: Option<u64>,
    /// With the `probe_update` Render switch off.
    frozen: bool,
    switches: EntrySwitches,
    /// The camera's World position on each frame outside a hold, the
    /// latest last, as far back as the longest cycle.
    camera_history: std::collections::VecDeque<glam::DVec3>,
    /// Each Cascade's lookup reach under the speed window, as it grows back.
    speed_window_reaches: [[f32; 3]; CASCADE_COUNT],
    /// Each Cascade's credit toward its next frame, as `cascade_by_credit` keeps it.
    cascade_credits: [f32; CASCADE_COUNT],
}

impl ProbeUpdatePass {
    /// The Cascades and their update, tracing the Ray scene, whose group is of
    /// `ray_scene_layout`, reading `shared`'s buffers, fetching each hit's
    /// triangle and Primitive from `mesh_pool`'s and its Material's Bounce
    /// colour from `material_pool`'s, and a miss's sky from `sky_pass`'s
    /// sky-view table; `frozen`, once every Cascade is filled, as `record`
    /// says.
    #[expect(clippy::too_many_arguments)]
    pub fn new(
        device: &wgpu::Device,
        memory: &GpuMemory,
        ray_scene_layout: &wgpu::BindGroupLayout,
        shared: &SharedBuffers,
        mesh_pool: &MeshPool,
        material_pool: &MaterialPool,
        sky_pass: &SkyPass,
        frozen: bool,
    ) -> ProbeUpdatePass {
        let cascades = Cascades::new(device, memory);
        let buffer = |label, size, usage, mapped_at_creation| {
            memory.create_buffer(
                device,
                GpuMemoryKind::Probes,
                &wgpu::BufferDescriptor {
                    label: Some(label),
                    size,
                    usage,
                    mapped_at_creation,
                },
            )
        };
        let uniform_buffer = buffer(
            "Probe Update Uniform",
            size_of::<ProbeUpdateUniform>() as u64,
            wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            false,
        );
        let cascades_buffer = buffer(
            "Probe Cascades",
            size_of::<[ProbeCascade; CASCADE_COUNT]>() as u64,
            wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            false,
        );
        let directions = probe_ray_directions();
        let ray_directions = buffer(
            "Probe Ray Directions",
            size_of_val(&directions) as u64,
            wgpu::BufferUsages::UNIFORM,
            true,
        );
        ray_directions
            .slice(..)
            .get_mapped_range_mut()
            .expect("a buffer created mapped is mapped")
            .copy_from_slice(bytemuck::cast_slice(&directions));
        ray_directions.unmap();
        let edges = probe_ray_edges(&directions);
        let ray_edges = buffer(
            "Probe Ray Edges",
            size_of_val(edges.as_slice()) as u64,
            wgpu::BufferUsages::UNIFORM,
            true,
        );
        ray_edges
            .slice(..)
            .get_mapped_range_mut()
            .expect("a buffer created mapped is mapped")
            .copy_from_slice(bytemuck::cast_slice(&edges));
        ray_edges.unmap();
        let texel_edges_table = probe_texel_edges(&edges);
        let texel_edges = buffer(
            "Probe Texel Edges",
            size_of_val(texel_edges_table.as_slice()) as u64,
            wgpu::BufferUsages::STORAGE,
            true,
        );
        texel_edges
            .slice(..)
            .get_mapped_range_mut()
            .expect("a buffer created mapped is mapped")
            .copy_from_slice(bytemuck::cast_slice(&texel_edges_table));
        texel_edges.unmap();
        let rays = buffer(
            "Probe Rays",
            u64::from(PROBE_RAYS_PER_FRAME) * size_of::<[f32; 4]>() as u64,
            wgpu::BufferUsages::STORAGE,
            false,
        );
        let texel_gradients = buffer(
            "Probe Texel Gradients",
            TEXEL_GRADIENTS_BYTES,
            wgpu::BufferUsages::STORAGE,
            false,
        );
        let interior_boxes = buffer(
            "Interior Boxes",
            INTERIOR_BOXES_BYTES,
            wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            false,
        );
        let interior_openings = buffer(
            "Interior Openings",
            INTERIOR_OPENINGS_BYTES,
            wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            false,
        );
        let schedule = buffer(
            "Probe Schedule",
            SLOTS_BYTES + size_of::<[u32; CASCADE_COUNT]>() as u64,
            wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::UNIFORM,
            false,
        );
        let slots = wgpu::BindingResource::Buffer(wgpu::BufferBinding {
            buffer: &schedule,
            offset: 0,
            size: wgpu::BufferSize::new(SLOTS_BYTES),
        });
        let counts = buffer(
            "Probe Update Counts",
            size_of::<ProbeUpdateCounts>() as u64,
            wgpu::BufferUsages::STORAGE
                | wgpu::BufferUsages::COPY_SRC
                | wgpu::BufferUsages::COPY_DST,
            false,
        );

        let light_grid = LightGrid::new(device, memory, shared, &cascades_buffer, &counts);

        let schedule_layout = PROBE_SCHEDULE_INPUTS.layout(device);
        let schedule_shader = device.create_shader_module(shaders::PROBE_SCHEDULE.descriptor());
        let schedule_pipeline_layout = pipeline_layout(
            device,
            "Probe Schedule Pipeline Layout",
            &[(&PROBE_SCHEDULE_INPUTS, &schedule_layout)],
        );
        let schedule_pipeline = |entry_point| {
            compute_pipeline(
                device,
                &schedule_pipeline_layout,
                &schedule_shader,
                entry_point,
                &[],
            )
        };
        let schedule_bind_group = PROBE_SCHEDULE_INPUTS.bind_group(
            device,
            &schedule_layout,
            [
                ("probe_update", uniform_buffer.as_entire_binding()),
                ("probe_cascades", cascades_buffer.as_entire_binding()),
                ("probe_ray_directions", ray_directions.as_entire_binding()),
                ("probe_rays", rays.as_entire_binding()),
                ("probe_states", cascades.states().as_entire_binding()),
                ("probe_schedule", schedule.as_entire_binding()),
                ("probe_update_counts", counts.as_entire_binding()),
            ],
        );

        let irradiance_view = Cascades::layers(cascades.irradiance());
        let irradiance_gradient_view = Cascades::layers(cascades.irradiance_gradient());
        let depth_moments_view = Cascades::layers(cascades.depth_moments());
        let sampled = wgpu::BindingResource::TextureView;
        let trace_layout = PROBE_TRACE_INPUTS.layout(device);
        let trace_shader = shaders::PROBE_TRACE.create_with_untracked_queries(device);
        let trace_pipeline = compute_pipeline(
            device,
            &pipeline_layout(
                device,
                "Probe Trace Pipeline Layout",
                &[
                    (&RAY_SCENE, ray_scene_layout),
                    (&PROBE_TRACE_INPUTS, &trace_layout),
                ],
            ),
            &trace_shader,
            "trace_probe_rays",
            &[],
        );
        let trace_bind_group = PROBE_TRACE_INPUTS.bind_group(
            device,
            &trace_layout,
            [
                ("camera", shared.camera.as_entire_binding()),
                ("light", shared.light.as_entire_binding()),
                ("lights", shared.lights.as_entire_binding()),
                ("instances", shared.instances.as_entire_binding()),
                (
                    "materials",
                    material_pool.materials_buffer().as_entire_binding(),
                ),
                ("meshes", mesh_pool.mesh_table().as_entire_binding()),
                ("vertices", mesh_pool.vertex_arena().as_entire_binding()),
                ("indices", mesh_pool.index_arena().as_entire_binding()),
                ("probe_cascades", cascades_buffer.as_entire_binding()),
                ("probe_ray_directions", ray_directions.as_entire_binding()),
                ("probe_slots", slots.clone()),
                ("light_grid", light_grid.cells().as_entire_binding()),
                ("probe_rays", rays.as_entire_binding()),
                ("probe_update_counts", counts.as_entire_binding()),
                ("probe_irradiance", sampled(&irradiance_view)),
                (
                    "probe_irradiance_gradient",
                    sampled(&irradiance_gradient_view),
                ),
                ("probe_depth_moments", sampled(&depth_moments_view)),
                ("probe_states", cascades.states().as_entire_binding()),
                (
                    "probe_sampler",
                    wgpu::BindingResource::Sampler(cascades.sampler()),
                ),
                ("interior_boxes", interior_boxes.as_entire_binding()),
                ("interior_openings", interior_openings.as_entire_binding()),
                ("sky", sky_pass.uniform().as_entire_binding()),
                ("sky_view", sampled(sky_pass.sky_view())),
                (
                    "sky_sampler",
                    wgpu::BindingResource::Sampler(sky_pass.sampler()),
                ),
            ],
        );

        let gradient_layout = PROBE_GRADIENT_INPUTS.layout(device);
        let gradient_shader = device.create_shader_module(shaders::PROBE_GRADIENT.descriptor());
        let gradient_pipeline = compute_pipeline(
            device,
            &pipeline_layout(
                device,
                "Probe Gradient Pipeline Layout",
                &[(&PROBE_GRADIENT_INPUTS, &gradient_layout)],
            ),
            &gradient_shader,
            "sum_texel_gradients",
            &[],
        );
        let gradient_bind_group = PROBE_GRADIENT_INPUTS.bind_group(
            device,
            &gradient_layout,
            [
                ("probe_rays", rays.as_entire_binding()),
                ("probe_ray_edges", ray_edges.as_entire_binding()),
                ("probe_texel_edges", texel_edges.as_entire_binding()),
                ("probe_texel_gradients", texel_gradients.as_entire_binding()),
            ],
        );

        let blend_layout = PROBE_BLEND_INPUTS.layout(device);
        let blend_shader = device.create_shader_module(shaders::PROBE_BLEND.descriptor());
        let blend_pipeline_layout = pipeline_layout(
            device,
            "Probe Blend Pipeline Layout",
            &[(&PROBE_BLEND_INPUTS, &blend_layout)],
        );
        let blend_pipeline = |entry_point, format, write_mask, gradient_write_mask| {
            let target = |write_mask| {
                Some(wgpu::ColorTargetState {
                    format,
                    blend: (write_mask == wgpu::ColorWrites::ALL)
                        .then_some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask,
                })
            };
            let targets: Vec<_> = std::iter::once(write_mask)
                .chain(gradient_write_mask)
                .map(target)
                .collect();
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(entry_point),
                layout: Some(&blend_pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &blend_shader,
                    entry_point: Some("vs_probe_map"),
                    buffers: &[],
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                },
                fragment: Some(wgpu::FragmentState {
                    module: &blend_shader,
                    entry_point: Some(entry_point),
                    targets: &targets,
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                }),
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                multiview_mask: None,
                cache: None,
            })
        };
        let irradiance_format = cascades.irradiance().format();
        let irradiance_pipeline = blend_pipeline(
            "blend_irradiance",
            irradiance_format,
            wgpu::ColorWrites::ALL,
            Some(wgpu::ColorWrites::ALL),
        );
        let belonging_pipeline = blend_pipeline(
            "write_belonging",
            irradiance_format,
            wgpu::ColorWrites::ALPHA,
            Some(wgpu::ColorWrites::empty()),
        );
        let depth_moments_pipeline = blend_pipeline(
            "blend_depth_moments",
            cascades.depth_moments().format(),
            wgpu::ColorWrites::ALL,
            None,
        );
        let blend_bind_group = PROBE_BLEND_INPUTS.bind_group(
            device,
            &blend_layout,
            [
                ("probe_ray_directions", ray_directions.as_entire_binding()),
                ("probe_rays", rays.as_entire_binding()),
                ("probe_slots", slots.clone()),
                ("probe_states", cascades.states().as_entire_binding()),
                ("camera", shared.camera.as_entire_binding()),
                ("probe_cascades", cascades_buffer.as_entire_binding()),
                ("interior_boxes", interior_boxes.as_entire_binding()),
                ("probe_texel_gradients", texel_gradients.as_entire_binding()),
            ],
        );
        let layer_views = std::array::from_fn(|cascade| {
            [
                cascades.irradiance(),
                cascades.irradiance_gradient(),
                cascades.depth_moments(),
            ]
            .map(|texture| {
                texture.create_view(&wgpu::TextureViewDescriptor {
                    dimension: Some(wgpu::TextureViewDimension::D2),
                    base_array_layer: cascade as u32,
                    array_layer_count: Some(1),
                    ..Default::default()
                })
            })
        });
        ProbeUpdatePass {
            layer_views,
            cascades,
            light_grid,
            schedule_pipeline: schedule_pipeline("schedule_probes"),
            trace_pipeline,
            classify_pipeline: schedule_pipeline("classify_probes"),
            gradient_pipeline,
            irradiance_pipeline,
            belonging_pipeline,
            depth_moments_pipeline,
            schedule_bind_group,
            trace_bind_group,
            gradient_bind_group,
            blend_bind_group,
            uniform_buffer,
            cascades_buffer,
            interior_boxes,
            interior_openings,
            counts,
            rays,
            _buffers: [
                ray_directions,
                ray_edges,
                texel_edges,
                texel_gradients,
                schedule,
            ],
            uniform: ProbeUpdateUniform::default(),
            cascade_uniforms: Default::default(),
            cascade_updates: CASCADE_SPACINGS_METRES.map(|spacing_metres| CascadeUpdates {
                place: CascadePlace::about([0; 3], [0.0; 3], spacing_metres),
                cycle_places: [None; UPDATES_PER_CYCLE as usize],
                count: 0,
                filled_place: None,
            }),
            updated_cascade: 0,
            held_updates: None,
            arrival: None,
            frozen,
            switches: EntrySwitches::from_environment(),
            camera_history: std::collections::VecDeque::with_capacity(CYCLE_FRAMES[3] + 1),
            speed_window_reaches: [crate::render::probes::LOOKUP_REACH_SPACINGS; CASCADE_COUNT],
            cascade_credits: [0.0; CASCADE_COUNT],
        }
    }

    /// Empties every Cascade, as at the start, and fills none until rays
    /// trace the static Instances of the Frame data numbered `arrival`.
    pub(crate) fn reset(&mut self, arrival: u64) {
        for updates in &mut self.cascade_updates {
            updates.cycle_places.fill(None);
            updates.filled_place = None;
        }
        self.camera_history.clear();
        self.speed_window_reaches = [crate::render::probes::LOOKUP_REACH_SPACINGS; CASCADE_COUNT];
        self.arrival = Some(arrival);
    }

    /// Whether the frame `frame_uploads` last wrote has a Cascade the lookup
    /// reads none of.
    pub(crate) fn unfilled(&self) -> bool {
        first_unfilled(&self.cascade_uniforms).is_some()
    }

    /// Holds the next frame, which the caller draws with nothing moving, in
    /// the hold the first call begins; or, once each Cascade has had
    /// `SETTLED_UPDATES` updates in it, ends it. Returns whether it holds.
    pub(crate) fn hold_next_frame(&mut self) -> bool {
        let held_updates = self.held_updates.get_or_insert_default();
        if *held_updates.iter().min().unwrap_or(&0) >= SETTLED_UPDATES {
            self.held_updates = None;
        }
        self.held_updates.is_some()
    }

    pub(crate) fn cascades(&self) -> &Cascades {
        &self.cascades
    }

    /// The last update's `ProbeUpdateCounts`.
    pub fn counts(&self) -> &wgpu::Buffer {
        &self.counts
    }

    /// The Cascades' `ProbeCascade`s.
    pub fn cascades_buffer(&self) -> &wgpu::Buffer {
        &self.cascades_buffer
    }

    #[cfg(test)]
    pub(crate) fn cascade_uniforms(&self) -> &[ProbeCascade; CASCADE_COUNT] {
        &self.cascade_uniforms
    }

    /// The Light grid's cells.
    #[cfg(test)]
    pub(crate) fn light_grid(&self) -> &wgpu::Buffer {
        self.light_grid.cells()
    }

    #[cfg(test)]
    pub(crate) fn rays(&self) -> &wgpu::Buffer {
        &self.rays
    }

    /// The boxes of the last frame's Interior volumes.
    pub fn interior_boxes(&self) -> &wgpu::Buffer {
        &self.interior_boxes
    }

    pub fn interior_openings(&self) -> &wgpu::Buffer {
        &self.interior_openings
    }

    /// The most bytes `frame_uploads` gives: every buffer it writes, in full.
    pub fn most_uploaded_bytes() -> u64 {
        (size_of::<ProbeUpdateUniform>() + size_of::<[ProbeCascade; CASCADE_COUNT]>()) as u64
            + INTERIOR_BOXES_BYTES
            + INTERIOR_OPENINGS_BYTES
    }

    /// What `frame` writes, the buffer, offset and bytes of each: the Cascade
    /// it updates, the Cascades, which stand about its camera, the boxes of
    /// its Interior volumes and their Openings.
    pub fn frame_uploads<'frame>(
        &'frame mut self,
        frame: &'frame FrameData,
    ) -> impl Iterator<Item = (&'frame wgpu::Buffer, u64, &'frame [u8])> + Clone {
        let (camera_anchor, camera_offset) = (frame.camera.anchor, frame.camera.offset);
        let camera_position = glam::IVec3::from(camera_anchor).as_dvec3()
            * crate::render::instance::ANCHOR_CELL_SIZE
            + glam::Vec3::from(camera_offset).as_dvec3();
        if self.held_updates.is_none() {
            if self.camera_history.len() > CYCLE_FRAMES[3] {
                self.camera_history.pop_front();
            }
            self.camera_history.push_back(camera_position);
        }
        let switches = self.switches;
        for (cascade, spacing_metres) in CASCADE_SPACINGS_METRES.into_iter().enumerate() {
            let history = &self.camera_history;
            let back = history.len().saturating_sub(1 + CYCLE_FRAMES[cascade]);
            let travel = camera_position - history.get(back).copied().unwrap_or(camera_position);
            let pull = if switches.forward_pull {
                travel
            } else {
                glam::DVec3::ZERO
            };
            let shift = glam::DVec3::from(switches.probe_centre_shift);
            let place_shift = if switches.probe_centre_shift_place {
                shift
            } else {
                glam::DVec3::ZERO
            };
            let lookup_shift = if switches.probe_centre_shift_lookup {
                shift
            } else {
                glam::DVec3::ZERO
            };
            let (place_anchor, place_offset) =
                anchor_and_offset(camera_position + place_shift + pull);
            let (lookup_anchor, lookup_offset) = anchor_and_offset(camera_position + lookup_shift);
            let updates = &mut self.cascade_updates[cascade];
            let place = CascadePlace::about(place_anchor, place_offset, spacing_metres);
            updates.place = place;
            let (anchor, offset) = anchor_and_offset(place.centre());
            let (filled_first, filled_end) = match updates.filled_place {
                Some(filled_place) if switches.entering_first => {
                    place.probes_also_in(&[Some(filled_place)])
                }
                _ => place.probes_also_in(&updates.cycle_places),
            };
            let mut reach = crate::render::probes::LOOKUP_REACH_SPACINGS;
            if switches.tracking_window {
                reach[0] -= TRACKING_WINDOW_SPACINGS[cascade];
                reach[2] -= TRACKING_WINDOW_SPACINGS[cascade];
            }
            if switches.speed_window {
                if self.held_updates.is_none() {
                    self.speed_window_reaches[cascade] = regrown_reach(
                        self.speed_window_reaches[cascade],
                        speed_window_reach(travel, spacing_metres, switches.speed_window_dead_zone),
                        switches.speed_window_regrowth_spacings,
                    );
                }
                reach = self.speed_window_reaches[cascade];
            }
            let (lookup_filled_first, lookup_filled_end) = if switches.warm_start {
                ([0; 3], crate::render::probes::PROBE_COUNTS)
            } else {
                (filled_first, filled_end)
            };
            let (lookup_first, lookup_last) = place.lookup_box_within(
                reach,
                lookup_anchor,
                lookup_offset,
                lookup_filled_first,
                lookup_filled_end,
            );
            let first_from_camera = place.first_from(camera_anchor, camera_offset).as_vec3();
            self.cascade_uniforms[cascade] = ProbeCascade {
                anchor,
                spacing_metres,
                offset,
                scroll: place.scroll(),
                filled_first,
                filled_end,
                first_from_camera: first_from_camera.to_array(),
                lookup_first,
                lookup_last,
                ..ProbeCascade::default()
            };
        }
        let updates = self.cascade_updates.iter().map(|cascade| cascade.count);
        self.updated_cascade = first_unfilled(&self.cascade_uniforms)
            .or_else(|| {
                let held_updates = self.held_updates?;
                (0..CASCADE_COUNT).min_by_key(|&cascade| held_updates[cascade])
            })
            .unwrap_or_else(|| {
                if switches.shares_follow_reach {
                    let weights = weights_by_reach(self.speed_window_reaches);
                    cascade_by_credit(&mut self.cascade_credits, weights)
                } else {
                    cascade_in_turn(updates.sum())
                }
            });
        let cycle = self.cascade_updates[self.updated_cascade].count / UPDATES_PER_CYCLE;
        let updated = &self.cascade_uniforms[self.updated_cascade];
        let filled: u32 = (0..3)
            .map(|axis| updated.filled_end[axis].saturating_sub(updated.filled_first[axis]))
            .product();
        let entering_first = switches.entering_first && PROBE_COUNT - filled <= PROBES_PER_FRAME;
        self.uniform = ProbeUpdateUniform {
            updated_cascade: self.updated_cascade as u32,
            cycle: cycle as u32,
            entering_first: u32::from(entering_first),
            young_first: u32::from(switches.young_first),
        };
        let uniforms = [
            (&*self.uniform_buffer, 0, bytemuck::bytes_of(&self.uniform)),
            (
                &*self.cascades_buffer,
                0,
                bytemuck::cast_slice(&self.cascade_uniforms),
            ),
            (
                &*self.interior_boxes,
                0,
                bytemuck::cast_slice(&frame.interior_boxes),
            ),
            (
                &*self.interior_openings,
                0,
                bytemuck::cast_slice(&frame.interior_openings),
            ),
        ];
        uniforms.into_iter()
    }

    /// Records into `encoder` the update of the next Probes, of one Cascade,
    /// that are not disabled, and of the disabled ones of its cycle's class,
    /// tracing `ray_scene`, timed into `timestamps` and counted in `recorder`. A
    /// Probe's updates replace what it holds until one, since it entered the
    /// Cascade, has had a sample from its every ray; each later one keeps the
    /// hysteresis of it. While rays pass through static Instances no build
    /// has brought yet, or trace none of a reset's arrival, no Probe is
    /// filled. Frozen, with every Cascade filled, it records no update but
    /// counts it as one, so the Cascades follow the camera as they would.
    pub fn record(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        ray_scene: &RayScene,
        timestamps: &mut Option<FrameTimestamps<'_>>,
        recorder: &mut FrameRecorder,
    ) {
        encoder.clear_buffer(&self.counts, 0, None);
        let recorded = !self.frozen || first_unfilled(&self.cascade_uniforms).is_some();
        if recorded {
            self.record_update(encoder, ray_scene, timestamps);
            recorder.counters.draw_calls += 3;
            recorder.counters.probes_updated[self.updated_cascade] = PROBES_PER_FRAME;
            recorder.counters.probe_rays_traced = PROBE_RAYS_PER_FRAME;
        }
        let updates = &mut self.cascade_updates[self.updated_cascade];
        updates.cycle_places[(updates.count % UPDATES_PER_CYCLE) as usize] = Some(updates.place);
        updates.count += 1;
        updates.filled_place =
            (recorded && self.uniform.entering_first != 0).then_some(updates.place);
        if let Some(held_updates) = &mut self.held_updates {
            held_updates[self.updated_cascade] += 1;
            recorder.counters.probe_hold_frames = held_updates.iter().sum();
        }
        let traces_arrival =
            (self.arrival).is_none_or(|arrival| ray_scene.bound_traced_through() >= arrival);
        if traces_arrival {
            self.arrival = None;
        }
        if !traces_arrival || ray_scene.awaits_its_first_static_build() {
            for updates in &mut self.cascade_updates {
                updates.cycle_places.fill(None);
                updates.filled_place = None;
            }
        }
    }

    fn record_update(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        ray_scene: &RayScene,
        timestamps: &mut Option<FrameTimestamps<'_>>,
    ) {
        let (trace_writes, blend_writes) = timestamps
            .as_mut()
            .map(|timestamps| timestamps.pass(PROBE_UPDATE_PASS).span())
            .unzip();
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some(PROBE_UPDATE_PASS),
                timestamp_writes: trace_writes,
            });
            pass.set_pipeline(&self.schedule_pipeline);
            pass.set_bind_group(PROBE_SCHEDULE_INPUTS.index, &self.schedule_bind_group, &[]);
            pass.dispatch_workgroups(1, 1, 1);
            self.light_grid.record(&mut pass);
            pass.set_pipeline(&self.trace_pipeline);
            pass.set_bind_group(RAY_SCENE.index, ray_scene.bind_group(), &[]);
            pass.set_bind_group(PROBE_TRACE_INPUTS.index, &self.trace_bind_group, &[]);
            pass.dispatch_workgroups(PROBE_RAYS / PROBE_TRACE_WORKGROUP_SIZE, PROBES_PER_FRAME, 1);
            pass.set_pipeline(&self.gradient_pipeline);
            pass.set_bind_group(PROBE_GRADIENT_INPUTS.index, &self.gradient_bind_group, &[]);
            pass.dispatch_workgroups(PROBES_PER_FRAME, 1, 1);
            pass.set_pipeline(&self.classify_pipeline);
            pass.set_bind_group(PROBE_SCHEDULE_INPUTS.index, &self.schedule_bind_group, &[]);
            pass.dispatch_workgroups(PROBES_PER_FRAME / PROBE_TRACE_WORKGROUP_SIZE, 1, 1);
        }
        let [irradiance_view, gradient_view, depth_moments_view] =
            &self.layer_views[self.updated_cascade];
        fn attachment(view: &wgpu::TextureView) -> Option<wgpu::RenderPassColorAttachment<'_>> {
            Some(wgpu::RenderPassColorAttachment {
                view,
                resolve_target: None,
                depth_slice: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Load,
                    store: wgpu::StoreOp::Store,
                },
            })
        }
        let irradiance_attachments = [attachment(irradiance_view), attachment(gradient_view)];
        let depth_moments_attachments = [attachment(depth_moments_view)];
        let blends = [
            (
                &irradiance_attachments[..],
                &self.irradiance_pipeline,
                Some(&self.belonging_pipeline),
                None,
            ),
            (
                &depth_moments_attachments[..],
                &self.depth_moments_pipeline,
                None,
                blend_writes,
            ),
        ];
        for (color_attachments, pipeline, belonging_pipeline, timestamp_writes) in blends {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some(PROBE_UPDATE_PASS),
                color_attachments,
                depth_stencil_attachment: None,
                occlusion_query_set: None,
                timestamp_writes,
                multiview_mask: None,
            });
            pass.set_bind_group(PROBE_BLEND_INPUTS.index, &self.blend_bind_group, &[]);
            for pipeline in std::iter::once(pipeline).chain(belonging_pipeline) {
                pass.set_pipeline(pipeline);
                pass.draw(0..6, 0..PROBES_PER_FRAME);
            }
        }
    }
}

/// The finest of `cascades` with no cage filled, as at the start and after a
/// jump, which a frame updates before any other.
fn first_unfilled(cascades: &[ProbeCascade; CASCADE_COUNT]) -> Option<usize> {
    let no_cage_filled = |cascade: &ProbeCascade| {
        (0..3).any(|axis| cascade.filled_first[axis] + 1 >= cascade.filled_end[axis])
    };
    cascades.iter().position(no_cage_filled)
}

/// The Cascade whose turn it is after `updates` of them all: the finest in three
/// frames of four, the next in half of the others, and so on, the last two
/// as often.
fn cascade_in_turn(updates: u64) -> usize {
    let cascade = match updates % 4 {
        0..3 => 0,
        _ => (updates / 4 + 1).trailing_zeros() as usize + 1,
    };
    cascade.min(CASCADE_COUNT - 1)
}

const INTERIOR_BOXES_BYTES: u64 = INTERIOR_BOX_CAPACITY as u64 * size_of::<InteriorBox>() as u64;
const INTERIOR_OPENINGS_BYTES: u64 =
    INTERIOR_OPENING_CAPACITY as u64 * size_of::<InteriorOpeningData>() as u64;

/// Each ray's direction from a Probe: a Fibonacci spiral's even spread over
/// the sphere about Y [ref:majercik-2019-ddgi-ray-directions], the same every
/// update, as a set turned each update flickers at this hysteresis
/// (measured: `docs/performance.md`, Measurements behind the code).
pub(crate) fn probe_ray_directions() -> [[f32; 4]; PROBE_RAYS as usize] {
    let golden_angle = std::f64::consts::PI * (3.0 - 5f64.sqrt());
    std::array::from_fn(|ray| {
        let height = 1.0 - (2.0 * ray as f64 + 1.0) / f64::from(PROBE_RAYS);
        let radius = (1.0 - height * height).sqrt();
        let angle = golden_angle * ray as f64;
        [radius * angle.cos(), height, radius * angle.sin(), 0.0].map(|value| value as f32)
    })
}

/// The border two neighbouring rays' cells share on the sphere, as
/// `probes.wgsl` declares it.
#[repr(C)]
#[derive(Clone, Copy, Debug, bytemuck::Pod, bytemuck::Zeroable)]
pub(crate) struct ProbeRayEdge {
    pub(crate) midpoint: [f32; 3],
    pub(crate) length: f32,
    pub(crate) across: [f32; 3],
    pub(crate) rays: u32,
}

/// The borders of the cells of `directions` on the sphere, each point's cell
/// the directions nearer it than any other (a spherical Voronoi diagram),
/// zeroed edges after them up to `PROBE_RAY_EDGES`, which carry no light.
pub(crate) fn probe_ray_edges(directions: &[[f32; 4]]) -> Vec<ProbeRayEdge> {
    use std::f64::consts::FRAC_PI_2;
    let points: Vec<glam::DVec3> = directions
        .iter()
        .map(|[x, y, z, _]| glam::dvec3(f64::from(*x), f64::from(*y), f64::from(*z)))
        .collect();
    let mut edges = Vec::new();
    for (first, &first_point) in points.iter().enumerate() {
        for (second, &second_point) in points.iter().enumerate().skip(first + 1) {
            if first_point.dot(second_point) < 0.5 {
                continue;
            }
            let middle = (first_point + second_point).normalize();
            let along = (first_point - second_point).normalize().cross(middle);
            let (mut start, mut end) = (-FRAC_PI_2, FRAC_PI_2);
            for (other, &other_point) in points.iter().enumerate() {
                if other == first || other == second {
                    continue;
                }
                let nearer = first_point - other_point;
                let angle = nearer.dot(along).atan2(nearer.dot(middle));
                start = start.max(angle - FRAC_PI_2);
                end = end.min(angle + FRAC_PI_2);
            }
            if end - start <= 1e-9 {
                continue;
            }
            let centre = (start + end) / 2.0;
            let midpoint = middle * centre.cos() + along * centre.sin();
            edges.push(ProbeRayEdge {
                midpoint: midpoint.as_vec3().to_array(),
                length: (end - start) as f32,
                across: (second_point - first_point)
                    .normalize()
                    .as_vec3()
                    .to_array(),
                rays: first as u32 | (second as u32) << 16,
            });
        }
    }
    assert!(edges.len() <= PROBE_RAY_EDGES as usize);
    edges.resize(PROBE_RAY_EDGES as usize, bytemuck::Zeroable::zeroed());
    edges
}

/// An edge's weight in one irradiance texel's gradient, as
/// `probe_gradient.wgsl` unpacks it: the edge in the low 16 bits, and above
/// them the weight, which lies within ±1, as a 16-bit snorm.
pub(crate) fn packed_texel_edge(edge: u32, weight: f32) -> u32 {
    let snorm = (weight.clamp(-1.0, 1.0) * f32::from(i16::MAX)).round() as i16;
    edge | u32::from(snorm as u16) << 16
}

/// How much `edge`'s term moves the gradient of a texel facing `direction`:
/// how far the edge runs across the direction, times the cosine of its middle
/// to it [ref:ward-heckbert-1992-translational-gradient]; none behind it.
pub(crate) fn probe_edge_weight(direction: glam::Vec3, edge: &ProbeRayEdge) -> f32 {
    let facing = direction.dot(glam::Vec3::from(edge.midpoint));
    if facing > 0.0 {
        -direction.dot(glam::Vec3::from(edge.across)) * facing
    } else {
        0.0
    }
}

/// The direction at the centre of `texel` of a Probe's irradiance map, as
/// `probes.wgsl`'s `probe_map_direction` decodes it.
pub(crate) fn probe_map_direction(texel: [u32; 2]) -> glam::Vec3 {
    let side = IRRADIANCE_SIDE_TEXELS as f32;
    let folded = (glam::vec2(texel[0] as f32, texel[1] as f32) + 0.5) / side * 2.0 - 1.0;
    let z = 1.0 - folded.x.abs() - folded.y.abs();
    let mirrored = (1.0 - glam::vec2(folded.y, folded.x).abs()) * folded.signum();
    (if z >= 0.0 { folded } else { mirrored })
        .extend(z)
        .normalize()
}

/// Each irradiance texel's edges with a weight in its gradient, packed by
/// `packed_texel_edge`, in the order of
/// `edges`: the texels row by row, then each texel's next entry after them all,
/// zeroed entries after a texel's last up to `PROBE_TEXEL_EDGES`, which add
/// nothing.
pub(crate) fn probe_texel_edges(edges: &[ProbeRayEdge]) -> Vec<u32> {
    let texels = (IRRADIANCE_SIDE_TEXELS * IRRADIANCE_SIDE_TEXELS) as usize;
    let mut table = vec![0; PROBE_TEXEL_EDGES as usize * texels];
    for texel in 0..texels {
        let direction = probe_map_direction([
            texel as u32 % IRRADIANCE_SIDE_TEXELS,
            texel as u32 / IRRADIANCE_SIDE_TEXELS,
        ]);
        let weighted = edges.iter().enumerate().filter_map(|(edge, ray_edge)| {
            let weight = probe_edge_weight(direction, ray_edge);
            (weight != 0.0).then_some(packed_texel_edge(edge as u32, weight))
        });
        for (entry, texel_edge) in weighted.enumerate() {
            assert!(entry < PROBE_TEXEL_EDGES as usize);
            table[entry * texels + texel] = texel_edge;
        }
    }
    table
}

#[cfg(test)]
mod tests {
    use std::io::Write;
    use std::time::Duration;

    use glam::{DVec3, dvec3};

    use super::*;
    use crate::camera::Camera;
    use crate::capture::{FrameWait, ProbeCapture, ProbeHold, ReadBack, render_frames};
    use crate::gpu::GpuContext;
    use crate::render::RenderSwitches;
    use crate::render::probes::{IRRADIANCE_BYTES, PROBE_COUNTS, irradiance_by_probe};
    use crate::render::shader_function_tests::gpu_context;
    use crate::scenes::ReferenceScene;
    use crate::scenes::house::{DOOR_OPENS_AT_TICK, LAMP_SWITCHES_ON_AT_TICK, SUN_STEPS_AT_TICK};
    use crate::stats::FrameStats;

    #[test]
    fn the_speed_window_takes_the_planes_a_cycle_crossed_off_the_reach() {
        let [reach_x, reach_y, reach_z] = crate::render::probes::LOOKUP_REACH_SPACINGS;
        assert_eq!(
            speed_window_reach(dvec3(0.4, 0.0, -2.5), 1.0, false),
            [reach_x - 1.0, reach_y, reach_z - 3.0]
        );
        assert_eq!(
            speed_window_reach(dvec3(-6.0, 9.0, 0.0), 3.0, false),
            [reach_x - 2.0, reach_y - 3.0, reach_z]
        );
        assert_eq!(
            speed_window_reach(dvec3(0.0, 0.0, 500.0), 1.0, false),
            [reach_x, reach_y, 0.0]
        );
    }

    #[test]
    fn the_speed_windows_dead_zone_leaves_a_walk_the_whole_reach() {
        let [reach_x, reach_y, reach_z] = crate::render::probes::LOOKUP_REACH_SPACINGS;
        assert_eq!(
            speed_window_reach(dvec3(0.4, 0.0, -2.5), 1.0, true),
            [reach_x, reach_y, reach_z - 1.5]
        );
        assert_eq!(
            speed_window_reach(dvec3(-6.0, 1.5, 0.0), 3.0, true),
            [reach_x - 1.0, reach_y, reach_z]
        );
        assert_eq!(
            speed_window_reach(dvec3(0.0, 0.0, 500.0), 1.0, true),
            [reach_x, reach_y, 0.0]
        );
    }

    #[test]
    fn credits_give_each_cascade_its_weights_share_of_frames() {
        let picks = |weights: [f32; CASCADE_COUNT]| {
            let mut credits = [0.0; CASCADE_COUNT];
            let mut counts = [0; CASCADE_COUNT];
            for _ in 0..64 {
                counts[cascade_by_credit(&mut credits, weights)] += 1;
            }
            counts
        };
        assert_eq!(picks(CASCADE_SHARES), [48, 8, 4, 4]);
        assert_eq!(picks([0.25, 0.25, 0.25, 0.25]), [16, 16, 16, 16]);
        assert_eq!(picks([0.0, 0.5, 0.25, 0.25]), [0, 32, 16, 16]);
    }

    #[test]
    fn a_cascade_read_less_has_less_weight_down_to_a_floor() {
        let full = [crate::render::probes::LOOKUP_REACH_SPACINGS; CASCADE_COUNT];
        assert_eq!(weights_by_reach(full), CASCADE_SHARES);
        let mut finest_unread = full;
        finest_unread[0] = [0.0, 6.0, 0.0];
        let weights = weights_by_reach(finest_unread);
        assert_eq!(weights[0], CASCADE_SHARES[0] * SHARE_FLOOR);
        assert_eq!(weights[1..], CASCADE_SHARES[1..]);
    }

    #[test]
    fn the_speed_window_shrinks_at_once_and_grows_back_slowly() {
        assert_eq!(
            regrown_reach([10.0, 6.0, 14.0], [4.0, 6.0, 14.0], 0.25),
            [4.0, 6.0, 14.0]
        );
        assert_eq!(
            regrown_reach([4.0, 6.0, 0.0], [14.0, 6.0, 14.0], 0.25),
            [4.25, 6.0, 0.25]
        );
    }

    /// The Goldens test's, 1563 whole Anchor cells on X and Z.
    const FAR_SHIFT: DVec3 = dvec3(100_032.0, 0.0, 100_032.0);

    /// What the Probes hold after each of `frames` of `house` at `shift`,
    /// which runs no Tick, with the camera where `position_at` puts it, and
    /// the stats of each frame up to the last.
    fn still_house(
        context: &GpuContext,
        shift: DVec3,
        position_at: &dyn Fn(u32) -> DVec3,
        frames: &[u32],
    ) -> (Vec<ProbeCapture>, Vec<FrameStats>) {
        let house = ReferenceScene::House;
        let camera_at = |frame| Camera {
            position: position_at(frame) + shift,
            ..house.camera_at(0, shift)
        };
        let (texels, stats, _) = render_frames(
            context,
            house,
            shift,
            &camera_at,
            64,
            36,
            0..=frames[frames.len() - 1],
            frames,
            ReadBack::Probes { cascade_count: 1 },
            Duration::ZERO,
            RenderSwitches {
                probes: true,
                wait_for_static_tlas: true,
                ..RenderSwitches::default()
            },
            FrameWait::Block,
            ..,
            ProbeHold::Never,
        )
        .expect("capture failed");
        let captures = (frames.iter().zip(&texels))
            .map(|(&frame, texels)| ProbeCapture::new(texels, camera_at(frame)));
        (captures.collect(), stats)
    }

    /// Where the Probe of index `probe` stands in its Cascade, in spacings from
    /// its lowest.
    fn spacings_to(probe: usize) -> DVec3 {
        let [across, _, deep] = PROBE_COUNTS.map(|count| count as usize);
        let grid = [
            probe % across,
            probe / (across * deep),
            probe / across % deep,
        ];
        DVec3::from_array(grid.map(|index| index as f64))
    }

    /// How many Probes of `first` and of `second`, moved by `shift`, stand at
    /// one place, how many of them one alone disables, the largest difference
    /// between the light the others hold, in lux, and the share of the texels'
    /// channels of all that differ by over `changed_over_lx`.
    fn difference(
        first: &ProbeCapture,
        second: &ProbeCapture,
        shift: DVec3,
        changed_over_lx: f32,
    ) -> (usize, usize, f32, f64) {
        let (mut shared, mut switched) = (0, 0);
        let mut largest: f32 = 0.0;
        let (mut channels, mut changed) = (0, 0);
        for (probe, texels) in first.irradiance.iter().enumerate() {
            let spacing_metres = f64::from(CASCADE_SPACINGS_METRES[0]);
            let place = first.first_probe + spacings_to(probe) * spacing_metres;
            let Some(of_second) = second.probe_at(place + shift) else {
                continue;
            };
            shared += 1;
            let disabled =
                |capture: &ProbeCapture, probe: usize| capture.depth_moments[probe][0][0] < 0.0;
            let same_state = disabled(first, probe) == disabled(second, of_second);
            switched += usize::from(!same_state);
            let texels = texels.iter().zip(&second.irradiance[of_second]);
            for (held, expected) in texels.flat_map(|(held, expected)| held.iter().zip(expected)) {
                let difference = (held - expected).abs();
                largest = largest.max(if same_state { difference } else { 0.0 });
                channels += 1;
                changed += usize::from(difference > changed_over_lx);
            }
        }
        let changed = changed as f64 / f64::from(channels);
        (shared, switched, largest, changed)
    }

    /// Where `walk` leads: 4 m east and north and 1 m up of `house`'s room A,
    /// through its roof.
    const WALK_END: DVec3 = dvec3(34.4, 2.65, 26.7);

    /// Still in room A up to frame 160, by when the light has bounced enough to
    /// hold still, then to `WALK_END` over 16 frames, the last of the finest
    /// Cascade's steps in frame 174.
    fn walk(frame: u32) -> DVec3 {
        let start = ReferenceScene::House.camera_at(0, DVec3::ZERO).position;
        start.lerp(WALK_END, f64::from(frame.clamp(160, 176) - 160) / 16.0)
    }

    /// As the camera walks, stepping the Cascade every 4 frames, each Probe it
    /// still holds keeps the light it held before the walk, and after the 8
    /// updates from the last step's on, 11 frames, each Probe holds what it does
    /// in a Cascade that stood there from the start: within 550 lx, of the sky's
    /// 17,600 lx, and in all but 3.5 in 100 of the texels' channels within
    /// 20 lx, two steps of RGBA16F above 16,384, as a hit past the finest
    /// Cascade takes a wider one's light until a step brings the finest's
    /// Probes to it. That wider one carries its light to the hit over up to its
    /// own spacing, so it differs most from the finest's: on the M4 Pro the
    /// most is 192 lx, of 19,472, at a yard Probe, and 0.59 in 100 of the
    /// channels differ by over 20 lx.
    #[test]
    fn a_probe_keeps_its_light_as_the_cascade_steps_and_one_that_enters_takes_its_own_in_11_frames()
    {
        let Some(context) = gpu_context() else {
            return;
        };
        let frames = [159, 162, 166, 170, 174, 184];
        let (walked, _) = still_house(&context, DVec3::ZERO, &walk, &frames);
        let (stood, _) = still_house(&context, DVec3::ZERO, &|_| WALK_END, &[184]);

        let kept = [15_376, 14_400, 13_456, 11_760, 11_760];
        for ((frame, capture), kept) in frames.iter().zip(&walked).skip(1).zip(kept) {
            let (shared, switched, largest, changed) =
                difference(&walked[0], capture, DVec3::ZERO, 20.0);
            assert_eq!((shared, switched), (kept, 0), "frame {frame}");
            assert!(largest <= 550.0, "frame {frame}: {largest} lx");
            assert!(changed < 0.035, "frame {frame}: {changed} of the channels");
        }
        let (shared, switched, largest, changed) =
            difference(&walked[5], &stood[0], DVec3::ZERO, 20.0);
        assert_eq!((shared, switched), (32 * 16 * 32, 0));
        assert!(largest <= 550.0, "filled: {largest} lx");
        assert!(changed < 0.035, "filled: {changed} of the channels");
    }

    /// The walk 100 km away leaves each Probe the light it leaves it at the
    /// origin: within 1 lx, under a Golden's 8-bit step of the sky's
    /// 17,600 lx, and on the M4 Pro to the bit.
    #[test]
    fn a_cascade_100_km_away_holds_the_light_it_holds_at_the_origin() {
        let Some(context) = gpu_context() else {
            return;
        };
        let frames = [185];
        let (near, _) = still_house(&context, DVec3::ZERO, &walk, &frames);
        let (far, _) = still_house(&context, FAR_SHIFT, &walk, &frames);
        let (shared, switched, largest, changed) = difference(&near[0], &far[0], FAR_SHIFT, 10.0);
        assert_eq!((shared, switched, changed), (32 * 16 * 32, 0, 0.0));
        assert!(largest <= 1.0, "{largest} lx");
    }

    /// The camera starts five Anchor cells below the house's, moves up four,
    /// a Chunk's edge, which re-anchors nothing but in frame 1 takes back the
    /// house's small Instances left out from below, and in frame 160 the fifth,
    /// whose static TLAS, 320 m nearer its frame's origin, rays trace from
    /// the next frame on. Each Probe the Cascade still holds keeps the light
    /// it held before, over the frames that update each twice, but for the
    /// few rays that leave a hit by 320 m's rounding offset on one side and
    /// by metres' on the other: none changes a texel by over 1,940 lx, under
    /// a twentieth of what sunlit plaster sends back in red, and
    /// fewer than 1 in 100 of the texels' channels change by over 10 lx,
    /// those of a Probe one disables among them. On the M4 Pro the most is
    /// 672 lx, and 44 in 10,000 change so.
    #[test]
    fn the_probes_hold_their_light_across_the_frame_that_binds_a_re_anchored_static_tlas() {
        let Some(context) = gpu_context() else {
            return;
        };
        let room = ReferenceScene::House.camera_at(0, DVec3::ZERO).position;
        let height_at = |frame| match frame {
            0 => -300.0,
            1..160 => -0.4,
            _ => 0.6,
        };
        let position_at = |frame| room.with_y(height_at(frame));
        let frames: Vec<u32> = (159..185).collect();
        let (captures, stats) = still_house(&context, DVec3::ZERO, &position_at, &frames);
        let builds: Vec<usize> = (0..stats.len())
            .filter(|&frame| stats[frame].static_tlas_build_time > Duration::ZERO)
            .collect();
        assert_eq!(builds, [0, 1, 160]);
        for (frame, capture) in frames.iter().zip(&captures).skip(1) {
            let (shared, _, largest, changed) =
                difference(&captures[0], capture, DVec3::ZERO, 10.0);
            assert_eq!(shared, 32 * 15 * 32, "frame {frame}");
            assert!(largest < 1_940.0, "frame {frame}: {largest} lx");
            assert!(changed < 0.01, "frame {frame}: {changed} of the channels");
        }
    }

    /// A Probe in the middle of room A's door, 4 cm thick, is disabled while
    /// the door is shut, and its sphere in the probe view magenta; within the
    /// 60 frames after the door opens it is enabled.
    #[test]
    fn a_probe_in_the_shut_door_is_disabled_until_the_door_opens() {
        let Some(context) = gpu_context() else {
            return;
        };
        let house = ReferenceScene::House;
        let opening = house.frame_running_tick(DOOR_OPENS_AT_TICK);
        // The leaf, over x 29.45 to 30.45 and z 33.96 to 34, moved about a Probe's place.
        let shift = dvec3(-0.45, 0.0, 0.52);
        let place = dvec3(29.5, 1.5, 34.5);
        let camera = |_| Camera {
            position: place - 0.5,
            yaw: std::f32::consts::FRAC_PI_4,
            pitch: std::f32::consts::FRAC_1_SQRT_2.atan(),
            ..house.camera_at(0, shift)
        };
        let capture = |source| {
            let (frames, _, _) = render_frames(
                &context,
                house,
                shift,
                &camera,
                64,
                36,
                opening - 40..=opening + 60,
                &[opening - 1, opening + 60],
                source,
                house.frame_delta(),
                RenderSwitches {
                    probes: true,
                    probe_view: true,
                    wait_for_static_tlas: true,
                    ..RenderSwitches::default()
                },
                FrameWait::Block,
                ..,
                ProbeHold::Never,
            )
            .expect("capture failed");
            <[Vec<u8>; 2]>::try_from(frames).expect("two frames")
        };
        let disabled = capture(ReadBack::Probes { cascade_count: 1 }).map(|texels| {
            let probes = ProbeCapture::new(&texels, camera(0));
            let probe = probes.probe_at(place).expect("a Probe stands there");
            probes.depth_moments[probe][0][0] < 0.0
        });
        assert_eq!(disabled, [true, false]);
        let middle = (18 * 64 + 32) * 4;
        let magenta = capture(ReadBack::Target).map(|pixels| {
            let [red, green, blue] = [0, 1, 2].map(|channel| pixels[middle + channel]);
            green < red / 2 && green < blue / 2
        });
        assert_eq!(magenta, [true, false]);
    }

    /// `house`'s rooms, two corners of each from the house's centre.
    const ROOM_A: [DVec3; 2] = [dvec3(-4.0, 0.05, -2.0), dvec3(0.0, 2.65, 2.0)];
    const ROOM_B: [DVec3; 2] = [dvec3(0.0, 0.05, -2.0), dvec3(4.0, 2.65, 2.0)];

    /// What the Probes of `cascade` inside `room` hold in every direction and
    /// channel, in lux, of `texels`, read back as `ReadBack::Probes` of every
    /// Cascade in a frame seen from `camera`.
    fn held_in(room: [DVec3; 2], cascade: usize, texels: &[u8], camera: &Camera) -> Vec<f64> {
        let spacing_metres = CASCADE_SPACINGS_METRES[cascade];
        let (anchor, offset) = anchor_and_offset(camera.position);
        let place = CascadePlace::about(anchor, offset, spacing_metres);
        let cascade_bytes = texels.len() / CASCADE_COUNT;
        let irradiance = &texels[cascade * cascade_bytes..][..IRRADIANCE_BYTES];
        let room = room.map(|corner| corner + dvec3(32.0, 0.0, 32.0));
        let stands_inside = |probe: usize| {
            let position = place.first_probe() + spacings_to(probe) * f64::from(spacing_metres);
            position.clamp(room[0], room[1]) == position
        };
        (irradiance_by_probe(irradiance, place).iter().enumerate())
            .filter(|&(probe, _)| stands_inside(probe))
            .flat_map(|(_, texels)| texels.iter().flatten())
            .map(|&lux| f64::from(lux))
            .collect()
    }

    /// Fails unless, 32 Ticks after the step at the end of Tick `tick`, the light
    /// the finest Cascade's Probes in `room` hold has made nine tenths of its
    /// change from the frame before the step to what it converges to, held from
    /// there with nothing moving, as the sum of how far each texel is from its
    /// end, and the mean of every texel they hold has made eight tenths of it or
    /// is within 1% of where it converges, which a step that changes it little
    /// leaves. Prints the figures for each Cascade.
    fn assert_converges_in_32_ticks(step: &str, tick: u64, room: [DVec3; 2]) {
        let Some(context) = gpu_context() else {
            return;
        };
        // A software rasterizer would take minutes over the frames.
        if context.adapter.get_info().device_type == wgpu::DeviceType::Cpu {
            writeln!(std::io::stderr(), "skipped: needs a hardware adapter").ok();
            return;
        }
        let house = ReferenceScene::House;
        let first = house.frame_running_tick(tick);
        let last = house.frame_running_tick(tick + 32);
        let camera_at = |frame| house.camera_at(frame, DVec3::ZERO);
        let probes_after = |frames: &[u32], probe_hold| {
            let (texels, _, _) = render_frames(
                &context,
                house,
                DVec3::ZERO,
                &camera_at,
                64,
                36,
                first - 120..=last,
                frames,
                ReadBack::Probes {
                    cascade_count: CASCADE_COUNT as u32,
                },
                house.frame_delta(),
                RenderSwitches {
                    probes: true,
                    wait_for_static_tlas: true,
                    ..RenderSwitches::default()
                },
                FrameWait::Block,
                ..,
                probe_hold,
            )
            .expect("capture failed");
            texels
        };
        let lagging = probes_after(&[first - 1, last], ProbeHold::Never);
        let held = probes_after(&[last], ProbeHold::UntilConverged);
        for cascade in 0..CASCADE_COUNT {
            let [before, reached, converged] = [
                (&lagging[0], first - 1),
                (&lagging[1], last),
                (&held[0], last),
            ]
            .map(|(texels, frame)| held_in(room, cascade, texels, &camera_at(frame)));
            if before.is_empty() {
                assert!(cascade > 0, "{step}: no Probe of the finest Cascade");
                writeln!(std::io::stderr(), "{step}, Cascade {cascade}: no Probe").ok();
                continue;
            }
            let mean = |texels: &[f64]| texels.iter().sum::<f64>() / texels.len() as f64;
            let departure = |texels: &[f64]| {
                let pairs = texels.iter().zip(&converged);
                pairs.map(|(lux, end)| (lux - end).abs()).sum::<f64>()
            };
            let [mean_before, mean_reached, mean_end] =
                [&before, &reached, &converged].map(|texels| mean(texels));
            let share_of_mean = (mean_reached - mean_before) / (mean_end - mean_before);
            let left_of_mean = (mean_reached - mean_end).abs() / mean_end;
            let share_of_texels = 1.0 - departure(&reached) / departure(&before);
            let figures = format!(
                "{step}, Cascade {cascade}: {mean_before:.1} lx before, {mean_reached:.1} after \
                 32 Ticks, {mean_end:.1} converged; {share_of_mean:.3} of the mean's change, \
                 {:.2}% of the mean left, {share_of_texels:.3} of the texels' change",
                100.0 * left_of_mean
            );
            writeln!(std::io::stderr(), "{figures}").ok();
            if cascade == 0 {
                let mean_converged = share_of_mean >= 0.8 || left_of_mean < 0.01;
                assert!(mean_converged && share_of_texels >= 0.9, "{figures}");
            }
        }
    }

    #[test]
    fn room_bs_probes_make_nine_tenths_of_the_suns_step_in_32_ticks() {
        assert_converges_in_32_ticks("the sun's step, room B", SUN_STEPS_AT_TICK, ROOM_B);
    }

    #[test]
    fn room_as_probes_make_nine_tenths_of_the_lamps_toggle_in_32_ticks() {
        let tick = LAMP_SWITCHES_ON_AT_TICK;
        assert_converges_in_32_ticks("the lamp's toggle, room A", tick, ROOM_A);
    }

    #[test]
    fn room_as_probes_make_nine_tenths_of_the_doors_opening_in_32_ticks() {
        assert_converges_in_32_ticks("the door's opening, room A", DOOR_OPENS_AT_TICK, ROOM_A);
    }

    /// The most any colour channel of `frames`' pixels departs from its median
    /// over them, in 8-bit steps, and how many channels depart by more than one.
    fn departure_from_median(frames: &[Vec<u8>]) -> (u8, usize) {
        let colour_channels = (0..frames[0].len()).filter(|channel| channel % 4 != 3);
        let departures = colour_channels.map(|channel| {
            let mut values: Vec<u8> = frames.iter().map(|frame| frame[channel]).collect();
            values.sort_unstable();
            let median = values[values.len() / 2];
            values
                .iter()
                .map(|value| value.abs_diff(median))
                .max()
                .unwrap_or(0)
        });
        departures.fold((0, 0), |(largest, over_one), departure| {
            (
                largest.max(departure),
                over_one + usize::from(departure > 1),
            )
        })
    }

    /// `house` as it spawns, before its first Tick, holds still: seen from the
    /// yard and from room B, lit by the sun through its window, with the Probes
    /// converged before the first of 64 frames, no pixel's 8-bit value leaves
    /// one step of its median over them.
    #[test]
    fn house_held_still_keeps_every_pixel_within_one_step_of_its_median_over_64_frames() {
        let Some(context) = gpu_context() else {
            return;
        };
        const YARD_FRAME: u32 = 750;
        const ROOM_B_FRAME: u32 = 1320;
        let house = ReferenceScene::House;
        for golden_frame in [YARD_FRAME, ROOM_B_FRAME] {
            let frames: Vec<u32> = (0..64).collect();
            let (pixels, _, _) = render_frames(
                &context,
                house,
                DVec3::ZERO,
                &|_| house.camera_at(golden_frame, DVec3::ZERO),
                160,
                90,
                frames.clone(),
                &frames,
                ReadBack::Target,
                Duration::ZERO,
                RenderSwitches {
                    probes: true,
                    wait_for_static_tlas: true,
                    ..RenderSwitches::default()
                },
                FrameWait::Block,
                ..,
                ProbeHold::FirstDrawn,
            )
            .expect("capture failed");
            let (largest, over_one) = departure_from_median(&pixels);
            let figures = format!(
                "the view of frame {golden_frame}: {largest} steps from the median at most, \
                 {over_one} channels over one"
            );
            writeln!(std::io::stderr(), "{figures}").ok();
            assert!(largest <= 1, "{figures}");
        }
    }

    #[test]
    fn probe_rays_are_unit_directions_spread_over_the_sphere() {
        let directions = probe_ray_directions().map(|[x, y, z, _]| glam::vec3(x, y, z));
        for direction in directions {
            assert!((direction.length() - 1.0).abs() < 1e-6, "{direction}");
        }
        let mean = directions.iter().sum::<glam::Vec3>() / PROBE_RAYS as f32;
        assert!(mean.length() < 1.0 / PROBE_RAYS as f32, "{mean}");
    }

    #[test]
    fn ray_edges_tile_the_sphere_and_each_texel_weighs_those_facing_it_in_order() {
        let edges = probe_ray_edges(&probe_ray_directions());
        let bordered = edges.iter().filter(|edge| edge.length > 0.0).count();
        // Four cells meeting at a corner of the diagram take one edge fewer.
        assert!((PROBE_RAY_EDGES as usize - 8..=PROBE_RAY_EDGES as usize).contains(&bordered));
        let table = probe_texel_edges(&edges);
        let (side, texels) = (
            IRRADIANCE_SIDE_TEXELS,
            table.len() / PROBE_TEXEL_EDGES as usize,
        );
        for texel in 0..texels {
            let direction = probe_map_direction([texel as u32 % side, texel as u32 / side]);
            let weights = edges.iter().map(|edge| probe_edge_weight(direction, edge));
            let facing: Vec<(u32, f32)> = (0..)
                .zip(weights)
                .filter(|&(_, weight)| weight != 0.0)
                .collect();
            assert!(
                facing.len() >= PROBE_TEXEL_EDGES as usize - 16,
                "texel {texel}"
            );
            let expected = facing.into_iter().chain(std::iter::repeat((0, 0.0)));
            for (entry, (edge, weight)) in (0..PROBE_TEXEL_EDGES as usize).zip(expected) {
                let packed = table[entry * texels + texel];
                let packed_weight = f32::from((packed >> 16) as u16 as i16) / f32::from(i16::MAX);
                assert_eq!(packed & 0xffff, edge, "texel {texel}");
                assert!(
                    (packed_weight - weight).abs() <= 0.5 / f32::from(i16::MAX),
                    "texel {texel}"
                );
            }
        }
    }
}
