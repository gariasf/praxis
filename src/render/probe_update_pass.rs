use crate::assets::{MaterialPool, MeshPool};
use crate::render::bind_groups::{
    PROBE_BLEND_INPUTS, PROBE_SCHEDULE_INPUTS, PROBE_TRACE_INPUTS, RAY_SCENE, compute_pipeline,
    pipeline_layout,
};
use crate::render::bounce_colour::packed_bounce_colour;
use crate::render::probes::{Cascade, PROBE_COUNT};
use crate::render::readback::FrameTimestamps;
use crate::render::renderer::SharedBuffers;
use crate::render::shaders;
use crate::render::{FrameData, PackedBounceColour, RenderCapacities};
use crate::stats::{Counted, FrameRecorder, GpuMemory, GpuMemoryKind};

/// The Probe update's Timed pass, from the start of its schedule to the end
/// of its last blend.
pub(crate) const PROBE_UPDATE_PASS: &str = "probe_update";

pub(crate) const PROBE_RAYS: u32 = 128;

pub(crate) const PROBES_PER_FRAME: u32 = 2_048;

pub(crate) const PROBE_TRACE_WORKGROUP_SIZE: u32 = 64;

/// The share of what a Probe held that an update keeps. With none disabled
/// each is updated once in 8 frames and keeps 0.917 a frame, within DDGI's
/// 0.85 to 0.98 [ref:majercik-2019-ddgi-hysteresis]; 32 frames take 15/16 of
/// a step. Disabled Probes have the rest updated sooner: with five in eight
/// disabled they keep under 0.85 a frame, and at the least 0.71.
pub(crate) const PROBE_HYSTERESIS_PER_UPDATE: f32 = 0.5;

const PROBE_RAYS_PER_FRAME: u32 = PROBES_PER_FRAME * PROBE_RAYS;

/// Frames that update every Probe that is not disabled.
const FRAMES_PER_CYCLE: u64 = PROBE_COUNT.div_ceil(PROBES_PER_FRAME) as u64;

const _: () = assert!(PROBES_PER_FRAME.is_multiple_of(PROBE_TRACE_WORKGROUP_SIZE));
const _: () = assert!(PROBE_RAYS.is_multiple_of(PROBE_TRACE_WORKGROUP_SIZE));

const SLOTS_BYTES: u64 = PROBES_PER_FRAME as u64 * size_of::<u32>() as u64;

/// The Cascade's place, an Anchor and an offset (ADR 0014), and the cycles
/// of updates before the frame's.
#[repr(C)]
#[derive(Copy, Clone, Default, bytemuck::Pod, bytemuck::Zeroable)]
pub struct ProbeUpdateUniform {
    pub cascade_anchor: [i32; 3],
    pub _pad_cascade_anchor: u32,
    pub cascade_offset: [f32; 3],
    pub cycle: u32,
}

/// What the update counts on the GPU: its hits whose fetched triangle misses
/// their point, and the Probes it found disabled as it started.
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub(crate) struct ProbeUpdateCounts {
    pub(crate) hits_off_their_triangle: u32,
    pub(crate) probes_disabled: u32,
}

/// The Cascade it updates, its pipelines and the buffers its groups bind.
pub struct ProbeUpdatePass {
    cascade: Cascade,
    schedule_pipeline: wgpu::ComputePipeline,
    trace_pipeline: wgpu::ComputePipeline,
    classify_pipeline: wgpu::ComputePipeline,
    irradiance_pipeline: wgpu::RenderPipeline,
    depth_moments_pipeline: wgpu::RenderPipeline,
    schedule_bind_group: wgpu::BindGroup,
    trace_bind_group: wgpu::BindGroup,
    blend_bind_group: wgpu::BindGroup,
    uniform_buffer: Counted<wgpu::Buffer>,
    /// Each Instance slot's, written with its Instance.
    bounce_colours: Counted<wgpu::Buffer>,
    /// Those of the frame's Instances, in their order, kept for its memory.
    frame_bounce_colours: Vec<PackedBounceColour>,
    /// A `ProbeUpdateCounts`, which the GPU stats read back.
    counts: Counted<wgpu::Buffer>,
    /// Counted while the groups bind them.
    _buffers: [Counted<wgpu::Buffer>; 3],
    irradiance_view: wgpu::TextureView,
    depth_moments_view: wgpu::TextureView,
    uniform: ProbeUpdateUniform,
    /// Set from the camera of the first frame uploaded.
    placed: bool,
    updates: u64,
}

