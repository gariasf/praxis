//! Bind groups, each defined once: its index and, per binding, its WGSL name
//! and type, its layout entry and who writes it. A definition builds its
//! layout and bind groups, gives the index pipeline layouts and passes use,
//! and declares its bindings in every shader module assembled with it, so no
//! shader part declares one. Groups are packed by how often they change,
//! within the Capability floor's four (ADR 0021): 0 the frame's, 1 the
//! Materials', 2 the scene geometry's, or the TLAS in the passes that trace
//! rays, 3 a pass's own.

use std::num::NonZeroU32;

use crate::assets::material::CLASSES_PER_CHANNEL;
use crate::render::targets::{
    CONTACT_DEPTH_FORMAT, CONTACT_FORMAT, CONTACT_RAW_FORMAT, DEPTH_PYRAMID_FORMAT,
    SHADOW_MASK_FORMAT, SHADOW_MASK_SAMPLES_FORMAT,
};

/// Group 0, written every frame: the camera, the light buffer with its
/// counts, and each Froxel's list of its lights, which the Froxel pass
/// writes (`FROXEL_LISTS`).
pub const FRAME: BindGroupDefinition = BindGroupDefinition {
    index: 0,
    label: "Frame Bind Group",
    bindings: &[
        uniform(
            "camera",
            "CameraUniform",
            wgpu::ShaderStages::VERTEX
                .union(wgpu::ShaderStages::COMPUTE)
                .union(wgpu::ShaderStages::FRAGMENT),
        ),
        uniform("light", "LightUniform", wgpu::ShaderStages::FRAGMENT),
        read_only_storage("lights", "array<LightData>", wgpu::ShaderStages::FRAGMENT),
        Binding {
            writer: Writer::Gpu,
            ..read_only_storage(
                "froxel_lists",
                "array<FroxelList>",
                wgpu::ShaderStages::FRAGMENT,
            )
        },
    ],
};

/// Group 1, which the Material pool rebuilds when loads open Texture
/// classes: the Materials (ADR 0001), each Channel's Textures as a binding
/// array of texture arrays, one per Texture class, in `MaterialChannel`
/// order (ADR 0017), and their samplers: the colour Channels' and the data
/// Channels', at their own anisotropy.
pub const MATERIALS: BindGroupDefinition = BindGroupDefinition {
    index: 1,
    label: "Material Bind Group",
    bindings: &[
        read_only_storage(
            "materials",
            "array<MaterialData>",
            wgpu::ShaderStages::FRAGMENT,
        ),
        channel("albedo_textures"),
        channel("normal_textures"),
        channel("metallic_roughness_textures"),
        channel("occlusion_textures"),
        channel("emissive_textures"),
        filtering_sampler("colour_sampler", wgpu::ShaderStages::FRAGMENT),
        filtering_sampler("data_sampler", wgpu::ShaderStages::FRAGMENT),
    ],
};

/// Group 2, the scene geometry, built once since its buffers never grow: the
/// Instances, the vertex Arena the vertex shader pulls from (ADR 0019), and
/// the Mesh pool's tables of Meshes and Meshlets.
pub const SCENE_GEOMETRY: BindGroupDefinition = BindGroupDefinition {
    index: 2,
    label: "Scene Geometry Bind Group",
    bindings: &[
        read_only_storage(
            "instances",
            "array<InstanceData>",
            wgpu::ShaderStages::VERTEX.union(wgpu::ShaderStages::COMPUTE),
        ),
        read_only_storage(
            "vertices",
            "array<CookedVertex>",
            wgpu::ShaderStages::VERTEX,
        ),
        read_only_storage(
            "meshes",
            "array<MeshData>",
            wgpu::ShaderStages::VERTEX.union(wgpu::ShaderStages::COMPUTE),
        ),
        read_only_storage(
            "meshlets",
            "array<MeshletData>",
            wgpu::ShaderStages::VERTEX.union(wgpu::ShaderStages::COMPUTE),
        ),
        read_only_storage("meshlet_vertices", "array<u32>", wgpu::ShaderStages::VERTEX),
        read_only_storage(
            "meshlet_triangles",
            "array<u32>",
            wgpu::ShaderStages::COMPUTE,
        ),
    ],
};

/// Group 2 of a pass that traces, the Ray scene, built once per static TLAS
/// since each TLAS is rebuilt in place: a static TLAS and the dynamic TLAS,
/// which its rays are traced against (ADR 0020). The shadow mask pass and the
/// Probe update's trace set it, and the dynamic TLAS's markers bind the
/// dynamic one: at submit, wgpu-core walks a TLAS's dependencies, one per
/// distinct BLAS it holds [ref:wgpu-pr-9835], for each flush of a group
/// holding it, at least once per pass that binds one
/// [ref:wgpu-31-bind-tlas-per-flush] [ref:wgpu-31-submit-tlas-dependencies].
pub const RAY_SCENE: BindGroupDefinition = BindGroupDefinition {
    index: 2,
    label: "Ray Scene Bind Group",
    bindings: &[
        acceleration_structure("static_tlas", wgpu::ShaderStages::COMPUTE),
        acceleration_structure("dynamic_tlas", wgpu::ShaderStages::COMPUTE),
    ],
};

/// Group 3 of the culling pass: the Instance slots in use, which the CPU
/// writes when they change, and what the pass writes: each slot's offsets in
/// the frame's draw, and the draw, its Meshlet records, its packed indices,
/// and its indirect arguments and counts, which the CPU reads back; each
/// slot's visibility, which phase two writes for the next frame's phase one;
/// and the depth pyramid, which phase two tests Instances against.
pub const FRAME_DRAW: BindGroupDefinition = BindGroupDefinition {
    index: 3,
    label: "Frame Draw Bind Group",
    bindings: &[
        uniform("instance_slot_count", "u32", wgpu::ShaderStages::COMPUTE),
        storage("instance_offsets", "array<vec4<u32>>"),
        storage("meshlet_records", "array<MeshletRecord>"),
        storage("packed_indices", "array<u32>"),
        storage("frame_draw", "FrameDraw"),
        storage("instance_visibility", "array<u32>"),
        loaded_texture(
            "depth_pyramid",
            "texture_2d<f32>",
            wgpu::TextureSampleType::Float { filterable: false },
            false,
            wgpu::ShaderStages::COMPUTE,
        ),
    ],
};

