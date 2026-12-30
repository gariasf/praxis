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
    LOOKUP_LAGS_SPACINGS, LookupCentre, PROBE_COUNT, anchored_position,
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
/// short of `filled_end` along each axis; the lowest Probe's grid point, in
/// metres from the camera; and the box of them the lookup reads, in Probe indices.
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

/// A Cascade's place in the frame, its filled Probes there, from
/// `filled_first` to short of `filled_end` along each axis, and its updates so
/// far.
#[derive(Clone, Copy)]
struct CascadeUpdates {
    place: CascadePlace,
    filled_first: [u32; 3],
    filled_end: [u32; 3],
    /// Those of the last cycle's updates, each at its update's count modulo
    /// the cycle, `None` where it filled no Probe.
    cycle_places: [Option<CascadePlace>; UPDATES_PER_CYCLE as usize],
    count: u64,
}

/// The CPU's half of the schedule: the Cascade each frame updates, and which
/// Probes count as filled.
struct CascadeTurns {
    cascade_updates: [CascadeUpdates; CASCADE_COUNT],
    /// The frame's.
    updated_cascade: usize,
    /// In a hold, each Cascade's updates since it began.
    held_updates: Option<[u32; CASCADE_COUNT]>,
    /// After a reset, the Frame data whose static Instances rays trace before
    /// an update fills a Probe.
    arrival: Option<u64>,
}

impl CascadeTurns {
    fn new() -> CascadeTurns {
        CascadeTurns {
            cascade_updates: CASCADE_SPACINGS_METRES.map(|spacing_metres| CascadeUpdates {
                place: CascadePlace::about([0; 3], [0.0; 3], spacing_metres),
                filled_first: [0; 3],
                filled_end: [0; 3],
                cycle_places: [None; UPDATES_PER_CYCLE as usize],
                count: 0,
            }),
            updated_cascade: 0,
            held_updates: None,
            arrival: None,
        }
    }

    /// Stands the Cascades about the frame's camera, at `camera_offset` from
    /// `camera_anchor`'s corner, and chooses the one the frame updates.
    fn begin_frame(
        &mut self,
        camera_anchor: [i32; 3],
        camera_offset: [f32; 3],
    ) -> ProbeUpdateUniform {
        for (updates, spacing_metres) in
            (self.cascade_updates.iter_mut()).zip(CASCADE_SPACINGS_METRES)
        {
            updates.place = CascadePlace::about(camera_anchor, camera_offset, spacing_metres);
            (updates.filled_first, updates.filled_end) =
                updates.place.probes_also_in(&updates.cycle_places);
        }
        let updates = self.cascade_updates.iter().map(|cascade| cascade.count);
        self.updated_cascade = first_unfilled(&self.cascade_updates)
            .or_else(|| {
                let held_updates = self.held_updates?;
                (0..CASCADE_COUNT).min_by_key(|&cascade| held_updates[cascade])
            })
            .unwrap_or_else(|| cascade_in_turn(updates.sum()));
        let cycle = self.cascade_updates[self.updated_cascade].count / UPDATES_PER_CYCLE;
        ProbeUpdateUniform {
            updated_cascade: self.updated_cascade as u32,
            cycle: cycle as u32,
        }
    }

    /// Counts the frame's update, whose rays traced the static Instances of
    /// the Frame data up to `traced_through`. While they trace none of a
    /// reset's arrival, or pass through static Instances no build has brought
    /// yet (`awaits_static_build`), no Probe is filled.
    fn end_frame(&mut self, traced_through: u64, awaits_static_build: bool) {
        let updates = &mut self.cascade_updates[self.updated_cascade];
        updates.cycle_places[(updates.count % UPDATES_PER_CYCLE) as usize] = Some(updates.place);
        updates.count += 1;
        if let Some(held_updates) = &mut self.held_updates {
            held_updates[self.updated_cascade] += 1;
        }
        let traces_arrival = (self.arrival).is_none_or(|arrival| traced_through >= arrival);
        if traces_arrival {
            self.arrival = None;
        }
        if !traces_arrival || awaits_static_build {
            self.empty();
        }
    }

    fn empty(&mut self) {
        for updates in &mut self.cascade_updates {
            updates.cycle_places.fill(None);
        }
    }

    fn reset(&mut self, arrival: u64) {
        self.empty();
        self.arrival = Some(arrival);
    }

