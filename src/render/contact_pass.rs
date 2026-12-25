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
    cascades: wgpu::Buffer,
}

/// The pass's bind groups over the render targets, a dispatch each, and
/// the targets' size.
pub struct ContactTargetGroups {
    groups: [wgpu::BindGroup; 4],
    size: (u32, u32),
}

impl ContactPass {
    /// The pass, reading `shared`'s camera and the Cascades in `cascades`.
    pub fn new(
        device: &wgpu::Device,
        shared: &SharedBuffers,
        cascades: wgpu::Buffer,
    ) -> ContactPass {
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
            cascades,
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
                "probe_cascades" => self.cascades.as_entire_binding(),
                "near_rays" => view(render_targets.near_rays()),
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

    /// Records the pass into `encoder`, after the near rays' dispatches, if
    /// any, timed into `timestamps`.
    pub fn record(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        target_groups: &ContactTargetGroups,
        record_near_rays: impl FnOnce(&mut wgpu::ComputePass<'_>),
        timestamps: &mut Option<FrameTimestamps<'_>>,
    ) {
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some(CONTACT_PASS),
            timestamp_writes: timestamps
                .as_mut()
                .map(|timestamps| timestamps.pass(CONTACT_PASS).compute()),
        });
        record_near_rays(&mut pass);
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

    #[test]
    fn the_contact_term_reaches_the_finest_cascade_spacing_from_a_nominal_reach_of_0_686_metres() {
        assert_eq!(CASCADE_SPACINGS_METRES[0], 1.0);
        assert!((CONTACT_REACH_METRES - 0.686_342).abs() < 1e-6);
        assert!(
            (CONTACT_REACH_METRES * CONTACT_RADIUS_MULTIPLIER - CASCADE_SPACINGS_METRES[0]).abs()
                < 1e-6
        );
    }
}