/// Group 3 of the Froxel pass: the camera and the lights, which the CPU
/// writes as `FRAME` holds them, and what the pass writes: each Froxel's
/// list, and the light counts, among them how many lights the lists had no
/// room for, which the CPU reads back.
pub const FROXEL_LISTS: BindGroupDefinition = BindGroupDefinition {
    index: 3,
    label: "Froxel Lists Bind Group",
    bindings: &[
        uniform("camera", "CameraUniform", wgpu::ShaderStages::COMPUTE),
        uniform("light", "LightUniform", wgpu::ShaderStages::COMPUTE),
        read_only_storage("lights", "array<LightData>", wgpu::ShaderStages::COMPUTE),
        storage("froxel_lists", "array<FroxelList>"),
        storage("light_counts", "LightCounts"),
    ],
};

/// Group 3 of the dynamic TLAS's markers: the dynamic TLAS, which they query
/// so the GPU orders them around its build, and what they found, which they
/// write so the query stays.
pub const DYNAMIC_TLAS_MARKERS: BindGroupDefinition = BindGroupDefinition {
    index: 3,
    label: "Dynamic TLAS Markers Bind Group",
    bindings: &[
        acceleration_structure("dynamic_tlas", wgpu::ShaderStages::COMPUTE),
        storage("marker_result", "u32"),
    ],
};

/// Group 3 of the BLAS refit's marker, on Metal: the refits' scratch, which
/// it reads so the GPU runs it once they are done, and what it read, which
/// it writes so the read stays.
#[cfg(any(test, target_vendor = "apple"))]
pub const BLAS_REFIT_MARKERS: BindGroupDefinition = BindGroupDefinition {
    index: 3,
    label: "BLAS Refit Markers Bind Group",
    bindings: &[
        read_only_storage("refit_scratch", "array<u32>", wgpu::ShaderStages::COMPUTE),
        storage("marker_result", "u32"),
    ],
};

/// Group 3 of the bend pass: the frame's bends, which the CPU writes, and
/// the vertex Arena, which the CPU writes as Meshes load and the pass writes
/// each bent Mesh's range of, from its rest Mesh's.
pub const BENDS: BindGroupDefinition = BindGroupDefinition {
    index: 3,
    label: "Bends Bind Group",
    bindings: &[
        read_only_storage("bends", "array<BendData>", wgpu::ShaderStages::COMPUTE),
        Binding {
            writer: Writer::Cpu,
            ..storage("vertices", "array<CookedVertex>")
        },
    ],
};

/// Group 3 of the shadow mask pass, which builds the mask: the camera, the
/// lights and the Froxel lists, which `FRAME` holds, the culling pass's
/// per-slot offsets, which `FRAME_DRAW` holds, the dynamic TLAS's footprint
/// along the first directional light, its placement and its grid, which the
/// Ray scene writes, the depth target and the surface normals, and what the
/// pass writes: the shadow mask, which samples show its second surface and
/// the first directional lights' verdicts at each sample, how many lights it
/// had no bit for, which the CPU reads back, the list of second surfaces its
/// first dispatch writes for its second, with that dispatch's size, each
/// pixel's directional verdicts, and the list of shadow edges its third
/// dispatch writes for its fourth, with that dispatch's size.
pub const SHADOW_MASK_BUILD: BindGroupDefinition = BindGroupDefinition {
    index: 3,
    label: "Shadow Mask Build Bind Group",
    bindings: &[
        uniform("camera", "CameraUniform", wgpu::ShaderStages::COMPUTE),
        uniform("light", "LightUniform", wgpu::ShaderStages::COMPUTE),
        read_only_storage("lights", "array<LightData>", wgpu::ShaderStages::COMPUTE),
        Binding {
            writer: Writer::Gpu,
            ..read_only_storage(
                "froxel_lists",
                "array<FroxelList>",
                wgpu::ShaderStages::COMPUTE,
            )
        },
        Binding {
            writer: Writer::Gpu,
            ..read_only_storage(
                "instance_offsets",
                "array<vec4<u32>>",
                wgpu::ShaderStages::COMPUTE,
            )
        },
        uniform(
            "dynamic_footprint_placement",
            "FootprintPlacement",
            wgpu::ShaderStages::COMPUTE,
        ),
        read_only_storage(
            "dynamic_footprint",
            "array<u32>",
            wgpu::ShaderStages::COMPUTE,
        ),
        loaded_texture(
            "depth_target",
            "texture_depth_multisampled_2d",
            wgpu::TextureSampleType::Depth,
            true,
            wgpu::ShaderStages::COMPUTE,
        ),
        loaded_texture(
            "surface_normals",
            "texture_multisampled_2d<f32>",
            wgpu::TextureSampleType::Float { filterable: false },
            true,
            wgpu::ShaderStages::COMPUTE,
        ),
        Binding {
            name: "shadow_mask",
            wgsl_type: "texture_storage_2d_array<rg32uint, write>",
            binding_type: wgpu::BindingType::StorageTexture {
                access: wgpu::StorageTextureAccess::WriteOnly,
                format: SHADOW_MASK_FORMAT,
                view_dimension: wgpu::TextureViewDimension::D2Array,
            },
            stages: wgpu::ShaderStages::COMPUTE,
            count: None,
            writer: Writer::Gpu,
        },
        Binding {
            name: "shadow_mask_samples",
            wgsl_type: "texture_storage_2d<r32uint, write>",
            binding_type: wgpu::BindingType::StorageTexture {
                access: wgpu::StorageTextureAccess::WriteOnly,
                format: SHADOW_MASK_SAMPLES_FORMAT,
                view_dimension: wgpu::TextureViewDimension::D2,
            },
            stages: wgpu::ShaderStages::COMPUTE,
            count: None,
            writer: Writer::Gpu,
        },
        storage("shadow_mask_lights_overflowed", "atomic<u32>"),
        storage("second_surfaces", "PixelList"),
        storage("second_surface_dispatch", "array<atomic<u32>, 3>"),
        storage("directional_verdicts", "array<u32>"),
        storage("shadow_edges", "PixelList"),
        storage("shadow_edge_dispatch", "array<atomic<u32>, 3>"),
    ],
};