    fn unfilled(&self) -> bool {
        first_unfilled(&self.cascade_updates).is_some()
    }

    fn hold_next_frame(&mut self) -> bool {
        let held_updates = self.held_updates.get_or_insert_default();
        if *held_updates.iter().min().unwrap_or(&0) >= SETTLED_UPDATES {
            self.held_updates = None;
        }
        self.held_updates.is_some()
    }
}

/// Which Probes each frame updates: the Cascade by its `turns`, and its Probes
/// by `probe_schedule.wgsl`, which also classifies them once traced.
struct UpdateSchedule {
    turns: CascadeTurns,
    schedule_pipeline: wgpu::ComputePipeline,
    classify_pipeline: wgpu::ComputePipeline,
    bind_group: wgpu::BindGroup,
    uniform_buffer: Counted<wgpu::Buffer>,
    uniform: ProbeUpdateUniform,
    /// The frame's slots, then where each Cascade's next ones start.
    slots: Counted<wgpu::Buffer>,
}

impl UpdateSchedule {
    /// `cascades` holds a `ProbeCascade` for each Cascade, `states` their
    /// Probes' words, and `counts` a `ProbeUpdateCounts`; the classification
    /// reads what `rays` found along `ray_directions`.
    fn new(
        device: &wgpu::Device,
        memory: &GpuMemory,
        cascades: &wgpu::Buffer,
        ray_directions: &wgpu::Buffer,
        rays: &wgpu::Buffer,
        states: &wgpu::Buffer,
        counts: &wgpu::Buffer,
    ) -> UpdateSchedule {
        let buffer = |label, size, usage| {
            memory.create_buffer(
                device,
                GpuMemoryKind::Probes,
                &wgpu::BufferDescriptor {
                    label: Some(label),
                    size,
                    usage,
                    mapped_at_creation: false,
                },
            )
        };
        let uniform_buffer = buffer(
            "Probe Update Uniform",
            size_of::<ProbeUpdateUniform>() as u64,
            wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        );
        let slots = buffer(
            "Probe Schedule",
            SLOTS_BYTES + size_of::<[u32; CASCADE_COUNT]>() as u64,
            wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::UNIFORM,
        );
        let schedule_layout = PROBE_SCHEDULE_INPUTS.layout(device);
        let schedule_shader = device.create_shader_module(shaders::PROBE_SCHEDULE.descriptor());
        let schedule_pipeline_layout = pipeline_layout(
            device,
            "Probe Schedule Pipeline Layout",
            &[(&PROBE_SCHEDULE_INPUTS, &schedule_layout)],
        );
        let pipeline = |entry_point| {
            compute_pipeline(
                device,
                &schedule_pipeline_layout,
                &schedule_shader,
                entry_point,
                &[],
            )
        };
        let bind_group = PROBE_SCHEDULE_INPUTS.bind_group(
            device,
            &schedule_layout,
            [
                ("probe_update", uniform_buffer.as_entire_binding()),
                ("probe_cascades", cascades.as_entire_binding()),
                ("probe_ray_directions", ray_directions.as_entire_binding()),
                ("probe_rays", rays.as_entire_binding()),
                ("probe_states", states.as_entire_binding()),
                ("probe_schedule", slots.as_entire_binding()),
                ("probe_update_counts", counts.as_entire_binding()),
            ],
        );
        UpdateSchedule {
            turns: CascadeTurns::new(),
            schedule_pipeline: pipeline("schedule_probes"),
            classify_pipeline: pipeline("classify_probes"),
            bind_group,
            uniform_buffer,
            uniform: ProbeUpdateUniform::default(),
            slots,
        }
    }

    fn slots(&self) -> wgpu::BindingResource<'_> {
        wgpu::BindingResource::Buffer(wgpu::BufferBinding {
            buffer: &self.slots,
            offset: 0,
            size: wgpu::BufferSize::new(SLOTS_BYTES),
        })
    }

    /// Gives the frame's slots to the next Probes of its Cascade.
    fn record_slots(&self, pass: &mut wgpu::ComputePass<'_>) {
        pass.set_pipeline(&self.schedule_pipeline);
        pass.set_bind_group(PROBE_SCHEDULE_INPUTS.index, &self.bind_group, &[]);
        pass.dispatch_workgroups(1, 1, 1);
    }

    /// Writes the word of the Probe in each slot after what its rays found.
    fn record_classification(&self, pass: &mut wgpu::ComputePass<'_>) {
        pass.set_pipeline(&self.classify_pipeline);
        pass.set_bind_group(PROBE_SCHEDULE_INPUTS.index, &self.bind_group, &[]);
        pass.dispatch_workgroups(PROBES_PER_FRAME / PROBE_TRACE_WORKGROUP_SIZE, 1, 1);
    }
}

