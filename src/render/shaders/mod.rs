//! The WGSL shader modules, each assembled from ordered parts in this
//! directory, so passes share structs and functions without copying them,
//! after the constants Rust shares with WGSL, the Instance capacity among
//! them in a module given one, the Render switches' overrides and its
//! bindings' declarations, all generated from Rust (`assemble`,
//! `render::bind_groups`). A function under an oracle lives in a shared part,
//! which the oracle harness assembles with its kernel alone.

use crate::assets::material::SLICES_PER_CLASS;
use crate::cooked::{
    MESH_MAX_LODS, MESHLET_MAX_TRIANGLES, MESHLET_MAX_VERTICES, QTANGENT_SMALLEST_W,
};
use crate::render::acceleration_structures::{
    NARROWEST_SHADOW_CLASS_BOUNDS_PER_METRE, SHADOW_WIDTH_CLASSES,
};
use crate::render::bend_pass::BEND_WORKGROUP_SIZE;
#[cfg(any(test, target_vendor = "apple"))]
use crate::render::bind_groups::BLAS_REFIT_MARKERS;
use crate::render::bind_groups::{
    BENDS, BUFFER_VIEW_INPUT, BindGroupDefinition, CONTACT_BUILD, DEPTH_PYRAMID_LEVEL,
    DYNAMIC_TLAS_MARKERS, FRAME, FRAME_DRAW, FROXEL_LISTS, LIGHT_COUNT_INPUT, LIGHT_GRID_INPUTS,
    MAIN_PASS_INPUTS, MATERIALS, NEAR_RAY_TARGETS, PROBE_BLEND_INPUTS, PROBE_GRADIENT_INPUTS,
    PROBE_SCHEDULE_INPUTS, PROBE_TRACE_INPUTS, PROBE_VIEW_INPUTS, RAY_SCENE, SCENE_GEOMETRY,
    SHADOW_MASK_BUILD, SKY_TABLES, TONEMAPPING_INPUT,
};
use crate::render::contact_pass::{
    CONTACT_RADIUS_MULTIPLIER, CONTACT_REACH_METRES, CONTACT_STRIDE,
};
use crate::render::culling_pass::{MAX_WORKGROUPS_PER_DIMENSION, SCAN_BLOCK_SIZE, SLOT_LOD_SHIFT};
use crate::render::depth_pyramid_pass::DEPTH_PYRAMID_TILE_SIZE;
use crate::render::froxel_pass::{
    FIRST_FROXEL_SLICE_DEPTH, FROXEL_COLUMNS, FROXEL_LIGHT_CAPACITY, FROXEL_ROWS, FROXEL_SLICES,
    FROXEL_SLICES_PER_OCTAVE,
};
use crate::render::instance::{ANCHOR_CELL_SIZE, NO_MATERIAL, NO_MESH};
use crate::render::interior_volumes::{INTERIOR_BOX_CAPACITY, INTERIOR_OPENING_CAPACITY};
use crate::render::light_count_pass::LIGHT_COUNT_TILE_SIZE;
use crate::render::light_grid::{
    HIT_POINT_LIGHTS, LIGHT_GRID_BLOCK_SIDE, LIGHT_GRID_CELL_LIGHTS, LIGHT_GRID_CELL_SPACINGS,
};
use crate::render::near_ray_pass::{
    NEAR_RAY_REACH_SPACINGS, NEAR_RAY_TILE, NEAR_RAY_WINDOW, NEAR_RAYS,
};
use crate::render::probe_update_pass::{
    PROBE_HYSTERESIS_PER_UPDATE, PROBE_RAY_EDGES, PROBE_RAYS, PROBE_TEXEL_EDGES,
    PROBE_TRACE_WORKGROUP_SIZE, PROBES_PER_FRAME,
};
use crate::render::probe_view_pass::{
    PROBE_SPHERE_RADIUS_METRES, PROBE_SPHERE_RINGS, PROBE_SPHERE_SEGMENTS,
};
use crate::render::probes::{
    CASCADE_COUNT, CASCADE_FADE_SPACINGS, DEPTH_MOMENTS_SIDE_TEXELS, IRRADIANCE_SIDE_TEXELS,
    LOOKUP_REACH_SPACINGS, MAP_GRID, MAP_LEVELS_ACROSS, PROBE_COUNT, PROBE_COUNTS,
    PROBE_LIGHT_SCALE,
};
#[cfg(test)]
use crate::render::renderer::RenderCapacities;
use crate::render::renderer::RenderSwitches;
use crate::render::shadow_mask_pass::{
    SAMPLE_OFFSETS, SHADOW_EDGE_LIGHTS, SHADOW_MASK_LIGHTS, SHADOW_MASK_TILE_SIZE,
};
use crate::render::sky_pass::{
    AERIAL_PERSPECTIVE_RANGE_KM, AERIAL_PERSPECTIVE_SIZE, GROUND_ALBEDO, MIE_ASYMMETRY,
    MIE_EXTINCTION_PER_KM, MIE_SCALE_HEIGHT_KM, MIE_SCATTERING_PER_KM, MULTIPLE_SCATTERING_SIZE,
    OZONE_ABSORPTION_PER_KM, OZONE_CENTRE_KM, OZONE_HALF_WIDTH_KM, PLANET_RADIUS_KM,
    RAYLEIGH_SCALE_HEIGHT_KM, RAYLEIGH_SCATTERING_PER_KM, SKY_TABLE_TILE_SIZE, SKY_VIEW_SIZE,
    SUN_ANGULAR_RADIUS, TOP_OF_ATMOSPHERE_ILLUMINANCE, TOP_RADIUS_KM, TRANSMITTANCE_SAMPLES,
    TRANSMITTANCE_SIZE,
};
use crate::render::targets::{CONTACT_DEPTH_LEVELS, LUMINANCE_COEFFICIENTS, SAMPLE_COUNT};
use crate::render::tonemapping_pass::DITHER_MASK_SIDE;