/// Group 3 of the contact pass: the camera, the depth target and surface
/// normals, the depth chain read whole and written a level at a time, and
/// the term each dispatch writes for the next. Each dispatch's layout holds
/// the bindings it uses alone.
pub const CONTACT_BUILD: BindGroupDefinition = BindGroupDefinition {
    index: 3,
    label: "Contact Build Bind Group",
    bindings: &[
        uniform("camera", "CameraUniform", wgpu::ShaderStages::COMPUTE),
        loaded_texture(
            "depth_target",
            "texture_depth_multisampled_2d",
            wgpu::TextureSampleType::Depth,
            true,
            wgpu::ShaderStages::COMPUTE,
        ),
        loaded_texture(
            "surface_normals",
            "texture_multisampled_2d<f32>",
            wgpu::TextureSampleType::Float { filterable: false },
            true,
            wgpu::ShaderStages::COMPUTE,
        ),
        loaded_texture(
            "contact_depths",
            "texture_2d<f32>",
            wgpu::TextureSampleType::Float { filterable: false },
            false,
            wgpu::ShaderStages::COMPUTE,
        ),
        written_texture("contact_depth_level_0", CONTACT_DEPTH_FORMAT),
        written_texture("contact_depth_level_1", CONTACT_DEPTH_FORMAT),
        written_texture("contact_depth_level_2", CONTACT_DEPTH_FORMAT),
        written_texture("contact_depth_level_3", CONTACT_DEPTH_FORMAT),
        written_texture("contact_raw_written", CONTACT_RAW_FORMAT),
        loaded_texture(
            "contact_raw",
            "texture_2d<u32>",
            wgpu::TextureSampleType::Uint,
            false,
            wgpu::ShaderStages::COMPUTE,
        ),
        written_texture("contact_across_written", CONTACT_RAW_FORMAT),
        loaded_texture(
            "contact_across",
            "texture_2d<u32>",
            wgpu::TextureSampleType::Uint,
            false,
            wgpu::ShaderStages::COMPUTE,
        ),
        written_texture("contact_written", CONTACT_FORMAT),
        uniform(
            "probe_cascades",
            "array<ProbeCascade, CASCADE_COUNT>",
            wgpu::ShaderStages::COMPUTE,
        ),
        loaded_texture(
            "near_rays",
            "texture_2d<u32>",
            wgpu::TextureSampleType::Uint,
            false,
            wgpu::ShaderStages::COMPUTE,
        ),
    ],
};

/// Group 1 of the near rays' dispatches (#1473): the depth target and surface
/// normals, and what the tiles' rays found, before and after its filter.
pub const NEAR_RAY_TARGETS: BindGroupDefinition = BindGroupDefinition {
    index: 1,
    label: "Near Ray Targets Bind Group",
    bindings: &[
        loaded_texture(
            "depth_target",
            "texture_depth_multisampled_2d",
            wgpu::TextureSampleType::Depth,
            true,
            wgpu::ShaderStages::COMPUTE,
        ),
        loaded_texture(
            "surface_normals",
            "texture_multisampled_2d<f32>",
            wgpu::TextureSampleType::Float { filterable: false },
            true,
            wgpu::ShaderStages::COMPUTE,
        ),
        written_texture("near_rays_raw_written", CONTACT_RAW_FORMAT),
        loaded_texture(
            "near_rays_raw",
            "texture_2d<u32>",
            wgpu::TextureSampleType::Uint,
            false,
            wgpu::ShaderStages::COMPUTE,
        ),
        written_texture("near_rays_written", CONTACT_RAW_FORMAT),
    ],
};

/// The bindings of `NEAR_RAY_TARGETS` each of its dispatches uses, in order.
pub const NEAR_RAY_DISPATCH_BINDINGS: [&[&str]; 2] = [
    &["depth_target", "surface_normals", "near_rays_raw_written"],
    &["depth_target", "near_rays_raw", "near_rays_written"],
];

/// The bindings of `CONTACT_BUILD` each of the contact pass's dispatches
/// uses, in the order it records them.
pub const CONTACT_DISPATCH_BINDINGS: [&[&str]; 4] = [
    &[
        "camera",
        "depth_target",
        "contact_depth_level_0",
        "contact_depth_level_1",
        "contact_depth_level_2",
        "contact_depth_level_3",
    ],
    &[
        "camera",
        "depth_target",
        "surface_normals",
        "contact_depths",
        "contact_raw_written",
        "probe_cascades",
        "near_rays",
    ],
    &[
        "camera",
        "depth_target",
        "surface_normals",
        "contact_raw",
        "contact_across_written",
    ],
    &[
        "camera",
        "depth_target",
        "surface_normals",
        "contact_across",
        "contact_written",
    ],
];

/// Group 3 of the Probe update's schedule, which gives its slots to Probes,
/// and of the classification of those Probes after their trace: the Cascade
/// the frame updates and its cycle, the Cascades, the rays' directions, what
/// each ray found, the Probes' states, the slots, and the counts the CPU reads
/// back.
pub const PROBE_SCHEDULE_INPUTS: BindGroupDefinition = BindGroupDefinition {
    index: 3,
    label: "Probe Schedule Bind Group",
    bindings: &[
        uniform(
            "probe_update",
            "ProbeUpdateUniform",
            wgpu::ShaderStages::COMPUTE,
        ),
        uniform(
            "probe_cascades",
            "array<ProbeCascade, CASCADE_COUNT>",
            wgpu::ShaderStages::COMPUTE,
        ),
        uniform(
            "probe_ray_directions",
            "array<vec4<f32>, PROBE_RAYS>",
            wgpu::ShaderStages::COMPUTE,
        ),
        Binding {
            writer: Writer::Gpu,
            ..read_only_storage(
                "probe_rays",
                "array<vec4<f32>>",
                wgpu::ShaderStages::COMPUTE,
            )
        },
        storage("probe_states", "array<u32>"),
        storage("probe_schedule", "ProbeSchedule"),
        storage("probe_update_counts", "ProbeUpdateCounts"),
    ],
};