impl ProbeUpdatePass {
    /// A Cascade and its update, tracing the Ray scene, whose group is of
    /// `ray_scene_layout`, reading `shared`'s buffers and a Bounce colour per
    /// Instance slot of `capacities`, and fetching each hit's triangle from
    /// `mesh_pool`'s.
    pub fn new(
        device: &wgpu::Device,
        memory: &GpuMemory,
        ray_scene_layout: &wgpu::BindGroupLayout,
        shared: &SharedBuffers,
        capacities: &RenderCapacities,
        mesh_pool: &MeshPool,
    ) -> ProbeUpdatePass {
        let cascade = Cascade::new(device, memory);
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
        let rays = buffer(
            "Probe Rays",
            u64::from(PROBE_RAYS_PER_FRAME) * size_of::<[f32; 4]>() as u64,
            wgpu::BufferUsages::STORAGE,
            false,
        );
        let bounce_colours = buffer(
            "Bounce Colours",
            bounce_colours_bytes(capacities.instances),
            wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            false,
        );
        let schedule = buffer(
            "Probe Schedule",
            SLOTS_BYTES + size_of::<u32>() as u64,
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
                ("probe_rays", rays.as_entire_binding()),
                ("probe_states", cascade.states().as_entire_binding()),
                ("probe_schedule", schedule.as_entire_binding()),
                ("probe_update_counts", counts.as_entire_binding()),
            ],
        );