/// Every sample of a pixel, a bit each, as WGSL declares `ALL_SAMPLES`.
const ALL_SAMPLES: u32 = (1 << SAMPLE_COUNT) - 1;

// A packed index holds a Meshlet vertex in whole bits.
const _: () = assert!(MESHLET_MAX_VERTICES.is_power_of_two());

// Neither `exclusive_scan`'s doubling stride nor `append_triangles`' index
// wraps under its bound.
const _: () = assert!(SCAN_BLOCK_SIZE <= 1 << 31 && 3 * MESHLET_MAX_TRIANGLES < 1 << 31);

/// One WGSL file of this directory.
#[derive(Clone, Copy)]
pub struct Part {
    /// Its path from the crate root, as errors name it.
    #[cfg_attr(not(test), allow(dead_code))]
    pub path: &'static str,
    pub source: &'static str,
}

/// The part in `$file`, a file of this directory.
macro_rules! part {
    ($file:literal) => {
        Part {
            path: concat!("src/render/shaders/", $file),
            source: include_str!($file),
        }
    };
}

/// π, the structs more than one pass reads, the Anchor composition, the
/// position a depth places at a pixel, the ray and box test, the point
/// light's position, the packed index, the vertex decode, the octahedral
/// codec and the Layer decode.
const COMMON: Part = part!("common.wgsl");

/// The shading terms.
const SHADING: Part = part!("shading.wgsl");

/// The contact term's packing, its filter's tap weight and its noise's step.
const CONTACT_TERM: Part = part!("contact_term.wgsl");

/// The sample of a pixel that shows its nearest surface.
const NEAREST_SAMPLE: Part = part!("nearest_sample.wgsl");

/// The near rays' terms that read no binding.
const NEAR_RAY_TERMS: Part = part!("near_ray_terms.wgsl");

/// The Froxel grid: its slices, and where a Froxel's list starts.
const FROXEL_GRID: Part = part!("froxel_grid.wgsl");

/// Exposed colour as the HDR target stores it.
const HDR: Part = part!("hdr.wgsl");

/// Tracing the Ray scene, which every pass that traces shares.
const RAY_SCENE_TRACING: Part = part!("ray_scene.wgsl");

/// A Cascade's place, a Probe's place in it, its octahedral maps, and the
/// cage of Probes around a point with their weights.
const PROBES: Part = part!("probes.wgsl");

/// An Interior volume's box, the belonging it gives a point, and what an
/// Opening blends it with.
const INTERIOR_VOLUMES: Part = part!("interior_volumes.wgsl");

/// The belonging of a point among the frame's Interior volumes.
const INTERIOR_BELONGING: Part = part!("interior_belonging.wgsl");

/// What the Cascades' Probes about a point light a surface there with, which
/// the lit pass, the near rays and the Probe update's trace read.
const PROBE_LOOKUP: Part = part!("probe_lookup.wgsl");

/// The Light grid's cells, and the one that holds a point.
const LIGHT_GRID: Part = part!("light_grid.wgsl");

/// A hit's Bounce colour, its normal, and the terms of the light it sends
/// back that read no binding.
const HIT_SHADING: Part = part!("hit_shading.wgsl");

/// A ray's hit on the scene, and the light it sends back.
const HIT_RADIANCE: Part = part!("hit_radiance.wgsl");

/// GT7's tone mapping, under Polyphony's MIT notice.
const GT7: Part = part!("gt7.wgsl");

/// What turns exposed colour into display colour, around GT7.
const DISPLAY: Part = part!("display.wgsl");

/// The vertex stage of a pass that writes every pixel of a target.
const FULL_SCREEN: Part = part!("full_screen.wgsl");

/// The atmosphere: its medium, its phase functions, a ray's path through it
/// and its tables' coordinates.
const ATMOSPHERE: Part = part!("atmosphere.wgsl");

/// The transmittance table's read and a view ray.
const SKY_LOOKUP: Part = part!("sky_lookup.wgsl");

/// The sky-view table's read: the sky the camera sees in a direction.
const SKY_VIEW: Part = part!("sky_view.wgsl");