/// Group 3 of the Light grid's fill: the camera, the light uniform and the
/// lights, which `FRAME` holds, the Cascades, and what it writes: each cell's
/// list, and how many lights they had no room for, which the CPU reads back.
pub const LIGHT_GRID_INPUTS: BindGroupDefinition = BindGroupDefinition {
    index: 3,
    label: "Light Grid Fill Bind Group",
    bindings: &[
        uniform("camera", "CameraUniform", wgpu::ShaderStages::COMPUTE),
        uniform("light", "LightUniform", wgpu::ShaderStages::COMPUTE),
        read_only_storage("lights", "array<LightData>", wgpu::ShaderStages::COMPUTE),
        uniform(
            "probe_cascades",
            "array<ProbeCascade, CASCADE_COUNT>",
            wgpu::ShaderStages::COMPUTE,
        ),
        storage("light_grid", "array<LightGridCell>"),
        storage("probe_update_counts", "ProbeUpdateCounts"),
    ],
};

/// Group 3 of the Probe update's trace: the camera, the light uniform and
/// the lights, which `FRAME` holds, the Instances, the Mesh table and the
/// vertex Arena, which `SCENE_GEOMETRY` holds, the Material table, which a
/// hit's Bounce colour is read from, the index Arena, which a hit's triangle
/// and Primitive are fetched from, the
/// Cascades, the Probe of each slot, its rays' directions, the Light grid's
/// cells, which its fill writes, and what each ray found, which the blends
/// read, with the counts of hits whose fetched triangle misses their point and
/// of the lights hits had no room for, which the CPU reads back, and the
/// Probes as the frame before left them, with their states and sampler, the
/// boxes and Openings of the frame's Interior volumes, and the sky's uniform,
/// which the CPU writes, and its sky-view table, which the sky pass writes,
/// with its sampler.
pub const PROBE_TRACE_INPUTS: BindGroupDefinition = BindGroupDefinition {
    index: 3,
    label: "Probe Trace Bind Group",
    bindings: &[
        uniform("camera", "CameraUniform", wgpu::ShaderStages::COMPUTE),
        uniform("light", "LightUniform", wgpu::ShaderStages::COMPUTE),
        read_only_storage("lights", "array<LightData>", wgpu::ShaderStages::COMPUTE),
        read_only_storage(
            "instances",
            "array<InstanceData>",
            wgpu::ShaderStages::COMPUTE,
        ),
        read_only_storage(
            "materials",
            "array<MaterialData>",
            wgpu::ShaderStages::COMPUTE,
        ),
        read_only_storage("meshes", "array<MeshData>", wgpu::ShaderStages::COMPUTE),
        read_only_storage(
            "vertices",
            "array<CookedVertex>",
            wgpu::ShaderStages::COMPUTE,
        ),
        read_only_storage("indices", "array<u32>", wgpu::ShaderStages::COMPUTE),
        uniform(
            "probe_cascades",
            "array<ProbeCascade, CASCADE_COUNT>",
            wgpu::ShaderStages::COMPUTE,
        ),
        uniform(
            "probe_ray_directions",
            "array<vec4<f32>, PROBE_RAYS>",
            wgpu::ShaderStages::COMPUTE,
        ),
        probe_slots(wgpu::ShaderStages::COMPUTE),
        Binding {
            writer: Writer::Gpu,
            ..read_only_storage(
                "light_grid",
                "array<LightGridCell>",
                wgpu::ShaderStages::COMPUTE,
            )
        },
        storage("probe_rays", "array<vec4<f32>>"),
        storage("probe_update_counts", "ProbeUpdateCounts"),
        probe_texture("probe_irradiance", wgpu::ShaderStages::COMPUTE),
        probe_texture("probe_irradiance_gradient", wgpu::ShaderStages::COMPUTE),
        probe_texture("probe_depth_moments", wgpu::ShaderStages::COMPUTE),
        probe_states(wgpu::ShaderStages::COMPUTE),
        filtering_sampler("probe_sampler", wgpu::ShaderStages::COMPUTE),
        interior_boxes(wgpu::ShaderStages::COMPUTE),
        interior_openings(wgpu::ShaderStages::COMPUTE),
        uniform("sky", "SkyUniform", wgpu::ShaderStages::COMPUTE),
        sky_table("sky_view", wgpu::ShaderStages::COMPUTE),
        filtering_sampler("sky_sampler", wgpu::ShaderStages::COMPUTE),
    ],
};

/// Group 3 of the sum of the Probe update's irradiance gradients: what each
/// ray found, which the trace writes, the borders of the rays' cells, each
/// texel's weighted borders, and each slot's texels' gradients, which the
/// irradiance blend reads.
pub const PROBE_GRADIENT_INPUTS: BindGroupDefinition = BindGroupDefinition {
    index: 3,
    label: "Probe Gradient Bind Group",
    bindings: &[
        Binding {
            writer: Writer::Gpu,
            ..read_only_storage(
                "probe_rays",
                "array<vec4<f32>>",
                wgpu::ShaderStages::COMPUTE,
            )
        },
        uniform(
            "probe_ray_edges",
            "array<ProbeRayEdge, PROBE_RAY_EDGES>",
            wgpu::ShaderStages::COMPUTE,
        ),
        read_only_storage(
            "probe_texel_edges",
            "array<u32>",
            wgpu::ShaderStages::COMPUTE,
        ),
        storage("probe_texel_gradients", "array<vec4<f32>>"),
    ],
};