        let trace_layout = PROBE_TRACE_INPUTS.layout(device);
        let trace_shader = device.create_shader_module(shaders::PROBE_TRACE.descriptor());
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
                ("bounce_colours", bounce_colours.as_entire_binding()),
                ("meshes", mesh_pool.mesh_table().as_entire_binding()),
                ("vertices", mesh_pool.vertex_arena().as_entire_binding()),
                ("indices", mesh_pool.index_arena().as_entire_binding()),
                ("probe_update", uniform_buffer.as_entire_binding()),
                ("probe_ray_directions", ray_directions.as_entire_binding()),
                ("probe_slots", slots.clone()),
                ("probe_rays", rays.as_entire_binding()),
                ("probe_update_counts", counts.as_entire_binding()),
            ],
        );

        let blend_layout = PROBE_BLEND_INPUTS.layout(device);
        let blend_shader = device.create_shader_module(shaders::PROBE_BLEND.descriptor());
        let blend_pipeline_layout = pipeline_layout(
            device,
            "Probe Blend Pipeline Layout",
            &[(&PROBE_BLEND_INPUTS, &blend_layout)],
        );
        let blend_pipeline = |entry_point, format| {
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
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                }),
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                multiview_mask: None,
                cache: None,
            })
        };
        let irradiance_pipeline = blend_pipeline("blend_irradiance", cascade.irradiance().format());
        let depth_moments_pipeline =
            blend_pipeline("blend_depth_moments", cascade.depth_moments().format());
        let blend_bind_group = PROBE_BLEND_INPUTS.bind_group(
            device,
            &blend_layout,
            [
                ("probe_ray_directions", ray_directions.as_entire_binding()),
                ("probe_rays", rays.as_entire_binding()),
                ("probe_slots", slots.clone()),
                ("probe_states", cascade.states().as_entire_binding()),
            ],
        );
        let view = |texture: &wgpu::Texture| texture.create_view(&Default::default());
        ProbeUpdatePass {
            irradiance_view: view(cascade.irradiance()),
            depth_moments_view: view(cascade.depth_moments()),
            cascade,
            schedule_pipeline: schedule_pipeline("schedule_probes"),
            trace_pipeline,
            classify_pipeline: schedule_pipeline("classify_probes"),
            irradiance_pipeline,
            depth_moments_pipeline,
            schedule_bind_group,
            trace_bind_group,
            blend_bind_group,
            uniform_buffer,
            bounce_colours,
            frame_bounce_colours: Vec::new(),
            counts,
            _buffers: [ray_directions, rays, schedule],
            uniform: ProbeUpdateUniform::default(),
            placed: false,
            updates: 0,
        }
    }

    pub(crate) fn cascade(&self) -> &Cascade {
        &self.cascade
    }

    /// The last update's `ProbeUpdateCounts`.
    pub fn counts(&self) -> &wgpu::Buffer {
        &self.counts
    }

    pub fn uniform_buffer(&self) -> &wgpu::Buffer {
        &self.uniform_buffer
    }

    /// The most bytes `frame_uploads` gives with the Instance slots of
    /// `capacities`: every buffer it writes, in full.
    pub fn most_uploaded_bytes(capacities: &RenderCapacities) -> u64 {
        size_of::<ProbeUpdateUniform>() as u64 + bounce_colours_bytes(capacities.instances)
    }

    /// What `frame` writes, the buffer, offset and bytes of each: the
    /// uniform, whose Cascade stands where the camera of the first frame
    /// stood, and its Instances' Bounce colours, read from the pools.
    pub fn frame_uploads<'frame>(
        &'frame mut self,
        frame: &'frame FrameData,
        mesh_pool: &MeshPool,
        material_pool: &MaterialPool,
    ) -> impl Iterator<Item = (&'frame wgpu::Buffer, u64, &'frame [u8])> + Clone {
        if !self.placed {
            self.uniform.cascade_anchor = frame.camera.anchor;
            self.uniform.cascade_offset = frame.camera.offset;
            self.placed = true;
        }
        self.uniform.cycle = (self.updates / FRAMES_PER_CYCLE) as u32;
        self.frame_bounce_colours.clear();
        let colours = (frame.instances.iter())
            .map(|instance| packed_bounce_colour(instance, mesh_pool, material_pool));
        self.frame_bounce_colours.extend(colours);
        let colours = &self.frame_bounce_colours;
        let (uniform, buffer) = (bytemuck::bytes_of(&self.uniform), &*self.bounce_colours);
        let colour_writes = frame.instance_writes.iter().map(move |write| {
            let written = bytemuck::cast_slice(&colours[write.instances.clone()]);
            (buffer, bounce_colours_bytes(write.first_slot), written)
        });
        std::iter::once((&*self.uniform_buffer, 0, uniform)).chain(colour_writes)
    }

    /// Records into `encoder` the update of the next Probes that are not
    /// disabled, and of the disabled ones of the cycle's class, tracing the
    /// Ray scene of `ray_scene_bind_group`, timed into
    /// `timestamps` and counted in `recorder`. A Probe's updates replace what
    /// it holds until one has had a sample from its every ray; each later one
    /// keeps the hysteresis of it.
    pub fn record(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        ray_scene_bind_group: &wgpu::BindGroup,
        timestamps: &mut Option<FrameTimestamps<'_>>,
        recorder: &mut FrameRecorder,
    ) {
        let (trace_writes, blend_writes) = timestamps
            .as_mut()
            .map(|timestamps| timestamps.pass(PROBE_UPDATE_PASS).span())
            .unzip();
        encoder.clear_buffer(&self.counts, 0, None);
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some(PROBE_UPDATE_PASS),
                timestamp_writes: trace_writes,
            });
            pass.set_pipeline(&self.schedule_pipeline);
            pass.set_bind_group(PROBE_SCHEDULE_INPUTS.index, &self.schedule_bind_group, &[]);
            pass.dispatch_workgroups(1, 1, 1);
            pass.set_pipeline(&self.trace_pipeline);
            pass.set_bind_group(RAY_SCENE.index, ray_scene_bind_group, &[]);
            pass.set_bind_group(PROBE_TRACE_INPUTS.index, &self.trace_bind_group, &[]);
            pass.dispatch_workgroups(PROBE_RAYS / PROBE_TRACE_WORKGROUP_SIZE, PROBES_PER_FRAME, 1);
            pass.set_pipeline(&self.classify_pipeline);
            pass.set_bind_group(PROBE_SCHEDULE_INPUTS.index, &self.schedule_bind_group, &[]);
            pass.dispatch_workgroups(PROBES_PER_FRAME / PROBE_TRACE_WORKGROUP_SIZE, 1, 1);
        }
        let blends = [
            (&self.irradiance_view, &self.irradiance_pipeline, None),
            (
                &self.depth_moments_view,
                &self.depth_moments_pipeline,
                blend_writes,
            ),
        ];
        for (view, pipeline, timestamp_writes) in blends {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some(PROBE_UPDATE_PASS),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view,
                    resolve_target: None,
                    depth_slice: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                occlusion_query_set: None,
                timestamp_writes,
                multiview_mask: None,
            });
            pass.set_pipeline(pipeline);
            pass.set_bind_group(PROBE_BLEND_INPUTS.index, &self.blend_bind_group, &[]);
            pass.draw(0..6, 0..PROBES_PER_FRAME);
        }
        self.updates += 1;
        recorder.counters.draw_calls += 2;
        recorder.counters.probes_updated = PROBES_PER_FRAME;
        recorder.counters.probe_rays_traced = PROBE_RAYS_PER_FRAME;
    }
}