/// The Cascades it updates, its pipelines and the buffers its groups bind.
pub struct ProbeUpdatePass {
    cascades: Cascades,
    light_grid: LightGrid,
    schedule: UpdateSchedule,
    trace_pipeline: wgpu::ComputePipeline,
    gradient_pipeline: wgpu::ComputePipeline,
    irradiance_pipeline: wgpu::RenderPipeline,
    belonging_pipeline: wgpu::RenderPipeline,
    depth_moments_pipeline: wgpu::RenderPipeline,
    trace_layout: wgpu::BindGroupLayout,
    trace_bind_group: wgpu::BindGroup,
    gradient_bind_group: wgpu::BindGroup,
    blend_bind_group: wgpu::BindGroup,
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
    _buffers: [Counted<wgpu::Buffer>; 4],
    /// Each Cascade's irradiance, its gradient and depth moments.
    layer_views: [[wgpu::TextureView; 3]; CASCADE_COUNT],
    cascade_uniforms: [ProbeCascade; CASCADE_COUNT],
    /// Each Cascade's, `None` until a frame after a reset places it at the
    /// camera.
    lookup_centres: [Option<LookupCentre>; CASCADE_COUNT],
    /// With the `probe_update` Render switch off.
    frozen: bool,
    /// How far the place the lookup boxes follow stands off a still camera:
    /// the `probe_lookup_shift_millimetres` Render switch.
    lookup_shift_metres: glam::DVec3,
    /// The camera of the frame `frame_uploads` last wrote.
    last_camera: Option<([i32; 3], [f32; 3])>,
}

impl ProbeUpdatePass {
    /// The Cascades and their update, tracing the Ray scene, whose group is of
    /// `ray_scene_layout`, reading `shared`'s buffers, fetching each hit's
    /// triangle and Primitive from `mesh_pool`'s and its Material's Bounce
    /// colour from `material_pool`'s, and a miss's sky from `sky_pass`'s
    /// sky-view table; `frozen`, once every Cascade is filled, as `record`
    /// says; its lookup boxes following a place `lookup_shift_metres` off the
    /// camera while it stands still.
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
        lookup_shift_metres: glam::DVec3,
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
        let counts = buffer(
            "Probe Update Counts",
            size_of::<ProbeUpdateCounts>() as u64,
            wgpu::BufferUsages::STORAGE
                | wgpu::BufferUsages::COPY_SRC
                | wgpu::BufferUsages::COPY_DST,
            false,
        );

        let light_grid = LightGrid::new(device, memory, shared, &cascades_buffer, &counts);

