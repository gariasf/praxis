//! The contact pass: a compute pass after both culling phases' depth that
//! writes, at every pixel, the visibility of its nearest surface to geometry
//! nearby, which the lit pass scales indirect light by. It is complete each
//! frame, with no history (ADR 0008): XeGTAO's spatial form
//! [ref:xegtao-a5b1686-spatial-only] on a depth chain of its own, at one
//! pixel in each `CONTACT_STRIDE` × `CONTACT_STRIDE`, filtered over depth and
//! normals across rows, then down columns, back to every pixel.

use crate::render::bind_groups::{
    CONTACT_BUILD, CONTACT_DISPATCH_BINDINGS, compute_pipeline, pipeline_layout,
};
use crate::render::probes::CASCADE_SPACINGS_METRES;
use crate::render::readback::FrameTimestamps;
use crate::render::renderer::SharedBuffers;
use crate::render::shaders;
use crate::render::targets::{RenderTargets, SAMPLE_COUNT};

// The pass loads each pixel's samples by index (`contact.wgsl`).
const _: () = assert!(SAMPLE_COUNT == 4);

/// The contact pass's label, and its name in frame stats.
pub(crate) const CONTACT_PASS: &str = "contact_pass";

/// XeGTAO's default radius multiplier, by which it scales the effect radius
/// it is given [ref:xegtao-a5b1686-radius-multiplier].
pub(crate) const CONTACT_RADIUS_MULTIPLIER: f32 = 1.457;

/// The nominal reach, which `CONTACT_RADIUS_MULTIPLIER` scales to the finest
/// Cascade's spacing, so the Probes and the term darken nothing twice.
pub(crate) const CONTACT_REACH_METRES: f32 = CASCADE_SPACINGS_METRES[0] / CONTACT_RADIUS_MULTIPLIER;

/// The term is found at one pixel in each `CONTACT_STRIDE` ×
/// `CONTACT_STRIDE`.
pub(crate) const CONTACT_STRIDE: u32 = 2;

/// Texels along each side of a workgroup's tile.
const CONTACT_TILE_SIZE: u32 = 8;

/// Pixels along each side of the tile a workgroup of the depth chain's
/// dispatch reduces, two per invocation.
const CONTACT_PREFILTER_TILE_SIZE: u32 = 2 * CONTACT_TILE_SIZE;

/// The entry point of each dispatch, in the order the pass records them.
const CONTACT_ENTRY_POINTS: [&str; 4] = [
    "prefilter_depths",
    "horizon_contact",
    "filter_across",
    "filter_down",
];

/// The pass's pipelines and the layouts of their groups 3, a dispatch each,
/// and the camera it binds.
pub struct ContactPass {
    pipelines: [wgpu::ComputePipeline; 4],
    layouts: [wgpu::BindGroupLayout; 4],
    camera: wgpu::Buffer,
}

/// The pass's bind groups over the render targets, a dispatch each, and
/// the targets' size.
pub struct ContactTargetGroups {
    groups: [wgpu::BindGroup; 4],
    size: (u32, u32),
}

impl ContactPass {
    /// The pass, reading `shared`'s camera.
    pub fn new(device: &wgpu::Device, shared: &SharedBuffers) -> ContactPass {
        let shader = device.create_shader_module(shaders::CONTACT.descriptor());
        let layouts = CONTACT_DISPATCH_BINDINGS.map(|names| CONTACT_BUILD.layout_of(device, names));
        let pipelines = std::array::from_fn(|dispatch| {
            let entry_point = CONTACT_ENTRY_POINTS[dispatch];
            let layout =
                pipeline_layout(device, entry_point, &[(&CONTACT_BUILD, &layouts[dispatch])]);
            compute_pipeline(device, &layout, &shader, entry_point, &[])
        });
        ContactPass {
            pipelines,
            layouts,
            camera: wgpu::Buffer::clone(&shared.camera),
        }
    }