/// A WGSL module: the extensions it enables, the bind groups whose bindings
/// it declares, then its parts in order.
#[derive(Clone, Copy)]
pub struct ShaderModule {
    pub name: &'static str,
    pub enables: &'static [&'static str],
    pub bind_groups: &'static [&'static BindGroupDefinition],
    pub parts: &'static [Part],
    /// The Instance slots its parts read as `INSTANCE_CAPACITY`, which
    /// `with_instance_capacity` sets: a module whose parts read it compiles
    /// only with it.
    pub instance_capacity: Option<u32>,
}

/// The main pass.
pub const MAIN: ShaderModule = ShaderModule {
    name: "main",
    // Each Channel is a binding array of Texture classes (ADR 0017).
    enables: &["wgpu_binding_array"],
    bind_groups: &[&FRAME, &MATERIALS, &SCENE_GEOMETRY, &MAIN_PASS_INPUTS],
    parts: &[
        COMMON,
        SHADING,
        HDR,
        FROXEL_GRID,
        PROBES,
        INTERIOR_VOLUMES,
        ATMOSPHERE,
        SKY_LOOKUP,
        SKY_VIEW,
        part!("sky_draw.wgsl"),
        part!("ambient_light.wgsl"),
        part!("main.wgsl"),
    ],
    instance_capacity: None,
};

/// The main pass with the `probes` Render switch on.
pub const MAIN_WITH_PROBES: ShaderModule = ShaderModule {
    name: "main_with_probes",
    parts: &[
        COMMON,
        SHADING,
        HDR,
        FROXEL_GRID,
        PROBES,
        INTERIOR_VOLUMES,
        INTERIOR_BELONGING,
        PROBE_LOOKUP,
        ATMOSPHERE,
        SKY_LOOKUP,
        SKY_VIEW,
        part!("sky_draw.wgsl"),
        part!("probe_light.wgsl"),
        part!("main.wgsl"),
    ],
    ..MAIN
};

/// The sky pass's stages.
pub const SKY: ShaderModule = ShaderModule {
    name: "sky_tables",
    enables: &[],
    bind_groups: &[&SKY_TABLES],
    parts: &[COMMON, ATMOSPHERE, SKY_LOOKUP, part!("sky_tables.wgsl")],
    instance_capacity: None,
};

/// The shadow mask pass.
pub const SHADOW_MASK: ShaderModule = ShaderModule {
    name: "shadow_mask",
    // It traces rays against both TLAS.
    enables: &["wgpu_ray_query"],
    bind_groups: &[&RAY_SCENE, &SHADOW_MASK_BUILD],
    parts: &[
        COMMON,
        FROXEL_GRID,
        RAY_SCENE_TRACING,
        part!("shadow_mask.wgsl"),
    ],
    instance_capacity: None,
};

/// The contact pass.
pub const CONTACT: ShaderModule = ShaderModule {
    name: "contact",
    enables: &[],
    bind_groups: &[&CONTACT_BUILD],
    parts: &[COMMON, CONTACT_TERM, NEAREST_SAMPLE, part!("contact.wgsl")],
    instance_capacity: None,
};

/// The near rays and their filter.
pub const NEAR_RAY: ShaderModule = ShaderModule {
    name: "near_rays",
    // It traces rays against both TLAS.
    enables: &["wgpu_ray_query"],
    bind_groups: &[&NEAR_RAY_TARGETS, &RAY_SCENE, &PROBE_TRACE_INPUTS],
    parts: &[
        COMMON,
        CONTACT_TERM,
        NEAREST_SAMPLE,
        PROBES,
        INTERIOR_VOLUMES,
        INTERIOR_BELONGING,
        PROBE_LOOKUP,
        RAY_SCENE_TRACING,
        SHADING,
        LIGHT_GRID,
        HIT_SHADING,
        HIT_RADIANCE,
        NEAR_RAY_TERMS,
        part!("near_rays.wgsl"),
    ],
    instance_capacity: None,
};

/// The Probe update's schedule and the classification of its Probes.
pub const PROBE_SCHEDULE: ShaderModule = ShaderModule {
    name: "probe_schedule",
    enables: &[],
    bind_groups: &[&PROBE_SCHEDULE_INPUTS],
    parts: &[COMMON, PROBES, part!("probe_schedule.wgsl")],
    instance_capacity: None,
};

/// The Light grid's fill.
pub const LIGHT_GRID_FILL: ShaderModule = ShaderModule {
    name: "light_grid_fill",
    enables: &[],
    bind_groups: &[&LIGHT_GRID_INPUTS],
    parts: &[COMMON, PROBES, LIGHT_GRID, part!("light_grid_fill.wgsl")],
    instance_capacity: None,
};

/// The Probe update's trace.
pub const PROBE_TRACE: ShaderModule = ShaderModule {
    name: "probe_trace",
    // It traces rays against both TLAS.
    enables: &["wgpu_ray_query"],
    bind_groups: &[&RAY_SCENE, &PROBE_TRACE_INPUTS],
    parts: &[
        COMMON,
        PROBES,
        INTERIOR_VOLUMES,
        INTERIOR_BELONGING,
        PROBE_LOOKUP,
        RAY_SCENE_TRACING,
        SHADING,
        LIGHT_GRID,
        HIT_SHADING,
        HIT_RADIANCE,
        ATMOSPHERE,
        SKY_VIEW,
        part!("probe_trace.wgsl"),
    ],
    instance_capacity: None,
};