        let schedule = UpdateSchedule::new(
            device,
            memory,
            &cascades_buffer,
            &ray_directions,
            &rays,
            cascades.states(),
            &counts,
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
                ("probe_slots", schedule.slots()),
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
                ("probe_slots", schedule.slots()),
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
            schedule,
            trace_pipeline,
            gradient_pipeline,
            irradiance_pipeline,
            belonging_pipeline,
            depth_moments_pipeline,
            trace_layout,
            trace_bind_group,
            gradient_bind_group,
            blend_bind_group,
            cascades_buffer,
            interior_boxes,
            interior_openings,
            counts,
            rays,
            _buffers: [ray_directions, ray_edges, texel_edges, texel_gradients],
            cascade_uniforms: Default::default(),
            lookup_centres: [None; CASCADE_COUNT],
            frozen,
            lookup_shift_metres,
            last_camera: None,
        }
    }

    /// Empties every Cascade, as at the start, and fills none until rays
    /// trace the static Instances of the Frame data numbered `arrival`.
    pub(crate) fn reset(&mut self, arrival: u64) {
        self.schedule.turns.reset(arrival);
        self.lookup_centres = [None; CASCADE_COUNT];
    }

    /// Whether the frame `frame_uploads` last wrote has a Cascade the lookup
    /// reads none of.
    pub(crate) fn unfilled(&self) -> bool {
        self.schedule.turns.unfilled()
    }

    /// Holds the next frame, which the caller draws with nothing moving, in
    /// the hold the first call begins; or, once each Cascade has had
    /// `SETTLED_UPDATES` updates in it, ends it. Returns whether it holds.
    pub(crate) fn hold_next_frame(&mut self) -> bool {
        self.schedule.turns.hold_next_frame()
    }

    /// The layout of `trace_bind_group`, which is of `PROBE_TRACE_INPUTS`.
    pub(crate) fn trace_layout(&self) -> &wgpu::BindGroupLayout {
        &self.trace_layout
    }

    pub(crate) fn trace_bind_group(&self) -> &wgpu::BindGroup {
        &self.trace_bind_group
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
        let still = self.last_camera == Some((camera_anchor, camera_offset));
        self.last_camera = Some((camera_anchor, camera_offset));
        let camera = anchored_position(camera_anchor, camera_offset);
        let followed = camera
            + if still {
                self.lookup_shift_metres
            } else {
                glam::DVec3::ZERO
            };
        let schedule = &mut self.schedule;
        schedule.uniform = schedule.turns.begin_frame(camera_anchor, camera_offset);
        for (cascade, spacing_metres) in CASCADE_SPACINGS_METRES.into_iter().enumerate() {
            let CascadeUpdates {
                place,
                filled_first,
                filled_end,
                ..
            } = schedule.turns.cascade_updates[cascade];
            let (anchor, offset) = anchor_and_offset(place.centre());
            let lag_spacings = LOOKUP_LAGS_SPACINGS[cascade];
            let lag_metres = glam::Vec3::from(lag_spacings).as_dvec3() * f64::from(spacing_metres);
            let lookup_centre = self.lookup_centres[cascade]
                .get_or_insert(LookupCentre::at(followed))
                .follow(followed, lag_metres);
            let (lookup_first, lookup_last) =
                place.lookup_box(lookup_centre, lag_spacings, filled_first, filled_end);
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
        let uniforms = [
            (
                &*self.schedule.uniform_buffer,
                0,
                bytemuck::bytes_of(&self.schedule.uniform),
            ),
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
    /// hysteresis of it. Frozen, with every Cascade filled, it records no update but
    /// counts it as one, so the Cascades follow the camera as they would.
    pub fn record(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        ray_scene: &RayScene,
        timestamps: &mut Option<FrameTimestamps<'_>>,
        recorder: &mut FrameRecorder,
    ) {
        encoder.clear_buffer(&self.counts, 0, None);
        let updated_cascade = self.schedule.turns.updated_cascade;
        if !self.frozen || self.unfilled() {
            self.record_update(encoder, ray_scene, timestamps);
            recorder.counters.draw_calls += 3;
            recorder.counters.probes_updated[updated_cascade] = PROBES_PER_FRAME;
            recorder.counters.probe_rays_traced = PROBE_RAYS_PER_FRAME;
        }
        self.schedule.turns.end_frame(
            ray_scene.bound_traced_through(),
            ray_scene.awaits_its_first_static_build(),
        );
        if let Some(held_updates) = self.schedule.turns.held_updates {
            recorder.counters.probe_hold_frames = held_updates.iter().sum();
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
            self.schedule.record_slots(&mut pass);
            self.light_grid.record(&mut pass);
            pass.set_pipeline(&self.trace_pipeline);
            pass.set_bind_group(RAY_SCENE.index, ray_scene.bind_group(), &[]);
            pass.set_bind_group(PROBE_TRACE_INPUTS.index, &self.trace_bind_group, &[]);
            pass.dispatch_workgroups(PROBE_RAYS / PROBE_TRACE_WORKGROUP_SIZE, PROBES_PER_FRAME, 1);
            pass.set_pipeline(&self.gradient_pipeline);
            pass.set_bind_group(PROBE_GRADIENT_INPUTS.index, &self.gradient_bind_group, &[]);
            pass.dispatch_workgroups(PROBES_PER_FRAME, 1, 1);
            self.schedule.record_classification(&mut pass);
        }
        let [irradiance_view, gradient_view, depth_moments_view] =
            &self.layer_views[self.schedule.turns.updated_cascade];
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
fn first_unfilled(cascades: &[CascadeUpdates; CASCADE_COUNT]) -> Option<usize> {
    let no_cage_filled = |cascade: &CascadeUpdates| {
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
    use crate::assets::pools::tests::read_storage;
    use crate::camera::Camera;
    use crate::capture::{FrameWait, ProbeCapture, ProbeHold, ReadBack, render_frames};
    use crate::gpu::GpuContext;
    use crate::render::RenderSwitches;
    use crate::render::probes::{IRRADIANCE_BYTES, PROBE_COUNTS, irradiance_by_probe};
    use crate::render::shader_function_tests::gpu_context;
    use crate::scenes::ReferenceScene;
    use crate::scenes::house::{DOOR_OPENS_AT_TICK, LAMP_SWITCHES_ON_AT_TICK, SUN_STEPS_AT_TICK};
    use crate::stats::FrameStats;

    /// The Cascade each of the next `frames` frames updates, the camera at the
    /// corner of `camera_anchor` and rays tracing the static Instances of the
    /// Frame data up to `traced_through`, or with `awaits_static_build` none.
    fn cascades_updated(
        turns: &mut CascadeTurns,
        camera_anchor: [i32; 3],
        (traced_through, awaits_static_build): (u64, bool),
        frames: usize,
    ) -> Vec<usize> {
        let updated_cascade = |_| {
            let uniform = turns.begin_frame(camera_anchor, [0.0; 3]);
            turns.end_frame(traced_through, awaits_static_build);
            uniform.updated_cascade as usize
        };
        (0..frames).map(updated_cascade).collect()
    }

    /// The Cascades in the order they fill, finest first, 8 updates each.
    fn filling_order() -> Vec<usize> {
        (0..32).map(|frame| frame / 8).collect()
    }

    /// Once filled, the finest Cascade takes 12 frames of 16, the next 2 and
    /// each other 1, until a jump leaves them all to fill again.
    #[test]
    fn the_cascades_fill_finest_first_then_take_turns_until_a_jump() {
        let mut turns = CascadeTurns::new();
        let traced = (0, false);
        let filling = cascades_updated(&mut turns, [0; 3], traced, 32);
        assert_eq!(filling, filling_order());
        let in_turn = [0, 0, 0, 1, 0, 0, 0, 2, 0, 0, 0, 1, 0, 0, 0, 3];
        let filled = cascades_updated(&mut turns, [0; 3], traced, 48);
        assert_eq!(filled, in_turn.repeat(3));
        let after_a_jump = cascades_updated(&mut turns, [1_000, 0, 0], traced, 32);
        assert_eq!(after_a_jump, filling_order());
    }

    #[test]
    fn a_hold_ends_once_each_cascade_has_had_64_updates_in_it() {
        let mut turns = CascadeTurns::new();
        cascades_updated(&mut turns, [0; 3], (0, false), 37);
        for _ in 0..2 {
            let mut held_updates = [0; CASCADE_COUNT];
            for _ in 0..256 {
                assert!(turns.hold_next_frame(), "after {held_updates:?}");
                held_updates[cascades_updated(&mut turns, [0; 3], (0, false), 1)[0]] += 1;
            }
            assert_eq!(held_updates, [64; CASCADE_COUNT]);
            assert!(!turns.hold_next_frame());
        }
    }

    /// Until rays trace the static Instances of a reset's arrival, and while
    /// they pass through some no build has brought, the updates fill nothing.
    #[test]
    fn a_reset_empties_the_cascades_until_rays_trace_its_arrival() {
        let mut turns = CascadeTurns::new();
        cascades_updated(&mut turns, [0; 3], (4, false), 32);
        turns.begin_frame([0; 3], [0.0; 3]);
        assert!(!turns.unfilled());
        turns.reset(5);
        turns.begin_frame([0; 3], [0.0; 3]);
        assert!(turns.unfilled());
        for fills_nothing in [(4, false), (5, true)] {
            let updated = cascades_updated(&mut turns, [0; 3], fills_nothing, 12);
            assert_eq!(updated, [0; 12], "{fills_nothing:?}");
            assert!(turns.unfilled());
        }
        let filling = cascades_updated(&mut turns, [0; 3], (5, false), 32);
        assert_eq!(filling, filling_order());
        turns.begin_frame([0; 3], [0.0; 3]);
        assert!(!turns.unfilled());
    }

    /// A frame's update: its Cascade, as the frame began, and the state index
    /// of the Probe in each slot.
    struct ScheduledUpdate {
        cascade: usize,
        updates: CascadeUpdates,
        slots: Vec<u32>,
    }

    /// The updates of a frame with the camera at each of `cameras_metres` along
    /// X, on buffers alone, of Probes whose words no update changes: disabled
    /// where `is_disabled` says of their index in their Cascade.
    fn scheduled_updates(
        context: &GpuContext,
        is_disabled: impl Fn(u32) -> bool,
        cameras_metres: impl Iterator<Item = f32>,
    ) -> Vec<ScheduledUpdate> {
        /// `probes.wgsl`'s `PROBE_FILLED` and `PROBE_DISABLED`, on their grid points.
        const FILLED_WORD: u32 = 2;
        const DISABLED_WORD: u32 = 3;
        let (device, queue) = (&context.device, &context.queue);
        let memory = GpuMemory::new(false, 0.25);
        let buffer = |size, usage| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("Schedule Test"),
                size,
                usage: usage | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        };
        let words: Vec<u32> = (0..CASCADE_COUNT as u32 * PROBE_COUNT)
            .map(|index| match is_disabled(index % PROBE_COUNT) {
                true => DISABLED_WORD,
                false => FILLED_WORD,
            })
            .collect();
        let vector_bytes = size_of::<[f32; 4]>() as u64;
        let (uniform, storage) = (wgpu::BufferUsages::UNIFORM, wgpu::BufferUsages::STORAGE);
        let cascades = buffer(size_of::<[ProbeCascade; CASCADE_COUNT]>() as u64, uniform);
        let ray_directions = buffer(u64::from(PROBE_RAYS) * vector_bytes, uniform);
        let rays = buffer(u64::from(PROBE_RAYS_PER_FRAME) * vector_bytes, storage);
        let states = buffer(size_of_val(words.as_slice()) as u64, storage);
        let counts = buffer(size_of::<ProbeUpdateCounts>() as u64, storage);
        queue.write_buffer(&states, 0, bytemuck::cast_slice(&words));
        let mut schedule = UpdateSchedule::new(
            device,
            &memory,
            &cascades,
            &ray_directions,
            &rays,
            &states,
            &counts,
        );
        let scheduled = |camera_metres| {
            let uniform = schedule
                .turns
                .begin_frame([0; 3], [camera_metres, 0.0, 0.0]);
            let cascade_uniforms = schedule.turns.cascade_updates.map(|updates| ProbeCascade {
                scroll: updates.place.scroll(),
                filled_first: updates.filled_first,
                filled_end: updates.filled_end,
                ..ProbeCascade::default()
            });
            queue.write_buffer(&schedule.uniform_buffer, 0, bytemuck::bytes_of(&uniform));
            queue.write_buffer(&cascades, 0, bytemuck::cast_slice(&cascade_uniforms));
            let mut encoder = device.create_command_encoder(&Default::default());
            schedule.record_slots(&mut encoder.begin_compute_pass(&Default::default()));
            queue.submit([encoder.finish()]);
            let cascade = schedule.turns.updated_cascade;
            let updates = schedule.turns.cascade_updates[cascade];
            schedule.turns.end_frame(0, false);
            ScheduledUpdate {
                cascade,
                updates,
                slots: read_storage(context, &schedule.slots, PROBES_PER_FRAME as usize),
            }
        };
        cameras_metres.map(scheduled).collect()
    }

    /// Any 8 consecutive updates of a Cascade give each Probe not disabled a
    /// slot, no update gives a Probe two, and, once the finest is filled, a
    /// disabled Probe of it gets one in one cycle of four.
    #[test]
    fn eight_updates_of_a_cascade_reach_each_probe_not_disabled_and_one_cycle_of_four_the_others() {
        let Some(context) = gpu_context() else {
            return;
        };
        type IsDisabled = fn(u32) -> bool;
        let cases: [(&str, IsDisabled); 4] = [
            ("none", |_| false),
            ("every other", |probe| probe % 2 == 1),
            ("one block", |probe| (64..128).contains(&probe)),
            ("all", |_| true),
        ];
        for (disabled, is_disabled) in cases {
            let updates = scheduled_updates(&context, is_disabled, std::iter::repeat_n(0.0, 96));
            for cascade in 0..CASCADE_COUNT {
                let reached: Vec<Vec<bool>> = (updates.iter())
                    .filter(|update| update.cascade == cascade)
                    .map(|update| {
                        let mut reached = vec![false; PROBE_COUNT as usize];
                        for &slot in &update.slots {
                            let probe = slot.checked_sub(cascade as u32 * PROBE_COUNT);
                            let given = probe.and_then(|probe| reached.get_mut(probe as usize));
                            let given = given.expect("a Probe of the update's Cascade");
                            assert!(!*given, "{disabled} disabled: slot {slot} given twice");
                            *given = true;
                        }
                        reached
                    })
                    .collect();
                assert!(reached.len() >= 12);
                let cycles_reaching = |updates: &[Vec<bool>], probe: u32| {
                    let cycles = updates.chunks(8);
                    cycles
                        .filter(|cycle| cycle.iter().any(|reached| reached[probe as usize]))
                        .count()
                };
                for (first, window) in reached.windows(8).enumerate() {
                    let missed = (0..PROBE_COUNT)
                        .find(|&probe| !is_disabled(probe) && cycles_reaching(window, probe) == 0);
                    assert_eq!(
                        missed, None,
                        "{disabled} disabled: Cascade {cascade}, updates from {first}"
                    );
                }
                if cascade == 0 {
                    for probe in (0..PROBE_COUNT).filter(|&probe| is_disabled(probe)) {
                        let cycles = cycles_reaching(&reached[8..40], probe);
                        assert_eq!(cycles, 1, "{disabled} disabled: Probe {probe}");
                    }
                }
            }
        }
    }

    /// Where every word says disabled, so that only a Probe taken as empty is
    /// sure of a slot, each Probe the CPU counts as filled has had one where it
    /// stands, as the camera walks 19 m and the Cascades step.
    #[test]
    fn a_probe_counts_as_filled_only_after_a_slot_has_reached_it_where_it_stands() {
        let Some(context) = gpu_context() else {
            return;
        };
        let cameras_metres = (0..96u16).map(|frame| 0.3 * f32::from(frame.saturating_sub(32)));
        let updates = scheduled_updates(&context, |_| true, cameras_metres);
        let mut reached_at_metres = vec![None; CASCADE_COUNT * PROBE_COUNT as usize];
        let mut partly_filled = 0;
        for (frame, update) in updates.iter().enumerate() {
            let CascadeUpdates {
                place,
                filled_first,
                filled_end,
                ..
            } = update.updates;
            partly_filled += usize::from((1..PROBE_COUNTS[0]).contains(&filled_end[0]));
            let scroll = place.scroll();
            let spacing_metres = f64::from(CASCADE_SPACINGS_METRES[update.cascade]);
            // Its index along each axis and its grid point along X, the axis of the walk.
            let standing = |probe: u32| {
                let [across, levels, deep] = PROBE_COUNTS;
                let stored = [
                    probe % across,
                    probe / (across * deep) % levels,
                    probe / across % deep,
                ];
                let standing: [u32; 3] = std::array::from_fn(|axis| {
                    (stored[axis] + PROBE_COUNTS[axis] - scroll[axis]) % PROBE_COUNTS[axis]
                });
                let metres = place.first_probe().x + f64::from(standing[0]) * spacing_metres;
                (standing, metres)
            };
            let first_probe = update.cascade as u32 * PROBE_COUNT;
            for probe in first_probe..first_probe + PROBE_COUNT {
                let (standing, metres) = standing(probe);
                let filled = (0..3)
                    .all(|axis| (filled_first[axis]..filled_end[axis]).contains(&standing[axis]));
                assert!(
                    !filled || reached_at_metres[probe as usize] == Some(metres),
                    "frame {frame}: Probe {probe} counts as filled at {standing:?}"
                );
            }
            for &probe in &update.slots {
                reached_at_metres[probe as usize] = Some(standing(probe).1);
            }
        }
        assert!(partly_filled > 32, "{partly_filled} updates after a step");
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
    /// 15,960 lx, and in all but 3.5 in 100 of the texels' channels within
    /// 20 lx, two steps of RGBA16F above 16,384, as a hit past the finest
    /// Cascade takes a wider one's light until a step brings the finest's
    /// Probes to it. That wider one carries its light to the hit over up to its
    /// own spacing, so it differs most from the finest's: on the M4 Pro the
    /// most is 176 lx, and 0.51 in 100 of the channels differ by over 20 lx.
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
    /// 15,960 lx, and on the M4 Pro to the bit.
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
    /// 672 lx, and 43 in 10,000 change so.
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
