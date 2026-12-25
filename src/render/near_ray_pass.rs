//! The near rays (#1473): short rays from one pixel of each tile, which find
//! how much of the light the Probes give there stands past nearby surfaces and
//! how much those send back, joined with the contact term before its filter.

use crate::render::bind_groups::{
    NEAR_RAY_DISPATCH_BINDINGS, NEAR_RAY_TARGETS, PROBE_TRACE_INPUTS, RAY_SCENE, compute_pipeline,
    pipeline_layout,
};
use crate::render::probe_update_pass::ProbeUpdatePass;
use crate::render::shaders;
use crate::render::targets::RenderTargets;

const WORKGROUP_SIZE: u32 = 8;

const ENTRY_POINTS: [&str; 2] = ["trace_near_rays", "filter_near_rays"];

pub struct NearRayPass {
    pipelines: [wgpu::ComputePipeline; 2],
    layouts: [wgpu::BindGroupLayout; 2],
}

pub struct NearRayTargetGroups {
    groups: [wgpu::BindGroup; 2],
    tiles: (u32, u32),
}

impl NearRayPass {
    pub fn new(
        device: &wgpu::Device,
        ray_scene_layout: &wgpu::BindGroupLayout,
        probe_update: &ProbeUpdatePass,
    ) -> NearRayPass {
        let shader = shaders::NEAR_RAYS.create_with_untracked_queries(device);
        let layouts =
            NEAR_RAY_DISPATCH_BINDINGS.map(|names| NEAR_RAY_TARGETS.layout_of(device, names));
        let pipelines = std::array::from_fn(|dispatch| {
            let layout = pipeline_layout(
                device,
                ENTRY_POINTS[dispatch],
                &[
                    (&NEAR_RAY_TARGETS, &layouts[dispatch]),
                    (&RAY_SCENE, ray_scene_layout),
                    (&PROBE_TRACE_INPUTS, probe_update.trace_layout()),
                ],
            );
            compute_pipeline(device, &layout, &shader, ENTRY_POINTS[dispatch], &[])
        });
        NearRayPass { pipelines, layouts }
    }

    pub fn target_groups(
        &self,
        device: &wgpu::Device,
        render_targets: &RenderTargets,
    ) -> NearRayTargetGroups {
        let view = wgpu::BindingResource::TextureView;
        let resource = |name: &'static str| match name {
            "depth_target" => view(render_targets.depth()),
            "surface_normals" => view(render_targets.surface_normals()),
            "near_rays_raw_written" | "near_rays_raw" => view(render_targets.near_rays_raw()),
            _ => view(render_targets.near_rays()),
        };
        let size = render_targets.near_rays().texture().size();
        NearRayTargetGroups {
            groups: std::array::from_fn(|dispatch| {
                NEAR_RAY_TARGETS.bind_group(
                    device,
                    &self.layouts[dispatch],
                    NEAR_RAY_DISPATCH_BINDINGS[dispatch]
                        .iter()
                        .map(|&name| (name, resource(name))),
                )
            }),
            tiles: (size.width, size.height),
        }
    }

    /// Records the Light grid's fill, which the Probe update then leaves out,
    /// the rays and their filter into `pass`.
    pub fn record(
        &self,
        pass: &mut wgpu::ComputePass<'_>,
        target_groups: &NearRayTargetGroups,
        ray_scene: &wgpu::BindGroup,
        probe_update: &ProbeUpdatePass,
    ) {
        probe_update.record_light_grid(pass);
        let (columns, rows) = target_groups.tiles;
        for (pipeline, group) in self.pipelines.iter().zip(&target_groups.groups) {
            pass.set_pipeline(pipeline);
            pass.set_bind_group(NEAR_RAY_TARGETS.index, group, &[]);
            pass.set_bind_group(RAY_SCENE.index, ray_scene, &[]);
            pass.set_bind_group(
                PROBE_TRACE_INPUTS.index,
                probe_update.trace_bind_group(),
                &[],
            );
            pass.dispatch_workgroups(
                columns.div_ceil(WORKGROUP_SIZE),
                rows.div_ceil(WORKGROUP_SIZE),
                1,
            );
        }
    }
}
