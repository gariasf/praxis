//! The contact term's prototype pass: a compute pass after the shadow mask
//! pass that writes a visibility per pixel of its nearest surface, which the
//! lit pass multiplies indirect light by, complete each frame. Its form,
//! read from `PRAXIS_CONTACT`, is `rays`, short rays through both TLASes, or
//! `depth`, XeGTAO's spatial form on a depth chain of its own; both are
//! filtered over depth and normals. `PRAXIS_CONTACT_RAYS`,
//! `PRAXIS_CONTACT_REACH` (metres), `PRAXIS_CONTACT_FILTER_RADIUS`,
//! `PRAXIS_CONTACT_SLICES`, `PRAXIS_CONTACT_STEPS`, `PRAXIS_CONTACT_STRIDE`
//! (the term found at one pixel in each stride x stride block, the filter
//! upsampling it) and `PRAXIS_CONTACT_ANY_HIT` (form A's rays end at their
//! first hit) set its constants; `PRAXIS_CONTACT_SEPARABLE` filters rows
//! then columns; `PRAXIS_CONTACT_DISPATCHES` records only the pass's first
//! dispatches, to price each.

use crate::render::bind_groups::{
    CONTACT_ACROSS_BINDINGS, CONTACT_BUILD, CONTACT_DOWN_BINDINGS, CONTACT_FILTER_BINDINGS,
    CONTACT_HORIZON_BINDINGS, CONTACT_PREFILTER_BINDINGS, CONTACT_TRACE_BINDINGS, RAY_SCENE,
    compute_pipeline, pipeline_layout,
};
use crate::render::culling_pass::CullingPass;
use crate::render::ray_scene::RayScene;
use crate::render::readback::FrameTimestamps;
use crate::render::renderer::SharedBuffers;
use crate::render::shaders;
use crate::render::targets::RenderTargets;

/// The contact pass's label, and its name in frame stats.
pub(crate) const CONTACT_PASS: &str = "contact_pass";

const CONTACT_TILE_SIZE: u32 = 8;

/// Pixels along each side of the tile a workgroup of the depth chain's
/// dispatch reduces.
const CONTACT_PREFILTER_TILE_SIZE: u32 = 16;

/// What the contact term is found from.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ContactForm {
    /// Option A: short rays through both TLASes.
    Rays,
    /// Option B: XeGTAO's horizons on the depth chain.
    Depth,
}

impl ContactForm {
    /// The form `PRAXIS_CONTACT` names, if any.
    pub fn from_environment() -> Option<ContactForm> {
        match std::env::var("PRAXIS_CONTACT").ok()?.as_str() {
            "rays" => Some(ContactForm::Rays),
            "depth" => Some(ContactForm::Depth),
            _ => None,
        }
    }
}

/// The pass's constants, each from its variable or its default.
#[derive(Clone, Copy, Debug)]
struct ContactSettings {
    rays: u32,
    reach_metres: f32,
    filter_radius: u32,
    slices: u32,
    steps: u32,
    stride: u32,
    any_hit: bool,
    separable: bool,
    dispatches: usize,
}

impl ContactSettings {
    fn from_environment() -> ContactSettings {
        fn read<T: std::str::FromStr>(name: &str, default: T) -> T {
            std::env::var(name)
                .ok()
                .and_then(|value| value.parse().ok())
                .unwrap_or(default)
        }
        ContactSettings {
            rays: read("PRAXIS_CONTACT_RAYS", 4),
            reach_metres: read("PRAXIS_CONTACT_REACH", 0.5),
            filter_radius: read("PRAXIS_CONTACT_FILTER_RADIUS", 2),
            slices: read("PRAXIS_CONTACT_SLICES", 3),
            steps: read("PRAXIS_CONTACT_STEPS", 3),
            stride: read("PRAXIS_CONTACT_STRIDE", 1u32).max(1),
            any_hit: read("PRAXIS_CONTACT_ANY_HIT", 0u32) != 0,
            separable: read("PRAXIS_CONTACT_SEPARABLE", 0u32) != 0,
            dispatches: read("PRAXIS_CONTACT_DISPATCHES", usize::MAX),
        }
    }

