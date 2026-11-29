//! Every shader module is checked here without a GPU, as wgpu checks it when
//! it creates a shader module (backend code generation aside), every WGSL
//! file under `src/` is a part of some module, each binding is visible to
//! exactly the stages that use it, each struct whose bytes the CPU writes is
//! compared with its Rust twin, each loop of a module compiled without
//! loop bounding ends by its own text, and no call initializes a ray query
//! twice.

use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;
use std::path::{Path, PathBuf};

use wgpu::naga;

use crate::assets::material::MaterialData;
use crate::assets::{MeshData, MeshletData};
use crate::cooked::CookedVertex;
use crate::gpu::{floor_downlevel_flags, floor_features, floor_limits};
use crate::render::acceleration_structures::FootprintPlacement;
use crate::render::bend_pass::BendData;
use crate::render::bind_groups::{
    BindGroupDefinition, Binding, Writer, read_only_storage, uniform,
};
use crate::render::probe_update_pass::ProbeUpdateUniform;
use crate::render::shaders::{LOOPS_UNBOUNDED, Part, ShaderModule, modules};
use crate::render::{CameraUniform, InstanceData, LightData, LightUniform};

#[test]
fn every_module_parses_and_validates() {
    let errors: Vec<String> = modules()
        .iter()
        .filter_map(|module| validate(module).err())
        .collect();
    assert!(errors.is_empty(), "{}", errors.join("\n"));
}

/// wgpu checks only that a stage using a binding can see it, and only on a
/// GPU; this also fails a binding visible to a stage that never uses it.
#[test]
fn every_binding_is_visible_to_exactly_the_stages_that_use_it() {
    let problems = stage_problems(&modules());
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

/// At submit, wgpu-core walks a TLAS's dependencies, one per distinct BLAS,
/// for each flush of a group holding it, so only the passes that trace rays
/// and the markers that time the dynamic TLAS's build declare one.
#[test]
fn only_the_passes_that_trace_and_the_dynamic_tlas_markers_declare_a_tlas() {
    let declaring: Vec<&str> = modules()
        .iter()
        .filter(|module| {
            module
                .bind_groups
                .iter()
                .flat_map(|group| group.bindings)
                .any(|binding| {
                    matches!(
                        binding.binding_type,
                        wgpu::BindingType::AccelerationStructure { .. }
                    )
                })
        })
        .map(|module| module.name)
        .collect();
    assert_eq!(
        declaring,
        ["shadow_mask", "probe_trace", "dynamic_tlas_marker"]
    );
}

/// A group's layout serves every module that declares it, so a binding is
/// judged by the stages that use it in any of them.
#[test]
fn a_binding_seen_by_a_stage_that_does_not_use_it_or_hidden_from_one_that_does_fails() {
    const VALUES: BindGroupDefinition = BindGroupDefinition {
        index: 0,
        label: "Values",
        bindings: &[
            uniform("exact", "vec4<f32>", wgpu::ShaderStages::VERTEX),
            uniform("both", "vec4<f32>", wgpu::ShaderStages::VERTEX_FRAGMENT),
            uniform("seen", "vec4<f32>", wgpu::ShaderStages::VERTEX_FRAGMENT),
            uniform("hidden", "vec4<f32>", wgpu::ShaderStages::VERTEX),
        ],
    };
    const VERTEX: Part = Part {
        path: "vertex.wgsl",
        source: "
            @group(0) @binding(4) var<uniform> stray: vec4<f32>;

            @vertex
            fn vertex_main() -> @builtin(position) vec4<f32> {
                return exact + both + seen + hidden + stray;
            }
        ",
    };
    const FRAGMENT: Part = Part {
        path: "fragment.wgsl",
        source: "
            @fragment
            fn fragment_main() -> @location(0) vec4<f32> {
                return both + hidden;
            }
        ",
    };
    const PASSES: [ShaderModule; 2] = [
        ShaderModule {
            name: "vertex",
            enables: &[],
            bind_groups: &[&VALUES],
            parts: &[VERTEX],
            instance_capacity: None,
        },
        ShaderModule {
            name: "fragment",
            enables: &[],
            bind_groups: &[&VALUES],
            parts: &[FRAGMENT],
            instance_capacity: None,
        },
    ];
    assert_eq!(
        stage_problems(&PASSES),
        [
            "vertex module: stray: declared in a part, not by its bind group's definition",
            "Values: hidden: visible to ShaderStages(VERTEX), used by ShaderStages(VERTEX | FRAGMENT)",
            "Values: seen: visible to ShaderStages(VERTEX | FRAGMENT), used by ShaderStages(VERTEX)",
        ]
    );
}

#[test]
fn every_wgsl_file_is_a_part_of_some_module() {
    let parts: BTreeSet<&Path> = modules()
        .iter()
        .flat_map(|module| module.parts)
        .map(|part| Path::new(part.path))
        .collect();
    let unused: Vec<String> = wgsl_files()
        .iter()
        .filter(|file| !parts.contains(file.as_path()))
        .map(|file| format!("{}: no shader module uses it", file.display()))
        .collect();
    assert!(unused.is_empty(), "{}", unused.join("\n"));
}

/// The loops that end without being counted, each as its part holds it,
/// whole or by its header.
const PINNED_LOOPS: [&str; 3] = [
    // `middle` lies in `low..high`, so either branch shrinks the interval.
    "    while low < high {
        let middle = low + (high - low) / 2u;
        if froxel_lists[froxel].lights[middle] < index {
            low = middle + 1u;
        } else {
            high = middle;
        }
    }\n",
    // The stride doubles up to `SCAN_BLOCK_SIZE`, which is at most 2^31.
    "    for (var stride = 1u; stride < SCAN_BLOCK_SIZE; stride *= 2u) {\n",
    // The bound is at most three times `MESHLET_MAX_TRIANGLES`, so no step wraps under it.
    "    for (var index = invocation; index < 3u * min(meshlet.triangle_count, MESHLET_MAX_TRIANGLES); index += APPEND_WORKGROUP_SIZE) {\n",
];