    /// The bind groups over `render_targets`.
    pub fn target_groups(
        &self,
        device: &wgpu::Device,
        render_targets: &RenderTargets,
    ) -> ContactTargetGroups {
        let view = wgpu::BindingResource::TextureView;
        let levels = render_targets.contact_depth_levels();
        let resource = |name: &'static str| -> wgpu::BindingResource<'_> {
            match name {
                "camera" => self.camera.as_entire_binding(),
                "depth_target" => view(render_targets.depth()),
                "surface_normals" => view(render_targets.surface_normals()),
                "contact_depths" => view(render_targets.contact_depths()),
                "contact_depth_level_0" => view(&levels[0]),
                "contact_depth_level_1" => view(&levels[1]),
                "contact_depth_level_2" => view(&levels[2]),
                "contact_depth_level_3" => view(&levels[3]),
                "contact_raw_written" | "contact_raw" => view(render_targets.contact_raw()),
                "contact_across_written" | "contact_across" => {
                    view(render_targets.contact_across())
                }
                "contact_written" => view(render_targets.contact()),
                _ => unreachable!("{name} is a binding of CONTACT_BUILD"),
            }
        };
        let groups = std::array::from_fn(|dispatch| {
            let names = CONTACT_DISPATCH_BINDINGS[dispatch];
            CONTACT_BUILD.bind_group(
                device,
                &self.layouts[dispatch],
                names.iter().map(|&name| (name, resource(name))),
            )
        });
        let size = render_targets.contact().texture().size();
        ContactTargetGroups {
            groups,
            size: (size.width, size.height),
        }
    }