/// Group 3 of the Probe update's blends: the rays' directions, what each
/// ray found, which the trace writes, the Probe of each slot, the Probes'
/// states, the camera, the Cascades, the boxes of the frame's Interior
/// volumes, and each slot's texels' gradients.
pub const PROBE_BLEND_INPUTS: BindGroupDefinition = BindGroupDefinition {
    index: 3,
    label: "Probe Blend Bind Group",
    bindings: &[
        uniform(
            "probe_ray_directions",
            "array<vec4<f32>, PROBE_RAYS>",
            wgpu::ShaderStages::FRAGMENT,
        ),
        Binding {
            writer: Writer::Gpu,
            ..read_only_storage(
                "probe_rays",
                "array<vec4<f32>>",
                wgpu::ShaderStages::FRAGMENT,
            )
        },
        probe_slots(wgpu::ShaderStages::VERTEX),
        probe_states(wgpu::ShaderStages::VERTEX),
        uniform("camera", "CameraUniform", wgpu::ShaderStages::VERTEX),
        uniform(
            "probe_cascades",
            "array<ProbeCascade, CASCADE_COUNT>",
            wgpu::ShaderStages::VERTEX,
        ),
        interior_boxes(wgpu::ShaderStages::VERTEX),
        Binding {
            writer: Writer::Gpu,
            ..read_only_storage(
                "probe_texel_gradients",
                "array<vec4<f32>>",
                wgpu::ShaderStages::FRAGMENT,
            )
        },
    ],
};

/// Group 3 of the probe view, which the lit pass draws with the `probe_view`
/// Render switch on: the camera, which `FRAME` holds, the Cascades, and the
/// Probes' irradiance and states, which the Probe update writes.
pub const PROBE_VIEW_INPUTS: BindGroupDefinition = BindGroupDefinition {
    index: 3,
    label: "Probe View Bind Group",
    bindings: &[
        uniform(
            "camera",
            "CameraUniform",
            wgpu::ShaderStages::VERTEX.union(wgpu::ShaderStages::FRAGMENT),
        ),
        uniform(
            "probe_cascades",
            "array<ProbeCascade, CASCADE_COUNT>",
            wgpu::ShaderStages::VERTEX,
        ),
        probe_texture("probe_irradiance", wgpu::ShaderStages::FRAGMENT),
        probe_states(wgpu::ShaderStages::VERTEX),
    ],
};

/// Group 3 of the main pass: the Meshlet records of the frame's draw, which
/// the culling pass writes, and the shadow mask and which samples show its
/// second surface, which the shadow mask pass writes, and the contact term,
/// which the contact pass writes; with the Probes on,
/// the Cascades and the Probes the Probe update writes, with their states and
/// sampler, and the boxes and openings of the frame's Interior volumes.
pub const MAIN_PASS_INPUTS: BindGroupDefinition = BindGroupDefinition {
    index: 3,
    label: "Main Pass Inputs Bind Group",
    bindings: &[
        Binding {
            writer: Writer::Gpu,
            ..read_only_storage(
                "meshlet_records",
                "array<MeshletRecord>",
                wgpu::ShaderStages::VERTEX,
            )
        },
        Binding {
            name: "shadow_mask",
            wgsl_type: "texture_2d_array<u32>",
            binding_type: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Uint,
                view_dimension: wgpu::TextureViewDimension::D2Array,
                multisampled: false,
            },
            stages: wgpu::ShaderStages::FRAGMENT,
            count: None,
            writer: Writer::Gpu,
        },
        loaded_texture(
            "shadow_mask_samples",
            "texture_2d<u32>",
            wgpu::TextureSampleType::Uint,
            false,
            wgpu::ShaderStages::FRAGMENT,
        ),
        loaded_texture(
            "contact",
            "texture_2d<f32>",
            wgpu::TextureSampleType::Float { filterable: false },
            false,
            wgpu::ShaderStages::FRAGMENT,
        ),
        uniform(
            "probe_cascades",
            "array<ProbeCascade, CASCADE_COUNT>",
            wgpu::ShaderStages::FRAGMENT,
        ),
        probe_texture("probe_irradiance", wgpu::ShaderStages::FRAGMENT),
        probe_texture("probe_depth_moments", wgpu::ShaderStages::FRAGMENT),
        probe_states(wgpu::ShaderStages::FRAGMENT),
        filtering_sampler("probe_sampler", wgpu::ShaderStages::FRAGMENT),
        interior_boxes(wgpu::ShaderStages::FRAGMENT),
        interior_openings(wgpu::ShaderStages::FRAGMENT),
        uniform("sky", "SkyUniform", wgpu::ShaderStages::FRAGMENT),
        sky_table("sky_transmittance", wgpu::ShaderStages::FRAGMENT),
        sky_table("sky_view", wgpu::ShaderStages::FRAGMENT),
        filtering_sampler("sky_sampler", wgpu::ShaderStages::FRAGMENT),
        Binding {
            wgsl_type: "texture_3d<f32>",
            binding_type: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable: true },
                view_dimension: wgpu::TextureViewDimension::D3,
                multisampled: false,
            },
            ..sky_table("aerial_perspective", wgpu::ShaderStages::FRAGMENT)
        },
    ],
};

/// The bindings of `MAIN_PASS_INPUTS` that a lit pass without the Probes
/// reads.
pub const MAIN_PASS_INPUTS_WITHOUT_PROBES: [&str; 9] = [
    "meshlet_records",
    "shadow_mask",
    "shadow_mask_samples",
    "sky",
    "sky_transmittance",
    "sky_view",
    "sky_sampler",
    "aerial_perspective",
    "contact",
];