#[test]
fn every_loop_wgpu_leaves_unbounded_ends() {
    let parts: Vec<Part> = LOOPS_UNBOUNDED
        .iter()
        .flat_map(|module| module.parts)
        .copied()
        .collect();
    let problems: BTreeSet<String> = loop_problems(&parts, &PINNED_LOOPS).into_iter().collect();
    assert!(
        problems.is_empty(),
        "{}",
        problems.into_iter().collect::<Vec<_>>().join("\n")
    );
}

#[test]
fn a_loop_whose_text_does_not_end_it_fails() {
    let part = Part {
        path: "loops.wgsl",
        source: "fn loops(count: u32) {
    for (var counted = 0u; counted < count; counted++) {
        for (var inner = counted; inner < 4u && counted < 2u; inner++) { // while
        }
    }
    for (var stride = 1u; stride < count; stride *= 2u) {
    }
    for (var either = 0u; either < count || true; either++) {
    }
    for (var restarted = 0u; restarted < restart(&restarted); restarted++) {
    }
    for (var written = 0u; written < count; written++) {
        if written == 1u {
            written -= 1u;
        }
    }
    for (var pointed = 0u; pointed < count; pointed++) {
        let pointer = & pointed;
    }
    while true {
    }
    loop {
    }
    // The pinned loop:
    while count < 2u {
    }
}
",
    };
    let commented = Part {
        path: "commented.wgsl",
        source: "/* // */ loop {}\n",
    };
    assert_eq!(
        loop_problems(
            &[part, commented],
            &["    while count < 2u {\n", "    loop {}\n"]
        ),
        [
            "no part holds the pinned loop `loop {}`",
            "loops.wgsl:6: `for (var stride = 1u; stride < count; stride *= 2u) {` is neither a counted loop nor a pinned one",
            "loops.wgsl:8: `for (var either = 0u; either < count || true; either++) {` is neither a counted loop nor a pinned one",
            "loops.wgsl:10: `for (var restarted = 0u; restarted < restart(&restarted); restarted++) {` is neither a counted loop nor a pinned one",
            "loops.wgsl:12: its body writes `written`",
            "loops.wgsl:17: its body writes `pointed`",
            "loops.wgsl:20: `while true {` is neither a counted loop nor a pinned one",
            "loops.wgsl:22: `loop {` is neither a counted loop nor a pinned one",
            "commented.wgsl: a block comment may hide a loop",
        ]
    );
}

/// The floor requires ray queries (ADRs 0020, 0021), so a module that
/// traces them validates.
#[test]
fn a_module_with_ray_queries_validates() {
    const SHADOW: Part = Part {
        path: "shadow.wgsl",
        source: "
            @group(0) @binding(0) var scene: acceleration_structure;

            fn occluded(origin: vec3<f32>, direction: vec3<f32>) -> bool {
                var query: ray_query;
                rayQueryInitialize(
                    &query,
                    scene,
                    RayDesc(RAY_FLAG_TERMINATE_ON_FIRST_HIT, 0xFFu, 0.001, 100.0, origin, direction)
                );
                rayQueryProceed(&query);
                return rayQueryGetCommittedIntersection(&query).kind != RAY_QUERY_INTERSECTION_NONE;
            }
        ",
    };
    let module = ShaderModule {
        name: "shadow",
        enables: &["wgpu_ray_query"],
        bind_groups: &[],
        parts: &[SHADOW],
        instance_capacity: None,
    };
    assert_eq!(validate(&module).err(), None);
}

