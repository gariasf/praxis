//! The near rays: a few short rays from one pixel of each tile, which find how
//! much of the light the Probes give that pixel stands past the surfaces near
//! it, and how much those send back: the light at a surface split into a near
//! and a far field [ref:arikan-2005-near-and-far-fields], the Probes the far
//! one, with a reach that follows their spacing
//! [ref:kuenlin-2024-snowdrop-rays-to-twice-the-spacing]. They are complete
//! each frame, with no history (ADR 0008), and a filter averages the tiles.

use crate::render::bind_groups::{
    NEAR_RAY_DISPATCH_BINDINGS, NEAR_RAY_TARGETS, PROBE_TRACE_INPUTS, RAY_SCENE, compute_pipeline,
    pipeline_layout,
};
use crate::render::probe_update_pass::ProbeUpdatePass;
use crate::render::shaders;
use crate::render::targets::RenderTargets;

/// Rays each tile traces.
pub(crate) const NEAR_RAYS: u32 = 2;

/// Pixels along each side of a tile.
pub(crate) const NEAR_RAY_TILE: u32 = 8;

/// Tiles along each side of the window whose rays all differ, and which the
/// filter averages.
pub(crate) const NEAR_RAY_WINDOW: u32 = 8;

/// How far a ray reaches, in spacings of the Cascades that light its pixel.
pub(crate) const NEAR_RAY_REACH_SPACINGS: f32 = 3.0;

/// Tiles along each side of a workgroup (`near_rays.wgsl`).
const WORKGROUP_TILES: u32 = 8;

/// The rays' dispatch, then their filter's.
const ENTRY_POINTS: [&str; 2] = ["trace_near_rays", "filter_near_rays"];

/// The near rays' pipelines and the layouts of their groups 1, a dispatch
/// each.
pub struct NearRayPass {
    pipelines: [wgpu::ComputePipeline; 2],
    layouts: [wgpu::BindGroupLayout; 2],
}

/// The bind groups over the render targets, a dispatch each, and the
/// workgroups that cover their tiles.
pub struct NearRayTargetGroups {
    groups: [wgpu::BindGroup; 2],
    workgroups: [u32; 2],
}

impl NearRayPass {
    /// The near rays, tracing the Ray scene, whose group is of
    /// `ray_scene_layout`, and lit by the Probes of `probe_update`.
    pub fn new(
        device: &wgpu::Device,
        ray_scene_layout: &wgpu::BindGroupLayout,
        probe_update: &ProbeUpdatePass,
    ) -> NearRayPass {
        let shader = shaders::NEAR_RAY.create_with_untracked_queries(device);
        let layouts =
            NEAR_RAY_DISPATCH_BINDINGS.map(|names| NEAR_RAY_TARGETS.layout_of(device, names));
        let pipelines = std::array::from_fn(|dispatch| {
            let entry_point = ENTRY_POINTS[dispatch];
            let groups = [
                (&NEAR_RAY_TARGETS, &layouts[dispatch]),
                (&PROBE_TRACE_INPUTS, probe_update.trace_layout()),
                (&RAY_SCENE, ray_scene_layout),
            ];
            // The filter traces nothing, and a pass that binds a TLAS again
            // has its BLASes walked again.
            let groups = &groups[..groups.len() - dispatch];
            let layout = pipeline_layout(device, entry_point, groups);
            compute_pipeline(device, &layout, &shader, entry_point, &[])
        });
        NearRayPass { pipelines, layouts }
    }