    /// Records the pass into `encoder`, timed into `timestamps`, with what
    /// `record_first` records ahead of its own dispatches.
    pub fn record(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        target_groups: &ContactTargetGroups,
        record_first: impl FnOnce(&mut wgpu::ComputePass<'_>),
        timestamps: &mut Option<FrameTimestamps<'_>>,
    ) {
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some(CONTACT_PASS),
            timestamp_writes: timestamps
                .as_mut()
                .map(|timestamps| timestamps.pass(CONTACT_PASS).compute()),
        });
        record_first(&mut pass);
        let (width, height) = target_groups.size;
        let lattice_width = width.div_ceil(CONTACT_STRIDE);
        let lattice_height = height.div_ceil(CONTACT_STRIDE);
        let tiles = |texels: u32| texels.div_ceil(CONTACT_TILE_SIZE);
        let workgroups = [
            (
                width.div_ceil(CONTACT_PREFILTER_TILE_SIZE),
                height.div_ceil(CONTACT_PREFILTER_TILE_SIZE),
            ),
            (tiles(lattice_width), tiles(lattice_height)),
            (tiles(width), tiles(lattice_height)),
            (tiles(width), tiles(height)),
        ];
        let dispatches = self.pipelines.iter().zip(&target_groups.groups);
        for ((pipeline, group), (columns, rows)) in dispatches.zip(workgroups) {
            pass.set_pipeline(pipeline);
            pass.set_bind_group(CONTACT_BUILD.index, group, &[]);
            pass.dispatch_workgroups(columns, rows, 1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::assets::pools::tests::gpu_context;
    use crate::camera::{FIELD_OF_VIEW, projection_matrix};
    use crate::gpu::GpuContext;
    use crate::render::depth_pyramid_pass::tests::{read_texels, read_texture};
    use crate::render::drawn_surfaces::{DrawnTriangle, draw_surfaces};
    use crate::render::sky_pass::tests::shared_buffers;
    use crate::render::uniforms::CameraUniform;
    use crate::stats::gpu_memory::tests::gpu_memory;

    /// The targets' width and height, in pixels.
    const SIDE: u32 = 256;

    /// The floor's height and the wall's plane along z, in metres from the
    /// camera.
    const FLOOR_Y: f32 = -4.0;
    const WALL_Z: f32 = -5.0;

    const WALL_HEIGHT_METRES: f32 = 1.0;

    /// How far from the wall the pass cannot see it: its reach, then what its
    /// filter's taps span of this floor, under 0.2 m.
    const OUT_OF_REACH_METRES: f32 = CONTACT_REACH_METRES * CONTACT_RADIUS_MULTIPLIER + 0.2;

    #[test]
    fn the_contact_term_reaches_the_finest_cascade_spacing_from_a_nominal_reach_of_0_686_metres() {
        assert_eq!(CASCADE_SPACINGS_METRES[0], 1.0);
        assert!((CONTACT_REACH_METRES - 0.686_342).abs() < 1e-6);
        assert!(
            (CONTACT_REACH_METRES * CONTACT_RADIUS_MULTIPLIER - CASCADE_SPACINGS_METRES[0]).abs()
                < 1e-6
        );
    }

    #[test]
    fn an_open_floor_seen_at_a_slant_is_unoccluded() {
        let Some(context) = gpu_context() else {
            return;
        };
        let open = visibilities(&context, &floor(), 1);
        let darkest = |margin: u32| {
            let inside = margin..SIDE - margin;
            (0..SIDE * SIDE)
                .filter(|pixel| {
                    inside.contains(&(pixel % SIDE)) && inside.contains(&(pixel / SIDE))
                })
                .map(|pixel| open[pixel as usize])
                .fold(f32::INFINITY, f32::min)
        };
        let (inside, whole) = (darkest(16), darkest(0));
        assert!(inside >= 0.98, "{inside} away from the target's sides");
        assert!(whole >= 0.97, "{whole} over the target");
    }

    /// What lies past the target's sides is out of the pass's sight, so the
    /// sides only take occlusion away, but for the filter taps they cut off.
    #[test]
    fn a_floor_beside_a_wall_is_no_darker_than_on_a_wider_target() {
        let Some(context) = gpu_context() else {
            return;
        };
        let surfaces = [floor(), wall()].concat();
        let own = visibilities(&context, &surfaces, 1);
        let wider = visibilities(&context, &surfaces, 2);
        for (pixel, (own, wider)) in (0..).zip(own.iter().zip(&wider)) {
            let (column, row) = (pixel % SIDE, pixel / SIDE);
            assert!(
                own - wider >= -0.01,
                "{own} at column {column} of row {row}, {wider} on the wider target"
            );
        }
    }

    /// A wall `h` high and endless to both sides fills
    /// (1 - d / sqrt(d² + h²)) / 2 of the cosine-weighted hemisphere at `d`
    /// from its foot. The pass raises what is left to a power, and hides less
    /// than the wall does, as occlusion fades over its reach.
    #[test]
    fn a_floor_darkens_toward_a_wall_by_no_more_than_the_wall_hides() {
        let Some(context) = gpu_context() else {
            return;
        };
        let visibilities = visibilities(&context, &[floor(), wall()].concat(), 1);
        let mut bands = [(0.0, 0.0); 6];
        for (visibility, distance) in visibilities.into_iter().zip(floor_distances_from_wall()) {
            if !(0.0..1.0).contains(&distance) {
                continue;
            }
            let hidden = (1.0 - distance / distance.hypot(WALL_HEIGHT_METRES)) / 2.0;
            let least = (1.0 - hidden).powf(2.2);
            assert!(
                visibility >= least,
                "{visibility} at {distance} m, under {least}"
            );
            if let Some((sum, pixels)) = bands.get_mut((distance * 10.0) as usize) {
                *sum += visibility;
                *pixels += 1.0;
            }
        }
        // The mean over each tenth of a metre from the wall.
        let means = bands.map(|(sum, pixels)| sum / pixels);
        assert!(means[0] < 0.6, "{means:?}");
        assert!(
            means.windows(2).all(|pair| pair[1] - pair[0] > 0.02),
            "{means:?}"
        );
    }

    #[test]
    fn a_wall_out_of_reach_leaves_the_floor_as_it_was() {
        let Some(context) = gpu_context() else {
            return;
        };
        let open = visibilities(&context, &floor(), 1);
        let walled = visibilities(&context, &[floor(), wall()].concat(), 1);
        let pixels = open.iter().zip(&walled).zip(floor_distances_from_wall());
        let out_of_reach: Vec<_> = pixels
            .filter(|(_, distance)| *distance > OUT_OF_REACH_METRES)
            .collect();
        assert!(!out_of_reach.is_empty());
        for ((open, walled), distance) in out_of_reach {
            assert_eq!(open, walled, "at {distance} m");
        }
    }

    /// An upright bar a pixel wide that steps a pixel aside in every seventh
    /// row, between a nearer plate that hides half of its hemisphere and a
    /// facet turned 80° from it, whose samples weigh next to nothing on it.
    /// The filter reaches a sample along a row that holds both it and the
    /// pixel's column on the bar; the pixels with one in reach lie between
    /// the least and the most of theirs, and the others stay near 1.
    #[test]
    fn a_bar_a_pixel_wide_reads_as_its_samples_do() {
        let Some(context) = gpu_context() else {
            return;
        };
        let bar = |row: u32| {
            let start = 101 + row / 7;
            start..start + 1 + u32::from(row % 7 == 6)
        };
        let axis = |row: usize| view_projection().row(row).truncate().normalize();
        let turn = 80_f32.to_radians();
        let facet_normal = turn.sin() * axis(0) - turn.cos() * axis(3);
        let surfaces: Vec<_> = (0..SIDE)
            .flat_map(|row| {
                let mut facet = facing_rectangle(bar(row).end..SIDE, row..row + 1, 5.0);
                for triangle in &mut facet {
                    triangle.normal = facet_normal.extend(0.0).to_array();
                }
                [
                    facing_rectangle(0..bar(row).start, row..row + 1, 4.6),
                    facing_rectangle(bar(row), row..row + 1, 5.0),
                    facet,
                ]
            })
            .flatten()
            .collect();
        let render_targets = pass_targets(&context, &surfaces, 1);
        let filtered = read_texels(&context, render_targets.contact(), 0);
        let samples = lattice_visibilities(&context, &render_targets);
        // The pixels of a row or column with a sample, 2 beyond the nearest to
        // each side of `pixel`.
        let sampled_near = |pixel: u32| {
            let reach = 2 * CONTACT_STRIDE + pixel % CONTACT_STRIDE;
            (pixel.saturating_sub(reach)..(pixel + reach + 1).min(SIDE))
                .filter(|sampled| sampled % CONTACT_STRIDE == 0)
        };
        for (row, column) in (0..SIDE).flat_map(|row| bar(row).map(move |column| (row, column))) {
            let found: Vec<_> = sampled_near(row)
                .filter(|&sampled_row| bar(sampled_row).contains(&column))
                .flat_map(|sampled_row| {
                    sampled_near(column)
                        .filter(move |sampled_column| bar(sampled_row).contains(sampled_column))
                        .map(move |sampled_column| [sampled_row, sampled_column])
                })
                .map(|pixel| {
                    let [row, column] = pixel.map(|sampled| (sampled / CONTACT_STRIDE) as usize);
                    samples[row * (SIDE / CONTACT_STRIDE) as usize + column]
                })
                .collect();
            let visibility = filtered[(row * SIDE + column) as usize];
            if found.is_empty() {
                assert!(
                    visibility > 0.9,
                    "{visibility} at column {column} of row {row}, with no sample in reach"
                );
                continue;
            }
            let least = found.iter().copied().fold(f32::INFINITY, f32::min);
            let most = found.iter().copied().fold(0.0, f32::max);
            assert!(most < 0.7, "a sample of {most} beside the plate");
            assert!(
                (least - 1e-3..=most + 1e-3).contains(&visibility),
                "{visibility} at column {column} of row {row}, from samples of {least} to {most}"
            );
        }
    }

    /// The camera's projection times its rotation: it looks along -z and 45°
    /// down, at the floor alone where no wall stands, and leans 75° to one
    /// side, so the wall lies on both sides of the pass's slices.
    fn view_projection() -> glam::Mat4 {
        projection_matrix(1.0)
            * glam::Mat4::from_rotation_z(75_f32.to_radians())
            * glam::Mat4::from_rotation_x(45_f32.to_radians())
    }

    /// The rectangle from `corner` along `edges`, which faces `normal`.
    fn rectangle(
        corner: glam::Vec3,
        edges: [glam::Vec3; 2],
        normal: glam::Vec3,
    ) -> [DrawnTriangle; 2] {
        let [near, far] = edges.map(|edge| corner + edge);
        let opposite = near + edges[1];
        [[corner, near, opposite], [corner, opposite, far]].map(|corners| DrawnTriangle {
            corners: corners.map(|position| (view_projection() * position.extend(1.0)).to_array()),
            normal: normal.extend(0.0).to_array(),
        })
    }

    fn floor() -> [DrawnTriangle; 2] {
        rectangle(
            glam::vec3(-60.0, FLOOR_Y, -60.0),
            [120.0 * glam::Vec3::X, 120.0 * glam::Vec3::Z],
            glam::Vec3::Y,
        )
    }

    fn wall() -> [DrawnTriangle; 2] {
        rectangle(
            glam::vec3(-60.0, FLOOR_Y, WALL_Z),
            [120.0 * glam::Vec3::X, WALL_HEIGHT_METRES * glam::Vec3::Y],
            glam::Vec3::Z,
        )
    }

    /// The `columns` and `rows` of pixels, facing the camera `view_depth`
    /// metres before it.
    fn facing_rectangle(
        columns: std::ops::Range<u32>,
        rows: std::ops::Range<u32>,
        view_depth: f32,
    ) -> [DrawnTriangle; 2] {
        let near_plane = view_projection().w_axis.z;
        let corner = |column: u32, row: u32| {
            let clip = |pixel: u32| pixel as f32 / SIDE as f32 * 2.0 - 1.0;
            [
                clip(column) * view_depth,
                -clip(row) * view_depth,
                near_plane,
                view_depth,
            ]
        };
        let forward = view_projection().row(3).truncate();
        let near = corner(columns.start, rows.start);
        let opposite = corner(columns.end, rows.end);
        [
            corner(columns.end, rows.start),
            corner(columns.start, rows.end),
        ]
        .map(|side| DrawnTriangle {
            corners: [near, side, opposite],
            normal: (-forward).extend(0.0).to_array(),
        })
    }

    /// The visibility the pass writes at each pixel of `surfaces`, rows top
    /// first, on a target `widening` times as wide and as high, cut to the
    /// view's own pixels in its middle.
    fn visibilities(context: &GpuContext, surfaces: &[DrawnTriangle], widening: u32) -> Vec<f32> {
        let side = SIDE * widening;
        let render_targets = pass_targets(context, surfaces, widening);
        let texels = read_texels(context, render_targets.contact(), 0);
        let margin = (side - SIDE) / 2;
        (margin..margin + SIDE)
            .flat_map(|row| {
                let start = (row * side + margin) as usize;
                texels[start..start + SIDE as usize].to_vec()
            })
            .collect()
    }

    /// The visibility the pass finds at each lattice texel, before its filter.
    fn lattice_visibilities(context: &GpuContext, render_targets: &RenderTargets) -> Vec<f32> {
        read_texture(
            context,
            "@group(0) @binding(0) var source: texture_2d<u32>;
            @group(0) @binding(1) var<storage, read_write> values: array<f32>;
            @compute @workgroup_size(1)
            fn copy(@builtin(global_invocation_id) texel: vec3<u32>) {
                values[texel.y * textureDimensions(source).x + texel.x] =
                    unpack2x16unorm(textureLoad(source, texel.xy, 0).g).x * 2.0;
            }",
            render_targets.contact_raw(),
            [SIDE / CONTACT_STRIDE; 2],
            1,
        )
    }

    /// The targets once the pass has run on `surfaces`, `widening` times as
    /// wide and as high as the view, which stays in their middle.
    fn pass_targets(
        context: &GpuContext,
        surfaces: &[DrawnTriangle],
        widening: u32,
    ) -> RenderTargets {
        let device = &context.device;
        let memory = gpu_memory(context);
        let shared = shared_buffers(device, &memory);
        let share = 1.0 / widening as f32;
        let widened = glam::Mat4::from_scale(glam::vec3(share, share, 1.0));
        let surfaces: Vec<_> = surfaces
            .iter()
            .map(|triangle| DrawnTriangle {
                corners: triangle
                    .corners
                    .map(|corner| (widened * glam::Vec4::from_array(corner)).to_array()),
                ..*triangle
            })
            .collect();
        let camera = CameraUniform {
            view_proj: (widened * view_projection()).to_cols_array_2d(),
            pixel_size_per_metre: 2.0 * (0.5 * FIELD_OF_VIEW).tan() / SIDE as f32,
            ..CameraUniform::default()
        };
        context
            .queue
            .write_buffer(&shared.camera, 0, bytemuck::bytes_of(&camera));
        let side = SIDE * widening;
        let render_targets = RenderTargets::new(device, &memory, side, side, false);
        draw_surfaces(context, &render_targets, &surfaces);
        let pass = ContactPass::new(device, &shared);
        let target_groups = pass.target_groups(device, &render_targets);
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        pass.record(&mut encoder, &target_groups, |_| (), &mut None);
        context.queue.submit([encoder.finish()]);
        render_targets
    }

    /// How far from the wall, in metres, the floor under each pixel's centre
    /// lies, rows top first; negative past the wall.
    fn floor_distances_from_wall() -> Vec<f32> {
        let from_clip = view_projection().inverse();
        let clip = |pixel: u32| (pixel as f32 + 0.5) / SIDE as f32 * 2.0 - 1.0;
        (0..SIDE * SIDE)
            .map(|pixel| {
                let on_near_plane = glam::vec3(clip(pixel % SIDE), -clip(pixel / SIDE), 1.0);
                let ray = from_clip.project_point3(on_near_plane);
                ray.z * FLOOR_Y / ray.y - WALL_Z
            })
            .collect()
    }
}