/// Group 3 of the sky pass, each stage's group holding only the bindings it
/// reads or writes: the sky's uniform, which the CPU writes, the tables each
/// stage writes and those it reads, which the stages before it wrote, and
/// the sky's and the sun's illuminance at the ground.
pub const SKY_TABLES: BindGroupDefinition = BindGroupDefinition {
    index: 3,
    label: "Sky Tables Bind Group",
    bindings: &[
        uniform("sky", "SkyUniform", wgpu::ShaderStages::COMPUTE),
        filtering_sampler("sky_sampler", wgpu::ShaderStages::COMPUTE),
        sky_table("sky_transmittance", wgpu::ShaderStages::COMPUTE),
        sky_table("multiple_scattering", wgpu::ShaderStages::COMPUTE),
        written_sky_table("transmittance_out"),
        written_sky_table("multiple_scattering_out"),
        written_sky_table("sky_view_out"),
        Binding {
            wgsl_type: "texture_storage_3d<rgba16float, write>",
            binding_type: wgpu::BindingType::StorageTexture {
                access: wgpu::StorageTextureAccess::WriteOnly,
                format: wgpu::TextureFormat::Rgba16Float,
                view_dimension: wgpu::TextureViewDimension::D3,
            },
            ..written_sky_table("aerial_perspective_out")
        },
        storage("sky_lighting_out", "array<vec4<f32>, 2>"),
    ],
};

/// Group 3 of the light count pass, which runs with the
/// `count_point_lights` Render switch on: the camera and the lights, which
/// the CPU writes as `FRAME` holds them, the Froxel lists, which the Froxel
/// pass writes, the depth target, which the main pass writes, and the light
/// counts, which the pass adds to and the CPU reads back.
pub const LIGHT_COUNT_INPUT: BindGroupDefinition = BindGroupDefinition {
    index: 3,
    label: "Light Count Input Bind Group",
    bindings: &[
        uniform("camera", "CameraUniform", wgpu::ShaderStages::COMPUTE),
        read_only_storage("lights", "array<LightData>", wgpu::ShaderStages::COMPUTE),
        Binding {
            writer: Writer::Gpu,
            ..read_only_storage(
                "froxel_lists",
                "array<FroxelList>",
                wgpu::ShaderStages::COMPUTE,
            )
        },
        storage("light_counts", "LightCounts"),
        loaded_texture(
            "depth",
            "texture_depth_multisampled_2d",
            wgpu::TextureSampleType::Depth,
            true,
            wgpu::ShaderStages::COMPUTE,
        ),
    ],
};

/// Group 3 of the depth pyramid pass, one bind group per level of the
/// pyramid (`RenderTargets`): the level written, and what it reduces, the
/// depth target for level 0, the level below for the others.
pub const DEPTH_PYRAMID_LEVEL: BindGroupDefinition = BindGroupDefinition {
    index: 3,
    label: "Depth Pyramid Level Bind Group",
    bindings: &[
        Binding {
            name: "level",
            wgsl_type: "texture_storage_2d<r32float, write>",
            binding_type: wgpu::BindingType::StorageTexture {
                access: wgpu::StorageTextureAccess::WriteOnly,
                format: DEPTH_PYRAMID_FORMAT,
                view_dimension: wgpu::TextureViewDimension::D2,
            },
            stages: wgpu::ShaderStages::COMPUTE,
            count: None,
            writer: Writer::Gpu,
        },
        loaded_texture(
            "depth",
            "texture_depth_multisampled_2d",
            wgpu::TextureSampleType::Depth,
            true,
            wgpu::ShaderStages::COMPUTE,
        ),
        loaded_texture(
            "level_below",
            "texture_2d<f32>",
            wgpu::TextureSampleType::Float { filterable: false },
            false,
            wgpu::ShaderStages::COMPUTE,
        ),
    ],
};

/// Group 3 of the tonemapping pass: the HDR target, which the lit pass
/// resolves into, and the dither's mask, which the CPU loads.
pub const TONEMAPPING_INPUT: BindGroupDefinition = BindGroupDefinition {
    index: 3,
    label: "Tonemapping Input Bind Group",
    bindings: &[
        loaded_texture(
            "hdr_target",
            "texture_2d<f32>",
            wgpu::TextureSampleType::Float { filterable: false },
            false,
            wgpu::ShaderStages::FRAGMENT,
        ),
        Binding {
            writer: Writer::Cpu,
            ..loaded_texture(
                "dither_mask",
                "texture_2d<f32>",
                wgpu::TextureSampleType::Float { filterable: false },
                false,
                wgpu::ShaderStages::FRAGMENT,
            )
        },
    ],
};

/// Group 3 of the buffer view pass, which runs with the `buffer_view` Render
/// switch naming a buffer: the camera, which the CPU writes as `FRAME` holds
/// it, and the buffers its views read.
pub const BUFFER_VIEW_INPUT: BindGroupDefinition = BindGroupDefinition {
    index: 3,
    label: "Buffer View Input Bind Group",
    bindings: &[
        uniform("camera", "CameraUniform", wgpu::ShaderStages::FRAGMENT),
        Binding {
            writer: Writer::Gpu,
            ..read_only_storage(
                "froxel_lists",
                "array<FroxelList>",
                wgpu::ShaderStages::FRAGMENT,
            )
        },
        loaded_texture(
            "depth",
            "texture_depth_multisampled_2d",
            wgpu::TextureSampleType::Depth,
            true,
            wgpu::ShaderStages::FRAGMENT,
        ),
        loaded_texture(
            "surface_normals",
            "texture_multisampled_2d<f32>",
            wgpu::TextureSampleType::Float { filterable: false },
            true,
            wgpu::ShaderStages::FRAGMENT,
        ),
        loaded_texture(
            "depth_pyramid",
            "texture_2d<f32>",
            wgpu::TextureSampleType::Float { filterable: false },
            false,
            wgpu::ShaderStages::FRAGMENT,
        ),
        Binding {
            name: "shadow_mask",
            wgsl_type: "texture_2d_array<u32>",
            binding_type: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Uint,
                view_dimension: wgpu::TextureViewDimension::D2Array,
                multisampled: false,
            },
            stages: wgpu::ShaderStages::FRAGMENT,
            count: None,
            writer: Writer::Gpu,
        },
        loaded_texture(
            "hdr_target",
            "texture_2d<f32>",
            wgpu::TextureSampleType::Float { filterable: false },
            false,
            wgpu::ShaderStages::FRAGMENT,
        ),
    ],
};