    /// The bind groups over `render_targets`, None where they hold no targets
    /// for the near rays.
    pub fn target_groups(
        &self,
        device: &wgpu::Device,
        render_targets: &RenderTargets,
    ) -> Option<NearRayTargetGroups> {
        let near_rays = render_targets.near_rays()?;
        let view = |name: &'static str| match name {
            "depth_target" => render_targets.depth(),
            "surface_normals" => render_targets.surface_normals(),
            "near_rays_raw_written" | "near_rays_raw" => &near_rays.raw,
            "near_rays_written" => &near_rays.filtered,
            _ => unreachable!("{name} is a binding of NEAR_RAY_TARGETS"),
        };
        let groups = std::array::from_fn(|dispatch| {
            let names = NEAR_RAY_DISPATCH_BINDINGS[dispatch];
            NEAR_RAY_TARGETS.bind_group(
                device,
                &self.layouts[dispatch],
                (names.iter()).map(|&name| (name, wgpu::BindingResource::TextureView(view(name)))),
            )
        });
        let tiles = near_rays.filtered.texture().size();
        Some(NearRayTargetGroups {
            groups,
            workgroups: [tiles.width, tiles.height].map(|side| side.div_ceil(WORKGROUP_TILES)),
        })
    }

    /// Records the rays and their filter into `pass`, `ray_scene` the Ray
    /// scene's bind group.
    pub fn record(
        &self,
        pass: &mut wgpu::ComputePass<'_>,
        target_groups: &NearRayTargetGroups,
        ray_scene: &wgpu::BindGroup,
        probe_update: &ProbeUpdatePass,
    ) {
        let [columns, rows] = target_groups.workgroups;
        let probe_inputs = probe_update.trace_bind_group();
        pass.set_bind_group(RAY_SCENE.index, ray_scene, &[]);
        pass.set_bind_group(PROBE_TRACE_INPUTS.index, probe_inputs, &[]);
        for (pipeline, group) in self.pipelines.iter().zip(&target_groups.groups) {
            pass.set_pipeline(pipeline);
            pass.set_bind_group(NEAR_RAY_TARGETS.index, group, &[]);
            pass.dispatch_workgroups(columns, rows, 1);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::f64::consts::{PI, TAU};

    use glam::{Vec3, vec3};

    use super::*;
    use crate::assets::material::MaterialData;
    use crate::assets::pools::tests::{gpu_context, load, mesh};
    use crate::assets::{MaterialPool, MeshPool, PoolCapacities};
    use crate::camera::{FIELD_OF_VIEW, projection_matrix};
    use crate::gpu::GpuContext;
    use crate::render::depth_pyramid_pass::tests::read_texture;
    use crate::render::drawn_surfaces::{DrawnTriangle, draw_surfaces};
    use crate::render::instance::{NO_MATERIAL, padded_columns};
    use crate::render::prepare::InstanceWrite;
    use crate::render::ray_scene::{RayScene, tests::bind_build_of};
    use crate::render::sky_pass::{SkyPass, tests::shared_buffers};
    use crate::render::staging::LoadStaging;
    use crate::render::{
        CameraUniform, FrameData, InstanceData, LightUniform, RenderCapacities, RenderSwitches,
    };
    use crate::stats::gpu_memory::tests::gpu_memory;

    /// The target's width and height, in pixels.
    const SIDE: u32 = 512;
    const TILES: u32 = SIDE / NEAR_RAY_TILE;

    /// The floor's height, in metres from the camera, which looks straight
    /// down at it with the top of its image toward -z.
    const FLOOR_Y: f32 = -1.0;

    /// The light every Probe gives where no Cascade is filled, in lux.
    const AMBIENT_ILLUMINANCE: f32 = 1000.0;

    /// The most a share's two roundings to 16 bits of [0, 2] and the sum of a
    /// window's shares move it.
    const ROUNDING: f64 = 4e-5;

    /// A wall across the view, which faces +z, and the radiance it emits; it
    /// reflects nothing.
    struct Wall {
        z: f32,
        height_metres: f32,
        radiance: f32,
    }

    #[test]
    fn an_open_floor_keeps_all_its_light_though_its_mesh_stands_over_what_is_drawn() {
        let Some(context) = gpu_context() else {
            return;
        };
        for traced_floor_y in [FLOOR_Y, FLOOR_Y + 0.005] {
            for share in shares(&context, traced_floor_y, None) {
                assert!((share - 1.0).abs() <= ROUNDING, "{share}, {traced_floor_y}");
            }
        }
    }

    /// Rays reach 3 spacings: of the coarsest Cascade, 24 m, where none is
    /// filled.
    #[test]
    fn a_wall_past_the_rays_reach_hides_nothing() {
        let Some(context) = gpu_context() else {
            return;
        };
        let least = |z| {
            let wall = Wall {
                z,
                height_metres: 500.0,
                radiance: 0.0,
            };
            shares(&context, FLOOR_Y, Some(wall)).fold(1.0, f64::min)
        };
        assert!(least(-73.0) >= 1.0 - ROUNDING);
        assert!(least(-60.0) < 0.99);
    }

    /// A wall `h` high and endless to both sides leaves open
    /// (1 + d / sqrt(d² + h²)) / 2 of the cosine-weighted hemisphere at `d`
    /// from its foot, more the farther `d` is; so the rays of the floor's tiles
    /// in a window find what it leaves open between their nearest and farthest
    /// edges, and what the wall sends back of the rest.
    #[test]
    fn a_floor_beside_a_wall_keeps_what_the_wall_leaves_open_and_what_it_sends_back() {
        let Some(context) = gpu_context() else {
            return;
        };
        let height_metres = 1.5;
        let floor_metres = -2.0 * FLOOR_Y * (0.5 * FIELD_OF_VIEW).tan();
        let from_wall =
            |row: u32| f64::from(floor_metres * (row as f32 / TILES as f32 - 0.5) + 0.3);
        let open = |metres: f64| (1.0 + metres / metres.hypot(height_metres)) / 2.0;
        let beside = |radiance| -> Vec<f64> {
            let wall = Wall {
                z: -0.3,
                height_metres: height_metres as f32,
                radiance,
            };
            shares(&context, FLOOR_Y, Some(wall)).collect()
        };
        // The Bounce colour holds an emissive to 9 bits.
        let black = beside(0.0);
        let as_bright_as_the_probes = beside(AMBIENT_ILLUMINANCE / std::f32::consts::PI);
        let reach = NEAR_RAY_WINDOW / 2;
        let first_row = (0..TILES).find(|&row| from_wall(row) >= 0.0);
        let first_row = first_row.expect("the view holds floor");
        for row in first_row..TILES {
            let rows = row.saturating_sub(reach).max(first_row)..(row + reach).min(TILES);
            let (least, most) = (open(from_wall(rows.start)), open(from_wall(rows.end)));
            let tolerance = most_rows_err_by(rows);
            assert!(tolerance < 0.1, "{tolerance}");
            // The columns whose windows the target's sides do not cut.
            for column in reach..=TILES - reach {
                let tile = (row * TILES + column) as usize;
                let share = black[tile];
                assert!(
                    (least - tolerance..=most + tolerance).contains(&share),
                    "{share} in row {row}, not from {least} to {most} within {tolerance}"
                );
                let share = as_bright_as_the_probes[tile];
                assert!((share - 1.0).abs() < 1.0 / 512.0, "{share} in row {row}");
            }
        }
    }

    /// The most the share that a wall stops of the rays of `rows` of tiles
    /// differs from what it hides, over walls each 3° around and each 0.1 of
    /// their height farther, up to 5 times it: the rays cosine-weighted, a
    /// window's one in each of 128 strata of their squared sine from the
    /// normal.
    fn most_rows_err_by(rows: std::ops::Range<u32>) -> f64 {
        let cells = rows.flat_map(|row| (0..8).map(move |column| column + 8 * (row % 8)));
        let rays: Vec<[f64; 3]> = cells
            .flat_map(|cell| [0, 1].map(|ray| (f64::from(ray), f64::from(5 * cell % 64))))
            .map(|(ray, turn)| {
                let azimuth = TAU * (0.618_033_988_75 * ray + 0.754_877_666_246_692_8 * turn);
                let squared_sine = (64.0 * ray + turn + 0.5) / 128.0;
                [squared_sine.sqrt(), (1.0 - squared_sine).sqrt(), azimuth]
            })
            .collect();
        let error = |(degrees, distance): (u32, f64)| {
            let around = PI / 180.0 * f64::from(degrees);
            let stopped = rays.iter().filter(|[sine, cosine, azimuth]| {
                cosine * distance < sine * (azimuth - around).cos()
            });
            let hidden = (1.0 - distance / distance.hypot(1.0)) / 2.0;
            (stopped.count() as f64 / rays.len() as f64 - hidden).abs()
        };
        (0..360)
            .step_by(3)
            .flat_map(|degrees| (0..50).map(move |step| (degrees, f64::from(step) / 10.0)))
            .map(error)
            .fold(0.0, f64::max)
    }

    /// The rectangle from `corner` along `edges`, facing their cross product.
    fn corners(corner: Vec3, [along, up]: [Vec3; 2]) -> [Vec3; 4] {
        [corner, corner + along, corner + along + up, corner + up]
    }

    /// The share the pass writes at each tile, rows top first, of a floor and
    /// `wall`, lit by the ambient illuminance alone, with the floor its rays
    /// meet at `traced_floor_y`.
    fn shares(
        context: &GpuContext,
        traced_floor_y: f32,
        wall: Option<Wall>,
    ) -> impl Iterator<Item = f64> {
        let (device, queue) = (&context.device, &context.queue);
        let memory = gpu_memory(context);
        let capacities = PoolCapacities::checked_in();
        let mut staging = LoadStaging::new(device.clone());
        let mut mesh_pool = MeshPool::new(device, &memory, &capacities);
        let mut material_pool =
            MaterialPool::new(device, &memory, &mut staging, &capacities, false);
        let view_projection =
            projection_matrix(1.0) * glam::Mat4::from_rotation_x(TAU as f32 / 4.0);
        let mut frame = FrameData {
            camera: CameraUniform {
                view_proj: view_projection.to_cols_array_2d(),
                pixel_size_per_metre: 2.0 * (0.5 * FIELD_OF_VIEW).tan() / SIDE as f32,
                ..CameraUniform::default()
            },
            ..FrameData::default()
        };

        let glow = MaterialData {
            base_color: [0.0; 4],
            metallic_roughness: [0.0; 4],
            emissive: [wall.as_ref().map_or(0.0, |wall| wall.radiance); 4],
            layers: [MaterialPool::DEFAULT_LAYER; 4],
            extra: [MaterialPool::DEFAULT_LAYER, 0, 0, 0],
        };
        let glow = material_pool.insert(&mut staging, glow).expect("it fits");
        let floor = |y| corners(vec3(-200.0, y, 200.0), [400.0 * Vec3::X, -400.0 * Vec3::Z]);
        let mut drawn = Vec::new();
        let mut add = |drawn_at: [Vec3; 4], traced_at: [Vec3; 4], material_id| {
            let normal = (drawn_at[1] - drawn_at[0])
                .cross(drawn_at[2] - drawn_at[1])
                .normalize();
            drawn.extend([[0, 1, 2], [0, 2, 3]].map(|triangle| {
                DrawnTriangle {
                    corners: triangle
                        .map(|corner| (view_projection * drawn_at[corner].extend(1.0)).to_array()),
                    normal: normal.extend(0.0).to_array(),
                }
            }));
            let mut rectangle = mesh(4, vec![0, 1, 2, 0, 2, 3]);
            for (vertex, position) in rectangle.vertices.iter_mut().zip(traced_at) {
                vertex.position = position.to_array();
            }
            rectangle.bounds = [
                traced_at.into_iter().reduce(Vec3::min),
                traced_at.into_iter().reduce(Vec3::max),
            ]
            .map(|corner| corner.expect("4 corners").to_array());
            let mesh = load(&mut mesh_pool, &mut staging, &rectangle, &[None]).expect("it fits");
            let slot = frame.instances.len();
            frame.instances.push(InstanceData {
                rotation_scale: padded_columns(glam::Mat3::IDENTITY),
                normal_matrix: padded_columns(glam::Mat3::IDENTITY),
                anchor: [0; 3],
                material_id,
                offset: [0.0; 3],
                mesh: mesh.index,
            });
            frame.instance_writes.push(InstanceWrite {
                first_slot: slot as u32,
                instances: slot..slot + 1,
                moving: false,
            });
        };
        add(floor(FLOOR_Y), floor(traced_floor_y), NO_MATERIAL);
        if let Some(wall) = wall {
            let edges = [400.0 * Vec3::X, wall.height_metres * Vec3::Y];
            let at = corners(vec3(-200.0, FLOOR_Y, wall.z), edges);
            add(at, at, glow.index);
        }
        staging.submit(queue);
        mesh_pool.compact_blases(queue);

        let shared = shared_buffers(device, &memory);
        let light = LightUniform {
            ambient_illuminance: [AMBIENT_ILLUMINANCE; 4],
            ..LightUniform::default()
        };
        queue.write_buffer(&shared.camera, 0, bytemuck::bytes_of(&frame.camera));
        queue.write_buffer(&shared.light, 0, bytemuck::bytes_of(&light));
        queue.write_buffer(&shared.instances, 0, bytemuck::cast_slice(&frame.instances));
        let switches = RenderSwitches {
            wait_for_static_tlas: true,
            ..RenderSwitches::default()
        };
        let mut ray_scene = RayScene::new(
            device,
            &memory,
            queue,
            context.backend(),
            switches,
            &RenderCapacities::checked_in(),
        );
        let anchor = bind_build_of(&mut frame, &mut ray_scene, &mesh_pool, context);
        assert_eq!(anchor, [0; 3]);
        let mut probe_update = ProbeUpdatePass::new(
            device,
            &memory,
            ray_scene.layout(),
            &shared,
            &mesh_pool,
            &material_pool,
            &SkyPass::new(device, &memory),
            false,
            glam::DVec3::ZERO,
        );
        for (buffer, offset, bytes) in probe_update.frame_uploads(&frame) {
            queue.write_buffer(buffer, offset, bytes);
        }

        let render_targets = RenderTargets::new(device, &memory, SIDE, SIDE, true);
        draw_surfaces(context, &render_targets, &drawn);
        let pass = NearRayPass::new(device, ray_scene.layout(), &probe_update);
        let target_groups = (pass.target_groups(device, &render_targets)).expect("they are on");
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        pass.record(
            &mut encoder.begin_compute_pass(&wgpu::ComputePassDescriptor::default()),
            &target_groups,
            ray_scene.bind_group(),
            &probe_update,
        );
        queue.submit([encoder.finish()]);
        let near_rays = render_targets.near_rays().expect("they are on");
        read_texture(
            context,
            "@group(0) @binding(0) var source: texture_2d<u32>;
            @group(0) @binding(1) var<storage, read_write> values: array<f32>;
            @compute @workgroup_size(1)
            fn copy(@builtin(global_invocation_id) texel: vec3<u32>) {
                values[texel.y * textureDimensions(source).x + texel.x] =
                    f32(textureLoad(source, texel.xy, 0).g & 0xffffu);
            }",
            &near_rays.filtered,
            [TILES; 2],
            1,
        )
        .into_iter()
        .map(|visibility| f64::from(visibility) / 65535.0 * 2.0)
    }
}