/// naga's HLSL proceeds a ray query only after its first initialization in a
/// call (gfx-rs/wgpu#11156 [ref:wgpu-issue-11156]), so on DX12 a query traced
/// twice finds nothing the second time.
#[test]
fn no_ray_query_is_initialized_twice_in_one_call() {
    let problems: Vec<String> = modules()
        .iter()
        .flat_map(|module| {
            let (parsed, _) = validate(module).unwrap_or_else(|error| panic!("{error}"));
            reinitialized_queries(&parsed)
                .into_iter()
                .map(|problem| format!("{} module: {problem}", module.name))
        })
        .collect();
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

#[test]
fn a_ray_query_initialized_twice_in_a_call_fails() {
    const TRACES: Part = Part {
        path: "traces.wgsl",
        source: "
            @group(0) @binding(0) var first_scene: acceleration_structure;
            @group(0) @binding(1) var second_scene: acceleration_structure;

            fn ray() -> RayDesc {
                return RayDesc(RAY_FLAG_NONE, 0xFFu, 0.0, 1.0, vec3(0.0), vec3(0.0, 0.0, 1.0));
            }

            fn twice() {
                var reused: ray_query;
                rayQueryInitialize(&reused, first_scene, ray());
                rayQueryInitialize(&reused, second_scene, ray());
            }

            fn looped() {
                for (var index = 0u; index < 2u; index++) {
                    var repeated: ray_query;
                    rayQueryInitialize(&repeated, first_scene, ray());
                }
            }

            fn branched(near: bool) {
                var either: ray_query;
                if near {
                    rayQueryInitialize(&either, first_scene, ray());
                } else {
                    rayQueryInitialize(&either, second_scene, ray());
                }
            }

            fn apart() {
                var first: ray_query;
                var second: ray_query;
                rayQueryInitialize(&first, first_scene, ray());
                rayQueryInitialize(&second, second_scene, ray());
            }
        ",
    };
    let module = ShaderModule {
        name: "traces",
        enables: &["wgpu_ray_query"],
        bind_groups: &[],
        parts: &[TRACES],
        instance_capacity: None,
    };
    let (parsed, _) = validate(&module).unwrap_or_else(|error| panic!("{error}"));
    assert_eq!(
        reinitialized_queries(&parsed),
        [
            "twice: `reused` is initialized more than once in a call",
            "looped: `repeated` is initialized more than once in a call",
            "branched: `either` is initialized more than once in a call",
        ]
    );
}

/// A parse error, and a validation error found after parsing, each name
/// their module, their part and their line within it, past the module's
/// `enable` directives and earlier parts.
#[test]
fn an_error_names_its_module_part_and_line() {
    const LIGHT: Part = Part {
        path: "light.wgsl",
        source: "struct Light {\n    color: vec4<f32>,\n}\n",
    };
    const MISSPELT: Part = Part {
        path: "intensity.wgsl",
        source: "// A misspelt member, line 4.\n\nfn intensity(light: Light) -> f32 {\n    return light.colour.a;\n}\n",
    };
    const UNALIGNED_UNIFORM: Part = Part {
        path: "counts.wgsl",
        source: "// A uniform array with a 4-byte stride, line 3.\n\n\
                 @group(0) @binding(0) var<uniform> counts: array<u32>;\n",
    };
    let parse_error = validate(&ShaderModule {
        name: "test",
        enables: &["wgpu_binding_array"],
        bind_groups: &[],
        parts: &[LIGHT, MISSPELT],
        instance_capacity: None,
    })
    .unwrap_err();
    let validation_error = validate(&ShaderModule {
        name: "test",
        enables: &["wgpu_binding_array"],
        bind_groups: &[],
        parts: &[LIGHT, UNALIGNED_UNIFORM],
        instance_capacity: None,
    })
    .unwrap_err();
    assert!(
        parse_error.starts_with("test module: intensity.wgsl:4:"),
        "{parse_error}"
    );
    assert!(
        validation_error.starts_with("test module: counts.wgsl:3:"),
        "{validation_error}"
    );
}

/// The `Twin` of `$type`, matched to the WGSL struct of the same name. The
/// field list builds a `$type` literal, so a field added to `$type` fails to
/// compile until it is listed.
macro_rules! twin {
    ($type:ident { $($field:ident),+ $(,)? }) => {{
        let value = $type {
            $($field: bytemuck::Zeroable::zeroed()),+
        };
        Twin {
            wgsl_name: stringify!($type),
            size: size_of::<$type>(),
            fields: vec![$(Field {
                name: stringify!($field),
                offset: std::mem::offset_of!($type, $field),
                size: size_of_val(&value.$field),
                scalar: scalar_of(&value.$field),
                strides: strides_of(&value.$field),
            }),+],
        }
    }};
}

#[test]
fn structs_shared_with_the_cpu_match_their_rust_twins() {
    let modules: Vec<(ShaderModule, naga::Module)> = modules()
        .iter()
        .map(|module| {
            let (parsed, _) = validate(module).unwrap_or_else(|error| panic!("{error}"));
            (*module, parsed)
        })
        .collect();
    let twins = [
        twin!(CameraUniform {
            view_proj,
            anchor,
            exposure,
            offset,
            lod_error_per_metre,
            tlas_anchor,
            dynamic_tlas_entries,
            dynamic_tlas_bounds_min,
            pixel_size_per_metre,
            dynamic_tlas_bounds_max,
            _pad_dynamic_tlas_bounds_max,
        }),
        twin!(LightUniform {
            ambient_illuminance,
            directional_light_count,
            point_light_count,
            _pad,
        }),
        twin!(LightData {
            anchor,
            range,
            offset,
            _pad_offset,
            intensity,
            _pad_intensity,
        }),
        twin!(InstanceData {
            rotation_scale,
            normal_matrix,
            anchor,
            material_id,
            offset,
            mesh,
        }),
        twin!(MeshData {
            lod_count,
            first_meshlets,
            meshlet_counts,
            first_triangles,
            triangle_counts,
            thin_triangle_counts,
            lod_errors_metres,
            bounds_min,
            bounds_max,
        }),
        twin!(MeshletData {
            first_vertex,
            first_triangle,
            triangle_count,
            material_id,
            thin_radius_metres,
        }),
        twin!(MaterialData {
            base_color,
            metallic_roughness,
            emissive,
            layers,
            extra,
        }),
        twin!(CookedVertex {
            position,
            uv,
            qtangent
        }),
        twin!(BendData {
            rest_first_vertex,
            first_vertex,
            vertex_count,
            azimuth,
            curvature,
        }),
        twin!(ProbeUpdateUniform {
            cascade_anchor,
            first_level,
            cascade_offset,
            _pad_cascade_offset,
        }),
        twin!(FootprintPlacement {
            first_axis,
            second_axis,
            cells,
            _pad_cells,
        }),
    ];
    let problems = layout_problems(&modules, &twins);
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

#[test]
fn layout_check_reports_every_kind_of_mismatch() {
    const SOURCE: &str = "
        struct Light {
            color: vec3<f32>, count: u32, direction: vec4<f32>, rotation: mat3x3<f32>,
        }
        struct Material { base_color: vec4<f32>, roughness: f32 }
        struct Orphan { value: f32 }
        @group(0) @binding(0) var<uniform> light: Light;
        @group(0) @binding(1) var<storage, read> materials: array<Material>;
        @group(0) @binding(2) var<storage, read> orphans: array<Orphan>;
    ";
    #[repr(C)]
    struct Light {
        color: [f32; 3],
        count: f32,
        direction: [f32; 4],
        // As many bytes as a `mat3x3<f32>`, but its columns 12 bytes apart,
        // not 16.
        rotation: [[f32; 3]; 4],
    }
    #[repr(C)]
    struct Material {
        base_color: [f32; 4],
        roughness: f32,
    }
    let twins = [
        twin!(Light {
            color,
            count,
            direction,
            rotation
        }),
        twin!(Material {
            base_color,
            roughness
        }),
        Twin {
            wgsl_name: "Missing",
            ..twin!(Material {
                base_color,
                roughness
            })
        },
    ];
    const PART: Part = Part {
        path: "test.wgsl",
        source: SOURCE,
    };
    let module = ShaderModule {
        name: "test",
        enables: &[],
        bind_groups: &[],
        parts: &[PART],
        instance_capacity: None,
    };
    let (parsed, _) = validate(&module).unwrap_or_else(|error| panic!("{error}"));

    let mut problems = layout_problems(&[(module, parsed)], &twins);
    problems.sort();
    assert_eq!(
        problems,
        [
            "Missing: no shader module shares it",
            "test module: Light: Rust `count` at offset 12: 4 bytes of f32",
            "test module: Light: Rust `rotation` at offset 32: 48 bytes of f32, strides [12, 4]",
            "test module: Light: WGSL `count` at offset 12: 4 bytes of u32",
            "test module: Light: WGSL `rotation` at offset 32: 48 bytes of f32, strides [16, 4]",
            "test module: Material: Rust size: 20 bytes",
            "test module: Material: WGSL size: 32 bytes",
            "test module: Orphan: shared with the CPU but has no twin",
        ]
    );
}

/// The twin check covers what the CPU writes, so a struct only the GPU
/// writes needs no Rust twin, while one the CPU writes still does.
#[test]
fn a_struct_only_the_gpu_writes_needs_no_twin() {
    const COUNTS: BindGroupDefinition = BindGroupDefinition {
        index: 0,
        label: "Counts",
        bindings: &[
            read_only_storage("requests", "array<Request>", wgpu::ShaderStages::COMPUTE),
            Binding {
                writer: Writer::Gpu,
                ..read_only_storage("counts", "array<Count>", wgpu::ShaderStages::COMPUTE)
            },
        ],
    };
    const PART: Part = Part {
        path: "test.wgsl",
        source: "
            struct Request { value: f32 }
            struct Count { drawn: u32 }

            @compute @workgroup_size(1)
            fn count() {
                let total = requests[0].value + f32(counts[0].drawn);
            }
        ",
    };
    let module = ShaderModule {
        name: "test",
        enables: &[],
        bind_groups: &[&COUNTS],
        parts: &[PART],
        instance_capacity: None,
    };
    let (parsed, _) = validate(&module).unwrap_or_else(|error| panic!("{error}"));
    assert_eq!(
        layout_problems(&[(module, parsed)], &[]),
        ["test module: Request: shared with the CPU but has no twin"]
    );
}

#[test]
fn a_bind_group_past_the_device_limit_fails_validation() {
    const PART: Part = Part {
        path: "test.wgsl",
        source: "\n@group(4) @binding(0) var<uniform> value: vec4<f32>;\n",
    };
    assert_eq!(
        validate(&ShaderModule {
            name: "test",
            enables: &[],
            bind_groups: &[],
            parts: &[PART],
            instance_capacity: None,
        })
        .err()
        .as_deref(),
        Some("test module: test.wgsl:2:23: @group(4) exceeds the device's max_bind_groups of 4")
    );
}

/// Parses and validates `module` as wgpu does on a device that requests
/// exactly the Capability floor, as `GpuContext` does, so a shader that needs
/// more fails until the floor gains it (ADR 0021), and returns it with
/// naga's analysis of it. An error names the module, and the part and line
/// it is in.
fn validate(module: &ShaderModule) -> Result<(naga::Module, naga::valid::ModuleInfo), String> {
    let source = module.source();
    let label = format!("{} module", module.name);
    let error = |location: Option<naga::SourceLocation>, message: &str| match location
        .and_then(|location| module.locate(location.offset as usize))
    {
        Some((path, line, column)) => format!("{label}: {path}:{line}:{column}: {message}"),
        None => format!("{label}: {message}"),
    };
    let capabilities =
        wgpu_naga_bridge::features_to_naga_capabilities(floor_features(), floor_downlevel_flags());
    let mut options = naga::front::wgsl::Options::new();
    options.capabilities = capabilities;
    let parsed = naga::front::wgsl::Frontend::new_with_options(options)
        .parse(&source)
        .map_err(|parse_error| error(parse_error.location(&source), parse_error.message()))?;
    let max_bind_groups = floor_limits().max_bind_groups;
    for (handle, global) in parsed.global_variables.iter() {
        if let Some(binding) = &global.binding
            && binding.group >= max_bind_groups
        {
            let span = parsed.global_variables.get_span(handle);
            return Err(error(
                Some(span.location(&source)),
                &format!(
                    "@group({}) exceeds the device's max_bind_groups of {max_bind_groups}",
                    binding.group
                ),
            ));
        }
    }
    let info = naga::valid::Validator::new(naga::valid::ValidationFlags::all(), capabilities)
        .validate(&parsed)
        .map_err(|validation_error| {
            // The outermost error names the item; its sources say why.
            let causes: Vec<String> = std::iter::successors(
                Some(validation_error.as_inner() as &dyn std::error::Error),
                |cause| cause.source(),
            )
            .map(ToString::to_string)
            .collect();
            error(validation_error.location(&source), &causes.join(": "))
        })?;
    Ok((parsed, info))
}

/// Each binding a part of `modules` declares rather than its bind group's
/// definition, as `module: binding: problem`; then each binding visible to
/// a stage whose entry points, in every module that declares it, never use
/// it, or used by a stage it is not visible to, per naga's analysis, as
/// `group: binding: problem`.
fn stage_problems(modules: &[ShaderModule]) -> Vec<String> {
    let mut problems = Vec::new();
    // Each defined binding's stages, and the stages that use it.
    let mut stages = BTreeMap::new();
    for module in modules {
        let (parsed, info) = validate(module).unwrap_or_else(|error| panic!("{error}"));
        for (handle, global) in parsed.global_variables.iter() {
            let Some(resource) = &global.binding else {
                continue;
            };
            let name = global.name.as_deref().unwrap_or_default();
            let Some((group, binding)) =
                defined_binding(module, resource).filter(|(_, binding)| binding.name == name)
            else {
                problems.push(format!(
                    "{} module: {name}: declared in a part, not by its bind group's definition",
                    module.name
                ));
                continue;
            };
            let used_by = (0..)
                .zip(&parsed.entry_points)
                .filter(|&(index, _)| !info.get_entry_point(index)[handle].is_empty())
                .fold(wgpu::ShaderStages::NONE, |stages, (_, entry_point)| {
                    stages | wgpu_naga_bridge::map_naga_stage(entry_point.stage)
                });
            stages
                .entry((group.label, binding.name))
                .or_insert((binding.stages, wgpu::ShaderStages::NONE))
                .1 |= used_by;
        }
    }
    problems.extend(
        stages
            .into_iter()
            .filter(|(_, (visible_to, used_by))| visible_to != used_by)
            .map(|((group, name), (visible_to, used_by))| {
                format!("{group}: {name}: visible to {visible_to:?}, used by {used_by:?}")
            }),
    );
    problems
}

/// The bind group and the definition of the binding `resource` names, among
/// `module`'s bind groups.
fn defined_binding(
    module: &ShaderModule,
    resource: &naga::ResourceBinding,
) -> Option<(&'static BindGroupDefinition, &'static Binding)> {
    let group = module
        .bind_groups
        .iter()
        .copied()
        .find(|bind_group| bind_group.index == resource.group)?;
    Some((group, group.bindings.get(resource.binding as usize)?))
}

/// Each local ray query a function of `module` may initialize more than once
/// in a call, as ``function: `query` is initialized more than once in a
/// call``: one initialized by two statements, even in branches that exclude
/// each other, or by one inside a loop.
fn reinitialized_queries(module: &naga::Module) -> Vec<String> {
    let functions = module.functions.iter().map(|(_, function)| function).chain(
        module
            .entry_points
            .iter()
            .map(|entry_point| &entry_point.function),
    );
    let mut problems = Vec::new();
    for function in functions {
        let mut initializations = BTreeMap::new();
        count_initializations(function, &function.body, false, &mut initializations);
        for (variable, count) in initializations {
            if count > 1 {
                problems.push(format!(
                    "{}: `{}` is initialized more than once in a call",
                    function.name.as_deref().unwrap_or_default(),
                    function.local_variables[variable]
                        .name
                        .as_deref()
                        .unwrap_or_default()
                ));
            }
        }
    }
    problems
}

/// Adds to `counts` each `rayQueryInitialize` of a local variable in
/// `block`, twice for one inside a loop.
fn count_initializations(
    function: &naga::Function,
    block: &naga::Block,
    in_loop: bool,
    counts: &mut BTreeMap<naga::Handle<naga::LocalVariable>, usize>,
) {
    for statement in block.iter() {
        match statement {
            naga::Statement::RayQuery {
                query,
                fun: naga::RayQueryFunction::Initialize { .. },
            } => {
                if let naga::Expression::LocalVariable(variable) = function.expressions[*query] {
                    *counts.entry(variable).or_default() += if in_loop { 2 } else { 1 };
                }
            }
            naga::Statement::Block(inner) => {
                count_initializations(function, inner, in_loop, counts);
            }
            naga::Statement::If { accept, reject, .. } => {
                count_initializations(function, accept, in_loop, counts);
                count_initializations(function, reject, in_loop, counts);
            }
            naga::Statement::Switch { cases, .. } => {
                for case in cases {
                    count_initializations(function, &case.body, in_loop, counts);
                }
            }
            naga::Statement::Loop {
                body, continuing, ..
            } => {
                count_initializations(function, body, true, counts);
                count_initializations(function, continuing, true, counts);
            }
            _ => {}
        }
    }
}

/// Every `.wgsl` file under `src/`, by its path from the crate root.
fn wgsl_files() -> Vec<PathBuf> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut files = Vec::new();
    let mut directories = vec![root.join("src")];
    while let Some(directory) = directories.pop() {
        let entries = std::fs::read_dir(&directory)
            .unwrap_or_else(|error| panic!("read {}: {error}", directory.display()));
        for entry in entries {
            let path = entry.expect("read a directory entry").path();
            if path.is_dir() {
                directories.push(path);
            } else if path
                .extension()
                .is_some_and(|extension| extension == "wgsl")
            {
                let relative = path.strip_prefix(root).expect("under the crate root");
                files.push(relative.to_path_buf());
            }
        }
    }
    files.sort();
    files
}

/// What keeps the text of `parts` from showing that their loops end: a loop
/// that is neither within one of `pinned` nor counted, by a counter its
/// header declares, compares with `<` alone and steps by `++`, which reaches
/// any bound; a `for` loop whose body writes its counter; a block comment,
/// which this reads as code; and a loop of `pinned` that no part holds.
fn loop_problems(parts: &[Part], pinned: &[&str]) -> Vec<String> {
    let mut problems: Vec<String> = pinned
        .iter()
        .filter(|pin| !parts.iter().any(|part| part.source.contains(**pin)))
        .map(|pin| format!("no part holds the pinned loop `{}`", pin.trim()))
        .collect();
    for part in parts {
        if part.source.contains("/*") {
            problems.push(format!("{}: a block comment may hide a loop", part.path));
        }
        let pinned_ranges: Vec<Range<usize>> = pinned
            .iter()
            .flat_map(|pin| part.source.match_indices(pin))
            .map(|(start, pin)| start..start + pin.len())
            .collect();
        let mut offset = 0;
        let lines: Vec<(usize, &str)> = part
            .source
            .split_inclusive('\n')
            .map(|line| {
                let start = offset;
                offset += line.len();
                (start, line.split("//").next().unwrap_or_default())
            })
            .collect();
        for (index, &(start, line)) in lines.iter().enumerate() {
            let is_loop = line
                .split(|character| !is_word_character(character))
                .any(|word| matches!(word, "for" | "while" | "loop"));
            if !is_loop {
                continue;
            }
            let location = format!("{}:{}", part.path, index + 1);
            let counter = for_counter(line);
            let is_pinned = pinned_ranges.iter().any(|range| range.contains(&start));
            if !is_pinned && !counter.is_some_and(|(_, counted)| counted) {
                problems.push(format!(
                    "{location}: `{}` is neither a counted loop nor a pinned one",
                    line.trim()
                ));
            }
            let Some((name, _)) = counter else {
                continue;
            };
            let mut depth = 1;
            for &(_, body_line) in &lines[index + 1..] {
                depth += body_line.matches('{').count() as isize;
                depth -= body_line.matches('}').count() as isize;
                if depth <= 0 {
                    break;
                }
                if writes(body_line, name) {
                    problems.push(format!("{location}: its body writes `{name}`"));
                    break;
                }
            }
        }
    }
    problems
}

fn is_word_character(character: char) -> bool {
    character.is_alphanumeric() || character == '_'
}

/// The counter a `for` header declares, and whether the header counts with
/// it: compares it with `<` alone, without writing it, and steps it by `++`.
fn for_counter(header: &str) -> Option<(&str, bool)> {
    let (name, rest) = header.trim().strip_prefix("for (var ")?.split_once(" = ")?;
    let mut clauses = rest.split(';').skip(1).map(str::trim);
    let condition = clauses.next()?;
    let counted = condition.starts_with(&format!("{name} < "))
        && !condition.contains("||")
        && !writes(condition, name)
        && clauses.next()? == format!("{name}++) {{");
    Some((name, counted))
}

/// Whether `line` assigns to the variable `name`, steps it or takes its
/// address.
fn writes(line: &str, name: &str) -> bool {
    line.match_indices(name).any(|(start, _)| {
        let before = line[..start].chars().next_back();
        let after = &line[start + name.len()..];
        if before.is_some_and(|character| is_word_character(character) || character == '.')
            || after.starts_with(is_word_character)
        {
            return false;
        }
        let after = after.trim_start();
        let before = line[..start].trim_end();
        (before.ends_with('&') && !before.ends_with("&&"))
            || (after.starts_with('=') && !after.starts_with("=="))
            || [
                "++", "--", "+=", "-=", "*=", "/=", "%=", "&=", "|=", "^=", "<<=", ">>=",
            ]
            .iter()
            .any(|operator| after.starts_with(operator))
    })
}

/// A Rust struct whose bytes the GPU reads, and the WGSL struct it must match.
struct Twin {
    wgsl_name: &'static str,
    size: usize,
    fields: Vec<Field>,
}

struct Field {
    name: &'static str,
    offset: usize,
    size: usize,
    scalar: naga::Scalar,
    strides: Vec<usize>,
}

/// The scalar WGSL reads a Rust field as: `f32` for `[[f32; 4]; 4]`.
trait ShaderScalar {
    const SCALAR: naga::Scalar;

    /// The bytes between consecutive elements at each level of nesting,
    /// outermost first: `[16, 4]` for `[[f32; 4]; 4]`, none for a scalar.
    fn strides() -> Vec<usize> {
        Vec::new()
    }
}

impl ShaderScalar for f32 {
    const SCALAR: naga::Scalar = naga::Scalar::F32;
}

impl ShaderScalar for i32 {
    const SCALAR: naga::Scalar = naga::Scalar::I32;
}

impl ShaderScalar for u32 {
    const SCALAR: naga::Scalar = naga::Scalar::U32;
}

/// WGSL has no 16-bit integers, so a shader reads them in pairs, as u32s.
impl ShaderScalar for i16 {
    const SCALAR: naga::Scalar = naga::Scalar::U32;
}

impl<T: ShaderScalar, const LENGTH: usize> ShaderScalar for [T; LENGTH] {
    const SCALAR: naga::Scalar = T::SCALAR;

    /// An element narrower than the scalar WGSL reads it as is packed, so
    /// by convention its stride is the scalar's: an `[i16; 4]` is read as
    /// two u32s, and reports 4 where Rust's stride is 2. A nested pair such
    /// as `[[i16; 2]; 2]` would report `[4, 4]` against `array<u32, 2>`'s
    /// `[4]`, so it fails until this learns to pack it.
    fn strides() -> Vec<usize> {
        let stride = size_of::<T>().max(usize::from(T::SCALAR.width));
        [stride].into_iter().chain(T::strides()).collect()
    }
}

fn scalar_of<T: ShaderScalar>(_: &T) -> naga::Scalar {
    T::SCALAR
}

fn strides_of<T: ShaderScalar>(_: &T) -> Vec<usize> {
    T::strides()
}

/// Each way a struct shared with the CPU in `modules`, each parsed, disagrees
/// with its twin, as `module: struct: problem`; empty when all agree.
fn layout_problems(modules: &[(ShaderModule, naga::Module)], twins: &[Twin]) -> Vec<String> {
    let mut problems = Vec::new();
    let mut matched = BTreeSet::new();
    for (module, parsed) in modules {
        let label = format!("{} module", module.name);
        for struct_type in structs_shared_with_the_cpu(module, parsed) {
            let name = parsed.types[struct_type]
                .name
                .as_deref()
                .unwrap_or_default();
            let Some(twin) = twins.iter().find(|twin| twin.wgsl_name == name) else {
                problems.push(format!(
                    "{label}: {name}: shared with the CPU but has no twin"
                ));
                continue;
            };
            matched.insert(name);
            problems.extend(
                twin_problems(parsed, struct_type, twin)
                    .into_iter()
                    .map(|problem| format!("{label}: {name}: {problem}")),
            );
        }
    }
    for twin in twins {
        if !matched.contains(twin.wgsl_name) {
            problems.push(format!("{}: no shader module shares it", twin.wgsl_name));
        }
    }
    problems
}

/// Structs whose bytes the CPU writes, in `module` as `parsed`: those in
/// uniform, storage and immediate data, alone or as array elements, but for
/// bindings whose definition says only the GPU writes them.
fn structs_shared_with_the_cpu(
    module: &ShaderModule,
    parsed: &naga::Module,
) -> BTreeSet<naga::Handle<naga::Type>> {
    let mut types = BTreeSet::new();
    for (_, global) in parsed.global_variables.iter() {
        let only_the_gpu_writes = global
            .binding
            .as_ref()
            .and_then(|resource| defined_binding(module, resource))
            .is_some_and(|(_, binding)| binding.writer == Writer::Gpu);
        if !only_the_gpu_writes
            && matches!(
                global.space,
                naga::AddressSpace::Uniform
                    | naga::AddressSpace::Storage { .. }
                    | naga::AddressSpace::Immediate
            )
        {
            types.insert(match parsed.types[global.ty].inner {
                naga::TypeInner::Array { base, .. } => base,
                _ => global.ty,
            });
        }
    }
    types.retain(|&handle| matches!(parsed.types[handle].inner, naga::TypeInner::Struct { .. }));
    types
}

/// How WGSL struct `struct_type` and `twin` disagree, one line per difference.
fn twin_problems(
    module: &naga::Module,
    struct_type: naga::Handle<naga::Type>,
    twin: &Twin,
) -> Vec<String> {
    let naga::TypeInner::Struct { ref members, span } = module.types[struct_type].inner else {
        unreachable!("only structs are shared with the CPU");
    };
    let mut problems = Vec::new();
    let mut wgsl = BTreeSet::new();
    for member in members {
        let name = member.name.as_deref().unwrap_or_default();
        let size = module.types[member.ty].inner.size(module.to_ctx()) as usize;
        let scalar = wgsl_scalar(module, member.ty);
        let strides = wgsl_strides(module, member.ty);
        wgsl.insert(describe(
            name,
            member.offset as usize,
            size,
            scalar,
            &strides,
        ));
    }
    wgsl.insert(format!("size: {span} bytes"));
    let rust: BTreeSet<String> = twin
        .fields
        .iter()
        // An underscored field is explicit padding, absent from WGSL.
        .filter(|field| !field.name.starts_with('_'))
        .map(|field| {
            describe(
                field.name,
                field.offset,
                field.size,
                Some(field.scalar),
                &field.strides,
            )
        })
        .chain([format!("size: {} bytes", twin.size)])
        .collect();
    problems.extend(wgsl.difference(&rust).map(|line| format!("WGSL {line}")));
    problems.extend(rust.difference(&wgsl).map(|line| format!("Rust {line}")));
    problems
}

/// The scalar a WGSL type is built from: `f32` for `array<vec4<f32>, 4>`.
fn wgsl_scalar(
    module: &naga::Module,
    type_handle: naga::Handle<naga::Type>,
) -> Option<naga::Scalar> {
    match module.types[type_handle].inner {
        naga::TypeInner::Array { base, .. } => wgsl_scalar(module, base),
        ref inner => inner.scalar(),
    }
}

/// The bytes between consecutive elements of a WGSL type at each level of
/// nesting, outermost first, as naga lays it out: `[16, 4]` for
/// `mat3x3<f32>`, whose columns are each padded to a `vec4<f32>`.
fn wgsl_strides(module: &naga::Module, type_handle: naga::Handle<naga::Type>) -> Vec<usize> {
    let inner = &module.types[type_handle].inner;
    match *inner {
        naga::TypeInner::Array { base, stride, .. } => [stride as usize]
            .into_iter()
            .chain(wgsl_strides(module, base))
            .collect(),
        naga::TypeInner::Matrix {
            columns, scalar, ..
        } => {
            let column_stride = inner.size(module.to_ctx()) / columns as u32;
            vec![column_stride as usize, usize::from(scalar.width)]
        }
        naga::TypeInner::Vector { scalar, .. } => vec![usize::from(scalar.width)],
        _ => Vec::new(),
    }
}

/// A field's place and type.
fn describe(
    name: &str,
    offset: usize,
    size: usize,
    scalar: Option<naga::Scalar>,
    strides: &[usize],
) -> String {
    let scalar = scalar.map_or("?".to_string(), |scalar| {
        let kind = match scalar.kind {
            naga::ScalarKind::Sint => "i",
            naga::ScalarKind::Uint => "u",
            naga::ScalarKind::Float => "f",
            _ => "?",
        };
        format!("{kind}{}", u32::from(scalar.width) * 8)
    });
    let strides = if strides.is_empty() {
        String::new()
    } else {
        format!(", strides {strides:?}")
    };
    format!("`{name}` at offset {offset}: {size} bytes of {scalar}{strides}")
}
