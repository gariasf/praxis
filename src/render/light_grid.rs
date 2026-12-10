use crate::render::bind_groups::{LIGHT_GRID_INPUTS, compute_pipeline, pipeline_layout};
use crate::render::probes::{CASCADE_COUNT, PROBE_COUNTS};
use crate::render::renderer::SharedBuffers;
use crate::render::shaders;
use crate::stats::{Counted, GpuMemory, GpuMemoryKind};

/// The spacings of its Cascade along each side of a cell.
pub(crate) const LIGHT_GRID_CELL_SPACINGS: u32 = 2;

/// Cells along X, Y and Z of each Cascade.
pub(crate) const LIGHT_GRID_COUNTS: [u32; 3] = [
    PROBE_COUNTS[0] / LIGHT_GRID_CELL_SPACINGS,
    PROBE_COUNTS[1] / LIGHT_GRID_CELL_SPACINGS,
    PROBE_COUNTS[2] / LIGHT_GRID_CELL_SPACINGS,
];

/// Lights a cell lists; with its count, a cell is 128 bytes.
pub(crate) const LIGHT_GRID_CELL_LIGHTS: u32 = 31;

/// Cells along each side of the block a workgroup of the fill takes.
pub(crate) const LIGHT_GRID_BLOCK_SIDE: u32 = 4;

/// The most point lights a hit of the Probe update's rays traces a shadow ray
/// toward.
pub(crate) const HIT_POINT_LIGHTS: u32 = 4;

const BLOCK_SPACINGS: u32 = LIGHT_GRID_BLOCK_SIDE * LIGHT_GRID_CELL_SPACINGS;
const _: () = assert!(
    PROBE_COUNTS[0].is_multiple_of(BLOCK_SPACINGS)
        && PROBE_COUNTS[1].is_multiple_of(BLOCK_SPACINGS)
        && PROBE_COUNTS[2].is_multiple_of(BLOCK_SPACINGS)
);

/// The Light grid: each cell of each Cascade's list of the point lights whose
/// range reaches into it, but those kept out of the Probe update, filled each
/// frame for the hits of the Probe update's rays (ADR 0020).
pub(crate) struct LightGrid {
    pipeline: wgpu::ComputePipeline,
    bind_group: wgpu::BindGroup,
    cells: Counted<wgpu::Buffer>,
}

impl LightGrid {
    /// The grid over `cascades`, the Cascades' `ProbeCascade`s, of the lights of
    /// `shared`; its fill adds the lights it has no room for to `counts`, a
    /// `ProbeUpdateCounts`.
    pub(crate) fn new(
        device: &wgpu::Device,
        memory: &GpuMemory,
        shared: &SharedBuffers,
        cascades: &wgpu::Buffer,
        counts: &wgpu::Buffer,
    ) -> LightGrid {
        let cell_count = CASCADE_COUNT as u32 * LIGHT_GRID_COUNTS.iter().product::<u32>();
        let cells = memory.create_buffer(
            device,
            GpuMemoryKind::Probes,
            &wgpu::BufferDescriptor {
                label: Some("Light Grid"),
                size: u64::from(cell_count * (LIGHT_GRID_CELL_LIGHTS + 1))
                    * size_of::<u32>() as u64,
                usage: wgpu::BufferUsages::STORAGE,
                mapped_at_creation: false,
            },
        );
        let layout = LIGHT_GRID_INPUTS.layout(device);
        let bind_group = LIGHT_GRID_INPUTS.bind_group(
            device,
            &layout,
            [
                ("camera", shared.camera.as_entire_binding()),
                ("light", shared.light.as_entire_binding()),
                ("lights", shared.lights.as_entire_binding()),
                ("probe_cascades", cascades.as_entire_binding()),
                ("light_grid", cells.as_entire_binding()),
                ("probe_update_counts", counts.as_entire_binding()),
            ],
        );
        let shader = device.create_shader_module(shaders::LIGHT_GRID_FILL.descriptor());
        let groups = [(&LIGHT_GRID_INPUTS, &layout)];
        let pipeline_layout = pipeline_layout(device, "Light Grid Fill Pipeline Layout", &groups);
        LightGrid {
            pipeline: compute_pipeline(device, &pipeline_layout, &shader, "fill_light_grid", &[]),
            bind_group,
            cells,
        }
    }

    /// Records the fill into `pass`: a workgroup a block of cells, the
    /// Cascades' one after another along Z.
    pub(crate) fn record(&self, pass: &mut wgpu::ComputePass<'_>) {
        let [across, levels, deep] = LIGHT_GRID_COUNTS.map(|count| count / LIGHT_GRID_BLOCK_SIDE);
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(LIGHT_GRID_INPUTS.index, &self.bind_group, &[]);
        pass.dispatch_workgroups(across, levels, deep * CASCADE_COUNT as u32);
    }

    /// Each cell's list, which the trace reads.
    pub(crate) fn cells(&self) -> &wgpu::Buffer {
        &self.cells
    }
}

#[cfg(test)]
mod tests {
    use bevy_ecs::prelude::*;
    use glam::{DVec3, dvec3};

    use crate::capture::{ProbeCapture, read_back};
    use crate::components::{InteriorVolume, PointLight};
    use crate::gpu::GpuContext;
    use crate::render::interior_volumes::tests::{house_state, mean_lux};
    use crate::render::shader_function_tests::gpu_context;
    use crate::scenes::ReferenceScene;
    use crate::scenes::house::Lamp;