/// The sum of the Probe update's irradiance gradients.
pub const PROBE_GRADIENT: ShaderModule = ShaderModule {
    name: "probe_gradient",
    enables: &[],
    bind_groups: &[&PROBE_GRADIENT_INPUTS],
    parts: &[COMMON, HDR, PROBES, part!("probe_gradient.wgsl")],
    instance_capacity: None,
};

/// The Probe update's blends.
pub const PROBE_BLEND: ShaderModule = ShaderModule {
    name: "probe_blend",
    enables: &[],
    bind_groups: &[&PROBE_BLEND_INPUTS],
    parts: &[
        COMMON,
        HDR,
        PROBES,
        INTERIOR_VOLUMES,
        INTERIOR_BELONGING,
        part!("probe_blend.wgsl"),
    ],
    instance_capacity: None,
};

/// The probe view, with the `probe_view` Render switch on.
pub const PROBE_VIEW: ShaderModule = ShaderModule {
    name: "probe_view",
    enables: &[],
    bind_groups: &[&PROBE_VIEW_INPUTS],
    parts: &[COMMON, HDR, PROBES, part!("probe_view.wgsl")],
    instance_capacity: None,
};

/// The culling pass, whose parts read the Instance capacity.
pub const CULLING: ShaderModule = ShaderModule {
    name: "culling",
    enables: &[],
    bind_groups: &[&FRAME, &SCENE_GEOMETRY, &FRAME_DRAW],
    parts: &[COMMON, part!("culling.wgsl")],
    instance_capacity: None,
};

/// The Froxel pass.
pub const FROXEL: ShaderModule = ShaderModule {
    name: "froxel",
    enables: &[],
    bind_groups: &[&FROXEL_LISTS],
    parts: &[COMMON, FROXEL_GRID, part!("froxel.wgsl")],
    instance_capacity: None,
};

/// The light count pass, with the `count_point_lights` Render switch on.
pub const LIGHT_COUNT: ShaderModule = ShaderModule {
    name: "light_count",
    enables: &[],
    bind_groups: &[&LIGHT_COUNT_INPUT],
    parts: &[COMMON, FROXEL_GRID, part!("light_count.wgsl")],
    instance_capacity: None,
};

/// The depth pyramid pass.
pub const DEPTH_PYRAMID: ShaderModule = ShaderModule {
    name: "depth_pyramid",
    enables: &[],
    bind_groups: &[&DEPTH_PYRAMID_LEVEL],
    parts: &[part!("depth_pyramid.wgsl")],
    instance_capacity: None,
};

/// The tonemapping pass.
pub const TONEMAPPING: ShaderModule = ShaderModule {
    name: "tonemapping",
    enables: &[],
    bind_groups: &[&TONEMAPPING_INPUT],
    parts: &[HDR, GT7, DISPLAY, FULL_SCREEN, part!("tonemapping.wgsl")],
    instance_capacity: None,
};

/// The buffer view pass, with the `buffer_view` Render switch naming a
/// buffer.
pub const BUFFER_VIEW: ShaderModule = ShaderModule {
    name: "buffer_view",
    enables: &[],
    bind_groups: &[&BUFFER_VIEW_INPUT],
    parts: &[
        COMMON,
        FROXEL_GRID,
        HDR,
        GT7,
        DISPLAY,
        FULL_SCREEN,
        part!("buffer_view.wgsl"),
    ],
    instance_capacity: None,
};

/// The dynamic TLAS's markers, which time its build.
pub const DYNAMIC_TLAS_MARKER: ShaderModule = ShaderModule {
    name: "dynamic_tlas_marker",
    enables: &["wgpu_ray_query"],
    bind_groups: &[&DYNAMIC_TLAS_MARKERS],
    parts: &[part!("dynamic_tlas_marker.wgsl")],
    instance_capacity: None,
};

/// The BLAS refit's marker, which ends its time, on Metal.
#[cfg(any(test, target_vendor = "apple"))]
pub const BLAS_REFIT_MARKER: ShaderModule = ShaderModule {
    name: "blas_refit_marker",
    enables: &[],
    bind_groups: &[&BLAS_REFIT_MARKERS],
    parts: &[part!("blas_refit_marker.wgsl")],
    instance_capacity: None,
};

/// The bend pass.
pub const BEND: ShaderModule = ShaderModule {
    name: "bend",
    enables: &[],
    bind_groups: &[&BENDS],
    parts: &[COMMON, part!("bend.wgsl")],
    instance_capacity: None,
};

/// The shared parts alone, which the oracle harness appends its kernel to.
#[cfg(test)]
pub const SHARED: ShaderModule = ShaderModule {
    name: "shared",
    enables: &[],
    bind_groups: &[],
    parts: &[
        COMMON,
        SHADING,
        HDR,
        GT7,
        DISPLAY,
        CONTACT_TERM,
        PROBES,
        INTERIOR_VOLUMES,
        LIGHT_GRID,
        HIT_SHADING,
        ATMOSPHERE,
        NEAR_RAY_TERMS,
    ],
    instance_capacity: None,
};