const fn bounce_colours_bytes(instance_slots: u32) -> u64 {
    instance_slots as u64 * size_of::<PackedBounceColour>() as u64
}

/// Each ray's direction from a Probe, the same every update: a Fibonacci
/// spiral's even spread over the sphere about Y
/// [ref:majercik-2019-ddgi-ray-directions].
fn probe_ray_directions() -> [[f32; 4]; PROBE_RAYS as usize] {
    let golden_angle = std::f64::consts::PI * (3.0 - 5f64.sqrt());
    std::array::from_fn(|ray| {
        let height = 1.0 - (2.0 * ray as f64 + 1.0) / f64::from(PROBE_RAYS);
        let radius = (1.0 - height * height).sqrt();
        let angle = golden_angle * ray as f64;
        [radius * angle.cos(), height, radius * angle.sin(), 0.0].map(|value| value as f32)
    })
}

#[cfg(test)]
mod tests {
    use glam::DVec3;

    use super::*;
    use crate::camera::Camera;
    use crate::capture::{FrameWait, ReadBack, render_frames};
    use crate::render::RenderSwitches;
    use crate::render::probes::{IRRADIANCE_BYTES, PROBE_COUNTS, depth_moments_by_probe};
    use crate::render::shader_function_tests::gpu_context;
    use crate::scenes::ReferenceScene;
    use crate::scenes::house::DOOR_OPENS_AT_TICK;

    /// A Probe in the middle of room A's door, 4 cm thick, is disabled while
    /// the door is shut, and its sphere in the probe view magenta; within the
    /// 40 frames after the door opens it is enabled.
    #[test]
    fn a_probe_in_the_shut_door_is_disabled_until_the_door_opens() {
        let Some(context) = gpu_context() else {
            return;
        };
        let house = ReferenceScene::House;
        let opening = house.frame_running_tick(DOOR_OPENS_AT_TICK);
        // From room A's view at (-1.6, 1.65, -1.3) to the Probe, half a metre along each axis from a
        // camera at (-2.55, 0.65, 1.48), in the leaf over x -2.55 to -1.55 and z 1.96 to 2.
        let camera = |_| Camera {
            position: house.camera_at(0, DVec3::ZERO).position + DVec3::new(-0.95, -1.0, 2.78),
            yaw: std::f32::consts::FRAC_PI_4,
            pitch: std::f32::consts::FRAC_1_SQRT_2.atan(),
            ..house.camera_at(0, DVec3::ZERO)
        };
        let capture = |source| {
            let (frames, _, _) = render_frames(
                &context,
                house,
                DVec3::ZERO,
                &camera,
                64,
                36,
                opening - 16..=opening + 40,
                &[opening - 1, opening + 40],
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
            )
            .expect("capture failed");
            <[Vec<u8>; 2]>::try_from(frames).expect("two frames")
        };
        let [across, levels, deep] = PROBE_COUNTS.map(|count| count as usize);
        let probe = (levels / 2 * deep + deep / 2) * across + across / 2;
        let disabled = capture(ReadBack::Probes)
            .map(|texels| depth_moments_by_probe(&texels[IRRADIANCE_BYTES..])[probe][0][0] < 0.0);
        assert_eq!(disabled, [true, false]);
        let middle = (18 * 64 + 32) * 4;
        let magenta = capture(ReadBack::Target).map(|pixels| {
            let [red, green, blue] = [0, 1, 2].map(|channel| pixels[middle + channel]);
            green < red / 2 && green < blue / 2
        });
        assert_eq!(magenta, [true, false]);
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
}