    const SWITCHED_ON_FRAME: u32 = 16;
    const LAST_FRAME: u32 = 95;
    const LAMP: PointLight = PointLight {
        color: glam::Vec3::ONE,
        intensity: 10_000.0,
        range: 8.0,
        bounces: true,
    };

    /// `house` with its door shut, with or without its Interior volumes, and
    /// `lamp`, if any, in place of its own from `SWITCHED_ON_FRAME` on: that
    /// frame and `LAST_FRAME` as drawn, and the mean of what the Probes of room
    /// A, then of room B, hold after it, in lux.
    fn lit_by(
        context: &GpuContext,
        lamp: Option<PointLight>,
        with_volumes: bool,
    ) -> ([Vec<u8>; 2], [f64; 2]) {
        let house = ReferenceScene::House;
        let (mut state, target) = house_state(context, (64, 36), true);
        let world = &mut state.simulation.world;
        let mut query = world.query_filtered::<Entity, With<InteriorVolume>>();
        let volumes: Vec<Entity> = query.iter(world).collect();
        for volume in volumes.into_iter().filter(|_| !with_volumes) {
            world.despawn(volume);
        }
        let view = target.create_view(&Default::default());
        let mut images = Vec::new();
        for frame in 0..=LAST_FRAME {
            if let Some(lamp) = lamp
                && frame == SWITCHED_ON_FRAME
            {
                let world = &mut state.simulation.world;
                let mut lamps = world.query_filtered::<Entity, With<Lamp>>();
                let entity = lamps.single(world).expect("one lamp");
                world.entity_mut(entity).insert(lamp);
            }
            (state.update_settled(house.frame_delta())).expect("Chunks load");
            state.render(&view);
            (context.device.poll(wgpu::PollType::wait_indefinitely())).expect("the frame ends");
            if [SWITCHED_ON_FRAME, LAST_FRAME].contains(&frame) {
                images.push(read_back(context, &target).expect("read back failed"));
            }
        }
        let texels = [state.probe_irradiance(), state.probe_depth_moments()].map(|texture| {
            let texture = texture.expect("the Probes are on");
            read_back(context, texture).expect("read back failed")
        });
        let probes = ProbeCapture::new(&texels.concat(), house.camera_at(0, DVec3::ZERO));
        let rooms = [
            (dvec3(-3.5, 0.5, -1.5), dvec3(-0.5, 2.5, 1.5)),
            (dvec3(0.5, 0.5, -1.5), dvec3(3.5, 2.5, 1.5)),
        ];
        (
            images.try_into().expect("two frames"),
            rooms.map(|(first, last)| mean_lux(&probes, first, last)),
        )
    }

    /// Twice the lamp gives room A's Probes twice the light, to 1 in 1,000, and
    /// changes what room B's hold by at most 1/1,024 of its change in room A,
    /// with the Interior volumes and without them: the visibility weight alone
    /// keeps the light from crossing the wall the rooms share.
    #[test]
    fn room_as_lamp_lights_room_as_probes_in_proportion_and_leaves_room_bs() {
        let Some(context) = gpu_context() else {
            return;
        };
        let brighter = PointLight {
            intensity: 2.0 * LAMP.intensity,
            ..LAMP
        };
        let [dark, lit, doubled] =
            [None, Some(LAMP), Some(brighter)].map(|lamp| lit_by(&context, lamp, true).1);
        let figures = format!("dark {dark:?}, lit {lit:?}, doubled {doubled:?} lx");
        let change = lit[0] - dark[0];
        assert!(change > 100.0, "{figures}");
        let proportion = (doubled[0] - dark[0]) / change;
        assert!((proportion - 2.0).abs() < 0.002, "{figures}");
        let room_b_change = (lit[1] - dark[1]).abs();
        assert!(room_b_change * 1_024.0 <= change, "{figures}");
        let [dark, lit] = [None, Some(LAMP)].map(|lamp| lit_by(&context, lamp, false).1);
        let leaked = (lit[1] - dark[1]).abs();
        assert!(
            leaked * 1_024.0 <= change,
            "{figures}; {leaked} lx leaked without"
        );
    }

    /// Switched on, a lamp kept out of the Probe update draws the frame one that
    /// bounces does, as the lit pass reads the Probes of the frame before, and
    /// that frame again once its light would have bounced, within the one
    /// 8-bit step by which the air's haze follows house's turning sun, where
    /// the bounced light moves some channel by more than eight; the Probes of
    /// room A hold what they hold in the dark.
    #[test]
    fn a_lamp_that_does_not_bounce_lights_room_a_directly_alone() {
        let Some(context) = gpu_context() else {
            return;
        };
        let unbouncing = PointLight {
            bounces: false,
            ..LAMP
        };
        let [bouncing, direct, dark] =
            [Some(LAMP), Some(unbouncing), None].map(|lamp| lit_by(&context, lamp, true));
        let [switched_on, last] = direct.0;
        assert!(switched_on == bouncing.0[0] && switched_on != dark.0[0]);
        let largest_step = |first: &[u8], second: &[u8]| {
            (first.iter().zip(second))
                .map(|(first, second)| first.abs_diff(*second))
                .max()
        };
        assert!(largest_step(&last, &switched_on) <= Some(1));
        assert!(largest_step(&last, &bouncing.0[1]) > Some(8));
        assert_eq!(direct.1[0], dark.1[0]);
    }
}