/// The modules wgpu compiles without bounding their loops: every loop of
/// their parts ends whatever its buffers hold, which `shader_tests` checks.
pub const LOOPS_UNBOUNDED: [ShaderModule; 3] = [MAIN, MAIN_WITH_PROBES, CULLING];

/// The modules wgpu compiles without tracking their ray queries, whose
/// queries and whose rays' guards `shader_tests` pins.
pub const QUERIES_UNTRACKED: [ShaderModule; 3] = [SHADOW_MASK, NEAR_RAY, PROBE_TRACE];

/// Every module, the culling pass's with the checked-in Instance capacity,
/// which `shader_tests` validates.
#[cfg(test)]
pub fn modules() -> [ShaderModule; 22] {
    [
        SHARED,
        MAIN,
        MAIN_WITH_PROBES,
        SHADOW_MASK,
        CONTACT,
        NEAR_RAY,
        PROBE_SCHEDULE,
        LIGHT_GRID_FILL,
        PROBE_TRACE,
        PROBE_GRADIENT,
        PROBE_BLEND,
        PROBE_VIEW,
        CULLING.with_instance_capacity(RenderCapacities::checked_in().instances),
        FROXEL,
        LIGHT_COUNT,
        DEPTH_PYRAMID,
        TONEMAPPING,
        BUFFER_VIEW,
        DYNAMIC_TLAS_MARKER,
        BLAS_REFIT_MARKER,
        BEND,
        SKY,
    ]
}

impl ShaderModule {
    /// The module with `instance_capacity`, the Instance buffer's slots, for
    /// its parts to read.
    pub fn with_instance_capacity(self, instance_capacity: u32) -> ShaderModule {
        ShaderModule {
            instance_capacity: Some(instance_capacity),
            ..self
        }
    }