/// A bind group: its index and its bindings, each numbered by its place.
pub struct BindGroupDefinition {
    /// Where pipeline layouts hold the group and passes set it.
    pub index: u32,
    pub label: &'static str,
    pub bindings: &'static [Binding],
}

/// One binding: its WGSL variable, its layout entry and who writes it.
pub struct Binding {
    pub name: &'static str,
    /// The variable's WGSL type; with a `count`, its elements'.
    pub wgsl_type: &'static str,
    pub binding_type: wgpu::BindingType,
    /// Exactly the stages whose entry points use it, in every module that
    /// declares its group (`shader_tests`).
    pub stages: wgpu::ShaderStages,
    /// The length of its binding array; `None` for one resource.
    pub count: Option<NonZeroU32>,
    #[cfg_attr(not(test), allow(dead_code))]
    pub writer: Writer,
}

/// Who writes a binding's contents. A struct the CPU writes has a Rust twin
/// whose layout `shader_tests` compares with it; one only the GPU writes
/// needs none.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Writer {
    Cpu,
    Gpu,
}

impl BindGroupDefinition {
    /// Whether `stage` sees any of the group's bindings.
    pub fn visible_to(&self, stage: wgpu::ShaderStages) -> bool {
        self.bindings
            .iter()
            .any(|binding| binding.stages.contains(stage))
    }

    pub fn layout(&self, device: &wgpu::Device) -> wgpu::BindGroupLayout {
        let names: Vec<&str> = self.bindings.iter().map(|binding| binding.name).collect();
        self.layout_of(device, &names)
    }

    /// The layout of the bindings `names` names alone, each at its index,
    /// for pipelines whose entry points use no others.
    pub fn layout_of(&self, device: &wgpu::Device, names: &[&str]) -> wgpu::BindGroupLayout {
        for name in names {
            assert!(
                self.bindings.iter().any(|binding| binding.name == *name),
                "{} has no binding `{name}`",
                self.label
            );
        }
        let entries: Vec<wgpu::BindGroupLayoutEntry> = (0..)
            .zip(self.bindings)
            .filter(|(_, binding)| names.contains(&binding.name))
            .map(|(index, binding)| wgpu::BindGroupLayoutEntry {
                binding: index,
                visibility: binding.stages,
                ty: binding.binding_type,
                count: binding.count,
            })
            .collect();
        device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some(self.label),
            entries: &entries,
        })
    }

    /// A bind group of `layout`, this group's, holding each resource at the
    /// binding it names, so no caller depends on the bindings' order.
    pub fn bind_group<'a>(
        &self,
        device: &wgpu::Device,
        layout: &wgpu::BindGroupLayout,
        resources: impl IntoIterator<Item = (&'static str, wgpu::BindingResource<'a>)>,
    ) -> wgpu::BindGroup {
        let entries: Vec<wgpu::BindGroupEntry> = resources
            .into_iter()
            .map(|(name, resource)| {
                let Some(index) = self
                    .bindings
                    .iter()
                    .position(|binding| binding.name == name)
                else {
                    panic!("{} has no binding `{name}`", self.label);
                };
                wgpu::BindGroupEntry {
                    binding: index as u32,
                    resource,
                }
            })
            .collect();
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some(self.label),
            layout,
            entries: &entries,
        })
    }

    /// The WGSL that declares each binding, one per line.
    pub fn declarations(&self) -> String {
        (0..)
            .zip(self.bindings)
            .map(|(binding_index, binding)| {
                let address_space = match binding.binding_type {
                    wgpu::BindingType::Buffer {
                        ty: buffer_type, ..
                    } => match buffer_type {
                        wgpu::BufferBindingType::Uniform => "<uniform>",
                        wgpu::BufferBindingType::Storage { read_only: true } => "<storage, read>",
                        wgpu::BufferBindingType::Storage { read_only: false } => {
                            "<storage, read_write>"
                        }
                    },
                    _ => "",
                };
                let wgsl_type = match binding.count {
                    Some(_) => format!("binding_array<{}>", binding.wgsl_type),
                    None => binding.wgsl_type.to_string(),
                };
                format!(
                    "@group({}) @binding({binding_index}) var{address_space} {}: {wgsl_type};\n",
                    self.index, binding.name
                )
            })
            .collect()
    }
}

/// A pipeline layout holding each of `groups` at its definition's index,
/// with any index below the highest left empty.
pub fn pipeline_layout(
    device: &wgpu::Device,
    label: &str,
    groups: &[(&BindGroupDefinition, &wgpu::BindGroupLayout)],
) -> wgpu::PipelineLayout {
    let mut layouts: Vec<Option<&wgpu::BindGroupLayout>> = Vec::new();
    for &(definition, layout) in groups {
        let index = definition.index as usize;
        layouts.resize(layouts.len().max(index + 1), None);
        layouts[index] = Some(layout);
    }
    device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some(label),
        bind_group_layouts: &layouts,
        immediate_size: 0,
    })
}

/// A compute pipeline running `entry_point` of `module` under `layout`,
/// labelled by its entry point, with `constants` overriding the module's
/// pipeline-overridable constants.
pub fn compute_pipeline(
    device: &wgpu::Device,
    layout: &wgpu::PipelineLayout,
    module: &wgpu::ShaderModule,
    entry_point: &str,
    constants: &[(&str, f64)],
) -> wgpu::ComputePipeline {
    device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
        label: Some(entry_point),
        layout: Some(layout),
        module,
        entry_point: Some(entry_point),
        compilation_options: wgpu::PipelineCompilationOptions {
            constants,
            ..wgpu::PipelineCompilationOptions::default()
        },
        cache: None,
    })
}

/// A uniform buffer, which the CPU writes.
pub(crate) const fn uniform(
    name: &'static str,
    wgsl_type: &'static str,
    stages: wgpu::ShaderStages,
) -> Binding {
    buffer(name, wgsl_type, wgpu::BufferBindingType::Uniform, stages)
}