    fn constants(&self) -> [(&'static str, f64); 7] {
        [
            ("CONTACT_RAYS", f64::from(self.rays)),
            ("CONTACT_REACH", f64::from(self.reach_metres)),
            ("CONTACT_FILTER_RADIUS", f64::from(self.filter_radius)),
            ("CONTACT_SLICES", f64::from(self.slices)),
            ("CONTACT_STEPS", f64::from(self.steps)),
            ("CONTACT_STRIDE", f64::from(self.stride)),
            ("CONTACT_ANY_HIT", f64::from(u8::from(self.any_hit))),
        ]
    }
}

/// The pass's pipelines, the layouts of their groups 3, and the buffers it
/// binds.
pub struct ContactPass {
    form: ContactForm,
    settings: ContactSettings,
    /// The first dispatch's: tracing, or the depth chain then the horizons.
    first_pipelines: Vec<wgpu::ComputePipeline>,
    first_layouts: Vec<wgpu::BindGroupLayout>,
    /// The filter's: whole, or across rows then down columns.
    filter_pipelines: Vec<wgpu::ComputePipeline>,
    filter_layouts: Vec<wgpu::BindGroupLayout>,
    camera: wgpu::Buffer,
    instance_offsets: wgpu::Buffer,
}

/// The pass's bind groups over the render targets, one per dispatch, and
/// the targets' size.
pub struct ContactTargetGroups {
    first_groups: Vec<wgpu::BindGroup>,
    filter_groups: Vec<wgpu::BindGroup>,
    size: (u32, u32),
}

impl ContactPass {
    /// The pass in `form`, reading `shared`'s camera and `culling_pass`'s
    /// per-slot offsets, tracing `ray_scene` in form A.
    pub fn new(
        device: &wgpu::Device,
        form: ContactForm,
        ray_scene: &RayScene,
        shared: &SharedBuffers,
        culling_pass: &CullingPass,
    ) -> ContactPass {
        let settings = ContactSettings::from_environment();
        tracing::info!(?form, ?settings, "contact term");
        let shader = shaders::CONTACT.create_with_untracked_queries(device);
        let constants = settings.constants();
        let pipeline = |names: &[&str], traces: bool, entry_point: &str| {
            let layout = CONTACT_BUILD.layout_of(device, names);
            let mut groups = vec![(&CONTACT_BUILD, &layout)];
            if traces {
                groups.push((&RAY_SCENE, ray_scene.layout()));
            }
            let pipeline_layout = pipeline_layout(device, entry_point, &groups);
            let pipeline =
                compute_pipeline(device, &pipeline_layout, &shader, entry_point, &constants);
            (pipeline, layout)
        };
        let first: Vec<_> = match form {
            ContactForm::Rays => vec![pipeline(&CONTACT_TRACE_BINDINGS, true, "trace_contact")],
            ContactForm::Depth => vec![
                pipeline(&CONTACT_PREFILTER_BINDINGS, false, "prefilter_depths"),
                pipeline(&CONTACT_HORIZON_BINDINGS, false, "horizon_contact"),
            ],
        };
        let (first_pipelines, first_layouts) = first.into_iter().unzip();
        let filter: Vec<_> = if settings.separable {
            vec![
                pipeline(&CONTACT_ACROSS_BINDINGS, false, "filter_across"),
                pipeline(&CONTACT_DOWN_BINDINGS, false, "filter_down"),
            ]
        } else {
            vec![pipeline(&CONTACT_FILTER_BINDINGS, false, "filter_contact")]
        };
        let (filter_pipelines, filter_layouts) = filter.into_iter().unzip();
        ContactPass {
            form,
            settings,
            first_pipelines,
            first_layouts,
            filter_pipelines,
            filter_layouts,
            camera: shared.camera.clone(),
            instance_offsets: culling_pass.instance_offsets().clone(),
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
                "instance_offsets" => self.instance_offsets.as_entire_binding(),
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
        let group = |layout: &wgpu::BindGroupLayout, names: &[&'static str]| {
            CONTACT_BUILD.bind_group(
                device,
                layout,
                names.iter().map(|&name| (name, resource(name))),
            )
        };
        let first_names: &[&[&'static str]] = match self.form {
            ContactForm::Rays => &[&CONTACT_TRACE_BINDINGS],
            ContactForm::Depth => &[&CONTACT_PREFILTER_BINDINGS, &CONTACT_HORIZON_BINDINGS],
        };
        let first_groups = self
            .first_layouts
            .iter()
            .zip(first_names)
            .map(|(layout, names)| group(layout, names))
            .collect();
        let filter_names: &[&[&'static str]] = if self.settings.separable {
            &[&CONTACT_ACROSS_BINDINGS, &CONTACT_DOWN_BINDINGS]
        } else {
            &[&CONTACT_FILTER_BINDINGS]
        };
        let filter_groups = self
            .filter_layouts
            .iter()
            .zip(filter_names)
            .map(|(layout, names)| group(layout, names))
            .collect();
        let size = render_targets.contact().texture().size();
        ContactTargetGroups {
            first_groups,
            filter_groups,
            size: (size.width, size.height),
        }
    }

    /// Records the pass into `encoder`, timed into `timestamps`.
    pub fn record(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        target_groups: &ContactTargetGroups,
        ray_scene_bind_group: &wgpu::BindGroup,
        timestamps: &mut Option<FrameTimestamps<'_>>,
    ) {
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some(CONTACT_PASS),
            // A pass with no dispatch writes zeros as its timestamps on Metal.
            timestamp_writes: timestamps
                .as_mut()
                .filter(|_| self.settings.dispatches > 0)
                .map(|timestamps| timestamps.pass(CONTACT_PASS).compute()),
        });
        let (width, height) = target_groups.size;
        let tiles = |tile_size: u32| (width.div_ceil(tile_size), height.div_ceil(tile_size));
        let lattice_tile_size = CONTACT_TILE_SIZE * self.settings.stride;
        let first = self
            .first_pipelines
            .iter()
            .zip(&target_groups.first_groups)
            .enumerate();
        for (index, (pipeline, group)) in first.take(self.settings.dispatches) {
            pass.set_pipeline(pipeline);
            pass.set_bind_group(CONTACT_BUILD.index, group, &[]);
            let tile_size = match (self.form, index) {
                (ContactForm::Rays, _) => {
                    pass.set_bind_group(RAY_SCENE.index, ray_scene_bind_group, &[]);
                    lattice_tile_size
                }
                (ContactForm::Depth, 0) => CONTACT_PREFILTER_TILE_SIZE,
                (ContactForm::Depth, _) => lattice_tile_size,
            };
            let (columns, rows) = tiles(tile_size);
            pass.dispatch_workgroups(columns, rows, 1);
        }
        let filter = self
            .filter_pipelines
            .iter()
            .zip(&target_groups.filter_groups)
            .enumerate();
        let remaining = self
            .settings
            .dispatches
            .saturating_sub(self.first_pipelines.len());
        for (index, (pipeline, group)) in filter.take(remaining) {
            pass.set_pipeline(pipeline);
            pass.set_bind_group(CONTACT_BUILD.index, group, &[]);
            let (columns, rows) = tiles(CONTACT_TILE_SIZE);
            let across = self.settings.separable && index == 0;
            let rows = if across {
                height
                    .div_ceil(self.settings.stride)
                    .div_ceil(CONTACT_TILE_SIZE)
            } else {
                rows
            };
            pass.dispatch_workgroups(columns, rows, 1);
        }
    }
}