    /// The descriptor that compiles the module, labelled with its name,
    /// under wgpu's tracking of its ray queries.
    pub fn descriptor(&self) -> wgpu::ShaderModuleDescriptor<'static> {
        assert!(
            !self.queries_untracked(),
            "{}: its ray queries trace on DX12 only untracked",
            self.name
        );
        self.labelled_descriptor()
    }

    pub fn queries_untracked(&self) -> bool {
        QUERIES_UNTRACKED
            .iter()
            .any(|module| module.name == self.name)
    }

    fn labelled_descriptor(&self) -> wgpu::ShaderModuleDescriptor<'static> {
        wgpu::ShaderModuleDescriptor {
            label: Some(self.name),
            source: wgpu::ShaderSource::Wgsl(self.source().into()),
        }
    }

    /// The module compiled under every runtime check of wgpu's but loop
    /// bounding. Only a module of `LOOPS_UNBOUNDED` is.
    pub fn create_with_unbounded_loops(&self, device: &wgpu::Device) -> wgpu::ShaderModule {
        assert!(
            LOOPS_UNBOUNDED
                .iter()
                .any(|module| module.name == self.name),
            "{}: no test checks that its loops end",
            self.name
        );
        let runtime_checks = wgpu::ShaderRuntimeChecks {
            force_loop_bounding: false,
            ..wgpu::ShaderRuntimeChecks::checked()
        };
        // SAFETY: without loop bounding a backend compiler may take an
        // infinite loop for unreachable code [ref:wgpu-types-30-loop-bounding],
        // so the module holds none: each loop of its parts ends whatever its
        // buffers hold, which `shader_tests` checks.
        unsafe { device.create_shader_module_trusted(self.descriptor(), runtime_checks) }
    }

    /// The module compiled under every runtime check of wgpu's but the
    /// tracking of its ray queries, under which naga's HLSL never proceeds a
    /// query initialized a second time (gfx-rs/wgpu#11156
    /// [ref:naga-30.0.2-hlsl-ray-query-tracker]). Only a module of `QUERIES_UNTRACKED` is.
    pub fn create_with_untracked_queries(&self, device: &wgpu::Device) -> wgpu::ShaderModule {
        assert!(
            self.queries_untracked(),
            "{}: no test checks its ray queries",
            self.name
        );
        let runtime_checks = wgpu::ShaderRuntimeChecks {
            ray_query_initialization_tracking: false,
            ..wgpu::ShaderRuntimeChecks::checked()
        };
        // SAFETY: untracked, a query's rules are the shader's to keep
        // [ref:wgpu-types-30-ray-query-tracking]. `scene_intersection`, the
        // modules' one tracing function, proceeds each query it initializes
        // once, which ends a traversal of opaque triangles, and reads it only
        // then, which `shader_tests` pins. A ray's direction is a Probe
        // ray's constant, a near ray's about a normal the depth passes wrote,
        // or leads to a light, whose direction or place
        // `prepare_lights` draws only if it is finite, and never from the
        // light's own place. Its origin is a Probe's, about a centre of whole
        // spacings, a drawn surface's, nearer than FARTHEST_TRACED_DEPTH
        // puts it, or a hit's, off a finite triangle. Its start is 0 or past
        // a hit, and its end is finite and not before its start.
        unsafe { device.create_shader_module_trusted(self.labelled_descriptor(), runtime_checks) }
    }

    /// The module's WGSL.
    pub fn source(&self) -> String {
        self.assemble().0
    }

    /// The part that byte `offset` of the module's WGSL falls in, and the
    /// 1-based line and column of `offset` within that part; `None` before
    /// the first part, in what `assemble` generates.
    #[cfg(test)]
    pub fn locate(&self, offset: usize) -> Option<(&'static str, usize, usize)> {
        let (_, starts) = self.assemble();
        let index = starts.iter().rposition(|&start| start <= offset)?;
        let part = self.parts[index];
        let before = &part.source[..(offset - starts[index]).min(part.source.len())];
        let line_start = before.rfind('\n').map_or(0, |newline| newline + 1);
        Some((
            part.path,
            before.matches('\n').count() + 1,
            before.len() - line_start + 1,
        ))
    }

    /// The module's WGSL, an `enable` directive per extension first, since
    /// directives precede every declaration, then the constants Rust shares,
    /// its Instance capacity among them if it has one, an `override` per
    /// Render switch, which has no default so a pipeline that uses it must
    /// set it, and the declarations of its bind groups' bindings, then each
    /// part on lines of its own; and the byte offset where each part starts.
    fn assemble(&self) -> (String, Vec<usize>) {
        let mut source: String = self
            .enables
            .iter()
            .map(|extension| format!("enable {extension};\n"))
            .collect();
        let instance_capacity = self.instance_capacity.map_or_else(String::new, |slots| {
            format!("const INSTANCE_CAPACITY: u32 = {slots}u;\n")
        });
        source.push_str(&format!(
            "const ANCHOR_CELL_SIZE: f32 = {:?};\n\
             const MESHLET_VERTEX_BITS: u32 = {}u;\n\
             const MESHLET_MAX_TRIANGLES: u32 = {MESHLET_MAX_TRIANGLES}u;\n\
             const MESH_MAX_LODS: u32 = {MESH_MAX_LODS}u;\n\
             const NO_MESH: u32 = {NO_MESH}u;\n\
             const NO_MATERIAL: u32 = {NO_MATERIAL}u;\n\
             const SCAN_BLOCK_SIZE: u32 = {SCAN_BLOCK_SIZE}u;\n\
             const SLOT_LOD_SHIFT: u32 = {SLOT_LOD_SHIFT}u;\n\
             const MAX_WORKGROUPS_PER_DIMENSION: u32 = {MAX_WORKGROUPS_PER_DIMENSION}u;\n\
             {instance_capacity}\
             const DEPTH_PYRAMID_TILE_SIZE: u32 = {DEPTH_PYRAMID_TILE_SIZE}u;\n\
             const LIGHT_COUNT_TILE_SIZE: u32 = {LIGHT_COUNT_TILE_SIZE}u;\n\
             const LUMINANCE_COEFFICIENTS: vec3<f32> = vec3<f32>({:?}, {:?}, {:?});\n\
             const DITHER_MASK_SIDE: u32 = {DITHER_MASK_SIDE}u;\n\
             const FROXEL_COLUMNS: u32 = {FROXEL_COLUMNS}u;\n\
             const FROXEL_ROWS: u32 = {FROXEL_ROWS}u;\n\
             const FROXEL_SLICES: u32 = {FROXEL_SLICES}u;\n\
             const FIRST_FROXEL_SLICE_DEPTH: f32 = {FIRST_FROXEL_SLICE_DEPTH:?};\n\
             const FROXEL_SLICES_PER_OCTAVE: f32 = {FROXEL_SLICES_PER_OCTAVE:?};\n\
             const FROXEL_LIGHT_CAPACITY: u32 = {FROXEL_LIGHT_CAPACITY}u;\n\
             const BEND_WORKGROUP_SIZE: u32 = {BEND_WORKGROUP_SIZE}u;\n\
             const QTANGENT_SMALLEST_W: f32 = {QTANGENT_SMALLEST_W:?};\n\
             const SHADOW_MASK_TILE_SIZE: u32 = {SHADOW_MASK_TILE_SIZE}u;\n\
             const SHADOW_MASK_LIGHTS: u32 = {SHADOW_MASK_LIGHTS}u;\n\
             const SHADOW_EDGE_LIGHTS: u32 = {SHADOW_EDGE_LIGHTS}u;\n\
             const SAMPLE_COUNT: u32 = {SAMPLE_COUNT}u;\n\
             const CONTACT_REACH_METRES: f32 = {CONTACT_REACH_METRES:?};\n\
             const CONTACT_RADIUS_MULTIPLIER: f32 = {CONTACT_RADIUS_MULTIPLIER:?};\n\
             const CONTACT_STRIDE: u32 = {CONTACT_STRIDE}u;\n\
             const CONTACT_DEPTH_LEVELS: u32 = {CONTACT_DEPTH_LEVELS}u;\n\
             const NEAR_RAYS: u32 = {NEAR_RAYS}u;\n\
             const NEAR_RAY_TILE: u32 = {NEAR_RAY_TILE}u;\n\
             const NEAR_RAY_WINDOW: u32 = {NEAR_RAY_WINDOW}u;\n\
             const NEAR_RAY_REACH_SPACINGS: f32 = {NEAR_RAY_REACH_SPACINGS:?};\n\
             const ALL_SAMPLES: u32 = {ALL_SAMPLES}u;\n\
             const SLICES_PER_CLASS: u32 = {SLICES_PER_CLASS}u;\n\
             const NARROWEST_SHADOW_CLASS_BOUNDS_PER_METRE: f32 = {NARROWEST_SHADOW_CLASS_BOUNDS_PER_METRE:?};\n\
             const SHADOW_WIDTH_CLASSES: u32 = {SHADOW_WIDTH_CLASSES}u;\n\
             const PROBE_COUNTS: vec3<u32> = vec3<u32>({}u, {}u, {}u);\n\
             const PROBE_COUNT: u32 = {PROBE_COUNT}u;\n\
             const CASCADE_COUNT: u32 = {CASCADE_COUNT}u;\n\
             const CASCADE_FADE_SPACINGS: f32 = {CASCADE_FADE_SPACINGS:?};\n\
             const LOOKUP_REACH_SPACINGS: vec3<f32> = vec3<f32>({:?}, {:?}, {:?});\n\
             const PROBE_IRRADIANCE_SIDE_TEXELS: u32 = {IRRADIANCE_SIDE_TEXELS}u;\n\
             const PROBE_DEPTH_MOMENTS_SIDE_TEXELS: u32 = {DEPTH_MOMENTS_SIDE_TEXELS}u;\n\
             const PROBE_MAP_LEVELS_ACROSS: u32 = {MAP_LEVELS_ACROSS}u;\n\
             const PROBE_MAP_GRID: vec2<u32> = vec2<u32>({}u, {}u);\n\
             const PROBE_LIGHT_SCALE: f32 = {PROBE_LIGHT_SCALE:?};\n\
             const PROBE_RAYS: u32 = {PROBE_RAYS}u;\n\
             const PROBE_RAY_EDGES: u32 = {PROBE_RAY_EDGES}u;\n\
             const PROBE_TEXEL_EDGES: u32 = {PROBE_TEXEL_EDGES}u;\n\
             const PROBES_PER_FRAME: u32 = {PROBES_PER_FRAME}u;\n\
             const PROBE_HYSTERESIS_PER_UPDATE: f32 = {PROBE_HYSTERESIS_PER_UPDATE:?};\n\
             const PROBE_TRACE_WORKGROUP_SIZE: u32 = {PROBE_TRACE_WORKGROUP_SIZE}u;\n\
             const PROBE_SPHERE_SEGMENTS: u32 = {PROBE_SPHERE_SEGMENTS}u;\n\
             const PROBE_SPHERE_RINGS: u32 = {PROBE_SPHERE_RINGS}u;\n\
             const PROBE_SPHERE_RADIUS_METRES: f32 = {PROBE_SPHERE_RADIUS_METRES:?};\n\
             const INTERIOR_BOX_CAPACITY: u32 = {INTERIOR_BOX_CAPACITY}u;\n\
             const INTERIOR_OPENING_CAPACITY: u32 = {INTERIOR_OPENING_CAPACITY}u;\n\
             const LIGHT_GRID_CELL_SPACINGS: u32 = {LIGHT_GRID_CELL_SPACINGS}u;\n\
             const LIGHT_GRID_CELL_LIGHTS: u32 = {LIGHT_GRID_CELL_LIGHTS}u;\n\
             const LIGHT_GRID_BLOCK_SIDE: u32 = {LIGHT_GRID_BLOCK_SIDE}u;\n\
             const HIT_POINT_LIGHTS: u32 = {HIT_POINT_LIGHTS}u;\n\
             const SKY_PLANET_RADIUS_KM: f32 = {PLANET_RADIUS_KM:?};\n\
             const SKY_TOP_RADIUS_KM: f32 = {TOP_RADIUS_KM:?};\n\
             const SKY_RAYLEIGH_SCATTERING_PER_KM: vec3<f32> = vec3<f32>({:?}, {:?}, {:?});\n\
             const SKY_RAYLEIGH_SCALE_HEIGHT_KM: f32 = {RAYLEIGH_SCALE_HEIGHT_KM:?};\n\
             const SKY_MIE_SCATTERING_PER_KM: f32 = {MIE_SCATTERING_PER_KM:?};\n\
             const SKY_MIE_EXTINCTION_PER_KM: f32 = {MIE_EXTINCTION_PER_KM:?};\n\
             const SKY_MIE_SCALE_HEIGHT_KM: f32 = {MIE_SCALE_HEIGHT_KM:?};\n\
             const SKY_MIE_ASYMMETRY: f32 = {MIE_ASYMMETRY:?};\n\
             const SKY_OZONE_ABSORPTION_PER_KM: vec3<f32> = vec3<f32>({:?}, {:?}, {:?});\n\
             const SKY_OZONE_CENTRE_KM: f32 = {OZONE_CENTRE_KM:?};\n\
             const SKY_OZONE_HALF_WIDTH_KM: f32 = {OZONE_HALF_WIDTH_KM:?};\n\
             const SKY_GROUND_ALBEDO: f32 = {GROUND_ALBEDO:?};\n\
             const SKY_TOP_OF_ATMOSPHERE_ILLUMINANCE: f32 = {TOP_OF_ATMOSPHERE_ILLUMINANCE:?};\n\
             const SKY_SUN_ANGULAR_RADIUS: f32 = {SUN_ANGULAR_RADIUS:?};\n\
             const SKY_TRANSMITTANCE_SAMPLES: u32 = {TRANSMITTANCE_SAMPLES}u;\n\
             const SKY_TABLE_TILE_SIZE: u32 = {SKY_TABLE_TILE_SIZE}u;\n\
             const SKY_TRANSMITTANCE_SIZE: vec2<u32> = vec2<u32>({}u, {}u);\n\
             const SKY_MULTIPLE_SCATTERING_SIZE: vec2<u32> = vec2<u32>({}u, {}u);\n\
             const SKY_VIEW_SIZE: vec2<u32> = vec2<u32>({}u, {}u);\n\
             const SKY_AERIAL_PERSPECTIVE_SIZE: vec3<u32> = vec3<u32>({}u, {}u, {}u);\n\
             const SKY_AERIAL_PERSPECTIVE_RANGE_KM: f32 = {AERIAL_PERSPECTIVE_RANGE_KM:?};\n",
            ANCHOR_CELL_SIZE as f32,
            MESHLET_MAX_VERTICES.ilog2(),
            LUMINANCE_COEFFICIENTS[0],
            LUMINANCE_COEFFICIENTS[1],
            LUMINANCE_COEFFICIENTS[2],
            PROBE_COUNTS[0],
            PROBE_COUNTS[1],
            PROBE_COUNTS[2],
            LOOKUP_REACH_SPACINGS[0],
            LOOKUP_REACH_SPACINGS[1],
            LOOKUP_REACH_SPACINGS[2],
            MAP_GRID[0],
            MAP_GRID[1],
            RAYLEIGH_SCATTERING_PER_KM[0],
            RAYLEIGH_SCATTERING_PER_KM[1],
            RAYLEIGH_SCATTERING_PER_KM[2],
            OZONE_ABSORPTION_PER_KM[0],
            OZONE_ABSORPTION_PER_KM[1],
            OZONE_ABSORPTION_PER_KM[2],
            TRANSMITTANCE_SIZE[0],
            TRANSMITTANCE_SIZE[1],
            MULTIPLE_SCATTERING_SIZE[0],
            MULTIPLE_SCATTERING_SIZE[1],
            SKY_VIEW_SIZE[0],
            SKY_VIEW_SIZE[1],
            AERIAL_PERSPECTIVE_SIZE[0],
            AERIAL_PERSPECTIVE_SIZE[1],
            AERIAL_PERSPECTIVE_SIZE[2],
        ));
        let sample_offsets: Vec<String> = SAMPLE_OFFSETS
            .iter()
            .map(|[x, y]| format!("vec2<f32>({x:?}, {y:?})"))
            .collect();
        source.push_str(&format!(
            "const SAMPLE_OFFSETS: array<vec2<f32>, {}> = array<vec2<f32>, {0}>({});\n",
            SAMPLE_OFFSETS.len(),
            sample_offsets.join(", ")
        ));
        for (switch, _) in RenderSwitches::default().constants() {
            source.push_str(&format!("override {switch}: bool;\n"));
        }
        for bind_group in self.bind_groups {
            source.push_str(&bind_group.declarations());
        }
        let mut starts = Vec::with_capacity(self.parts.len());
        for part in self.parts {
            starts.push(source.len());
            source.push_str(part.source);
            source.push('\n');
        }
        for entry_point in early_tested_entry_points() {
            source = source.replace(
                &format!("fn {entry_point}("),
                &format!("@early_depth_test(force) fn {entry_point}("),
            );
        }
        (source, starts)
    }
}

/// The lit pass's fragment stages whose depth test the environment variable
/// `PRAXIS_EARLY_DEPTH` forces ahead of them: `thin` for thin fragments',
/// `both` for every Material's, none without it.
fn early_tested_entry_points() -> &'static [&'static str] {
    static ENTRY_POINTS: std::sync::OnceLock<&[&str]> = std::sync::OnceLock::new();
    ENTRY_POINTS.get_or_init(|| {
        let variant = std::env::var("PRAXIS_EARLY_DEPTH").unwrap_or_default();
        let entry_points: &[&str] = match variant.as_str() {
            "" => &[],
            "thin" => &["fs_thin_main"],
            "both" => &["fs_thin_main", "fs_main"],
            other => panic!("PRAXIS_EARLY_DEPTH is thin or both, not {other}"),
        };
        tracing::info!(?entry_points, "depth test forced ahead of the shading");
        entry_points
    })
}