/// A storage buffer the shaders only read, which the CPU writes.
pub(crate) const fn read_only_storage(
    name: &'static str,
    wgsl_type: &'static str,
    stages: wgpu::ShaderStages,
) -> Binding {
    let buffer_type = wgpu::BufferBindingType::Storage { read_only: true };
    buffer(name, wgsl_type, buffer_type, stages)
}

/// A storage buffer the compute stage reads and writes, which only the GPU
/// writes.
pub(crate) const fn storage(name: &'static str, wgsl_type: &'static str) -> Binding {
    let buffer_type = wgpu::BufferBindingType::Storage { read_only: false };
    Binding {
        writer: Writer::Gpu,
        ..buffer(name, wgsl_type, buffer_type, wgpu::ShaderStages::COMPUTE)
    }
}

/// The Probe of each slot of the Probe update, which its schedule writes.
const fn probe_slots(stages: wgpu::ShaderStages) -> Binding {
    Binding {
        writer: Writer::Gpu,
        ..uniform(
            "probe_slots",
            "array<vec4<u32>, PROBES_PER_FRAME / 4u>",
            stages,
        )
    }
}

/// The boxes of the frame's Interior volumes.
const fn interior_boxes(stages: wgpu::ShaderStages) -> Binding {
    uniform(
        "interior_boxes",
        "array<InteriorBox, INTERIOR_BOX_CAPACITY>",
        stages,
    )
}

const fn interior_openings(stages: wgpu::ShaderStages) -> Binding {
    uniform(
        "interior_openings",
        "array<InteriorOpeningData, INTERIOR_OPENING_CAPACITY>",
        stages,
    )
}

/// Each Probe's state and offset, which the Probe update's classification
/// writes.
const fn probe_states(stages: wgpu::ShaderStages) -> Binding {
    Binding {
        writer: Writer::Gpu,
        ..read_only_storage("probe_states", "array<u32>", stages)
    }
}

const fn buffer(
    name: &'static str,
    wgsl_type: &'static str,
    buffer_type: wgpu::BufferBindingType,
    stages: wgpu::ShaderStages,
) -> Binding {
    Binding {
        name,
        wgsl_type,
        binding_type: wgpu::BindingType::Buffer {
            ty: buffer_type,
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        stages,
        count: None,
        writer: Writer::Cpu,
    }
}

/// A texture `stages` load texels from, which only the GPU writes.
const fn loaded_texture(
    name: &'static str,
    wgsl_type: &'static str,
    sample_type: wgpu::TextureSampleType,
    multisampled: bool,
    stages: wgpu::ShaderStages,
) -> Binding {
    Binding {
        name,
        wgsl_type,
        binding_type: wgpu::BindingType::Texture {
            sample_type,
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled,
        },
        stages,
        count: None,
        writer: Writer::Gpu,
    }
}

/// A texture the compute stage writes as storage, which only the GPU writes.
const fn written_texture(name: &'static str, format: wgpu::TextureFormat) -> Binding {
    Binding {
        name,
        wgsl_type: match format {
            wgpu::TextureFormat::Rg32Uint => "texture_storage_2d<rg32uint, write>",
            wgpu::TextureFormat::R32Float => "texture_storage_2d<r32float, write>",
            _ => panic!("a written texture is Rg32Uint or R32Float"),
        },
        binding_type: wgpu::BindingType::StorageTexture {
            access: wgpu::StorageTextureAccess::WriteOnly,
            format,
            view_dimension: wgpu::TextureViewDimension::D2,
        },
        stages: wgpu::ShaderStages::COMPUTE,
        count: None,
        writer: Writer::Gpu,
    }
}

/// A texture of a layer per Cascade, which `stages` sample with filtering and
/// only the GPU writes.
const fn probe_texture(name: &'static str, stages: wgpu::ShaderStages) -> Binding {
    Binding {
        name,
        wgsl_type: "texture_2d_array<f32>",
        binding_type: wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: true },
            view_dimension: wgpu::TextureViewDimension::D2Array,
            multisampled: false,
        },
        stages,
        count: None,
        writer: Writer::Gpu,
    }
}

/// An acceleration structure `stages` trace rays against, which the GPU
/// builds.
const fn acceleration_structure(name: &'static str, stages: wgpu::ShaderStages) -> Binding {
    Binding {
        name,
        wgsl_type: "acceleration_structure",
        binding_type: wgpu::BindingType::AccelerationStructure {
            vertex_return: false,
        },
        stages,
        count: None,
        writer: Writer::Gpu,
    }
}

/// One Channel's Texture classes, which the fragment shader samples.
const fn channel(name: &'static str) -> Binding {
    Binding {
        name,
        wgsl_type: "texture_2d_array<f32>",
        binding_type: wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: true },
            view_dimension: wgpu::TextureViewDimension::D2Array,
            multisampled: false,
        },
        stages: wgpu::ShaderStages::FRAGMENT,
        count: NonZeroU32::new(CLASSES_PER_CHANNEL),
        writer: Writer::Cpu,
    }
}

/// A table of the sky pass, which `stages` sample with filtering.
const fn sky_table(name: &'static str, stages: wgpu::ShaderStages) -> Binding {
    loaded_texture(
        name,
        "texture_2d<f32>",
        wgpu::TextureSampleType::Float { filterable: true },
        false,
        stages,
    )
}

/// A table the sky pass writes.
const fn written_sky_table(name: &'static str) -> Binding {
    Binding {
        name,
        wgsl_type: "texture_storage_2d<rgba16float, write>",
        binding_type: wgpu::BindingType::StorageTexture {
            access: wgpu::StorageTextureAccess::WriteOnly,
            format: wgpu::TextureFormat::Rgba16Float,
            view_dimension: wgpu::TextureViewDimension::D2,
        },
        stages: wgpu::ShaderStages::COMPUTE,
        count: None,
        writer: Writer::Gpu,
    }
}

/// A sampler `stages` filter with.
const fn filtering_sampler(name: &'static str, stages: wgpu::ShaderStages) -> Binding {
    Binding {
        name,
        wgsl_type: "sampler",
        binding_type: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
        stages,
        count: None,
        writer: Writer::Cpu,
    }
}
