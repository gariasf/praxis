//! Functions of the shared shader parts run on the GPU over test vectors and
//! are compared with oracles written apart from the shader: literals, analytic
//! results and CPU references.

use std::io::Write;

use glam::{Mat3, Vec3};

use crate::assets::material::{CLASSES_PER_CHANNEL, ClassAndSlice, ClassTable, TextureShape};
use crate::assets::{MaterialChannel, MaterialPool};
use crate::cooked::CookedVertex;
use crate::gpu::GpuContext;
use crate::render::BounceColour;
use crate::render::instance::{ANCHOR_CELL_SIZE, anchor_and_offset};
use crate::render::near_ray_pass::{NEAR_RAY_WINDOW, NEAR_RAYS};
use crate::render::probe_update_pass::{
    PROBE_RAYS, ProbeRayEdge, probe_edge_weight, probe_map_direction, probe_ray_directions,
    probe_ray_edges,
};
use crate::render::shaders;
use crate::render::sky_pass;
use crate::scenes::TEXTURE_WALL_TEXTURES;

/// Largest difference allowed between a result and its expectation. Results
/// land within 2e-7 of theirs on the M4 Pro. WGSL floors, worst first: D's
/// peak 16/π, about 1.3e-6 under a 2.5 ULP division
/// [ref:wgsl-2026-float-accuracy], over this, and 4.4e-7 correctly rounded;
/// `tangent_space_normal`, about 6e-7 (1.2e-6, over this, under round toward
/// zero [ref:msl-4.1-rounding]); `fresnel_weight`, 7 roundings on values at
/// most 1, about 4.2e-7 (8.3e-7); Smith's G, V's 7.8e-7; `relative_luminance`,
/// 3.6e-7 (7e-7); `dither_noise`, its root's 2.7e-7.
const TOLERANCE: f32 = 1e-6;

/// Schlick adds (1 − |cos θ|)⁵ of the light the base reflectance misses:
/// none at normal incidence, or where a dot product of unit vectors rounds
/// just past 1, 1/32 at cos θ = ±0.5, and all of it at grazing.
#[test]
fn fresnel_rises_from_the_base_reflectance_to_one_at_grazing() {
    let Some(context) = gpu_context() else {
        return;
    };
    // One base reflectance per channel: a dielectric, a midpoint, a mirror.
    let base_reflectance = [0.04, 0.5, 1.0];
    let cases = [
        (1.0, base_reflectance),
        (f32::from_bits(1.0f32.to_bits() + 1), base_reflectance),
        (0.5, [0.07, 0.515625, 1.0]),
        (-0.5, [0.07, 0.515625, 1.0]),
        (0.0, [1.0, 1.0, 1.0]),
    ];

    let [red, green, blue] = base_reflectance;
    let inputs = cases.map(|(cosine, _)| [cosine, red, green, blue]);
    let results = evaluate(
        &context,
        "vec4<f32>(input.yzw + (vec3<f32>(1.0) - input.yzw) * fresnel_weight(input.x), 0.0)",
        &inputs,
    );

    for ((cosine, expected), result) in cases.into_iter().zip(results) {
        assert!(
            result
                .iter()
                .zip(expected)
                .all(|(actual, expected)| (actual - expected).abs() <= TOLERANCE),
            "F at cos θ = {cosine} is {:?}, expected {expected:?}",
            &result[..3]
        );
    }
}

/// A microfacet distribution weighted by projected area integrates to 1 over
/// the hemisphere (Walter et al. 2007, eq. 4
/// [ref:walter-2007-projected-area]): 2π ∫ D(cos θ) cos θ sin θ dθ
/// = 1 for θ from 0 to π/2. The sum takes θ = π/2 · u² at the midpoints of
/// even steps in u, which crowds samples near the normal, where D peaks.
#[test]
fn distribution_ggx_integrates_to_one_over_the_hemisphere() {
    let Some(context) = gpu_context() else {
        return;
    };
    // f32 holds cos θ too coarsely near D's peak at the roughness floor, so
    // sin² θ, which D takes as |N × H|², comes from f64.
    let roughnesses = [minimum_roughness(&context), 0.25, 0.5, 0.75, 1.0];
    let sample_count = 4096;
    // Each sample's angle θ and the width dθ = π u du it stands for.
    let samples: Vec<(f64, f64)> = (0..sample_count)
        .map(|sample| {
            let position = (sample as f64 + 0.5) / sample_count as f64;
            (
                std::f64::consts::FRAC_PI_2 * position * position,
                std::f64::consts::PI * position / sample_count as f64,
            )
        })
        .collect();

    let inputs: Vec<[f32; 4]> = roughnesses
        .iter()
        .flat_map(|&roughness| {
            samples.iter().map(move |(angle, _)| {
                [
                    angle.cos() as f32,
                    roughness,
                    angle.sin().powi(2) as f32,
                    0.0,
                ]
            })
        })
        .collect();
    let results = evaluate(
        &context,
        "vec4<f32>(distribution_ggx(input.x, input.z, input.y * input.y))",
        &inputs,
    );

    for (roughness, distribution) in roughnesses.iter().zip(results.chunks(sample_count)) {
        let integral = samples
            .iter()
            .zip(distribution)
            .map(|((angle, width), result)| {
                f64::from(result[0]) * angle.cos() * angle.sin() * width
            })
            .sum::<f64>()
            * std::f64::consts::TAU;
        // The sums land within 2e-7 of 1 on the M4 Pro; the sampling alone
        // is off by under 1e-7. WGSL floor: each D within about 1.1e-6
        // relative, so the sum within about 1.2e-6 with the sampling.
        assert!(
            (integral - 1.0).abs() <= 1e-5,
            "roughness {roughness}: D integrates to {integral}, expected 1"
        );
    }

    // Any normalised D passes the sum, so the peak pins the shape: at n·h = 1,
    // D is 1/(π α²) (Walter et al. 2007, eq. 33 [ref:walter-2007-ggx]), with
    // α = roughness² (glTF 2.0, Appendix B [ref:gltf-2.0-roughness-mapping]),
    // which is 16/π at roughness 0.5.
    let peak = evaluate(
        &context,
        "vec4<f32>(distribution_ggx(input.x, input.z, input.y * input.y))",
        &[[1.0, 0.5, 0.0, 0.0]],
    )[0][0];
    assert!(
        (f64::from(peak) - 16.0 / std::f64::consts::PI).abs() <= f64::from(TOLERANCE),
        "D at n·h = 1, roughness 0.5, is {peak}, expected 16/π"
    );
}

/// D matches glTF 2.0 Appendix B's Trowbridge-Reitz formula, evaluated in
/// f64, from below the horizon, where χ⁺ makes it 0, to the normal, and from
/// the roughness floor to 1, given 1 − (N·H)² from f64 as |N × H|². At the
/// floor's peak the formula's (N·H)² (α² − 1) + 1 falls to α² = 2.56e-6,
/// which f32 keeps only as the shader sums it.
#[test]
fn distribution_ggx_matches_appendix_b_from_the_roughness_floor_to_one() {
    let Some(context) = gpu_context() else {
        return;
    };
    let cosines = [-0.5, 0.0, 1e-3, 0.5, 0.9, 0.99, 0.999, 0.9999, 0.99999, 1.0];
    let inputs: Vec<[f32; 4]> = [minimum_roughness(&context), 0.25, 0.5, 1.0]
        .into_iter()
        .flat_map(|roughness| {
            cosines.map(|cosine| {
                let sine_squared = (1.0 - f64::from(cosine)) * (1.0 + f64::from(cosine));
                [cosine, roughness * roughness, sine_squared as f32, 0.0]
            })
        })
        .collect();
    let results = evaluate(
        &context,
        "vec4<f32>(distribution_ggx(input.x, input.z, input.y))",
        &inputs,
    );

    for (&[normal_dot_half, alpha, ..], result) in inputs.iter().zip(results) {
        let expected = reference_distribution(normal_dot_half.into(), alpha.into());
        let case = format_args!("D(N·H = {normal_dot_half}, α = {alpha})");
        assert_close(result[0], expected, RELATIVE_TOLERANCE * expected, case);
    }
}

/// V, Smith's height-correlated masking-shadowing over 4 |N·L| |N·V|,
/// matches Appendix B's formula, evaluated in f64, at cosines from grazing to
/// the normal and widths from the roughness floor to 1, and is 0, not
/// infinite, where both cosines are 0, and where χ⁺(H·V) is 0. G, which is
/// 4 |N·L| |N·V| V, the share of microfacets both seen and lit, stays in
/// [0, 1].
#[test]
fn smith_visibility_matches_appendix_b_and_keeps_g_within_zero_to_one() {
    let Some(context) = gpu_context() else {
        return;
    };
    let cosines = [0.0, 1e-4, 0.01, 0.3, 0.7, 1.0];
    let mut inputs = Vec::new();
    for roughness in [minimum_roughness(&context), 0.5, 1.0] {
        for normal_dot_light in cosines {
            for normal_dot_view in cosines {
                for view_dot_half in [0.0, 0.5] {
                    let alpha = roughness * roughness;
                    inputs.push([normal_dot_light, normal_dot_view, view_dot_half, alpha]);
                }
            }
        }
    }
    let results = evaluate(
        &context,
        "vec4<f32>(smith_visibility(input.x, input.y, input.z, input.w))",
        &inputs,
    );

    for (&[normal_dot_light, normal_dot_view, view_dot_half, alpha], result) in
        inputs.iter().zip(results)
    {
        let input = [normal_dot_light, normal_dot_view, view_dot_half, alpha].map(f64::from);
        let expected = reference_visibility(input);
        let case = format_args!("V{input:?}");
        assert_close(result[0], expected, RELATIVE_TOLERANCE * expected, case);
        let geometry = 4.0 * normal_dot_light * normal_dot_view * result[0];
        assert!(geometry <= 1.0 + TOLERANCE, "{case}: G is {geometry}");
    }
}

/// The BRDF, mix(dielectric_brdf, metal_brdf, metallic), matches Appendix
/// B's "full code" evaluated in f64, from the cosines of lights and views
/// from the normal to grazing, at the roughness floor and above, for a
/// dielectric, a metal and half of each, and is reciprocal: the light and
/// view swapped give the same value.
#[test]
fn metallic_roughness_brdf_matches_appendix_b_and_is_reciprocal() {
    let Some(context) = gpu_context() else {
        return;
    };
    let polar_angles = [0.0, 30.0, 60.0, 85.0, 90.0];
    let mut cases = Vec::new();
    for roughness in [minimum_roughness(&context), 0.5, 1.0] {
        for metallic in [0.0, 0.5, 1.0] {
            for view_angle in polar_angles {
                for light_angle in polar_angles {
                    for azimuth in [0.0, 90.0, 180.0] {
                        let view = direction(view_angle, 0.0);
                        let light = direction(light_angle, azimuth);
                        let cosines =
                            cosines(glam::DVec3::Z, view, light).map(|cosine| cosine as f32);
                        // 1 − (N·H)², from the N·H the shader takes.
                        let normal_dot_half = f64::from(cosines[2]);
                        let normal_cross_half_squared =
                            (1.0 - normal_dot_half) * (1.0 + normal_dot_half);
                        let [red, green, blue] = GOLD;
                        cases.push([
                            cosines,
                            [red, green, blue, metallic],
                            [roughness, normal_cross_half_squared as f32, 0.0, 0.0],
                        ]);
                    }
                }
            }
        }
    }
    let surface = surface("inputs[1].rgb", "inputs[1].w", "inputs[2].x", "1.0");
    let brdf = |normal_dot_light: &str, normal_dot_view: &str| {
        format!(
            "vec4<f32>(metallic_roughness_brdf({surface}, {normal_dot_light}, \
             {normal_dot_view}, inputs[0].z, inputs[2].y, inputs[0].w), 0.0)"
        )
    };
    let results = evaluate_cases(&context, &brdf("inputs[0].x", "inputs[0].y"), &cases, &[]);
    let swapped = evaluate_cases(&context, &brdf("inputs[0].y", "inputs[0].x"), &cases, &[]);

    for ((&[cosines, material, [roughness, ..]], result), swapped) in
        cases.iter().zip(results).zip(swapped)
    {
        let [red, green, blue, metallic] = material.map(f64::from);
        let cosines = cosines.map(f64::from);
        let expected = reference_brdf(cosines, [red, green, blue], metallic, roughness.into());
        for channel in 0..3 {
            let case = format_args!(
                "BRDF{cosines:?} metallic {metallic} roughness {roughness}, channel {channel}"
            );
            let tolerance = RELATIVE_TOLERANCE * expected[channel];
            assert_close(result[channel], expected[channel], tolerance, case);
            let value = f64::from(result[channel]);
            let tolerance = RELATIVE_TOLERANCE * value;
            assert_close(
                swapped[channel],
                value,
                tolerance,
                format_args!("{case}, swapped"),
            );
        }
    }
}

/// What a point reflects from a punctual light, f(L, V) E (N·L)⁺, from unit
/// vectors around a normal off every axis, matches the f64 reference: 0 for a
/// light at or below the horizon, finite where the light is opposite the
/// view, even at the roughness floor. Under illuminance 1 from each direction
/// of the hemisphere in turn (a white furnace), at roughnesses from the floor
/// to 1, which is every roughness the lit pass's widening gives, what a
/// surface reflects sums to what the reference's sum gives and stays under
/// its bound: a white metal reflects at most what it receives, 1; a white
/// dielectric at most its base colour, 1, plus the Fresnel it receives, what
/// a black dielectric reflects, whose lobe is the white metal's weighted by
/// F ≤ 1, so the metal's bound holds its specular too. Appendix B's
/// dielectric is held to no more,
/// since its fresnel_mix weighs only the diffuse lobe by 1 − F and is not
/// energy conserving (Appendix B, "Coupling Diffuse and Specular Reflection"
/// [ref:gltf-2.0-coupling]).
#[test]
fn reflected_luminance_follows_the_brdf_and_a_white_metal_reflects_at_most_what_it_receives() {
    let Some(context) = gpu_context() else {
        return;
    };
    let tilt = glam::DQuat::from_euler(glam::EulerRot::XYZ, 0.3, -0.5, 0.7);
    let case = |view_angle: f64, light: glam::DVec3, metallic: f32, roughness: f32| {
        let [normal, view, light] = [glam::DVec3::Z, direction(view_angle, 0.0), light]
            .map(|vector| (tilt * vector).as_vec3().extend(0.0).to_array());
        let [red, green, blue] = GOLD;
        [
            normal,
            view,
            light,
            [red, green, blue, metallic],
            [roughness; 4],
        ]
    };
    let floor = minimum_roughness(&context);
    let mut cases = Vec::new();
    for (view_angle, light) in [
        (60.0, direction(90.0, 180.0)),
        (60.0, direction(120.0, 180.0)),
        (90.0, direction(90.0, 180.0)),
        (90.0, direction(45.0, 180.0)),
        (120.0, -direction(120.0, 0.0)),
    ] {
        for metallic in [0.0, 1.0] {
            cases.push(case(view_angle, light, metallic, floor));
        }
    }
    let direction_cases = cases.len();
    // The hemisphere is summed over half vectors H, each giving the light
    // L = 2 (V·H) H − V and the solid angle 4 (V·H) dω_H about it, so the
    // specular lobe, as narrow as α about the normal in H, is as narrow at
    // every view. Cells are rings about the normal, 2π/48 apart in azimuth,
    // each 10% wider than the one inside it, from 1e-5 radians, up to 1°.
    let mut ring_edges = vec![0.0, 1e-5];
    while let Some(&edge) = ring_edges.last()
        && edge < std::f64::consts::FRAC_PI_2
    {
        ring_edges.push(
            (edge * 1.1)
                .min(edge + 1f64.to_radians())
                .min(std::f64::consts::FRAC_PI_2),
        );
    }
    const AZIMUTHS: u32 = 48;
    let half_vectors: Vec<(glam::DVec3, f64)> = ring_edges
        .windows(2)
        .flat_map(|ring| {
            let solid_angle =
                (ring[0].cos() - ring[1].cos()) * std::f64::consts::TAU / f64::from(AZIMUTHS);
            let polar = (ring[0] + ring[1]) / 2.0;
            (0..AZIMUTHS).map(move |azimuth| {
                let azimuth = (f64::from(azimuth) + 0.5) * 360.0 / f64::from(AZIMUTHS);
                (direction(polar.to_degrees(), azimuth), solid_angle)
            })
        })
        .collect();
    // White metal, white dielectric, black dielectric, about the normal +Z,
    // which f32 holds exactly: near the floor's peak, a normal rounded off
    // unit length moves D, and the reference's sum with it, by about 1%.
    let materials = [[1.0; 4], [1.0, 1.0, 1.0, 0.0], [0.0; 4]];
    let mut furnaces = Vec::new();
    for view_angle in [0.0, 60.0, 85.0] {
        let view = direction(view_angle, 0.0);
        let cells: Vec<(glam::DVec3, f64)> = half_vectors
            .iter()
            .filter(|(half, _)| view.dot(*half) > 0.0)
            .map(|&(half, solid_angle)| {
                let view_dot_half = view.dot(half);
                (
                    2.0 * view_dot_half * half - view,
                    4.0 * view_dot_half * solid_angle,
                )
            })
            .collect();
        for roughness in [floor, 0.1, 0.2, 0.3, 0.5, 0.7, 1.0] {
            for material in materials {
                let start = cases.len();
                for &(light, _) in &cells {
                    let [normal, view, light] = [glam::DVec3::Z, view, light]
                        .map(|vector| vector.as_vec3().extend(0.0).to_array());
                    cases.push([normal, view, light, material, [roughness; 4]]);
                }
                let solid_angles: Vec<f64> =
                    cells.iter().map(|&(_, solid_angle)| solid_angle).collect();
                furnaces.push((view_angle, roughness, start, solid_angles));
            }
        }
    }
    let surface = surface("inputs[3].rgb", "inputs[3].w", "inputs[4].x", "1.0");
    let results = evaluate_cases(
        &context,
        &format!(
            "vec4<f32>(reflected_luminance({surface}, inputs[0].xyz, inputs[1].xyz, \
             inputs[2].xyz, vec3<f32>(1.0)), 0.0)"
        ),
        &cases,
        &[],
    );

    let expected: Vec<([f64; 3], [f64; 3])> = cases
        .iter()
        .map(|case| {
            let [normal, view, light, material, roughness] =
                case.map(|vector| glam::Vec4::from_array(vector).as_dvec4());
            let [normal, view, light] = [normal, view, light].map(glam::DVec4::truncate);
            let brdf = reference_brdf(
                cosines(normal, view, light),
                material.truncate().to_array(),
                material.w,
                roughness.x,
            );
            let normal_dot_light = normal.dot(light).max(0.0);
            // f32's N·L is three products and two sums, each rounded once:
            // Vulkan rounds them correctly (its precision table
            // [ref:vulkan-spirv-precision]) and D3D to 0.5 ULP
            // [ref:d3d11.3-fp32-rules]. Metal's fast math, which wgpu-hal
            // leaves at its default [ref:wgpu-hal-30-metal-compile-options],
            // rounds them and fused multiply-adds correctly but may reorder
            // them [ref:msl-4.1-fast-math], and Metal may round toward zero
            // [ref:msl-4.1-rounding]. In any order and with any fusing, the
            // dot product errs by at most γ₃ |N|ᵀ|L| ≤ γ₃ ‖N‖ ‖L‖ with
            // γ₃ = 3u / (1 − 3u) (Higham, Accuracy and Stability of Numerical
            // Algorithms, §3.1 [ref:higham-3.1]), where u is 2⁻²³ to cover
            // rounding toward zero, not round-to-nearest's 2⁻²⁴. Against
            // N·L ≈ 0, for a light on the horizon, that error is all there
            // is, which a tolerance relative to the result rules out.
            let unit_roundoff = f64::from(f32::EPSILON);
            let normal_dot_light_rounding = 3.0 * unit_roundoff / (1.0 - 3.0 * unit_roundoff)
                * normal.length()
                * light.length();
            (
                brdf.map(|brdf| brdf * normal_dot_light),
                brdf.map(|brdf| brdf * normal_dot_light_rounding),
            )
        })
        .collect();
    for ((case, result), (expected, rounding)) in cases
        .iter()
        .zip(&results)
        .zip(&expected)
        .take(direction_cases)
    {
        for channel in 0..3 {
            let case = format_args!("{case:?}, channel {channel}");
            assert_close(
                result[channel],
                expected[channel],
                DIRECTION_TOLERANCE * expected[channel] + rounding[channel],
                case,
            );
        }
    }
    let mut albedos = Vec::new();
    for (view_angle, roughness, start, solid_angles) in &furnaces {
        let cells = *start..start + solid_angles.len();
        let albedo: f64 = results[cells.clone()]
            .iter()
            .zip(solid_angles)
            .map(|(result, solid_angle)| f64::from(result[0]) * solid_angle)
            .sum();
        let reference: f64 = expected[cells]
            .iter()
            .zip(solid_angles)
            .map(|((expected, _), solid_angle)| expected[0] * solid_angle)
            .sum();
        assert!(
            (albedo - reference).abs() <= FURNACE_SUM_TOLERANCE,
            "a furnace at roughness {roughness}, seen {view_angle}° off its normal, reflects \
             {albedo}, expected {reference}"
        );
        albedos.push(albedo);
    }
    // Each view and roughness's white metal, white dielectric and black
    // dielectric, in turn.
    for ([(view_angle, roughness, ..), ..], &[white_metal, white, black]) in furnaces
        .as_chunks::<3>()
        .0
        .iter()
        .zip(albedos.as_chunks::<3>().0)
    {
        let case = format!("roughness {roughness}, seen {view_angle}° off its normal");
        assert!(
            white_metal <= 1.0 + QUADRATURE_TOLERANCE,
            "a white metal of {case} reflects {white_metal} of what it receives"
        );
        assert!(
            white <= 1.0 + black + QUADRATURE_TOLERANCE,
            "a white dielectric of {case} reflects {white}, past 1 plus a black one's {black}"
        );
    }
}

/// How far a white furnace's sum may stray from the reference's over the same
/// cells: they land within 2e-7 of each other on the M4 Pro. WGSL floor:
/// about 2e-6, each cell within 1e-6 to 2e-6 relative, their weights
/// summing to at most about 1.
const FURNACE_SUM_TOLERANCE: f64 = 1e-5;

/// How far a white furnace's sum may pass its bound: sums over the cells
/// land within 7.1e-4 of sums over cells half or a quarter their size, low
/// where the lobe is narrow. A bound on the quadrature, not on rounding: the
/// sums' WGSL floor, about 2e-6, is two thousandths of it.
const QUADRATURE_TOLERANCE: f64 = 1e-3;

/// A point light's attenuation is KHR_lights_punctual's
/// max(min(1 − (d / r)⁴, 1), 0) / d², evaluated in f64 from the same d² the
/// shader takes: inverse square near the light, then windowed smoothly to
/// exactly 0 at the range and past it. Errors are judged against the
/// inverse square alone, since f32 cancels to a few ulps of it in
/// 1 − (d / r)⁴ just inside the range.
#[test]
fn point_light_attenuation_falls_by_inverse_square_to_zero_at_the_range() {
    let Some(context) = gpu_context() else {
        return;
    };
    let cases = [
        (0.02, 4.0),
        (0.5, 1.0),
        (1.0, 10.0),
        (2.0, 4.0),
        (3.0, 4.0),
        (3.999, 4.0),
        (4.0, 4.0),
        (5.0, 4.0),
        (20.0, 20.0),
    ];
    let inputs = cases.map(|(distance, range): (f32, f32)| [distance * distance, range, 0.0, 0.0]);
    let results = evaluate(
        &context,
        "vec4<f32>(point_light_attenuation(input.x, input.y))",
        &inputs,
    );

    for ([distance_squared, range, ..], result) in inputs.into_iter().zip(results) {
        let (distance_squared, range) = (f64::from(distance_squared), f64::from(range));
        let inverse_square = 1.0 / distance_squared;
        let window = (1.0 - (distance_squared / (range * range)).powi(2)).clamp(0.0, 1.0);
        let case = format_args!(
            "attenuation at {} m of a {range} m range",
            distance_squared.sqrt()
        );
        let tolerance = RELATIVE_TOLERANCE * inverse_square;
        assert_close(result[0], window * inverse_square, tolerance, case);
        if distance_squared >= range * range {
            // Exact past the range, where the clamp gives 0; at it, only where
            // d² over an equal r² is 1, as a correctly rounded division gives.
            assert_eq!(result[0], 0.0, "{case}");
        }
    }
}

/// What a surface point reflects from a point light matches the f64
/// reference: the light's colour times its intensity, attenuated over the
/// light's distance within its range, distance² held at 1 cm² or more, then
/// reflected from its direction as `reflected_luminance` reflects it, for
/// lights near and far, beside and above the normal, up to and past the
/// range, where it is exactly 0; at the light itself, which has no
/// direction, it is 0, not NaN.
#[test]
fn point_light_luminance_attenuates_the_intensity_it_reflects() {
    let Some(context) = gpu_context() else {
        return;
    };
    let range = 4.0;
    let intensity = [2.0, 1.0, 0.5, 0.0];
    let normal = [0.0, 0.0, 1.0, 0.0];
    let view = direction(30.0, 0.0).as_vec3().extend(0.0).to_array();
    let [red, green, blue] = GOLD;
    let mut offsets = vec![glam::DVec3::ZERO];
    for (polar, azimuth) in [(0.0, 0.0), (45.0, 180.0), (80.0, 90.0), (120.0, 0.0)] {
        for distance in [0.5, 2.0, 3.9, 4.0, 5.0] {
            offsets.push(direction(polar, azimuth) * distance);
        }
    }
    let cases: Vec<[[f32; 4]; 6]> = offsets
        .iter()
        .map(|offset| {
            let offset = offset.as_vec3().extend(0.0).to_array();
            let material = [red, green, blue, 0.5];
            [
                normal,
                view,
                offset,
                material,
                [0.5, range, 0.0, 0.0],
                intensity,
            ]
        })
        .collect();
    let surface = surface("inputs[3].rgb", "inputs[3].w", "inputs[4].x", "1.0");
    let results = evaluate_cases(
        &context,
        &format!(
            "vec4<f32>(point_light_luminance({surface}, inputs[0].xyz, inputs[1].xyz, \
             inputs[2].xyz, inputs[5].rgb, inputs[4].y), 0.0)"
        ),
        &cases,
        &[],
    );

    for (case, result) in cases.iter().zip(results) {
        let [normal, view, offset] = [case[0], case[1], case[2]]
            .map(|vector| glam::Vec4::from_array(vector).truncate().as_dvec3());
        let distance = offset.length();
        let light = offset.try_normalize().unwrap_or(glam::DVec3::ZERO);
        let brdf = reference_brdf(
            cosines(normal, view, light),
            [red, green, blue].map(f64::from),
            0.5,
            0.5,
        );
        let inverse_square = 1.0 / (distance * distance).max(1e-4);
        let window = (1.0 - (distance / f64::from(range)).powi(4)).clamp(0.0, 1.0);
        let normal_dot_light = normal.dot(light).max(0.0);
        for channel in 0..3 {
            let reflected = brdf[channel] * f64::from(intensity[channel]) * normal_dot_light;
            let case = format_args!("a light {distance} m off along {light}, channel {channel}");
            // WGSL floor: about 4e-6 of the value at roughness 0.5, the
            // BRDF's 2.5e-6, the attenuation's 8e-7 and the direction's 4e-7
            // length error through D and V.
            let tolerance = DIRECTION_TOLERANCE * reflected * inverse_square;
            assert_close(
                result[channel],
                reflected * window * inverse_square,
                tolerance,
                case,
            );
            // Exact: the window clamps to 0, the one case at the range has
            // d² = r² = 16 exactly, and a zero direction gives N·L = 0.
            if distance >= f64::from(range) || distance == 0.0 {
                assert_eq!(result[channel], 0.0, "{case}");
            }
        }
    }
}

/// Indirect light, the Probes' or the constant ambient, lights diffuse and
/// rough specular reflection alike, and leaves as from a Lambertian surface
/// of its base colour, E/π, darkened by occlusion: under an illuminance of
/// π, the base colour times occlusion, whatever the metallic.
#[test]
fn ambient_luminance_is_the_base_colour_over_pi_darkened_by_occlusion() {
    let Some(context) = gpu_context() else {
        return;
    };
    let cases = [(0.0, 1.0), (0.5, 1.0), (1.0, 1.0), (0.0, 0.25)];
    let inputs = cases.map(|(metallic, occlusion)| [metallic, occlusion, 0.0, 0.0]);
    let [red, green, blue] = GOLD;
    let base_color = format!("vec3<f32>({red}, {green}, {blue})");
    let surface = surface(&base_color, "input.x", "0.5", "input.y");
    let results = evaluate(
        &context,
        &format!("vec4<f32>(ambient_luminance({surface}, vec3<f32>(PI)), 0.0)"),
        &inputs,
    );

    for ((metallic, occlusion), result) in cases.into_iter().zip(results) {
        for (channel, base_color) in GOLD.into_iter().enumerate() {
            let expected = f64::from(base_color * occlusion);
            let case = format_args!("metallic {metallic}, occlusion {occlusion}");
            assert_close(
                result[channel],
                expected,
                RELATIVE_TOLERANCE * expected,
                case,
            );
        }
    }
}

/// GTAO's multi-bounce fit, eq. (33) [ref:jimenez-2016-gtao-multibounce],
/// ((a x − b) x + c) x in f64 with its coefficients as printed, floored at
/// the visibility x: unoccluded light is kept within the fit's error, and
/// interreflections give back more at a higher albedo.
#[test]
fn multi_bounce_follows_gtaos_fit_and_never_darkens_below_the_visibility() {
    let Some(context) = gpu_context() else {
        return;
    };
    let visibilities = [0.0, 0.03, 0.1, 0.25, 0.5, 0.75, 0.9, 1.0];
    let inputs = visibilities.map(|visibility| [visibility, 0.0, 0.5, 1.0]);
    let results = evaluate(
        &context,
        "vec4<f32>(multi_bounce(input.x, input.yzw), 0.0)",
        &inputs,
    );

    for (visibility, result) in visibilities.into_iter().zip(results) {
        let visibility = f64::from(visibility);
        for (channel, albedo) in [0.0, 0.5, 1.0].into_iter().enumerate() {
            let cubic = 2.0404 * albedo - 0.3324;
            let quadratic = 4.7951 * albedo - 0.6417;
            let linear = 2.7552 * albedo + 0.6903;
            let fit = ((cubic * visibility - quadratic) * visibility + linear) * visibility;
            let expected = fit.max(visibility);
            let case = format_args!("visibility {visibility}, albedo {albedo}");
            assert_close(result[channel], expected, MULTI_BOUNCE_TOLERANCE, case);
            if visibility == 1.0 {
                assert!((expected - 1.0).abs() < 1e-3, "{case} is {expected}");
            }
        }
        assert!(result[0] <= result[1] && result[1] <= result[2]);
    }
}

/// Results land within 1e-6 of theirs on the M4 Pro. WGSL floor about 7.4e-7:
/// about 8 roundings of terms at most 4.8, at the test's inputs.
const MULTI_BOUNCE_TOLERANCE: f64 = 4e-6;

/// A contact filter tap's weight, in f64: max(0, 1 − d / t) for a tap d from
/// the centre's plane under a tolerance t, times the normals' agreement,
/// clamped to [0, 1], to the 8th power.
#[test]
fn contact_tap_weight_falls_with_plane_distance_and_normal_disagreement() {
    let Some(context) = gpu_context() else {
        return;
    };
    let cases: [[f32; 3]; 9] = [
        [0.0, 1.0, 1.0],
        [0.5, 1.0, 1.0],
        [1.0, 1.0, 1.0],
        [2.0, 1.0, 1.0],
        [0.0, 1.0, 0.5],
        [0.0, 1.0, -0.3],
        [0.0, 1.0, 1.2],
        [0.25, 0.5, 0.9],
        [0.003, 0.011, 0.99],
    ];
    let inputs =
        cases.map(|[distance, tolerance, agreement]| [distance, tolerance, agreement, 0.0]);
    let results = evaluate(
        &context,
        "vec4<f32>(contact_tap_weight(input.x, input.y, input.z))",
        &inputs,
    );

    for ([distance, tolerance, agreement], result) in cases.into_iter().zip(results) {
        let plane = (1.0 - f64::from(distance) / f64::from(tolerance)).clamp(0.0, 1.0);
        let expected = plane * f64::from(agreement).clamp(0.0, 1.0).powi(8);
        let case =
            format_args!("distance {distance}, tolerance {tolerance}, agreement {agreement}");
        // WGSL floor about 3.7e-7: a 2.5 ULP division, the agreement's three
        // squarings and two products, of values at most 1.
        assert_close(result[0], expected, TOLERANCE.into(), case);
    }
}

/// The directions of a window's near rays about `normal`, tile by tile, and of
/// the window `windows` past it along each axis.
fn near_ray_window(context: &GpuContext, normal: Vec3, windows: u32) -> Vec<glam::DVec3> {
    let cases: Vec<[[f32; 4]; 2]> = (0..NEAR_RAY_WINDOW * NEAR_RAY_WINDOW)
        .flat_map(|cell| {
            let tile = [cell % NEAR_RAY_WINDOW, cell / NEAR_RAY_WINDOW]
                .map(|place| (place + windows * NEAR_RAY_WINDOW) as f32);
            (0..NEAR_RAYS).map(move |ray| {
                [
                    [tile[0], tile[1], ray as f32, 0.0],
                    normal.extend(0.0).into(),
                ]
            })
        })
        .collect();
    let noise = "near_ray_noise(vec2<i32>(inputs[0].xy))";
    let direction = format!("near_ray_direction(u32(inputs[0].z), {noise}, inputs[1].xyz)");
    evaluate_cases(
        context,
        &format!("vec4<f32>({direction}, 0.0)"),
        &cases,
        &[],
    )
    .iter()
    .map(|direction| Vec3::from_slice(direction).as_dvec3())
    .collect()
}

/// Normals along each axis, whose components a tangent basis divides or
/// branches by, and between them.
const NEAR_RAY_NORMALS: [Vec3; 8] = [
    Vec3::X,
    Vec3::NEG_X,
    Vec3::Y,
    Vec3::Z,
    Vec3::NEG_Z,
    glam::vec3(0.6, 0.0, 0.8),
    glam::vec3(-0.36, 0.48, -0.8),
    glam::vec3(0.48, -0.6, 0.64),
];

/// A direction's sin² from the normal is uniform under a cosine-weighted
/// density, so a window's `n` rays take the middles of `n`
/// equal strata of it, once each. No two are alike, and the next window
/// repeats them.
#[test]
fn a_windows_near_rays_share_the_cosine_weighted_hemisphere_evenly() {
    let Some(context) = gpu_context() else {
        return;
    };
    for normal in NEAR_RAY_NORMALS {
        let directions = near_ray_window(&context, normal, 0);
        assert_eq!(directions.len(), 128);
        assert_eq!(directions, near_ray_window(&context, normal, 3));
        let mut squared_sines: Vec<f64> = directions
            .iter()
            .map(|direction| 1.0 - direction.dot(normal.as_dvec3()).powi(2))
            .collect();
        squared_sines.sort_by(f64::total_cmp);
        for (stratum, squared_sine) in (0..).zip(squared_sines) {
            // WGSL floor 3.5e-4: a sine and a cosine within 2^-11 each leave
            // their squares' sum within √2 · 2^-10 of 1, and sin² within a
            // quarter of that.
            let middle = (f64::from(stratum) + 0.5) / 128.0;
            let error = (squared_sine - middle).abs();
            assert!(error <= 1e-3, "{normal}: {squared_sine}, not {middle}");
        }
        for (index, direction) in directions.iter().enumerate() {
            assert!((direction.length() - 1.0).abs() <= f64::from(TOLERANCE));
            assert!(direction.dot(normal.as_dvec3()) > 0.0);
            let nearest = directions[..index]
                .iter()
                .map(|other| other.distance(*direction))
                .fold(f64::INFINITY, f64::min);
            assert!(nearest > 0.05, "{normal}: two rays {nearest} apart");
        }
    }
}

/// An occluder over all on one side of a plane through the normal hides half
/// the cosine-weighted light, and so does one over all within 45° of the
/// normal, as sin² is 1/2 there.
#[test]
fn an_occluder_over_half_a_floors_light_hides_half_a_windows_near_rays() {
    let Some(context) = gpu_context() else {
        return;
    };
    // A window's azimuths, in turns: the n-th tile's rays at n steps of the R2
    // sequence's first axis and a golden ratio past it. Their extreme
    // discrepancy is the most an arc's share of them can differ from its
    // length.
    let mut azimuths: Vec<f64> = (0..64)
        .flat_map(|turn| [0.0, 0.618_033_988_75].map(|ray| (ray, turn)))
        .map(|(ray, turn)| (ray + (f64::from(turn) * 0.754_877_666_246_692_8).fract()).fract())
        .collect();
    azimuths.sort_by(f64::total_cmp);
    let over = |rank: usize| (rank + 1) as f64 / 128.0 - azimuths[rank];
    let under = |rank: usize| azimuths[rank] - rank as f64 / 128.0;
    let most = |excess: &dyn Fn(usize) -> f64| (0..128).map(excess).fold(0.0, f64::max);
    let tolerance = most(&over) + most(&under);
    assert!(tolerance < 0.035, "{tolerance}");

    for normal in NEAR_RAY_NORMALS {
        let directions = near_ray_window(&context, normal, 0);
        let hidden_by = |occludes: &dyn Fn(glam::DVec3) -> bool| {
            directions.iter().filter(|&&ray| occludes(ray)).count() as f64 / 128.0
        };
        let normal = normal.as_dvec3();
        let within = hidden_by(&|ray| ray.dot(normal) > 0.5_f64.sqrt());
        assert_eq!(within, 0.5, "{normal}: within 45° of it");
        for degrees in 0..360 {
            let turn = glam::DQuat::from_axis_angle(normal, f64::from(degrees).to_radians());
            let side = turn * normal.any_orthonormal_vector();
            let hidden = hidden_by(&|ray| ray.dot(side) > 0.0);
            assert!(
                (hidden - 0.5).abs() <= tolerance,
                "{normal}: {hidden} of the light, turned {degrees}°"
            );
        }
    }
}

/// Each Cascade gives its share of what the finer ones leave, and the coarsest
/// what is left, so a near ray's reach follows the Probes that light its pixel.
#[test]
fn a_near_rays_spacing_blends_the_cascades_as_their_light_is_blended() {
    let Some(context) = gpu_context() else {
        return;
    };
    let cases = [
        ([1.0, 1.0, 1.0, 1.0], 1.0),
        ([0.0, 1.0, 1.0, 1.0], 3.0),
        ([0.0, 0.0, 0.0, 1.0], 24.0),
        ([0.0, 0.0, 0.0, 0.0], 24.0),
        ([0.5, 1.0, 1.0, 1.0], 2.0),
        ([0.25, 0.5, 0.75, 0.0], 5.875),
    ];
    let results = evaluate(
        &context,
        "vec4<f32>(blended_spacing(
            array<f32, CASCADE_COUNT>(input.x, input.y, input.z, input.w),
            array<f32, CASCADE_COUNT>(1.0, 3.0, 8.0, 24.0)
        ))",
        &cases.map(|case| case.0),
    );
    // WGSL floor 0: every product and sum is a dyadic value of few bits.
    assert_eq!(results, cases.map(|case| [case.1; 4]));
}

/// A tile's rays leave a pixel of the tile, on the target where the target
/// ends within it.
#[test]
fn a_tiles_near_rays_leave_a_pixel_of_the_tile_and_of_the_target() {
    let Some(context) = gpu_context() else {
        return;
    };
    let tiles: Vec<[f32; 4]> = (0..100_u32)
        .map(|index| [(index % 10) as f32, (index / 10) as f32, 0.0, 0.0])
        .collect();
    let pixel = "near_ray_pixel(vec2<i32>(input.xy), vec2<i32>(75, 73))";
    let results = evaluate(
        &context,
        &format!("vec4<f32>(vec2<f32>({pixel}), 0.0, 0.0)"),
        &tiles,
    );
    for (tile, pixel) in tiles.iter().zip(&results) {
        for (axis, size) in [75.0, 73.0].into_iter().enumerate() {
            let first = 8.0 * tile[axis];
            let end = (first + 8.0).min(size);
            assert!((first..end).contains(&pixel[axis]), "{tile:?}: {pixel:?}");
        }
    }
}

/// The near rays' filter weighs a tile by how far it stands off the centre's
/// plane, none from 4.4% of the view depth, and by the 8th power of the cosine
/// between their normals: in f64.
#[test]
fn a_near_ray_tap_weighs_less_off_the_centres_plane_and_turned_from_it() {
    let Some(context) = gpu_context() else {
        return;
    };
    let normal = glam::vec3(0.36, 0.48, 0.8);
    let along = glam::vec3(0.8, -0.6, 0.0);
    let turned = |degrees: f32| glam::Quat::from_axis_angle(along, degrees.to_radians()) * normal;
    let cases = [
        (3.0 * along, normal, 10.0),
        (3.0 * along + 0.11 * normal, normal, 10.0),
        (-0.11 * normal, normal, 10.0),
        (0.11 * normal, normal, 2.5),
        (0.5 * normal, normal, 10.0),
        (Vec3::ZERO, turned(20.0), 10.0),
        (0.2 * normal, turned(35.0), 10.0),
        (Vec3::ZERO, turned(100.0), 10.0),
    ];
    let inputs = cases.map(|(to_tap, tap_normal, view_depth)| {
        [
            normal.extend(view_depth),
            to_tap.extend(0.0),
            tap_normal.extend(0.0),
        ]
        .map(Into::into)
    });
    let results = evaluate_cases::<3>(
        &context,
        "vec4<f32>(near_ray_tap_weight(inputs[1].xyz, inputs[0].xyz, inputs[2].xyz, inputs[0].w))",
        &inputs,
        &[],
    );
    for ((to_tap, tap_normal, view_depth), result) in cases.into_iter().zip(results) {
        let normal = normal.as_dvec3();
        let off_plane = normal.dot(to_tap.as_dvec3()).abs() / (0.044 * f64::from(view_depth));
        let agreement = normal.dot(tap_normal.as_dvec3()).clamp(0.0, 1.0);
        let expected = (1.0 - off_plane).max(0.0) * agreement.powi(8);
        // WGSL floor about 1.6e-6: a dot product of terms at most 2.4, over
        // 0.44, then a division and four products of values at most 1.
        let case = format_args!("{to_tap} off, {tap_normal}, {view_depth} m away");
        assert_close(result[0], expected, 4e-6, case);
    }
}

/// Rec. 709's relative luminance weighs each linear primary by ITU-R BT.709-6's
/// coefficients [ref:bt709-6-luma], which sum to 1, so white's is 1.
#[test]
fn relative_luminance_weighs_the_primaries_by_bt_709() {
    let Some(context) = gpu_context() else {
        return;
    };
    let cases = [
        ([1.0, 0.0, 0.0], 0.2126),
        ([0.0, 1.0, 0.0], 0.7152),
        ([0.0, 0.0, 1.0], 0.0722),
        ([1.0, 1.0, 1.0], 1.0),
    ];
    let inputs = cases.map(|([red, green, blue], _)| [red, green, blue, 0.0]);
    let results = evaluate(
        &context,
        "vec4<f32>(relative_luminance(input.xyz))",
        &inputs,
    );

    for ((color, expected), result) in cases.into_iter().zip(results) {
        let case = format_args!("the luminance of {color:?}");
        assert_close(result[0], expected, TOLERANCE.into(), case);
    }
}

/// The lit pass weights exposed colour by 1/(1 + luminance), the hardware's box
/// resolve averages four samples so weighted, and the tonemapping pass undoes
/// the weighting: the result is the samples' average weighted by 1/(1 +
/// luminance) (Karis 2013 [ref:karis-2013-weighted-average]), Σ w c / Σ w in
/// f64. One sample of 100 over three of 0.05 resolves to 0.395 where the box
/// gives 25.04, so a bright sub-pixel highlight no longer whitens its edge, and
/// four equal samples resolve to their colour. A weighted luminance at or past
/// 1, which only rounding reaches, undoes to fp16's largest finite value, not
/// infinity.
#[test]
fn the_weighted_resolve_undone_averages_samples_by_one_over_one_plus_luminance() {
    let Some(context) = gpu_context() else {
        return;
    };
    let grey = |value: f32| [value; 3];
    let sample_sets = [
        [[0.5, 0.25, 0.125]; 4],
        [grey(100.0), grey(0.05), grey(0.05), grey(0.05)],
        [[10.0, 0.0, 0.0], [0.0, 10.0, 0.0], grey(0.0), grey(0.0)],
        [
            [2047.0, 1000.0, 3.0],
            [0.0, 0.1, 0.0],
            grey(1.0),
            [0.2, 0.3, 0.4],
        ],
        [grey(0.0); 4],
    ];
    let cases =
        sample_sets.map(|samples| samples.map(|[red, green, blue]| [red, green, blue, 0.0]));
    let results = evaluate_cases::<4>(
        &context,
        "vec4<f32>(resolve_unweighted((resolve_weighted(inputs[0].xyz) \
             + resolve_weighted(inputs[1].xyz) + resolve_weighted(inputs[2].xyz) \
             + resolve_weighted(inputs[3].xyz)) / 4.0), 0.0)",
        &cases,
        &[],
    );

    for (samples, result) in sample_sets.into_iter().zip(results) {
        let weights = samples.map(|sample| {
            let [red, green, blue] = sample.map(f64::from);
            1.0 / (1.0 + 0.2126 * red + 0.7152 * green + 0.0722 * blue)
        });
        let weight_sum: f64 = weights.iter().sum();
        for channel in 0..3 {
            let weighted_sum: f64 = samples
                .iter()
                .zip(weights)
                .map(|(sample, weight)| weight * f64::from(sample[channel]))
                .sum();
            let expected = weighted_sum / weight_sum;
            let case = format_args!("channel {channel} of {samples:?}");
            let tolerance = RELATIVE_TOLERANCE * expected.max(1.0);
            assert_close(result[channel], expected, tolerance, case);
        }
    }

    let limits = evaluate(
        &context,
        "vec4<f32>(resolve_unweighted(input.xyz), 0.0)",
        &[
            [1.0, 1.0, 1.0, 0.0],
            [2.0, 2.0, 2.0, 0.0],
            [0.0, 1.5, 0.0, 0.0],
        ],
    );
    let limits: Vec<[f32; 3]> = limits
        .iter()
        .map(|result| [result[0], result[1], result[2]])
        .collect();
    // Exact: 1/65504 rounds down in f32, so a correctly rounded 1 over it is
    // 65504, which min keeps; a 2.5 ULP division may land a step under.
    assert_eq!(limits, [[65504.0; 3], [65504.0; 3], [0.0, 65504.0, 0.0]]);
}

/// The GT tone curve at GT7's parameters matches Polyphony's sample
/// implementation, compiled unmodified: 0 below 0, a toe below the mid
/// point 0.538, the identity from there to 0.444 of the 2.5 peak, 1.11, then
/// a shoulder towards 2.963, 1.19 times the peak.
#[test]
fn gt7_curve_matches_polyphonys_sample_implementation() {
    let Some(context) = gpu_context() else {
        return;
    };
    let reference = [
        (-1.0, 0.0),
        (0.0, 0.0),
        (0.05, 0.026298122),
        (0.2, 0.1666931),
        (0.4, 0.39478737),
        (0.538, 0.538),
        (0.8, 0.8),
        (1.0, 1.0),
        (1.1, 1.1),
        (1.11, 1.1099999),
        (1.2, 1.1978496),
        (1.5, 1.4616987),
        (2.0, 1.8167689),
        (2.5, 2.0878806),
        (3.0, 2.2948864),
        (4.0, 2.5736287),
        (8.0, 2.9183128),
        (100.0, 2.9633331),
    ];
    let inputs = reference.map(|(frame_buffer, _)| [frame_buffer, 0.0, 0.0, 0.0]);
    let results = evaluate(&context, "vec4<f32>(gt7_curve(input.x))", &inputs);

    for ((frame_buffer, expected), result) in reference.into_iter().zip(results) {
        let case = format_args!("the GT curve at {frame_buffer}");
        assert_close(result[0], expected, GT7_TOLERANCE, case);
    }
}

/// PQ's encoding is SMPTE ST 2084's inverse EOTF, evaluated in f64, of
/// frame-buffer values of 100 cd/m² each: 100 cd/m² encodes to 0.508 and
/// 10,000 to 1. Decoding returns each value, PQ's 10,000 cd/m² range
/// spanning the curve's dark end to past GT7's paper white.
#[test]
fn pq_encodes_as_st_2084_and_decodes_back() {
    let Some(context) = gpu_context() else {
        return;
    };
    let frame_buffer_values = [0.0, 0.001, 0.05, 0.25, 1.0, 2.5, 10.0, 100.0];
    let inputs = frame_buffer_values.map(|value| [value, value, value, 0.0]);
    let encoded = evaluate(&context, "vec4<f32>(pq_encode(input.xyz), 0.0)", &inputs);
    let decoded = evaluate(
        &context,
        "vec4<f32>(pq_decode(pq_encode(input.xyz)), 0.0)",
        &inputs,
    );

    let (m1, m2) = (2610.0 / 16384.0, 2523.0 / 4096.0 * 128.0);
    let (c1, c2, c3) = (
        3424.0 / 4096.0,
        2413.0 / 4096.0 * 32.0,
        2392.0 / 4096.0 * 32.0,
    );
    for ((value, encoded), decoded) in frame_buffer_values.into_iter().zip(&encoded).zip(decoded) {
        let normalized = (f64::from(value) * 100.0 / 10000.0).powf(m1);
        let expected = ((c1 + c2 * normalized) / (1.0 + c3 * normalized)).powf(m2);
        let case = format_args!("PQ of {value}");
        assert_close(encoded[0], expected, GT7_TOLERANCE, case);
        let case = format_args!("PQ decoding {value}");
        assert_close(
            decoded[0],
            value.into(),
            GT7_TOLERANCE * f64::from(value).max(1.0),
            case,
        );
    }
    // ST 2084's 0.508078 to three places, 7.8e-5 off; the WGSL floor adds 4e-5.
    assert_close(encoded[4][0], 0.508, 1e-3, format_args!("PQ of 100 cd/m²"));
    assert_close(
        encoded[7][0],
        1.0,
        GT7_TOLERANCE,
        format_args!("PQ of 10,000 cd/m²"),
    );
}

/// ICtCp (ITU-R BT.2100-3, Table 7 [ref:bt2100-ictcp]) puts a grey's PQ-encoded
/// value in I and none in Ct and Cp, its chroma; converting a colour there and
/// back returns it, within the sample's six-digit inverse matrix.
#[test]
fn ictcp_holds_a_grey_in_its_intensity_and_converts_back() {
    let Some(context) = gpu_context() else {
        return;
    };
    let colors = [
        [0.5, 0.5, 0.5],
        [2.5, 2.5, 2.5],
        [1.0, 0.25, 0.05],
        [0.02, 0.6, 0.3],
        [3.0, 2.0, 8.0],
    ];
    let inputs = colors.map(|[red, green, blue]| [red, green, blue, 0.0]);
    let ictcp = evaluate(
        &context,
        "vec4<f32>(rec2020_to_ictcp(input.xyz), 0.0)",
        &inputs,
    );
    let encoded = evaluate(&context, "vec4<f32>(pq_encode(input.xyz), 0.0)", &inputs);
    let round_trip = evaluate(
        &context,
        "vec4<f32>(ictcp_to_rec2020(rec2020_to_ictcp(input.xyz)), 0.0)",
        &inputs,
    );

    for (index, color) in colors.into_iter().enumerate() {
        if color[0] == color[1] && color[1] == color[2] {
            let case = format_args!("ICtCp of the grey {color:?}");
            assert_close(
                ictcp[index][0],
                encoded[index][0].into(),
                GT7_TOLERANCE,
                case,
            );
            assert_close(ictcp[index][1], 0.0, GT7_TOLERANCE, case);
            assert_close(ictcp[index][2], 0.0, GT7_TOLERANCE, case);
        }
        for channel in 0..3 {
            let expected = f64::from(color[channel]);
            let case = format_args!("channel {channel} of {color:?} through ICtCp");
            // WGSL floor: PQ's own round trip, 1e-4 typical and 4.5e-4 by the
            // worst case, plus the six-digit inverse's 2e-5.
            assert_close(
                round_trip[index][channel],
                expected,
                1e-3 * expected.max(1.0),
                case,
            );
        }
    }
}

/// GT7's SDR tone mapping matches outputs of Polyphony's sample
/// implementation, gt7_tone_mapping.cpp 1.0 (MIT; SHA-256 94df7e7e…9822),
/// compiled unmodified with clang++ -O0 -ffp-contract=off on the M4 Pro and
/// run on linear Rec. 2020 frame-buffer inputs: the sample's own three;
/// greys through the toe, the linear section from 0.538, the shoulder from
/// 1.11 and past the paper white of 2.5, which saturates; and saturated
/// colours from dim to far past it, which whiten through the ICtCp blend,
/// red and green but not blue.
#[test]
fn gt7_tonemap_matches_polyphonys_sample_implementation() {
    let Some(context) = gpu_context() else {
        return;
    };
    let inputs: Vec<[f32; 4]> = GT7_REFERENCE
        .iter()
        .map(|&([red, green, blue], _)| [red, green, blue, 0.0])
        .collect();
    let results = evaluate(&context, "vec4<f32>(gt7_tonemap(input.xyz), 0.0)", &inputs);

    for ((input, expected), result) in GT7_REFERENCE.iter().zip(results) {
        for channel in 0..3 {
            let case = format_args!("channel {channel} of GT7{input:?}");
            assert_close(
                result[channel],
                expected[channel].into(),
                GT7_TOLERANCE,
                case,
            );
        }
    }
}

/// `tonemap` reads exposed 1 as GT7's paper white, and converts Rec. 709 to
/// Rec. 2020 and back around GT7, clipping into [0, 1]. Against the sample
/// implementation's GT7 between the conversions in f64, from BT.709-6's and
/// BT.2020-2's primaries [ref:bt709-6-primaries] [ref:bt2020-2-primaries]:
/// greys, which both conversions keep grey, pass the linear section, exposed
/// 0.2152 to 0.444, unchanged, so mid-tones keep their exposure; Rec. 709's
/// primaries stay pure but green, which picks up red; past the paper white,
/// colours whiten.
#[test]
fn tonemap_is_gt7_between_rec_709_and_rec_2020_with_exposed_1_at_paper_white() {
    let Some(context) = gpu_context() else {
        return;
    };
    let inputs: Vec<[f32; 4]> = TONEMAP_REFERENCE
        .iter()
        .map(|&([red, green, blue], _)| [red, green, blue, 0.0])
        .collect();
    let results = evaluate(&context, "vec4<f32>(tonemap(input.xyz), 0.0)", &inputs);

    for ((input, expected), result) in TONEMAP_REFERENCE.iter().zip(results) {
        for channel in 0..3 {
            let case = format_args!("channel {channel} of tonemap{input:?}");
            assert_close(
                result[channel],
                expected[channel].into(),
                GT7_TOLERANCE,
                case,
            );
        }
    }
}

/// Linear Rec. 2020 frame-buffer inputs and their outputs from Polyphony's
/// gt7_tone_mapping.cpp 1.0, initialised for SDR, printed to nine digits by
/// a harness that includes the file unmodified.
const GT7_REFERENCE: [([f32; 3], [f32; 3]); 26] = [
    ([0.5, 1.23, 0.75], [0.1996225, 0.49070296, 0.29956776]),
    ([12.3, 34.3, 56.9], [1.0, 1.0, 1.0]),
    ([1504.7, 64.51, 0.5], [1.0, 1.0, 0.7387512]),
    ([0.0, 0.0, 0.0], [0.0, 0.0, 0.0]),
    (
        [0.01, 0.01, 0.01],
        [0.0013133113, 0.0013132402, 0.0013132499],
    ),
    ([0.1, 0.1, 0.1], [0.02633636, 0.026336258, 0.026336217]),
    ([0.3, 0.3, 0.3], [0.11250466, 0.11250422, 0.11250404]),
    ([0.538, 0.538, 0.538], [0.2152061, 0.2152053, 0.21520495]),
    ([0.8, 0.8, 0.8], [0.3200031, 0.3200019, 0.32000136]),
    ([1.11, 1.11, 1.11], [0.4440012, 0.4439995, 0.44399878]),
    ([1.5, 1.5, 1.5], [0.58467156, 0.5846693, 0.5846684]),
    ([2.5, 2.5, 2.5], [0.8351579, 0.8351547, 0.8351534]),
    ([5.0, 5.0, 5.0], [1.0, 1.0, 1.0]),
    ([50.0, 50.0, 50.0], [1.0, 1.0, 1.0]),
    ([0.2, 0.0, 0.0], [0.06769287, 0.0, 0.0]),
    ([2.0, 0.0, 0.0], [0.7297, 0.0, 0.0]),
    ([20.0, 0.0, 0.0], [0.6966279, 0.17642365, 0.15613371]),
    ([0.0, 0.2, 0.0], [0.0, 0.067029335, 0.0]),
    ([0.0, 2.0, 0.0], [0.0, 0.72763175, 0.0]),
    ([0.0, 20.0, 0.0], [0.4372026, 0.91132194, 0.4371986]),
    ([0.0, 0.0, 0.2], [0.0, 0.0, 0.069220796]),
    ([0.0, 0.0, 2.0], [0.0, 0.0, 0.73478824]),
    ([0.0, 0.0, 20.0], [0.0, 0.0, 1.0]),
    ([1.0, 0.6, 0.1], [0.3988926, 0.23934059, 0.034391593]),
    ([3.0, 2.4, 0.2], [0.9566267, 0.79841584, 0.06546863]),
    ([0.05, 0.3, 0.9], [0.014997541, 0.11209259, 0.3466799]),
];

/// Exposed Rec. 709 inputs and the display colours the sample's GT7 gives
/// them between Rec. 709 and Rec. 2020, with the conversions in f64 from
/// the standards' primaries, exposed 1 read as 2.5, and the result clipped
/// to [0, 1].
const TONEMAP_REFERENCE: [([f32; 3], [f32; 3]); 14] = [
    ([0.0, 0.0, 0.0], [0.0, 0.0, 0.0]),
    (
        [0.0864, 0.0864, 0.0864],
        [0.073816635, 0.073816106, 0.073816],
    ),
    ([0.2152, 0.2152, 0.2152], [0.21520665, 0.2152052, 0.2152049]),
    ([0.32, 0.32, 0.32], [0.32000393, 0.32000175, 0.32000127]),
    ([0.6, 0.6, 0.6], [0.5846731, 0.584669, 0.5846683]),
    ([1.0, 1.0, 1.0], [0.8351601, 0.83515435, 0.83515316]),
    ([4.0, 4.0, 4.0], [1.0, 1.0, 1.0]),
    ([0.1, 0.2, 0.3], [0.09670808, 0.19929703, 0.29879954]),
    ([1.0, 0.0, 0.0], [0.9479998, 0.0, 0.0]),
    ([0.0, 1.0, 0.0], [0.027424455, 0.8751596, 0.0]),
    ([0.0, 0.0, 1.0], [0.0, 0.0, 0.85535264]),
    ([8.0, 0.0, 0.0], [1.0, 0.50304955, 0.23320603]),
    ([0.5, 0.25, 0.125], [0.499791, 0.24980466, 0.1230321]),
    ([3.0, 2.0, 0.5], [1.0, 1.0, 0.83223754]),
];

/// Largest difference allowed between GT7 on the GPU and the sample's
/// outputs, on each test's own scale: display-linear, where 1 is display
/// white, for `gt7_tonemap` and `tonemap`; the frame buffer's, where display
/// white is `GT7_PAPER_WHITE`'s 2.5, for the curve; and PQ's signal, where 1
/// is 10,000 cd/m², for PQ and ICtCp, PQ's round trip back to the frame
/// buffer relative above 1. On the M4 Pro, GT7 lands within 7e-5 of them,
/// PQ's exponents amplifying f32 rounding, and `tonemap` within 2.3e-4,
/// where its conversion back to Rec. 709 subtracts near-equal terms for
/// saturated green: a fifth of an 8-bit step. WGSL floors, worst first: PQ's
/// round trip, 4.0e-4 to 5.4e-4 relative at frame-buffer 1 to 10 by `log2`'s
/// 3 ULP [ref:vulkan-glsl-std-450-precision], over this; `tonemap`, 2.3e-4
/// typical; `gt7_tonemap`, 2e-4 typical; `pq_encode`, 4e-5 at signal 0.5;
/// `gt7_curve`, 5e-6 with the sample's own f32; a grey's ICtCp chroma, 2e-6,
/// and intensity, 3e-7; PQ of 10,000 cd/m², exact.
const GT7_TOLERANCE: f64 = 3e-4;

/// IEC 61966-2-1's sRGB encoding, as the Khronos Data Format Specification
/// restates it [ref:khronos-dfs-srgb], evaluated in f64: 12.92 x up to 0.0031308,
/// then 1.055 x^(1/2.4) − 0.055, so 0 encodes to 0 and 1 to 1, across the
/// knee and through the mid-tones; values outside [0, 1] clamp first.
#[test]
fn srgb_encode_follows_iec_61966_2_1() {
    let Some(context) = gpu_context() else {
        return;
    };
    let values = [
        -0.5, 0.0, 0.001, 0.0031308, 0.0032, 0.05, 0.18, 0.5, 0.9, 1.0, 1.5,
    ];
    let inputs = values.map(|value| [value, value, value, 0.0]);
    let results = evaluate(&context, "vec4<f32>(srgb_encode(input.xyz), 0.0)", &inputs);

    for (value, result) in values.into_iter().zip(results) {
        let linear = f64::from(value).clamp(0.0, 1.0);
        let expected = if linear <= 0.0031308 {
            12.92 * linear
        } else {
            1.055 * linear.powf(1.0 / 2.4) - 0.055
        };
        let case = format_args!("the sRGB encoding of {value}");
        assert_close(result[0], expected, SRGB_TOLERANCE, case);
    }
}

/// Largest difference allowed between the shader's sRGB encoding and the
/// standard's in f64: a thousandth of an 8-bit step. WGSL floor: under 1e-6,
/// about 6e-7 near 1, from `pow` as exp2(y · log2(x)), which Metal's fast
/// math implements [ref:msl-4.1-fast-math] and Vulkan's allowance inherits
/// [ref:vulkan-glsl-std-450-precision]: `log2`'s 2⁻²¹ near 1 (2⁻²² on Metal)
/// or 3 ULP below 0.5, then `exp2`'s 3 to 10 ULP.
const SRGB_TOLERANCE: f64 = 4e-6;

/// The dither's noise from each of the mask's 256 levels, k/255 as the
/// texture holds it, is the inverse of the CDF of the triangular
/// distribution on (−1, 1) at the level's bin centre u = (k + ½)/256,
/// −1 + √(2u) below ½ and 1 − √(2 − 2u) from it, in f64: odd about ½, and
/// over the 256 levels, which the mask holds 16 times each, its mean is 0
/// and its variance within 1e-4 of the distribution's 1/6.
#[test]
fn dither_noise_is_the_triangular_inverse_cdf_of_each_mask_level() {
    let Some(context) = gpu_context() else {
        return;
    };
    let inputs: Vec<[f32; 4]> = (0..256)
        .map(|level| [level as f32 / 255.0, 0.0, 0.0, 0.0])
        .collect();
    let results = evaluate(&context, "vec4<f32>(dither_noise(input.x))", &inputs);

    let noise: Vec<f64> = results.iter().map(|result| f64::from(result[0])).collect();
    for (level, &noise) in noise.iter().enumerate() {
        let uniform = (level as f64 + 0.5) / 256.0;
        let expected = if uniform < 0.5 {
            -1.0 + (2.0 * uniform).sqrt()
        } else {
            1.0 - (2.0 - 2.0 * uniform).sqrt()
        };
        let case = format_args!("the dither noise of level {level}");
        assert_close(noise as f32, expected, TOLERANCE.into(), case);
    }
    let mean = noise.iter().sum::<f64>() / noise.len() as f64;
    let variance = noise.iter().map(|value| value * value).sum::<f64>() / noise.len() as f64;
    // WGSL floor: the mean is exactly 0, levels k and 255 − k giving opposite
    // values; the bin centres' variance is 0.166585, 8.2e-5 under 1/6, and the
    // GPU adds at most 6e-7.
    assert!(mean.abs() <= 1e-6, "mean {mean}");
    assert!((variance - 1.0 / 6.0).abs() <= 1e-4, "variance {variance}");
}

/// The display transform, `srgb_encode(tonemap(exposed))`, on a ramp of
/// exposed colours from 0 to 16 times past the paper white, greys and
/// saturated colours alike, agrees with the values in
/// `scripts/cycles-reference/display-ramp.txt`, which the Cycles reference's
/// port of it is checked against: the GPU's own values, so the port follows
/// the shader. `PRAXIS_UPDATE_GOLDENS=1` rewrites the file from this GPU.
#[test]
fn the_display_ramp_holds_the_display_transforms_values() {
    let Some(context) = gpu_context() else {
        return;
    };
    let colours = [
        [1.0, 1.0, 1.0],
        [1.0, 0.6, 0.1],
        [0.05, 0.3, 0.9],
        [1.0, 0.0, 0.0],
        [0.0, 1.0, 0.0],
        [0.0, 0.0, 1.0],
    ];
    // 0, then 2⁻¹⁰ to 2⁴ in quarter stops.
    let scales =
        std::iter::once(0.0).chain((-40..=16).map(|quarter| 2f32.powf(quarter as f32 / 4.0)));
    let inputs: Vec<[f32; 4]> = colours
        .iter()
        .flat_map(|colour| {
            scales
                .clone()
                .map(move |scale| colour.map(|value| value * scale))
        })
        .map(|[red, green, blue]| [red, green, blue, 0.0])
        .collect();
    let results = evaluate(
        &context,
        "vec4<f32>(srgb_encode(tonemap(input.xyz)), 0.0)",
        &inputs,
    );

    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("scripts/cycles-reference/display-ramp.txt");
    if std::env::var_os("PRAXIS_UPDATE_GOLDENS").is_some() {
        let mut text = String::from(
            "# Exposed red green blue, then the display transform's sRGB-encoded red\n\
             # green blue on the GPU, undithered (src/render/shader_function_tests.rs).\n",
        );
        for (input, result) in inputs.iter().zip(&results) {
            text += &format!(
                "{} {} {} {:.7} {:.7} {:.7}\n",
                input[0], input[1], input[2], result[0], result[1], result[2]
            );
        }
        std::fs::write(&path, text).expect("writing the display ramp");
    }
    let text = std::fs::read_to_string(&path).expect("reading the display ramp");
    let rows: Vec<Vec<f64>> = text
        .lines()
        .filter(|line| !line.starts_with('#'))
        .map(|line| {
            line.split(' ')
                .map(|value| value.parse().unwrap())
                .collect()
        })
        .collect();
    assert_eq!(rows.len(), inputs.len(), "rows of {}", path.display());
    for ((input, result), row) in inputs.iter().zip(&results).zip(&rows) {
        for channel in 0..3 {
            // Written as the shortest decimal that reads back as the f32.
            assert_eq!(input[channel], row[channel] as f32, "input of row {row:?}");
            // Compared display-linear, where GT7_TOLERANCE bounds each
            // GPU: sRGB's slope of 12.92 near black would multiply it.
            let error = (srgb_decode(result[channel].into()) - srgb_decode(row[3 + channel])).abs();
            assert!(
                error <= DISPLAY_RAMP_TOLERANCE,
                "channel {channel} of the display of {input:?} is {}, expected {}",
                result[channel],
                row[3 + channel]
            );
        }
    }
}

/// Largest display-linear difference allowed between one GPU's display
/// values and the ramp's, recorded on another: each lands within
/// GT7_TOLERANCE of the sample implementation. WGSL floor: each within
/// `tonemap`'s 2.3e-4, so 4.6e-4 between two, plus the file's seven decimals,
/// under 1.2e-7.
const DISPLAY_RAMP_TOLERANCE: f64 = 2.0 * GT7_TOLERANCE;

/// The sRGB EOTF, the inverse of IEC 61966-2-1's sRGB encoding
/// [ref:khronos-dfs-srgb-eotf], in f64.
fn srgb_decode(encoded: f64) -> f64 {
    if encoded <= 0.04045 {
        encoded / 12.92
    } else {
        ((encoded + 0.055) / 1.055).powf(2.4)
    }
}

/// Linear sRGB reflectance of gold at normal incidence, F0 (Hoffman 2013,
/// Table 1 [ref:hoffman-2013-f0]), as the pbr-sweep scene uses it: each
/// channel a different base colour.
const GOLD: [f32; 3] = [1.0, 0.71, 0.29];

/// Largest error allowed between a result and its f64 reference, relative to
/// the reference, or to a scale the test names. Results land within 2e-6 of
/// theirs on the M4 Pro. WGSL floors, worst first: `metallic_roughness_brdf`,
/// about 2.5e-6 where the specular lobe dominates (5e-6, over this, under
/// round toward zero); the resolve undone, 1.7e-6 (3.4e-6);
/// `distribution_ggx`, 1.1e-6; `point_light_attenuation`, 8e-7 of the inverse
/// square; `smith_visibility`, 7.8e-7; `specular_antialiased_roughness`,
/// 5.5e-7; `ambient_luminance`, 5e-7; the BRDF with light and view swapped,
/// about 2u, from a fused multiply-add alone.
const RELATIVE_TOLERANCE: f64 = 4e-6;

/// The same for shading from unit vectors. Smith V at a grazing view sets
/// its floor, in the case of view 90° and light 45° at the roughness floor:
/// N·V is 0 there, so V's |N·V| term, |N·V| times about 0.71, holds only the
/// f32 dot's error, up to γ₃ of the unit vectors [ref:higham-3.1], about
/// 3.6e-7 at the u of 2⁻²³ this file takes for Metal: against the |N·L| α
/// term's 1.1e-3, a relative error of up to 2.2e-4. On the M4 Pro, whose dot
/// lands well inside γ₃, results land within 1.1e-5 of their references; a
/// backend that rounds each product and sum of the dot may exceed this
/// tolerance in that case.
const DIRECTION_TOLERANCE: f64 = 5e-5;

/// Asserts that `actual` is finite and within `tolerance` of `expected`, so
/// exactly where `tolerance` is 0.
fn assert_close(actual: f32, expected: f64, tolerance: f64, case: std::fmt::Arguments) {
    let error = (f64::from(actual) - expected).abs();
    assert!(
        actual.is_finite() && error <= tolerance.abs(),
        "{case} is {actual}, expected {expected}"
    );
}

/// The unit direction `polar` degrees from +Z, turned `azimuth` degrees about
/// it from +X.
fn direction(polar: f64, azimuth: f64) -> glam::DVec3 {
    let (polar, azimuth) = (polar.to_radians(), azimuth.to_radians());
    glam::DVec3::new(
        polar.sin() * azimuth.cos(),
        polar.sin() * azimuth.sin(),
        polar.cos(),
    )
}

/// N·L, N·V, N·H and V·H for unit `normal`, `view` and `light` directions,
/// H halfway between L and V, or zero where they are opposite, as the shader
/// leaves it.
fn cosines(normal: glam::DVec3, view: glam::DVec3, light: glam::DVec3) -> [f64; 4] {
    let half = (light + view).try_normalize().unwrap_or(glam::DVec3::ZERO);
    [
        normal.dot(light),
        normal.dot(view),
        normal.dot(half),
        view.dot(half),
    ]
}

/// Appendix B's D, α² χ⁺(N·H) / (π ((N·H)² (α² − 1) + 1)²), as it writes it
/// (glTF 2.0, Khronos, CC BY 4.0).
fn reference_distribution(normal_dot_half: f64, alpha: f64) -> f64 {
    let alpha_squared = alpha * alpha;
    let denominator = normal_dot_half * normal_dot_half * (alpha_squared - 1.0) + 1.0;
    let heaviside = if normal_dot_half > 0.0 { 1.0 } else { 0.0 };
    alpha_squared * heaviside / (std::f64::consts::PI * denominator * denominator)
}

/// Appendix B's V from N·L, N·V, V·H (for H·L and H·V) and α, 0 where its
/// denominator is, as the shader makes it.
fn reference_visibility(
    [normal_dot_light, normal_dot_view, view_dot_half, alpha]: [f64; 4],
) -> f64 {
    let alpha_squared = alpha * alpha;
    let root = |cosine: f64| (alpha_squared + (1.0 - alpha_squared) * cosine * cosine).sqrt();
    let denominator = 2.0
        * (normal_dot_view.abs() * root(normal_dot_light)
            + normal_dot_light.abs() * root(normal_dot_view));
    if view_dot_half > 0.0 && denominator > 0.0 {
        1.0 / denominator
    } else {
        0.0
    }
}

/// Appendix B's "full code" (glTF 2.0, Khronos, CC BY 4.0
/// [ref:gltf-2.0-metal-and-dielectric-brdf]): the BRDF of a
/// surface of `base_color`, `metallic` and `roughness`, from the cosines
/// N·L, N·V, N·H and V·H.
fn reference_brdf(
    cosines: [f64; 4],
    base_color: [f64; 3],
    metallic: f64,
    roughness: f64,
) -> [f64; 3] {
    let [
        normal_dot_light,
        normal_dot_view,
        normal_dot_half,
        view_dot_half,
    ] = cosines;
    let alpha = roughness * roughness;
    let specular_brdf = reference_distribution(normal_dot_half, alpha)
        * reference_visibility([normal_dot_light, normal_dot_view, view_dot_half, alpha]);
    let fresnel_weight = (1.0 - view_dot_half.abs()).powi(5);
    let mix = |base: f64, layer: f64, weight: f64| base * (1.0 - weight) + layer * weight;
    base_color.map(|base_color| {
        let diffuse_brdf = base_color / std::f64::consts::PI;
        let dielectric_fresnel = 0.04 + (1.0 - 0.04) * fresnel_weight;
        let dielectric_brdf = mix(diffuse_brdf, specular_brdf, dielectric_fresnel);
        let metal_fresnel = base_color + (1.0 - base_color) * fresnel_weight;
        let metal_brdf = metal_fresnel * specular_brdf;
        mix(dielectric_brdf, metal_brdf, metallic)
    })
}

/// A cooked normal Texture stores a unit normal's x and y, each mapped to
/// [0, 1]; the shader rebuilds z = √(1 − x² − y²), the cosine between the
/// normal and the surface's, which falls to 0 at grazing slopes, multiplies
/// x and y by the Material's normal scale, and normalises once the tangent
/// frame has turned the result into World space: for a texture of unit
/// normals, glTF 2.0's normalize((sample · 2 − 1) ⊙ ⟨scale, scale, 1⟩)
/// ("Normal Texture" [ref:gltf-2.0-normal-texture-scale]), evaluated here in
/// f64 on a lattice of encodings 1/256 apart, whose x, y and squares f32
/// holds exactly, at scales of 1/2, 1 and 2. Past the unit circle, where
/// BC5's error can carry an encoding, z is 0, not NaN, and a scale of 0
/// gives the surface's normal at every texel, those included.
#[test]
fn tangent_space_normal_scales_x_and_y_and_normalises_as_gltf_writes_it() {
    let Some(context) = gpu_context() else {
        return;
    };
    let steps: Vec<f64> = (0..=1024)
        .step_by(4)
        .map(|step| f64::from(step) / 1024.0)
        .collect();
    let lattice: Vec<[f32; 2]> = steps
        .iter()
        .flat_map(|&x| steps.iter().map(move |&y| [x as f32, y as f32]))
        .collect();
    let inputs: Vec<[f32; 4]> = [0.0, 0.5, 1.0, 2.0]
        .into_iter()
        .flat_map(|scale| lattice.iter().map(move |&[x, y]| [x, y, scale, 0.0]))
        .collect();
    let results = evaluate(
        &context,
        "vec4<f32>(normalize(tangent_space_normal(input.xy, input.z)), 0.0)",
        &inputs,
    );

    let mut without_z = 0;
    for (input, result) in inputs.iter().zip(results) {
        let [x, y] = [input[0], input[1]].map(|encoded| f64::from(encoded) * 2.0 - 1.0);
        let scale = f64::from(input[2]);
        let z = (1.0 - x * x - y * y).max(0.0).sqrt();
        let scaled = glam::DVec3::new(x * scale, y * scale, z);
        let expected = scaled.try_normalize().unwrap_or(glam::DVec3::Z);
        for (axis, (actual, expected)) in result.iter().zip(expected.to_array()).enumerate() {
            assert_close(
                *actual,
                expected,
                f64::from(TOLERANCE),
                format_args!(
                    "encoded ({}, {}) at scale {scale}, axis {axis}: {result:?}, expected {expected}",
                    input[0], input[1]
                ),
            );
        }
        without_z += usize::from(z == 0.0);
    }
    // Encodings at or past the unit circle are among the cases.
    assert!(without_z > 0);
}

/// Layer 0 of the normal Channel, which every Material without a normal
/// Texture samples, decodes to the flat normal exactly at every normal
/// scale, glTF's default of 1 included. The texel the pool uploads there is
/// binary16, decoded here as the sampler decodes binary16, and 0.5 has an
/// exact code in it.
#[test]
fn the_neutral_normal_layer_decodes_to_the_flat_normal_exactly() {
    let Some(context) = gpu_context() else {
        return;
    };
    let neutral = MaterialPool::neutral_texture(MaterialChannel::Normal);
    assert_eq!(neutral.format, wgpu::TextureFormat::Rgba16Float);
    let x_and_y = f32::from_le_bytes(neutral.levels[0][..4].try_into().unwrap());
    let inputs = [0.0, 0.5, 1.0, 2.0].map(|scale| [x_and_y, scale, 0.0, 0.0]);
    let results = evaluate(
        &context,
        "vec4<f32>(tangent_space_normal(unpack2x16float(bitcast<u32>(input.x)), input.y), 0.0)",
        &inputs,
    );
    // WGSL floor 0: binary16 widens exactly, 0.5 · 2 − 1 is 0 and 1 − 0 is 1,
    // but z is sqrt(1), exact only where sqrt rounds correctly, which Vulkan's
    // allowance, inherited from 1/inversesqrt
    // [ref:vulkan-glsl-std-450-precision], does not require.
    assert_eq!(results, [[0.0, 0.0, 1.0, 0.0]; 4]);
}

/// Roughness widens for the shading normal's screen-space derivatives as
/// Tokuyoshi and Kaplanyan's eq. (4) gives it, evaluated in f64
/// [ref:tokuyoshi-2019-normal-derivatives]: α² + min(2σ² (|∂n/∂x|² +
/// |∂n/∂y|²), κ) with σ = 0.5 and κ = 0.18
/// [ref:tokuyoshi-2019-roughness-matrix], capped at 1, α = roughness². A
/// still normal leaves roughness as it is; the added α² grows with the
/// derivatives' squared lengths in either axis and any direction, stops at
/// κ, and the total stops at 1, roughness 1.
#[test]
fn specular_antialiased_roughness_adds_the_normals_variance_to_alpha_squared() {
    let Some(context) = gpu_context() else {
        return;
    };
    let derivatives: [([f32; 3], [f32; 3]); 6] = [
        ([0.0; 3], [0.0; 3]),
        ([0.1, 0.0, 0.0], [0.0; 3]),
        ([0.0; 3], [0.0, 0.0, 0.1]),
        ([0.06, -0.08, 0.0], [0.0, 0.3, 0.4]),
        ([0.6, 0.0, 0.0], [0.0, 0.8, 0.0]),
        ([2.0, 0.0, 0.0], [0.0, 0.0, -2.0]),
    ];
    let mut cases = Vec::new();
    for roughness in [minimum_roughness(&context), 0.2, 0.5, 0.9, 1.0] {
        for (x, y) in derivatives {
            cases.push([
                [roughness, 0.0, 0.0, 0.0],
                [x[0], x[1], x[2], 0.0],
                [y[0], y[1], y[2], 0.0],
            ]);
        }
    }
    let results = evaluate_cases(
        &context,
        "vec4<f32>(specular_antialiased_roughness(inputs[0].x, inputs[1].xyz, inputs[2].xyz))",
        &cases,
        &[],
    );

    for (case, result) in cases.iter().zip(&results) {
        let [roughness, x, y] = case.map(|vector| glam::Vec4::from_array(vector).as_dvec4());
        let normal_variance = 0.25 * (x.length_squared() + y.length_squared());
        let alpha_squared = roughness.x.powi(4) + (2.0 * normal_variance).min(0.18);
        let expected = alpha_squared.min(1.0).powf(0.25);
        assert_close(
            result[0],
            expected,
            RELATIVE_TOLERANCE * expected,
            format_args!("widened {case:?}"),
        );
    }
}

/// A surface decodes as its Material's factors times its texels (glTF's
/// metallic-roughness Material): base colour and its alpha, metallic from the
/// cooked metallic-roughness texel's green and roughness from its red,
/// occlusion and emissive; a roughness below the floor rises to it, after
/// widening for the normal's derivatives, which are 0 here, so widening
/// leaves roughness as it is. The values are binary fractions, so each
/// product is exact.
#[test]
fn decode_surface_scales_each_texel_by_its_factor_and_floors_roughness() {
    let Some(context) = gpu_context() else {
        return;
    };
    // The factors (base colour, metallic and roughness, emissive), then the
    // texels (albedo; roughness, metallic and occlusion; emissive).
    let material = [
        [0.5, 0.25, 1.0, 0.75],
        [0.5, 0.75, 0.0, 0.0],
        [2.0, 1.0, 0.5, 1.0],
    ];
    let texels = |roughness| {
        [
            [0.5, 1.0, 0.25, 0.5],
            [roughness, 0.5, 0.75, 0.0],
            [0.25, 0.5, 1.0, 0.0],
        ]
    };
    let cases = [0.5, 1.0 / 64.0].map(|roughness| {
        let [albedo, metallic_roughness, emissive] = texels(roughness);
        [
            material[0],
            material[1],
            material[2],
            albedo,
            metallic_roughness,
            emissive,
        ]
    });
    let decode = |expression: &str| {
        let surface = "decode_surface(MaterialData(inputs[0], inputs[1], inputs[2], vec4<u32>(0u), \
                       vec4<u32>(0u)), inputs[3], inputs[4].xy, inputs[4].z, inputs[5].xyz, vec3<f32>(0.0), \
                       vec3<f32>(0.0))";
        evaluate_cases(
            &context,
            &expression.replace("{surface}", surface),
            &cases,
            &[],
        )
    };
    let colours = decode("vec4<f32>({surface}.base_color, {surface}.opacity)");
    let scalars =
        decode("vec4<f32>({surface}.metallic, {surface}.roughness, {surface}.occlusion, 0.0)");
    let emissives = decode("vec4<f32>({surface}.emissive, 0.0)");

    let floor = minimum_roughness(&context);
    // WGSL floor 0 for the products; the first case's roughness 0.375 comes
    // back through sqrt(sqrt(81/4096)), exact only where sqrt rounds
    // correctly, which Vulkan's allowance [ref:vulkan-glsl-std-450-precision]
    // does not require.
    assert_eq!(colours, [[0.25, 0.25, 0.25, 0.375]; 2]);
    assert_eq!(
        scalars,
        [[0.25, 0.375, 0.75, 0.0], [0.25, floor, 0.75, 0.0]]
    );
    assert_eq!(emissives, [[0.5, 0.5, 0.5, 0.0]; 2]);
}

/// WGSL for an opaque Surface with no emissive, from WGSL expressions for
/// its base colour, metallic, roughness and occlusion.
fn surface(base_color: &str, metallic: &str, roughness: &str, occlusion: &str) -> String {
    format!("Surface({base_color}, 1.0, {metallic}, {roughness}, {occlusion}, vec3<f32>(0.0))")
}

/// The shader's roughness floor, `MINIMUM_ROUGHNESS` (shading.wgsl).
fn minimum_roughness(context: &GpuContext) -> f32 {
    evaluate(context, "vec4<f32>(MINIMUM_ROUGHNESS)", &[[0.0; 4]])[0][0]
}

/// Vertices as the cooker writes them, each QTangent from its encoder, laid
/// out as the vertex Arena holds them and read on the GPU by index: each
/// position and UV decodes exact, and each QTangent, unpacked from Snorm16
/// (each component over 32,767, clamped at −1), to the normal, tangent and
/// bitangent sign it was cooked from, both signs and frames near the half
/// turns whose w rounds towards zero included. A rotated axis is a product
/// of two quaternions, each component off by at most half a Snorm16 step,
/// plus the nudge that keeps w a whole step: within 4 steps, to which the
/// f32 decode's WGSL floor, about 20u, adds under a tenth of a step.
#[cfg(feature = "cook")]
#[test]
fn cooked_vertices_decode_to_their_position_uv_and_tangent_frame() {
    use crate::cook::mesh::{qtangent, tests::sample_rotations};

    let Some(context) = gpu_context() else {
        return;
    };
    let step = 1.0 / f32::from(i16::MAX);
    let mut tangent_frames = Vec::new();
    for rotation in sample_rotations() {
        for bitangent_sign in [1.0, -1.0] {
            let (normal, tangent) = (rotation * glam::Vec3::Z, rotation * glam::Vec3::X);
            tangent_frames.push((normal, tangent, bitangent_sign));
        }
    }
    // Every position and UV component a different value, so a read at the
    // wrong offset or stride returns another.
    let vertices: Vec<CookedVertex> = tangent_frames
        .iter()
        .enumerate()
        .map(|(index, &(normal, tangent, bitangent_sign))| {
            let first = 8.0 * index as f32;
            CookedVertex {
                position: [first, first + 1.0, first + 2.0],
                uv: [first + 3.0, first + 4.0],
                qtangent: qtangent(normal.into(), tangent.extend(bitangent_sign).into()),
            }
        })
        .collect();
    // Read last to first, so no case reads the vertex at its own index.
    let inputs: Vec<[[f32; 4]; 1]> = (0..vertices.len())
        .rev()
        .map(|index| [[index as f32, 0.0, 0.0, 0.0]])
        .collect();
    // `{vertex}` in an expression stands for the decoded vertex.
    let decode = |expression: &str| {
        let expression =
            expression.replace("{vertex}", "decode_vertex(test_vertices[u32(input.x)])");
        evaluate_cases(&context, &expression, &inputs, &vertices)
    };
    let positions = decode("vec4<f32>({vertex}.position, 0.0)");
    let uvs = decode("vec4<f32>({vertex}.uv, 0.0, 0.0)");
    let normals_and_signs =
        decode("vec4<f32>({vertex}.tangent_frame.normal, {vertex}.tangent_frame.bitangent_sign)");
    let tangents = decode("vec4<f32>({vertex}.tangent_frame.tangent, 0.0)");

    let decoded = positions
        .into_iter()
        .zip(uvs)
        .zip(normals_and_signs.into_iter().zip(tangents));
    for ([input], ((position, uv), (normal_and_sign, tangent))) in inputs.iter().zip(decoded) {
        let vertex_index = input[0] as usize;
        let vertex = &vertices[vertex_index];
        let (normal, tangent_expected, bitangent_sign) = tangent_frames[vertex_index];
        let decoded_normal = glam::Vec3::from_slice(&normal_and_sign);
        let decoded_tangent = glam::Vec3::from_slice(&tangent);
        assert!(
            position[..3] == vertex.position
                && uv[..2] == vertex.uv
                && normal_and_sign[3] == bitangent_sign
                && decoded_normal.abs_diff_eq(normal, 4.0 * step)
                && decoded_tangent.abs_diff_eq(tangent_expected, 4.0 * step),
            "{vertex:?}: normal {normal}, tangent {tangent_expected}, bitangent sign \
             {bitangent_sign} decode to {position:?}, {uv:?}, {decoded_normal}, \
             {decoded_tangent}, {}",
            normal_and_sign[3]
        );
    }
}

/// A packed index holds its Meshlet record in its top 26 bits and the vertex
/// within that record's Meshlet in its low six (ADR 0019): packing and
/// unpacking keep both at each bit boundary, the top bit and alternating
/// bits included, against indices written out by hand. f32 holds a 16-bit
/// half exactly, so each index crosses the harness as two.
#[test]
fn a_packed_index_holds_its_meshlet_record_above_six_bits_of_vertex() {
    let Some(context) = gpu_context() else {
        return;
    };
    let cases: [(u32, u32, u32); 9] = [
        (0, 0, 0x0000_0000),
        (0, 63, 0x0000_003F),
        (1, 0, 0x0000_0040),
        (1, 63, 0x0000_007F),
        (0x0200_0000, 0, 0x8000_0000),
        (0x03FF_FFFF, 0, 0xFFFF_FFC0),
        (0x03FF_FFFF, 63, 0xFFFF_FFFF),
        (0x02AA_AAAA, 0x2A, 0xAAAA_AAAA),
        (0x0155_5555, 0x15, 0x5555_5555),
    ];
    let halves = |value: u32| [(value >> 16) as f32, (value & 0xFFFF) as f32];
    // `{index}` in an expression stands for the index the case packs.
    let index = "((u32(input.x) << 16u) | u32(input.y))";
    let unpacked = evaluate(
        &context,
        &"vec4<f32>(f32(unpack_index({index}).record >> 16u), \
          f32(unpack_index({index}).record & 0xFFFFu), f32(unpack_index({index}).vertex), 0.0)"
            .replace("{index}", index),
        &cases.map(|(_, _, packed)| {
            let [high, low] = halves(packed);
            [high, low, 0.0, 0.0]
        }),
    );
    let packed = evaluate(
        &context,
        "vec4<f32>(f32(pack_index((u32(input.x) << 16u) | u32(input.y), u32(input.z)) >> 16u), \
         f32(pack_index((u32(input.x) << 16u) | u32(input.y), u32(input.z)) & 0xFFFFu), 0.0, 0.0)",
        &cases.map(|(record, vertex, _)| {
            let [high, low] = halves(record);
            [high, low, vertex as f32, 0.0]
        }),
    );

    // WGSL floor 0: integer shifts and masks, on halves f32 holds exactly.
    for ((record, vertex, index), (unpacked, packed)) in
        cases.into_iter().zip(unpacked.into_iter().zip(packed))
    {
        let [high, low] = halves(record);
        let [index_high, index_low] = halves(index);
        assert_eq!(
            unpacked,
            [high, low, vertex as f32, 0.0],
            "{index:#010x} unpacks to the wrong record or vertex"
        );
        assert_eq!(
            packed,
            [index_high, index_low, 0.0, 0.0],
            "record {record:#x}, vertex {vertex} packs to the wrong index"
        );
    }
}

/// The shadow mask pass rebuilds the point a depth target shows through a
/// pixel from its depth and the camera's view_proj. Through a camera turned
/// off every axis, at points across a 1440p target, its corners and sample
/// offsets included, and depths from the near plane to 10 km, each lands
/// where the f64 inverse of that view_proj puts it, within 2^-20 of its
/// largest coordinate: sixteen times inside the 2^-16 a shadow ray's origin
/// leaves its surface by (`shadow_mask.wgsl`).
#[test]
fn position_at_rebuilds_the_point_a_depth_shows_through_a_pixel() {
    let Some(context) = gpu_context() else {
        return;
    };
    let size = [2560.0_f32, 1440.0];
    let view = glam::camera::rh::view::look_to_mat4(
        glam::Vec3::ZERO,
        glam::vec3(0.3, -0.5, -0.8).normalize(),
        glam::Vec3::Y,
    );
    let view_proj = crate::camera::projection_matrix(size[0] / size[1]) * view;
    let columns = view_proj.to_cols_array_2d();
    // The near plane's distance, which over a point's distance along the
    // view axis gives its depth.
    let near = f64::from(columns[3][2]);
    let points = [0.0, 0.375, 640.5, 1279.875, 2559.625, 2560.0]
        .into_iter()
        .flat_map(|x| [0.0, 0.125, 720.5, 1439.875, 1440.0].map(|y| [x, y]));
    let mut cases = Vec::new();
    for [x, y] in points {
        for distance in [0.1, 0.35, 2.0, 40.0, 900.0, 10_000.0] {
            let depth = (near / distance) as f32;
            cases.push([
                columns[0],
                columns[1],
                columns[2],
                columns[3],
                [x, y, depth, 0.0],
                [size[0], size[1], 0.0, 0.0],
            ]);
        }
    }
    let results = evaluate_cases(
        &context,
        "vec4<f32>(position_at(mat4x4<f32>(inputs[0], inputs[1], inputs[2], inputs[3]), \
         inputs[4].xy, inputs[4].z, inputs[5].xy), 0.0)",
        &cases,
        &[],
    );

    let inverse = view_proj.as_dmat4().inverse();
    for (case, result) in cases.iter().zip(results) {
        let [x, y, depth, _] = case[4].map(f64::from);
        let device = glam::dvec4(
            x / f64::from(size[0]) * 2.0 - 1.0,
            1.0 - y / f64::from(size[1]) * 2.0,
            depth,
            1.0,
        );
        let homogeneous = inverse * device;
        let expected = homogeneous.truncate() / homogeneous.w;
        let gpu = glam::Vec3::from_slice(&result).as_dvec3();
        // WGSL floor: about 41u · w over the three components, 2.5e-6 · w
        // (4.9e-6 · w under round toward zero), 2.6 to 6.4 times this bound:
        // tight, passing where the roundings do not align.
        let bound = expected.abs().max_element() * 2f64.powi(-20);
        assert!(
            gpu.distance(expected) <= bound,
            "({x}, {y}) at depth {depth}: rebuilt {gpu}, {expected} by the f64 inverse"
        );
    }
}

/// Octahedral coordinates hold a unit vector: decoded, they give it back,
/// over the axes, the octahedron's edges where the lower half folds, and an
/// even spread of directions; stored as 8-bit unorms, as the surface normals
/// store them, within 0.9532° of it, the bound the shadow mask's margins take.
#[test]
fn octahedral_coordinates_decode_to_the_unit_vector_they_encode() {
    let Some(context) = gpu_context() else {
        return;
    };
    let axes = [glam::DVec3::X, glam::DVec3::Y, glam::DVec3::Z].into_iter();
    let edges = [
        (1.0, 1.0, 0.0),
        (1.0, 0.0, -1.0),
        (0.0, -1.0, -1.0),
        (-1.0, 1.0, 0.0),
    ]
    .map(|(x, y, z)| glam::dvec3(x, y, z).normalize())
    .into_iter();
    // A Fibonacci lattice: even in z, the golden angle apart around it.
    let count = 4096;
    let golden_angle = std::f64::consts::PI * (3.0 - 5f64.sqrt());
    let spread = (0..count).map(|index| {
        let z = 1.0 - (2.0 * index as f64 + 1.0) / count as f64;
        let radius = (1.0 - z * z).sqrt();
        let angle = golden_angle * index as f64;
        glam::dvec3(radius * angle.cos(), radius * angle.sin(), z)
    });
    let directions: Vec<glam::DVec3> = axes
        .clone()
        .chain(axes.map(|axis| -axis))
        .chain(edges.clone())
        .chain(edges.map(|edge| -edge))
        .chain(spread)
        .collect();
    let inputs: Vec<[f32; 4]> = directions
        .iter()
        .map(|direction| direction.as_vec3().extend(0.0).to_array())
        .collect();
    let encoded = evaluate(
        &context,
        "vec4<f32>(octahedral_encode(input.xyz), 0.0, 0.0)",
        &inputs,
    );
    // Each coordinate as the full float, then rounded to 8 bits from [0, 1]
    // and mapped back to [-1, 1], as an Rgba8Unorm target stores it.
    let stored: Vec<[f32; 4]> = encoded
        .iter()
        .map(|&[x, y, _, _]| {
            let quantised =
                |coordinate: f32| (((coordinate * 0.5 + 0.5) * 255.0).round() / 255.0) * 2.0 - 1.0;
            [x, y, quantised(x), quantised(y)]
        })
        .collect();
    let decoded = evaluate(
        &context,
        "vec4<f32>(octahedral_decode(input.xy), 0.0)",
        &stored,
    );
    let decoded_from_8_bits = evaluate(
        &context,
        "vec4<f32>(octahedral_decode(input.zw), 0.0)",
        &stored,
    );

    // The 8-bit rounding's bound, half a step per coordinate over a vector no
    // shorter than 1/√3, is atan(√18/255) = 0.95319°, which normalize(84, 84,
    // 87) reaches; f32 adds about 2e-6 rad, 0.00012°.
    let largest_8_bit_error = 0.9534f64.to_radians();
    for (((direction, coordinates), full), quantised) in directions
        .iter()
        .zip(&encoded)
        .zip(decoded)
        .zip(decoded_from_8_bits)
    {
        // Exact where the division rounds correctly: |x| is at most the
        // rounded sum it is divided by.
        assert!(
            coordinates[0].abs().max(coordinates[1].abs()) <= 1.0,
            "{direction} encodes to {coordinates:?}, outside [-1, 1]²"
        );
        let full = glam::Vec3::from_slice(&full).as_dvec3();
        // WGSL floor: about 30u on the direction, 1.8e-6 (3.6e-6 under round
        // toward zero).
        assert!(
            full.distance(*direction) <= 4.0 * f64::from(TOLERANCE),
            "{direction} decodes back as {full}"
        );
        let quantised = glam::Vec3::from_slice(&quantised).as_dvec3();
        let angle = quantised.dot(*direction).clamp(-1.0, 1.0).acos();
        assert!(
            angle <= largest_8_bit_error,
            "{direction} decodes from 8 bits as {quantised}, {}° off",
            angle.to_degrees()
        );
    }
}

/// A cage's Cascade gives all the light two spacings and more inside the box
/// the lookup reads, none at its faces and past them, and between in
/// proportion to the nearest face's distance; and none in an empty box.
#[test]
fn a_cascades_share_falls_to_none_over_the_last_two_spacings_of_its_box() {
    let Some(context) = gpu_context() else {
        return;
    };
    let cages = |lookup_last: &str, points: &[[f32; 3]]| {
        let cage = format!("probe_cage(input.xyz, vec3<f32>(2.5, 1.0, 0.0), {lookup_last})");
        let expression = format!("vec4<f32>(vec3<f32>({cage}.first), {cage}.share)");
        let inputs: Vec<[f32; 4]> = points.iter().map(|&[x, y, z]| [x, y, z, 0.0]).collect();
        evaluate(&context, &expression, &inputs)
    };
    let cases = [
        ([15.5, 7.5, 15.5], [15.0, 7.0, 15.0, 1.0]),
        ([4.5, 7.5, 15.5], [4.0, 7.0, 15.0, 1.0]),
        ([4.0, 7.5, 15.5], [4.0, 7.0, 15.0, 0.75]),
        ([4.0, 1.5, 15.5], [4.0, 1.0, 15.0, 0.25]),
        ([2.5, 7.5, 15.5], [2.0, 7.0, 15.0, 0.0]),
        ([1.0, 7.5, 15.5], [1.0, 7.0, 15.0, 0.0]),
        ([15.5, 13.5, 15.5], [15.0, 13.0, 15.0, 0.25]),
        ([15.5, 7.5, 28.0], [15.0, 7.0, 28.0, 0.5]),
        ([-9.0, 7.5, 40.0], [0.0, 7.0, 30.0, 0.0]),
    ];
    let (points, expected) = (cases.map(|case| case.0), cases.map(|case| case.1));
    // WGSL floor 0 where the division by `CASCADE_FADE_SPACINGS`, 2, is exact,
    // as it is when correctly rounded or taken as a reciprocal: `floor`,
    // `clamp` and each distance to a face, a difference of values of a few
    // bits, are exact. A division 2.5 ULP off [ref:wgsl-2026-float-accuracy]
    // would move 0.75 by up to 1.5e-7.
    assert_eq!(cages("vec3<f32>(30.5, 14.0, 29.0)", &points), expected);
    let in_an_empty_box = cages("vec3<f32>(-1.0)", &points);
    assert!(in_an_empty_box.iter().all(|result| result[3] == 0.0));
}

/// Each Cascade gives its share of what the finer ones leave and the last
/// light the rest, so with all its light in every cage their weights sum to one:
/// a quarter and a half leave three eighths, a whole share leaves none, and one
/// field's light comes back whatever the shares. A cage that has part of a
/// point's light passes the rest of its share to the next Cascade, and none of
/// it to the last light.
#[test]
fn a_cascade_gives_its_share_of_what_the_finer_ones_leave() {
    let Some(context) = gpu_context() else {
        return;
    };
    let blended = |fields: [&str; 3], shares: &[[f32; 4]]| {
        let [first, second, last] = fields;
        let empty = "CascadeBlend(vec3<f32>(0.0), 1.0, 1.0)";
        let first = format!("blend_cascade({empty}, input.x, CageLight({first}, input.z))");
        let second = format!("blend_cascade({first}, input.y, CageLight({second}, input.w))");
        let expression = format!("vec4<f32>(blend_outside({second}, {last}), 0.0)");
        evaluate(&context, &expression, shares)
    };
    let shares = [[0.25, 0.5], [1.0, 0.5], [0.0, 1.0], [0.0, 0.0]].map(|[x, y]| [x, y, 1.0, 1.0]);
    let apart = [
        "vec3<f32>(8.0, 0.0, 0.0)",
        "vec3<f32>(0.0, 8.0, 0.0)",
        "vec3<f32>(0.0, 0.0, 8.0)",
    ];
    let expected = [
        [2.0, 3.0, 3.0, 0.0],
        [8.0, 0.0, 0.0, 0.0],
        [0.0, 8.0, 0.0, 0.0],
        [0.0, 0.0, 8.0, 0.0],
    ];
    // WGSL floor 0, here and below: every share, field, product and sum is a
    // dyadic value of under 12 significant bits, exact in any rounding, fused
    // or not.
    assert_eq!(blended(apart, &shares), expected);
    for uniform in blended(["vec3<f32>(625.0)"; 3], &shares) {
        assert_eq!(uniform, [625.0, 625.0, 625.0, 0.0]);
    }
    let partly_lit = [
        ([0.25, 0.5, 0.0, 1.0], [0.0, 4.0, 3.0, 0.0]),
        ([1.0, 0.5, 0.0, 1.0], [0.0, 4.0, 0.0, 0.0]),
        ([1.0, 1.0, 0.25, 1.0], [2.0, 6.0, 0.0, 0.0]),
        ([0.5, 0.5, 0.5, 0.5], [2.0, 1.5, 2.0, 0.0]),
        ([0.25, 0.5, 0.0, 0.0], [0.0, 0.0, 3.0, 0.0]),
        ([1.0, 0.5, 0.0, 0.0], [0.0; 4]),
    ];
    let (shares, expected) = (partly_lit.map(|case| case.0), partly_lit.map(|case| case.1));
    assert_eq!(blended(apart, &shares), expected);
}

/// Each texel of a Probe's 8- and 16-texel maps gives a unit direction that
/// encodes back to its centre, and the axes lie where the octahedral map
/// puts them: +Z at its centre, -Z at its four corners, ±X at the middles of
/// its right and left edges and ±Y of its bottom and top, the texels around
/// each point symmetric about the axis.
#[test]
fn a_probe_maps_texels_to_directions_that_round_trip_with_the_axes_in_place() {
    let Some(context) = gpu_context() else {
        return;
    };
    for side in [8u32, 16] {
        let texels: Vec<[u32; 2]> = (0..side)
            .flat_map(|row| (0..side).map(move |column| [column, row]))
            .collect();
        let inputs: Vec<[f32; 4]> = texels
            .iter()
            .map(|&[column, row]| [column as f32, row as f32, side as f32, 0.0])
            .collect();
        let directions = evaluate(
            &context,
            "vec4<f32>(probe_map_direction(vec2<u32>(input.xy), u32(input.z)), 0.0)",
            &inputs,
        );
        let direction_inputs: Vec<[f32; 4]> = directions.clone();
        let encoded = evaluate(
            &context,
            "vec4<f32>(octahedral_encode(input.xyz), 0.0, 0.0)",
            &direction_inputs,
        );
        // WGSL floors: a coordinate that round-trips, about 8u, 4.8e-7 (9.5e-7
        // under round toward zero): the encode's projection is scale-free, so
        // what is left of the decode's error is its roundings, beside the
        // encode's sum, fold and 2.5 ULP division; a direction's length, about
        // 9u, 5.4e-7, from the dot's γ₃, `inverseSqrt`'s 2 ULP
        // [ref:vulkan-glsl-std-450-precision], the products and glam's f32
        // length; an axis, the mean of directions each that near.
        for ((&[column, row], direction), coordinates) in
            texels.iter().zip(&directions).zip(encoded)
        {
            let length = glam::Vec3::from_slice(direction).length();
            assert!(
                (length - 1.0).abs() <= 4.0 * TOLERANCE,
                "texel {column}, {row}: {length}"
            );
            let centre = [column, row].map(|index| (index as f32 + 0.5) / side as f32 * 2.0 - 1.0);
            for (coordinate, expected) in coordinates.into_iter().zip(centre) {
                assert!(
                    (coordinate - expected).abs() <= 4.0 * TOLERANCE,
                    "texel {column}, {row} of {side}: {coordinates:?}, its centre {centre:?}"
                );
            }
        }
        let direction_at = |[column, row]: [u32; 2]| {
            glam::Vec3::from_slice(&directions[(row * side + column) as usize]).as_dvec3()
        };
        let (low, high, last) = (side / 2 - 1, side / 2, side - 1);
        let axes = [
            (
                glam::DVec3::Z,
                vec![[low, low], [high, low], [low, high], [high, high]],
            ),
            (
                -glam::DVec3::Z,
                vec![[0, 0], [last, 0], [0, last], [last, last]],
            ),
            (glam::DVec3::X, vec![[last, low], [last, high]]),
            (-glam::DVec3::X, vec![[0, low], [0, high]]),
            (glam::DVec3::Y, vec![[low, last], [high, last]]),
            (-glam::DVec3::Y, vec![[low, 0], [high, 0]]),
        ];
        for (axis, around) in axes {
            let mean = around
                .iter()
                .map(|&texel| direction_at(texel))
                .sum::<glam::DVec3>();
            assert!(
                mean.normalize().distance(axis) <= 4.0 * f64::from(TOLERANCE),
                "{axis} on the {side}-texel map: the texels {around:?} centre on {}",
                mean.normalize()
            );
        }
    }
}

/// The texel of a Probe that faces each of its map's texel directions is that
/// texel, where a Cascade's texture holds the Probe's map, inside a gutter a
/// texel wide: X then 8 levels across, Z then the other 8 down, as a capture
/// reads the maps back.
#[test]
fn a_probes_texel_facing_a_texels_direction_is_that_texel_in_the_probes_map() {
    let Some(context) = gpu_context() else {
        return;
    };
    let cases = [
        ([0, 0, 0], 8u32, [1u32, 1u32]),
        ([3, 1, 1], 8, [(32 + 3) * 10 + 1, 11]),
        (
            [31, 15, 31],
            16,
            [(7 * 32 + 31) * 18 + 1, (32 + 31) * 18 + 1],
        ),
    ];
    for ([across, level, deep], side, [first_column, first_row]) in cases {
        let texels: Vec<[u32; 2]> = (0..side)
            .flat_map(|row| (0..side).map(move |column| [column, row]))
            .collect();
        let inputs: Vec<[f32; 4]> = texels
            .iter()
            .map(|&[column, row]| [column as f32, row as f32, side as f32, 0.0])
            .collect();
        let directions = evaluate(
            &context,
            "vec4<f32>(probe_map_direction(vec2<u32>(input.xy), u32(input.z)), 0.0)",
            &inputs,
        );
        let facing = evaluate(
            &context,
            &format!(
                "vec4<f32>(vec2<f32>(probe_texel_facing(vec3<u32>({across}u, {level}u, {deep}u), \
                 input.xyz, {side}u)), 0.0, 0.0)"
            ),
            &directions,
        );
        for (&[column, row], texel) in texels.iter().zip(facing) {
            // WGSL floor 0 in effect: each direction is a texel's centre, half a
            // texel from its edges, and the round trip moves it about 8u of a
            // coordinate, under 1e-5 texel.
            assert_eq!(
                [texel[0], texel[1]],
                [first_column + column, first_row + row].map(|index| index as f32),
                "Probe {across}, {level}, {deep}: texel {column}, {row} of {side}"
            );
        }
    }
}

/// A disc of unit radiance 0.5 spacings in radius, a spacing away along
/// each irradiance texel's direction, the rest dark and far: the irradiance facing it,
/// π R² / (R² + D²), grows by 2π R² D / (R² + D²)² per spacing moved toward
/// it. The rays' edges, each term weighted for the direction toward the
/// disc, sum to that on the mean within 5%. A field the same along both of
/// an edge's rays carries none across it, nor does a ray that found no
/// sample, and an edge behind the direction adds none.
#[test]
fn the_rays_edges_give_a_discs_translational_gradient() {
    let Some(context) = gpu_context() else {
        return;
    };
    let directions = probe_ray_directions();
    let edges = probe_ray_edges(&directions);
    let (radius, distance) = (0.5_f64, 1.0_f64);
    let side = crate::render::probes::IRRADIANCE_SIDE_TEXELS;
    let towards: Vec<glam::DVec3> = (0..side * side)
        .map(|texel| probe_map_direction([texel % side, texel / side]).as_dvec3())
        .collect();
    let found = |toward: glam::DVec3, ray: u32| {
        let [x, y, z, _] = directions[ray as usize];
        let facing = glam::dvec3(f64::from(x), f64::from(y), f64::from(z)).dot(toward);
        if facing * (radius * radius + distance * distance).sqrt() >= distance {
            [1.0, 1.0, 1.0, (distance / facing) as f32]
        } else {
            [0.0, 0.0, 0.0, 100.0]
        }
    };
    let cases: Vec<[[f32; 4]; 3]> = towards
        .iter()
        .flat_map(|&toward| {
            edges.iter().map(move |edge| {
                [
                    found(toward, edge.rays & 0xffff),
                    found(toward, edge.rays >> 16),
                    [edge.length, 0.0, 0.0, 0.0],
                ]
            })
        })
        .collect();
    let results = evaluate_cases::<3>(
        &context,
        "vec4<f32>(probe_edge_term(inputs[0], inputs[1], inputs[2].x), 0.0)",
        &cases,
        &[],
    );
    let expected = std::f64::consts::TAU * radius * radius * distance
        / (radius * radius + distance * distance).powi(2);
    let mean = results
        .chunks(edges.len())
        .zip(&towards)
        .map(|(terms, toward)| {
            terms
                .iter()
                .zip(&edges)
                .map(|(term, edge)| {
                    f64::from(probe_edge_weight(toward.as_vec3(), edge)) * f64::from(term[0])
                })
                .sum::<f64>()
        })
        .sum::<f64>()
        / towards.len() as f64;
    // The rays' sampling leaves 2.4%, beside a WGSL floor of about 1e-6: a
    // 2.5 ULP division and a product a term.
    assert!(
        (mean / expected - 1.0).abs() < 0.05,
        "mean {mean}, expected {expected}"
    );

    let zero = evaluate(
        &context,
        "vec4<f32>(probe_edge_term(vec4<f32>(0.3), vec4<f32>(0.3), 0.2), 0.0) \
         + vec4<f32>(probe_edge_term(vec4<f32>(1.0, 1.0, 1.0, NO_SAMPLE), vec4<f32>(0.0, 0.0, 0.0, 1.0), 0.2), 0.0) \
         + vec4<f32>(probe_edge_term(vec4<f32>(1.0), vec4<f32>(0.0, 0.0, 0.0, NO_SAMPLE), 0.2), 0.0)",
        &[[0.0; 4]],
    );
    assert_eq!(zero, [[0.0; 4]]);
    let far = evaluate(
        &context,
        "vec4<f32>(probe_edge_term(vec4<f32>(1.0, 1.0, 1.0, PROBE_MISS), vec4<f32>(0.0, 0.0, 0.0, -5.0), 0.2), 0.0)",
        &[[0.0; 4]],
    );
    assert_eq!(far, [[0.1, 0.1, 0.1, 0.0]]);
    let behind = ProbeRayEdge {
        midpoint: [0.0, 1.0, 0.0],
        across: [1.0, 0.0, 0.0],
        ..bytemuck::Zeroable::zeroed()
    };
    assert_eq!(probe_edge_weight(glam::Vec3::NEG_Y, &behind), 0.0);
}

/// fp16 holds a colour to its precision, and a channel past its range at its
/// largest value, never infinity.
#[test]
fn a_colour_packed_as_fp16_comes_back_clamped_to_its_range() {
    let Some(context) = gpu_context() else {
        return;
    };
    let results = evaluate(
        &context,
        "vec4<f32>(unpacked_half3(packed_half3(input.xyz)), 0.0)",
        &[[0.25, -3.5, 1000.0, 0.0], [1e6, -1e9, 1.0 / 3.0, 0.0]],
    );
    assert_eq!(results[0], [0.25, -3.5, 1000.0, 0.0]);
    assert_eq!(&results[1][..2], &[65504.0, -65504.0]);
    // WGSL floor 1.2e-4, half of fp16's step at 1/3, or 2.4e-4, the whole of
    // it, where the pack rounds toward zero.
    assert!((results[1][2] - 1.0 / 3.0).abs() < 1e-3, "{:?}", results[1]);
}

/// The weights of a texel's gradient are found on the CPU at the direction the
/// GPU's irradiance blend gives the texel.
#[test]
fn an_irradiance_texels_direction_is_the_same_on_the_cpu() {
    let Some(context) = gpu_context() else {
        return;
    };
    let side = crate::render::probes::IRRADIANCE_SIDE_TEXELS;
    let texels = (0..side * side).map(|texel| [texel % side, texel / side]);
    let inputs: Vec<[f32; 4]> = texels
        .clone()
        .map(|[x, y]| [x as f32, y as f32, 0.0, 0.0])
        .collect();
    let call =
        "vec4<f32>(probe_map_direction(vec2<u32>(input.xy), PROBE_IRRADIANCE_SIDE_TEXELS), 0.0)";
    for (texel, direction) in texels.zip(evaluate(&context, call, &inputs)) {
        let difference = probe_map_direction(texel) - glam::Vec3::from_slice(&direction);
        // WGSL floor about 4.8e-7, the division by the side, 8, exact: 2.7e-7
        // from the dot, `inverseSqrt`'s 2 ULP [ref:wgsl-2026-float-accuracy]
        // and a product, and 2.1e-7 from glam's own.
        assert!(
            difference.abs().max_element() < 1e-6,
            "{texel:?}: {difference}"
        );
    }
}

/// A point 0.25, 0.5 and 0.75 spacings from its cage's first Probe, read a
/// bias off it, lies past each corner along a normal by the dot product of
/// the normal with what separates the corner from where the point is read.
#[test]
fn a_hit_is_carried_from_each_corner_of_its_cage_along_its_normal() {
    let Some(context) = gpu_context() else {
        return;
    };
    let from_first = glam::vec3(0.25, 0.5, 0.75);
    let bias = glam::vec3(0.0625, -0.125, 0.25);
    let normal = glam::vec3(0.0, 0.6, 0.8);
    let inputs: Vec<[[f32; 4]; 3]> = (0..8)
        .map(|corner| {
            [
                from_first.extend(corner as f32).to_array(),
                bias.extend(0.0).to_array(),
                normal.extend(0.0).to_array(),
            ]
        })
        .collect();
    let results = evaluate_cases::<3>(
        &context,
        "vec4<f32>(probe_carry_steps(inputs[0].xyz, inputs[1].xyz, u32(inputs[0].w), inputs[2].xyz))",
        &inputs,
        &[],
    );
    for (corner, result) in results.iter().enumerate() {
        // Corners bit by bit along X, Y and Z, as `probe_cage_corner` takes them.
        let offset = glam::vec3(
            (corner & 1) as f32,
            (corner >> 1 & 1) as f32,
            (corner >> 2 & 1) as f32,
        );
        let expected = f64::from((from_first - bias - offset).dot(normal));
        // WGSL floor about 9e-8: the differences are exact, and each side's dot
        // product, the expected value's in f32 too, may be 4.5e-8 off.
        assert_close(result[0], expected, 1e-6, format_args!("corner {corner}"));
    }
}

/// A Probe's light carried along its gradient: by none with no steps or no
/// gradient, by the steps times the gradient either way, and to none, never
/// less.
#[test]
fn a_probes_light_is_carried_along_its_gradient_down_to_none() {
    let Some(context) = gpu_context() else {
        return;
    };
    // Held, gradient, steps; and the light carried.
    let cases = [
        ([1.0, 0.5, 0.25], [0.5, -0.5, 1.0], 0.0, [1.0, 0.5, 0.25]),
        ([1.0, 0.5, 0.25], [0.0; 3], 0.75, [1.0, 0.5, 0.25]),
        (
            [1.0, 0.5, 0.25],
            [0.5, -0.25, 0.125],
            0.5,
            [1.25, 0.375, 0.3125],
        ),
        ([1.0, 0.5, 0.25], [0.5, 0.25, 1.0], -0.5, [0.75, 0.375, 0.0]),
    ];
    let inputs = cases.map(|(held, gradient, steps, _)| {
        [held, gradient, [steps; 3]].map(|[x, y, z]| [x, y, z, 0.0])
    });
    let results = evaluate_cases::<3>(
        &context,
        "vec4<f32>(probe_light_carried(inputs[0].xyz, inputs[1].xyz, inputs[2].x), 0.0)",
        &inputs,
        &[],
    );
    for ((held, gradient, steps, expected), result) in cases.into_iter().zip(results) {
        assert_eq!(
            result[..3],
            expected,
            "{held:?} carried {steps} steps along {gradient:?}"
        );
    }
}

/// A hit takes a point light's attenuation as a surface does, exactly, where
/// the light is at least as far as the radius of its Probe ray's cone, which
/// holds 4π / PROBE_RAYS steradians, there: t tan θ at a hit t along the ray,
/// with 2π(1 − cos θ) the cone's solid angle. Nearer, the inverse square holds
/// at that radius² and the range's window at the light's own distance.
#[test]
fn a_hits_point_light_attenuation_bounds_the_inverse_square_at_its_rays_cone() {
    let Some(context) = gpu_context() else {
        return;
    };
    let half_angle = (1.0 - 2.0 / f64::from(PROBE_RAYS)).acos();
    // Light distance, range and ray length, in metres.
    let cases = [
        (0.15, 18.0, 0.0),
        (0.15, 18.0, 0.5),
        (0.15, 18.0, 3.0),
        (2.0, 18.0, 3.0),
        (0.5, 18.0, 20.0),
        (3.5, 18.0, 20.0),
        (12.0, 18.0, 100.0),
        (17.5, 18.0, 150.0),
        (18.0, 18.0, 150.0),
    ];
    let inputs = cases.map(|(distance, range, ray_length): (f32, f32, f32)| {
        [distance * distance, range, ray_length, 0.0]
    });
    let results = evaluate(
        &context,
        "vec4<f32>(hit_point_light_attenuation(input.x, input.y, input.z), \
         point_light_attenuation(input.x, input.y), 0.0, 0.0)",
        &inputs,
    );
    // WGSL floor about 5.25e-6, of a light 17.5 m from a hit 150 m along its
    // ray, of an 18 m range: the range's window, 1 − (d/r)⁴ = 0.107, makes the
    // ratio's 2.5 ULP division [ref:wgsl-2026-float-accuracy] and its square's
    // rounding 17 times larger, 2.9e-6; the cone's tan², which naga folds in
    // f32, is 1.7e-6 over 127/3969; and the later divisions and products, in
    // any order, add 6.4e-7 (4.9e-6 in all under round toward zero, where the
    // square's rounding can only raise the result, so adds nothing to how far
    // the rest lower it). Every other case's is under 2.4e-6, and this one's
    // 2.7e-6 where the divisions round correctly.
    let tolerance = 5.3e-6;
    for ([distance_squared, range, ray_length, _], result) in inputs.into_iter().zip(results) {
        let (distance_squared, range) = (f64::from(distance_squared), f64::from(range));
        let cone_radius = f64::from(ray_length) * half_angle.tan();
        let window = (1.0 - (distance_squared / (range * range)).powi(2)).clamp(0.0, 1.0);
        let expected = window / distance_squared.max(cone_radius * cone_radius);
        let case = format_args!(
            "a light {} m from a hit {ray_length} m along its ray, of a {range} m range",
            distance_squared.sqrt()
        );
        assert_close(result[0], expected, tolerance * expected, case);
        // WGSL floor 0: past the cone the function returns
        // `point_light_attenuation`'s own value.
        if cone_radius * cone_radius <= distance_squared {
            assert_eq!(result[0], result[1], "{case}");
        }
    }
}

/// A white surface facing a light sends back E/π along every direction; one
/// of albedo ρ lit 60° off its normal, ρ E cos 60°/π; one the light reaches
/// from behind or at grazing, nothing.
#[test]
fn a_lambertian_hit_sends_back_its_albedo_times_the_illuminance_times_the_cosine_over_pi() {
    let Some(context) = gpu_context() else {
        return;
    };
    let up = [0.0, 1.0, 0.0, 0.0];
    let cases = [
        (
            [
                [1.0, 1.0, 1.0, 0.0],
                up,
                up,
                [100_000.0, 50_000.0, 25_000.0, 0.0],
            ],
            [31_830.988, 15_915.494, 7_957.747],
        ),
        (
            [
                [0.5, 0.25, 1.0, 0.0],
                up,
                [0.866_025_4, 0.5, 0.0, 0.0],
                [1_000.0; 4],
            ],
            [79.577_47, 39.788_734, 159.154_94],
        ),
        (
            [[1.0; 4], up, [0.0, -1.0, 0.0, 0.0], [1_000.0; 4]],
            [0.0; 3],
        ),
        ([[1.0; 4], up, [1.0, 0.0, 0.0, 0.0], [1_000.0; 4]], [0.0; 3]),
    ];
    let inputs: Vec<[[f32; 4]; 4]> = cases.iter().map(|(inputs, _)| *inputs).collect();
    let results = evaluate_cases::<4>(
        &context,
        "vec4<f32>(lambertian_radiance(inputs[0].xyz, inputs[1].xyz, inputs[2].xyz, inputs[3].xyz), 0.0)",
        &inputs,
        &[],
    );
    for ((_, expected), result) in cases.iter().zip(results) {
        for (actual, expected) in result.iter().zip(expected) {
            // WGSL floor about 7.5u relative, 4.5e-7 (5.7e-7 under round toward
            // zero): `/ PI`'s 2.5 ULP division, at most 5u, f32 π's 2.8e-8 over
            // π and two products; the cosines here, 1, 0.5, 0 and −1, are
            // exact.
            assert!(
                (actual - expected).abs() <= TOLERANCE * expected.abs().max(1.0),
                "{:?}, expected {expected:?}",
                &result[..3]
            );
        }
    }
}

/// The first and last Probes, on maps of 8 and 16 texels.
const MAP_PROBES: [([u32; 3], u32); 2] = [([0, 0, 0], 8), ([31, 15, 31], 16)];

/// Where `probe_map_coordinates` samples the map of `probe`, `side` texels
/// wide, toward each direction `direction` gives from `inputs`, in texels
/// from the corner of the map's gutter.
fn sampled_in_padded_map(
    context: &GpuContext,
    ([across, level, deep], side): ([u32; 3], u32),
    direction: &str,
    inputs: &[[f32; 4]],
) -> Vec<[f32; 2]> {
    let padded = side + 2;
    let probe = format!("vec3<u32>({across}u, {level}u, {deep}u)");
    let size = format!("vec2<f32>({}.0, {}.0)", 32 * 8 * padded, 64 * padded);
    let corner = [
        (level % 8 * 32 + across) * padded,
        (level / 8 * 32 + deep) * padded,
    ];
    let corner = format!("vec2<f32>({}.0, {}.0)", corner[0], corner[1]);
    let expression = format!(
        "vec4<f32>(probe_map_coordinates({probe}, {direction}, {side}u) * {size} - {corner}, 0.0, 0.0)"
    );
    evaluate(context, &expression, inputs)
        .into_iter()
        .map(|place| [place[0], place[1]])
        .collect()
}

/// A Probe's map is sampled at the centre of the texel facing a direction,
/// within 2e-3 texel, inside the gutter a texel wide about it, so a bilinear
/// tap past the map's edge reads the gutter and no neighbouring Probe's map.
#[test]
fn a_probes_map_is_sampled_at_the_texel_facing_a_direction_inside_its_gutter() {
    let Some(context) = gpu_context() else {
        return;
    };
    for (probe, side) in MAP_PROBES {
        let texels: Vec<[f32; 4]> = (0..side * side)
            .map(|texel| [(texel % side) as f32, (texel / side) as f32, 0.0, 0.0])
            .collect();
        let centre = format!("probe_map_direction(vec2<u32>(input.xy), {side}u)");
        let centres = sampled_in_padded_map(&context, (probe, side), &centre, &texels);
        // WGSL floor about 1.2e-3 texel, at the last texels of Probe (31, 15,
        // 31), near 4,607 of a texture 4,608 wide: the sum's half ULP,
        // 2.4e-4, the division's 2.5 ULP of a quotient under 1, 6.9e-4
        // [ref:wgsl-2026-float-accuracy], and the product's half ULP; the
        // encode's error of about 1e-5 texel sits under the sum's half ULP.
        // Under round toward zero [ref:msl-4.1-rounding] the sum and the
        // product can each fall a whole ULP, to 1.7e-3.
        let tolerance = 2e-3;
        for (texel, centre) in texels.iter().zip(centres) {
            for axis in 0..2 {
                let expected = texel[axis] + 1.5;
                assert!(
                    (centre[axis] - expected).abs() <= tolerance,
                    "texel {texel:?} of Probe {probe:?} is sampled at {centre:?}"
                );
            }
        }
        let edges = sampled_in_padded_map(
            &context,
            (probe, side),
            "input.xyz",
            &[[0.0, 0.0, -1.0, 0.0], [1.0, 0.0, 0.0, 0.0]],
        );
        let far_edge = side as f32 + 1.0;
        for (place, expected) in edges
            .iter()
            .zip([[far_edge; 2], [far_edge, far_edge / 2.0 + 0.5]])
        {
            for axis in 0..2 {
                assert!(
                    (place[axis] - expected[axis]).abs() <= tolerance,
                    "Probe {probe:?}'s map edge is sampled at {place:?}, not {expected:?}"
                );
            }
        }
    }
}

/// A gutter texel, one past an edge of a Probe's map, duplicates the texel
/// the octahedron's fold mirrors there, and one past a corner the opposite
/// corner; a texel inside the map is its own.
#[test]
fn a_gutter_texel_duplicates_the_texel_the_octahedrons_fold_mirrors() {
    let Some(context) = gpu_context() else {
        return;
    };
    for side in [8_i32, 16] {
        let places: Vec<[i32; 2]> = (-1..=side)
            .flat_map(|y| (-1..=side).map(move |x| [x, y]))
            .collect();
        let inputs: Vec<[f32; 4]> = places
            .iter()
            .map(|&[x, y]| [x as f32, y as f32, 0.0, 0.0])
            .collect();
        let expression = format!(
            "vec4<f32>(vec2<f32>(probe_map_folded(vec2<i32>(input.xy), {side})), 0.0, 0.0)"
        );
        let last = side - 1;
        for ([x, y], folded) in places.iter().zip(evaluate(&context, &expression, &inputs)) {
            let [past_x, past_y] = [x, y].map(|index| !(0..side).contains(index));
            let expected = match (past_x, past_y) {
                (false, false) => [*x, *y],
                (true, false) => [x.clamp(&0, &last).to_owned(), last - y],
                (false, true) => [last - x, y.clamp(&0, &last).to_owned()],
                (true, true) => [last - x.clamp(&0, &last), last - y.clamp(&0, &last)],
            };
            // WGSL floor 0: integer texels.
            assert_eq!(
                [folded[0], folded[1]],
                expected.map(|index| index as f32),
                "texel {x}, {y} of a map {side} wide"
            );
        }
    }
}

/// A Probe's map holding each texel's own direction, its gutter filled as
/// `probe_map_folded` gives it, reads bilinearly, as a sampler filters it,
/// toward two directions 2e-4 apart, values no farther apart than 1e-3
/// wherever they lie: across the seams where the octahedron folds its lower
/// half, X or Y 0 below the equator, its corner at −Z, and the equator.
#[test]
fn a_probes_map_is_read_without_a_step_across_its_folded_edges() {
    let Some(context) = gpu_context() else {
        return;
    };
    let offset = 1e-4;
    let mut pairs: Vec<[glam::DVec3; 2]> = Vec::new();
    for along in [-0.7_f64, -0.3, 0.2, 0.6] {
        let below = -(1.0 - along * along).sqrt();
        pairs.push([offset, -offset].map(|x| glam::dvec3(x, along, below)));
        pairs.push([offset, -offset].map(|y| glam::dvec3(along, y, below)));
        pairs.push([offset, -offset].map(|z| glam::dvec3(along, below, z)));
    }
    let corner = |x: f64, y: f64| glam::dvec3(x, y, -1.0);
    for [x, y] in [[-offset, offset], [offset, -offset], [-offset, -offset]] {
        pairs.push([corner(offset, offset), corner(x, y)]);
    }
    let directions: Vec<[f32; 4]> = pairs
        .iter()
        .flatten()
        .map(|direction| direction.normalize().as_vec3().extend(0.0).to_array())
        .collect();
    for (probe, side) in MAP_PROBES {
        let padded = side as usize + 2;
        let places: Vec<[f32; 4]> = (0..padded * padded)
            .map(|texel| {
                [
                    (texel % padded) as f32 - 1.0,
                    (texel / padded) as f32 - 1.0,
                    0.0,
                    0.0,
                ]
            })
            .collect();
        let expression = format!(
            "vec4<f32>(probe_map_direction(vec2<u32>(probe_map_folded(vec2<i32>(input.xy), {side})), {side}u), 0.0)"
        );
        let field = evaluate(&context, &expression, &places);
        let filtered = |[x, y]: [f32; 2]| {
            let [x, y] = [x, y].map(|place| f64::from(place) - 0.5);
            let [column, row] = [x.floor(), y.floor()];
            let [column_weight, row_weight] = [x - column, y - row];
            let texel = |column_offset: usize, row_offset: usize| {
                let index = (row as usize + row_offset) * padded + column as usize + column_offset;
                glam::Vec4::from(field[index]).truncate().as_dvec3()
            };
            let upper = texel(0, 0).lerp(texel(1, 0), column_weight);
            let lower = texel(0, 1).lerp(texel(1, 1), column_weight);
            upper.lerp(lower, row_weight)
        };
        let places = sampled_in_padded_map(&context, (probe, side), "input.xyz", &directions);
        // WGSL floor about 1e-5: the encode's 1e-5 texel times the field's
        // change across a texel, at most a quarter; the pair's own 2e-4 apart
        // moves the interpolant by up to about 6e-4 at the map's corners,
        // where the octahedron stretches it most.
        for (pair, place) in pairs.iter().zip(places.chunks(2)) {
            let step = (filtered(place[0]) - filtered(place[1])).length();
            assert!(
                step <= 1e-3,
                "map of Probe {probe:?}, {side} texels, steps by {step} from {} to {}",
                pair[0],
                pair[1]
            );
        }
    }
}

/// A hit's normal is the unit normal its Mesh's winding faces, as the inverse
/// transpose of the Instance's rotation-scale turns it, a mirrored one's
/// included; of an Instance flattened along an axis, which has no inverse, it
/// is the plane's. On a triangle with no area, and in an Instance scaled to a
/// line or to a point, it is zero, or, where the edges' products round, no
/// longer than a unit vector.
#[test]
fn a_hits_normal_is_a_unit_vector_and_finite_where_its_triangle_spans_no_area() {
    let Some(context) = gpu_context() else {
        return;
    };
    let (x, y, z, zero) = (Vec3::X, Vec3::Y, Vec3::Z, Vec3::ZERO);
    let slope = Vec3::new(1.0, 0.0, 1.0);
    let unscaled = Mat3::IDENTITY;
    let quarter_turn = Mat3::from_rotation_z(std::f32::consts::FRAC_PI_2);
    let scaled = |x, y, z| Mat3::from_diagonal(Vec3::new(x, y, z));
    let cases = [
        (unscaled, [x, y], z),
        (unscaled, [y, x], -z),
        (unscaled, [slope, y], Vec3::new(-1.0, 0.0, 1.0).normalize()),
        (scaled(1e-6, 1e-6, 1e-6), [x, y], z),
        (scaled(1e4, 1e4, 1e4), [x * 1e3, y], z),
        (quarter_turn, [x, z], x),
        (
            scaled(3.0, 1.0, 1.0),
            [slope, y],
            Vec3::new(-1.0, 0.0, 3.0).normalize(),
        ),
        (scaled(-1.0, 1.0, 1.0), [x, y], z),
        (scaled(1.0, 1.0, -1.0), [x, y], -z),
        (scaled(1.0, 1.0, 0.0), [slope, y], z),
        (scaled(1.0, 0.0, 0.0), [x, y], zero),
        (scaled(0.0, 0.0, 0.0), [x, y], zero),
        (unscaled, [x, x], zero),
        (unscaled, [zero, y], zero),
    ];
    let normals = |placed_edges: &[(Mat3, [Vec3; 2])]| -> Vec<Vec3> {
        let inputs: Vec<[[f32; 4]; 5]> = placed_edges
            .iter()
            .map(|&(rotation_scale, [first_edge, second_edge])| {
                let [x_axis, y_axis, z_axis] = rotation_scale.to_cols_array_2d().map(Vec3::from);
                [x_axis, y_axis, z_axis, first_edge, second_edge]
                    .map(|vector| vector.extend(0.0).into())
            })
            .collect();
        let results = evaluate_cases::<5>(
            &context,
            "vec4<f32>(hit_normal(mat3x3<f32>(inputs[0].xyz, inputs[1].xyz, inputs[2].xyz), inputs[3].xyz, inputs[4].xyz), 0.0)",
            &inputs,
            &[],
        );
        let normal = |[x, y, z, _]: [f32; 4]| Vec3::new(x, y, z);
        results.into_iter().map(normal).collect()
    };
    let placed_edges = cases.map(|(rotation_scale, edges, _)| (rotation_scale, edges));
    for ((rotation_scale, edges, expected), actual) in cases.into_iter().zip(normals(&placed_edges))
    {
        // WGSL floor about 2.1e-7: every case's placed edges and cross product
        // are exact, which leaves `inverseSqrt`'s 2 ULP and a product, on the
        // slope's 0.9487, and glam's f32 normalize of the expectation adds
        // about 1e-7.
        assert!(
            (actual - expected).abs().max_element() <= TOLERANCE,
            "{rotation_scale:?} of {edges:?}: {actual:?}, expected {expected:?}"
        );
    }

    let skew = Vec3::new(0.1, 0.7, -0.3);
    let rounded = [
        (unscaled, [skew, skew * 3.0]),
        (unscaled, [skew * 1e6, skew * -0.7e6]),
        (scaled(0.3, 0.0, 0.0), [skew, slope]),
    ];
    for ((rotation_scale, edges), actual) in rounded.into_iter().zip(normals(&rounded)) {
        // WGSL floor about 9u over 1, 5.4e-7: a normalized vector's length is
        // off by the dot's γ₃, `inverseSqrt`'s 2 ULP, the products and glam's
        // f32 length; one the floor on its squared length holds is shorter.
        assert!(
            actual.length() <= 1.0 + TOLERANCE,
            "{rotation_scale:?} of {edges:?}: {actual:?}"
        );
    }
}

/// The Probes are read along a hit's normal, and where its triangle spans no
/// area, so its normal is zero or short, against its ray.
#[test]
fn the_probes_are_read_along_a_hits_normal_or_against_its_ray_without_one() {
    let Some(context) = gpu_context() else {
        return;
    };
    let direction = Vec3::new(0.6, -0.8, 0.0);
    let slope = Vec3::new(0.0, 0.6, 0.8);
    let cases = [
        (slope, slope),
        (-slope, -slope),
        (Vec3::ZERO, -direction),
        (slope * 1e-20, -direction),
    ];
    let inputs =
        cases.map(|(normal, _)| [normal, direction].map(|vector| vector.extend(0.0).into()));
    let results = evaluate_cases::<2>(
        &context,
        "vec4<f32>(lookup_normal(inputs[0].xyz, inputs[1].xyz), 0.0)",
        &inputs,
        &[],
    );
    for ((normal, expected), [x, y, z, _]) in cases.into_iter().zip(results) {
        // WGSL floor 0: a `select` of an input or its negation, on a squared
        // length of about 1, 0 or 1e-40, far from the 0.5 it is held to.
        assert_eq!(Vec3::new(x, y, z), expected, "normal {normal}");
    }
}

/// A Probe's visibility of a point t from it is Chebyshev's one-tailed bound
/// on the depth moments it holds toward the point (Lauritzen 2007, Example
/// 8-1 [ref:lauritzen-2007-vsm-chebyshev]): 1 up to the mean μ, σ² / (σ² +
/// (t − μ)²) past it, σ² = E(x²) − μ² held at 0 where fp16 leaves it negative.
#[test]
fn a_probes_visibility_is_chebyshevs_one_tailed_bound_on_its_depth_moments() {
    let Some(context) = gpu_context() else {
        return;
    };
    let moment_sets = [[1.0, 1.25], [0.5, 0.5], [1.0, 1.0], [1.0, 0.99], [0.0, 0.0]];
    let inputs: Vec<[f32; 4]> = moment_sets
        .iter()
        .flat_map(|&[mean, mean_square]| {
            (0..=32).map(move |step| [step as f32 / 8.0, mean, mean_square, 0.0])
        })
        .collect();
    let results = evaluate(
        &context,
        "vec4<f32>(probe_visibility(input.x, input.yz))",
        &inputs,
    );

    for (input, result) in inputs.iter().zip(results) {
        let [distance, mean, mean_square] = [input[0], input[1], input[2]].map(f64::from);
        let variance = (mean_square - mean * mean).max(0.0);
        let gap = distance - mean;
        let expected = if gap <= 0.0 {
            1.0
        } else {
            variance / (variance + gap * gap)
        };
        let case = format_args!("at {distance} m, depth moments {mean}, {mean_square}");
        // WGSL floor 1.5e-7: the variances, gaps and squares are exact, a
        // negative variance held at 0, which leaves one 2.5 ULP division of a
        // result at most 1.
        assert_close(result[0], expected, TOLERANCE.into(), case);
    }
}

/// A blend's cases, each Probe's field holding `irradiance`: a sample point's
/// place in its cage, at its corners, centre and between; the surface's
/// normal, along axes, a diagonal and an oblique one; and each Probe's depth
/// moments toward the point, two to a test vector, that all eight see it,
/// none does, every other one does, or every other one is disabled and the
/// rest see it.
fn blend_cases(irradiance: [f32; 3]) -> Vec<[[f32; 4]; 7]> {
    let places = [
        [0.0; 3],
        [0.5; 3],
        [0.25, 0.75, 0.1],
        [1.0; 3],
        [0.9, 0.05, 0.6],
    ];
    let oblique = glam::vec3(0.3, -0.8, 0.52).normalize();
    let normals = [
        glam::Vec3::Y,
        glam::Vec3::NEG_Y,
        glam::Vec3::ONE.normalize(),
        glam::Vec3::NEG_X,
        oblique,
    ];
    let moment_pairs = [
        [2.0, 4.1, 2.0, 4.1],
        [0.05, 0.0025, 0.05, 0.0025],
        [2.0, 4.1, 0.3, 0.1],
        [2.0, 4.1, -1.0, 0.0],
    ];
    let [red, green, blue] = irradiance;
    let mut cases = Vec::new();
    for [x, y, z] in places {
        for normal in normals {
            for pair in moment_pairs {
                let normal = normal.extend(0.0).to_array();
                cases.push([
                    [x, y, z, 0.0],
                    normal,
                    pair,
                    pair,
                    pair,
                    pair,
                    [red, green, blue, 0.0],
                ]);
            }
        }
    }
    cases
}

const SHARES: [f32; 8] = [1.0, 0.75, 0.25, 0.0, 1.0, 0.5, 0.0, 1.0];

/// What `probe_blend` gives each of `cases` from each Probe's `irradiance`,
/// WGSL that may read the case's test vectors, each Probe `moved` off its
/// grid point.
fn blend(
    context: &GpuContext,
    cases: &[[[f32; 4]; 7]],
    shares: [f32; 8],
    irradiance: [&str; 8],
    moved: [[f32; 3]; 8],
) -> Vec<[f32; 4]> {
    let moments = "array<vec2<f32>, 8>(inputs[2].xy, inputs[2].zw, inputs[3].xy, inputs[3].zw, \
                   inputs[4].xy, inputs[4].zw, inputs[5].xy, inputs[5].zw)";
    let moved = moved.map(|[x, y, z]| format!("vec3<f32>({x:?}, {y:?}, {z:?})"));
    let expression = format!(
        "vec4<f32>(probe_blend(inputs[0].xyz, inputs[1].xyz, {moments}, array<f32, 8>({}), array<vec3<f32>, 8>({}), array<vec3<f32>, 8>({})), 0.0)",
        shares.map(|share| format!("{share:?}")).join(", "),
        irradiance.join(", "),
        moved.join(", ")
    );
    evaluate_cases(context, &expression, cases, &[])
}

/// Where `a_cages_weights_are_snowdrops_over_their_sum_and_sum_to_one` moves
/// each Probe of its second cage, within the optimizer's half spacing.
const MOVED: [[f32; 3]; 8] = [
    [0.3, 0.1, -0.2],
    [0.0; 3],
    [-0.45, 0.25, 0.4],
    [0.1, -0.49, 0.0],
    [0.0, 0.0, 0.35],
    [-0.2, -0.2, -0.2],
    [0.49, 0.49, 0.49],
    [0.0, 0.3, -0.1],
];

/// Snowdrop's weight of a Probe of a cage (Kuenlin 2024, Volume Sampling
/// [ref:kuenlin-2024-snowdrop-probe-sampling]), at `corner` of the cage,
/// `moved` off it, from a sample point `from_first` from the cage's first
/// grid point, in spacings, on a surface of normal `normal`, the Probe holding
/// depth moments `moments` toward the point: its trilinear weight about its
/// grid point, plus 1e-5, times the square of a wrap of its height over the
/// surface's plane, in spacings, times its visibility, Chebyshev's bound cubed
/// as DDGI's code does (Majercik et al. 2019
/// [ref:majercik-2019-ddgi-chebyshev-contrast]), held at 1e-6 or more and
/// crushed below 0.2 to w³ / 0.2²; the height and the bound's distance are the
/// moved Probe's, as NVIDIA's SDK takes them
/// [ref:nvidia-rtxgi-f33e496-relocated-probe-sampling].
/// A disabled Probe's is none.
fn reference_probe_weight(
    corner: [f64; 3],
    moved: [f64; 3],
    from_first: glam::DVec3,
    normal: glam::DVec3,
    [mean, mean_square]: [f64; 2],
) -> f64 {
    if mean < 0.0 {
        return 0.0;
    }
    let to_grid_point = glam::DVec3::from_array(corner) - from_first;
    let to_probe = to_grid_point + glam::DVec3::from_array(moved);
    let axis_weights = glam::DVec3::ONE - to_grid_point.abs();
    let trilinear = axis_weights.element_product().clamp(0.0, 1.0) + 1e-5;
    let wrap = ((to_probe.dot(normal) + 1.0) / 2.0).clamp(0.0, 1.0);
    let distance = to_probe.length();
    let variance = (mean_square - mean * mean).max(0.0);
    let visibility = if distance <= mean {
        1.0
    } else {
        (variance / (variance + (distance - mean).powi(2))).powi(3)
    };
    let seen = (wrap * wrap * visibility).max(1e-6);
    let crushed = if seen < 0.2 {
        seen.powi(3) / 0.04
    } else {
        seen
    };
    crushed * trilinear
}

/// Each Probe of a cage takes Snowdrop's weight times its share over the
/// eight's sum, so the weights sum to one wherever the point lies, whatever
/// its normal and whether or not any Probe sees it, in a cage of Probes on
/// their grid points and in one the optimizer moved. Each weight is read as the
/// blend of a field lit at that Probe alone. The weights land within 1e-6 of
/// their f64 reference, and their sum as near one.
#[test]
fn a_cages_weights_are_snowdrops_over_their_sum_and_sum_to_one() {
    let Some(context) = gpu_context() else {
        return;
    };
    let cases = blend_cases([0.0; 3]);
    for moved in [[[0.0; 3]; 8], MOVED] {
        cage_weights_match_their_reference(&context, &cases, moved);
    }
}

fn cage_weights_match_their_reference(
    context: &GpuContext,
    cases: &[[[f32; 4]; 7]],
    moved: [[f32; 3]; 8],
) {
    let weights_by_probe: Vec<Vec<[f32; 4]>> = (0..8)
        .map(|lit_probe| {
            let lit = |probe| {
                if probe == lit_probe {
                    "vec3<f32>(1.0, 0.0, 0.0)"
                } else {
                    "vec3<f32>(0.0)"
                }
            };
            let field = std::array::from_fn(lit);
            blend(context, cases, SHARES, field, moved)
        })
        .collect();

    for (index, case) in cases.iter().enumerate() {
        let [place, normal] = [case[0], case[1]].map(|vector| glam::Vec4::from(vector).truncate());
        let references: Vec<f64> = (0..8)
            .map(|probe| {
                let corner = [probe & 1, (probe >> 1) & 1, probe >> 2].map(|bit| bit as f64);
                let pair = case[2 + probe / 2];
                let moments = [pair[probe % 2 * 2], pair[probe % 2 * 2 + 1]].map(f64::from);
                let probe_moved = moved[probe].map(f64::from);
                f64::from(SHARES[probe])
                    * reference_probe_weight(
                        corner,
                        probe_moved,
                        place.as_dvec3(),
                        normal.as_dvec3(),
                        moments,
                    )
            })
            .collect();
        let reference_sum: f64 = references.iter().sum();
        // WGSL floors, by a linear worst case: a weight's, about 90u relative
        // near the crush, where what it has seen carries about 27u, the
        // bound's cube included, and is cubed, so up to 2.7e-6 on a weight
        // near a half, over this, and 20u to 30u away from it, 9e-7 on such a
        // weight; the sum's, the eight's γ₇ and a 2.5 ULP division, about 12u,
        // 7.2e-7.
        let mut sum = 0.0;
        for (probe, reference) in references.iter().enumerate() {
            let weight = weights_by_probe[probe][index][0];
            let case = format_args!(
                "Probe {probe}, moved {:?}, at {place}, normal {normal}, case {index}",
                moved[probe]
            );
            assert_close(weight, reference / reference_sum, 1e-6, case);
            sum += f64::from(weight);
        }
        let case = format_args!("the weights' sum at {place}, normal {normal}, case {index}");
        assert_close(sum as f32, 1.0, 1e-6, case);
    }
}

/// A field whose Probes all hold one irradiance returns it at any point and
/// normal, whichever Probes see the point: of a few lux, of the sky's
/// 10,000 lx as a Probe stores it, and up to fp16's largest. On the M4 Pro
/// each returns exactly.
#[test]
fn a_uniform_field_of_probes_returns_its_irradiance_at_any_point_and_normal() {
    let Some(context) = gpu_context() else {
        return;
    };
    // WGSL floor about 20u, 1.2e-6 (2.1e-6 under round toward zero): γ₈ of the
    // weighted sum, γ₇ of the weights' and a 2.5 ULP division.
    for value in [[1.0, 0.5, 0.25], [625.0; 3], [4096.0, 1e-3, 65504.0]] {
        let results = blend(
            &context,
            &blend_cases(value),
            SHARES,
            ["inputs[6].xyz"; 8],
            [[0.0; 3]; 8],
        );
        for (index, result) in results.iter().enumerate() {
            for (channel, expected) in value.map(f64::from).into_iter().enumerate() {
                let case = format_args!("case {index}, channel {channel} of {value:?}");
                assert_close(
                    result[channel],
                    expected,
                    RELATIVE_TOLERANCE * expected,
                    case,
                );
            }
        }
    }
}

/// A cage whose eight Probes are disabled lights nothing, whatever they hold.
#[test]
fn a_cage_of_disabled_probes_lights_nothing() {
    let Some(context) = gpu_context() else {
        return;
    };
    let mut cases = blend_cases([65504.0; 3]);
    for case in &mut cases {
        case[2..6].fill([-1.0, 0.0, -1.0, 0.0]);
    }
    let results = blend(
        &context,
        &cases,
        [1.0; 8],
        ["inputs[6].xyz"; 8],
        [[0.0; 3]; 8],
    );
    // WGSL floor 0: every weight is a `select` of 0, and 0 over 1e-30 is 0.
    assert_eq!(results, vec![[0.0; 4]; cases.len()]);
}

/// A wall over a table, lit by the Probe above the table and not by the dark
/// one under it, keeps its light within 1% wherever the moments of the one
/// under it, whose rays hit the table's underside and the wall past its back
/// edge, spread from 0.08 to 0.13 spacings about a mean of 0.34 to 0.37, the
/// range `house`'s Probe under room A's table holds toward the wall above it.
#[test]
fn an_occluded_probe_barely_moves_the_light_of_a_point_it_cannot_see() {
    let Some(context) = gpu_context() else {
        return;
    };
    let (under_table, over_table) = ([0.27; 3], [1.0; 3]);
    let place = [0.09, 0.43, 0.30, 0.0];
    let normal = [0.0, 0.0, -1.0, 0.0];
    let over_table_moments = [0.79, 0.79 * 0.79 + 0.1 * 0.1];
    let mut cases = Vec::new();
    for mean in [0.34f32, 0.355, 0.37] {
        for spread in [0.08f32, 0.1, 0.13] {
            let under_table_moments = [mean, mean * mean + spread * spread];
            cases.push([
                place,
                normal,
                [under_table_moments[0], under_table_moments[1], 0.0, 0.0],
                [over_table_moments[0], over_table_moments[1], 0.0, 0.0],
                [0.0; 4],
                [0.0; 4],
                [0.0; 4],
            ]);
        }
    }
    let shares = [1.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0];
    let colour = |[red, green, blue]: [f32; 3]| format!("vec3<f32>({red:?}, {green:?}, {blue:?})");
    let irradiance: [String; 8] = std::array::from_fn(|probe| match probe {
        0 => colour(under_table),
        2 => colour(over_table),
        _ => colour([0.0; 3]),
    });
    let results = blend(
        &context,
        &cases,
        shares,
        irradiance.each_ref().map(String::as_str),
        [[0.0; 3]; 8],
    );

    let reds: Vec<f32> = results.iter().map(|result| result[0]).collect();
    let [darkest, brightest] =
        [f32::min, f32::max].map(|pick| reds.iter().copied().reduce(pick).unwrap());
    assert!(
        brightest / darkest - 1.0 < 0.01,
        "the wall's light runs from {darkest} to {brightest}: {reds:?}"
    );
    for (case, red) in cases.iter().zip(&reds) {
        let from_first = glam::Vec4::from(case[0]).truncate().as_dvec3();
        let normal = glam::Vec4::from(case[1]).truncate().as_dvec3();
        let [under_weight, over_weight] = [([0.0, 0.0, 0.0], case[2]), ([0.0, 1.0, 0.0], case[3])]
            .map(|(corner, pair)| {
                reference_probe_weight(
                    corner,
                    [0.0; 3],
                    from_first,
                    normal,
                    [pair[0], pair[1]].map(f64::from),
                )
            });
        let expected = (under_weight * f64::from(under_table[0])
            + over_weight * f64::from(over_table[0]))
            / (under_weight + over_weight);
        // WGSL floor about 20u, as a uniform field's: the weights' own errors
        // move the light only by the dark Probe's share of it, under 1e-3.
        assert_close(
            *red,
            expected,
            RELATIVE_TOLERANCE * expected,
            format_args!("moments {:?}", case[2]),
        );
    }
}

/// Over a quarter of its sampled rays on back faces disable a Probe, whatever
/// its state: the share Majercik et al. 2021 take for being inside geometry
/// [ref:majercik-2021-ddgi-back-face-share] and their "off" of a Probe that
/// stays there [ref:majercik-2021-ddgi-probe-off-state]. Its updates replace
/// what it holds through the first that sampled its 128 rays; until then one
/// that sampled fewer leaves its state.
#[test]
fn a_probes_state_follows_its_sampled_rays_and_their_share_on_back_faces() {
    let Some(context) = gpu_context() else {
        return;
    };
    let cases = [
        ("PROBE_EMPTY", 128, 32, "PROBE_FILLING"),
        ("PROBE_EMPTY", 127, 31, "PROBE_EMPTY"),
        ("PROBE_FILLING", 128, 0, "PROBE_FILLED"),
        ("PROBE_FILLED", 100, 25, "PROBE_FILLED"),
        ("PROBE_FILLED", 100, 26, "PROBE_DISABLED"),
        ("PROBE_DISABLED", 128, 32, "PROBE_FILLING"),
        ("PROBE_DISABLED", 100, 0, "PROBE_DISABLED"),
        ("PROBE_DISABLED", 0, 0, "PROBE_DISABLED"),
    ];
    for (state, sampled, back_faces, after) in cases {
        let call = format!("probe_state_after({state}, {sampled}u, {back_faces}u)");
        let matches = format!("vec4<f32>(f32({call} == {after}))");
        let results = evaluate(&context, &matches, &[[0.0; 4]]);
        // WGSL floor 0: integer arithmetic.
        assert_eq!(results[0][0], 1.0, "{call} is not {after}");
    }
}

/// A Probe outside its Cascade's filled box is empty, with no iteration and no
/// offset, whatever its storage holds; one inside is as its word says.
#[test]
fn a_probe_outside_the_filled_box_is_empty_and_unmoved_whatever_its_word_says() {
    let Some(context) = gpu_context() else {
        return;
    };
    let cases = [
        [4.0, 2.0, 5.0, 1.0],
        [9.0, 8.0, 11.0, 1.0],
        [3.0, 2.0, 5.0, 0.0],
        [4.0, 1.0, 5.0, 0.0],
        [4.0, 2.0, 4.0, 0.0],
        [10.0, 8.0, 11.0, 0.0],
        [9.0, 9.0, 11.0, 0.0],
        [9.0, 8.0, 12.0, 0.0],
    ];
    // Disabled, after five iterations, moved along each axis.
    let word = "0xfffffff7u";
    let read = format!(
        "probe_word_if_filled({word}, vec3<u32>(input.xyz), vec3<u32>(4u, 2u, 5u), vec3<u32>(10u, 9u, 12u))"
    );
    let matches = format!("vec4<f32>(f32({read} == select(0u, {word}, input.w == 1.0)))");
    let results = evaluate(&context, &matches, &cases);
    for (case, result) in cases.iter().zip(results) {
        // WGSL floor 0: integer arithmetic.
        assert_eq!(result[0], 1.0, "{case:?}");
    }
}

/// One iteration of DDGI 2021's optimizer (Majercik et al. 2021, Listing 4
/// [ref:majercik-2021-ddgi-probe-relocation-listing]), from an offset in spacings: past
/// a quarter of its sampled rays on back faces a Probe crosses the closest, by
/// the largest of 1.99 to 1.01 times its distance, in hundredths, but no less
/// than 0.15 spacings, half the front-face gate, as RTXGI crosses
/// [ref:nvidia-rtxgi-f33e496-relocation-crossing], that keeps it within half a
/// spacing on every axis, or stays; else, with a front face
/// nearer than 0.3 spacings, as RTXGI gates the step
/// [ref:nvidia-rtxgi-f33e496-relocation-front-face-gate], it steps toward the
/// farthest front face by 0.2 spacings or that face's distance if nearer,
/// unless the two lie within 60° or the step would leave that half spacing.
#[test]
fn one_iteration_moves_a_probe_out_of_geometry_and_off_a_close_front_face() {
    let Some(context) = gpu_context() else {
        return;
    };
    let none = ([0.0; 3], 1e30);
    let (up, down) = (([0.0, 1.0, 0.0], 0.1), ([0.0, -1.0, 0.0], 0.1));
    let (x_close, x_near) = (([1.0, 0.0, 0.0], 0.15), ([1.0, 0.0, 0.0], 0.3));
    let x_far = ([1.0, 0.0, 0.0], 3.0);
    let cases = [
        (
            "inside",
            [0.0; 3],
            40,
            [down, none, none],
            [0.0, -0.199, 0.0],
        ),
        (
            "on the face",
            [0.0; 3],
            40,
            [([1.0, 0.0, 0.0], 0.001), none, none],
            [0.15, 0.0, 0.0],
        ),
        (
            "inside, to the limit",
            [0.1, 0.0, 0.0],
            40,
            [x_near, none, none],
            [0.499, 0.0, 0.0],
        ),
        (
            "inside, short of the face",
            [0.0; 3],
            40,
            [([1.0, 0.0, 0.0], 0.4999), none, none],
            [0.0; 3],
        ),
        (
            "inside, past the limit",
            [0.45, 0.0, 0.0],
            40,
            [x_near, none, none],
            [0.45, 0.0, 0.0],
        ),
        (
            "beside one surface",
            [0.0; 3],
            0,
            [none, down, ([0.6, -0.8, 0.0], 2.0)],
            [0.0; 3],
        ),
        (
            "between two",
            [0.0; 3],
            32,
            [up, up, x_far],
            [0.2, 0.0, 0.0],
        ),
        (
            "between two close",
            [0.0, 0.1, 0.0],
            0,
            [none, up, x_close],
            [0.15, 0.1, 0.0],
        ),
        (
            "past the gate",
            [0.0; 3],
            0,
            [none, ([0.0, 1.0, 0.0], 0.35), x_far],
            [0.0; 3],
        ),
        (
            "at the limit",
            [0.4, 0.0, 0.0],
            0,
            [none, up, x_far],
            [0.4, 0.0, 0.0],
        ),
        (
            "in open space",
            [0.0; 3],
            0,
            [none, none, ([0.0; 3], 0.0)],
            [0.0; 3],
        ),
    ];
    for (name, [x, y, z], back_faces, faces, expected) in cases {
        let [closest_back, closest_front, farthest_front] = faces.map(|([x, y, z], distance)| {
            format!("ProbeFace(vec3<f32>({x:?}, {y:?}, {z:?}), {distance:?})")
        });
        let call = format!(
            "vec4<f32>(relocated_offset(vec3<f32>({x:?}, {y:?}, {z:?}), 128u, {back_faces}u, {closest_back}, {closest_front}, {farthest_front}), 0.0)"
        );
        let result = evaluate(&context, &call, &[[0.0; 4]])[0];
        for axis in 0..3 {
            // WGSL floor: one multiply-add of offsets under a spacing, a few
            // 2^-24 of a half; the hundredths' scale rounds once more.
            assert_close(
                result[axis],
                expected[axis],
                1e-6,
                format_args!("{name}, axis {axis}"),
            );
        }
    }
}

/// A Probe's word holds its state, the optimizer's iterations and its offset
/// to the nearest 256th of a spacing, either side of its grid point.
#[test]
fn a_probes_word_holds_its_state_iterations_and_offset() {
    let Some(context) = gpu_context() else {
        return;
    };
    let cases = [
        (
            "PROBE_DISABLED",
            5,
            [-127.0 / 256.0, 0.25, 127.0 / 256.0],
            [-127.0 / 256.0, 0.25, 127.0 / 256.0],
        ),
        (
            "PROBE_FILLED",
            1,
            [0.1, -0.1, 0.0],
            [26.0 / 256.0, -26.0 / 256.0, 0.0],
        ),
        ("PROBE_EMPTY", 0, [0.0; 3], [0.0; 3]),
    ];
    for (state, iterations, [x, y, z], expected) in cases {
        let word = format!("probe_word({state}, {iterations}u, vec3<f32>({x:?}, {y:?}, {z:?}))");
        let held = format!(
            "vec4<f32>(probe_moved_by({word}), f32(probe_state_of({word}) == {state} && probe_iterations_of({word}) == {iterations}u))"
        );
        let result = evaluate(&context, &held, &[[0.0; 4]])[0];
        // WGSL floor 0: 256ths of a spacing and integers are exact in f32.
        assert_eq!(
            result,
            [expected[0], expected[1], expected[2], 1.0],
            "{word}"
        );
    }
}

/// A point belongs to the Interior volume whose box holds it, faces, edges and
/// corners included, and where two volumes hold it, on the face they share, to
/// the one of lower identity, whichever box comes first; outside every box it
/// belongs to none. A turned box holds what its own axes do. The boxes stand
/// about a point of the camera's.
#[test]
fn a_point_belongs_to_the_volume_whose_box_holds_it() {
    let Some(context) = gpu_context() else {
        return;
    };
    let interior_box = |axes: Mat3, identity: u32, centre_x: f32| {
        let [x, y, z] = axes
            .to_cols_array_2d()
            .map(|[x, y, z]| format!("vec3<f32>({x:?}, {y:?}, {z:?})"));
        format!(
            "InteriorBox(mat3x3<f32>({x}, {y}, {z}), vec3<f32>({centre_x:?}, 2.0, 20.0), {identity}u)"
        )
    };
    // Half as wide as (2, 1, 3) m, sharing a face, and one an eighth of a turn about Y, half as wide as
    // (0.5, 4, 0.5) m.
    let upright = Mat3::from_diagonal(glam::vec3(0.5, 1.0, 1.0 / 3.0));
    let turned = Mat3::from_diagonal(glam::vec3(2.0, 0.25, 2.0))
        * Mat3::from_rotation_y(-std::f32::consts::FRAC_PI_4);
    let boxes = [
        interior_box(upright, 7, 10.0),
        interior_box(upright, 3, 14.0),
        interior_box(turned, 5, 24.0),
    ];
    // From the first box's centre.
    let cases = [
        ("the first box's middle", [0.0, 0.0, 0.0], 7),
        ("inside the first", [1.0, -0.5, -2.9], 7),
        ("past its top", [0.0, 1.001, 0.0], 0),
        ("on its top", [0.0, 1.0, 0.0], 7),
        ("at its corner", [-2.0, -1.0, 3.0], 7),
        ("on the face it shares", [2.0, 0.5, 1.0], 3),
        ("inside the second", [5.0, 0.0, 0.0], 3),
        ("near the turned box's corner", [14.706, 0.0, 0.0], 5),
        ("beside the turned box", [14.45, 0.0, 0.45], 0),
        ("outside every box", [-30.0, 60.0, 5.0], 0),
    ];
    let inputs = cases.map(|(_, [x, y, z], _)| [x, y, z, 0.0]);
    let belonging = |order: [usize; 3]| {
        let point = "input.xyz + vec3<f32>(10.0, 2.0, 20.0)";
        let with = |belonging: String, index: usize| {
            let interior_box = &boxes[index];
            format!("belonging_with({belonging}, {interior_box}, {point})")
        };
        order.into_iter().fold("NO_INTERIOR".to_string(), with)
    };
    let (forward, backward) = (belonging([0, 1, 2]), belonging([2, 1, 0]));
    let expression = format!("vec4<f32>(f32({forward}), f32({backward}), 0.0, 0.0)");
    let results = evaluate(&context, &expression, &inputs);
    for ((place, _, identity), [forward, backward, ..]) in cases.into_iter().zip(results) {
        // WGSL floor 0 at the cases on a face: their offsets and the upright
        // boxes' axes are dyadic but for a third, and 3 × f32(1/3) rounds to 1
        // to nearest and toward zero; the turned box's cases lie 1.6e-3 or
        // more from a face.
        assert_eq!([forward, backward], [identity as f32; 2], "{place}");
    }
}

/// 5/32 is 1 − smoothstep(−1, 1, 1/2).
#[test]
fn a_point_near_an_opening_takes_a_share_of_the_probes_past_it() {
    let Some(context) = gpu_context() else {
        return;
    };
    let turn = Mat3::from_rotation_y(std::f32::consts::FRAC_PI_4);
    let [x, y, z] = (turn.transpose() * 2.0)
        .to_cols_array_2d()
        .map(|[x, y, z]| format!("vec3<f32>({x:?}, {y:?}, {z:?})"));
    let opening = format!(
        "InteriorOpeningData(mat3x3<f32>({x}, {y}, {z}), vec3<f32>(3.0, 1.0, -7.0), 4u, vec2<f32>(2.0, 4.0), 0u, 25.0)"
    );
    let on_the_rectangle = glam::vec3(0.9, -1.5, 0.0);
    let past_its_side = |metres: f32| glam::vec3(1.0 + metres, -1.5, 0.0);
    let across = |metres: f32| on_the_rectangle + glam::vec3(0.0, 0.0, metres);
    // From the opening's centre, in its axes; the point's belonging; what it takes of the other's.
    let cases = [
        (across(0.0), 4, 0.5),
        (across(0.0), 0, 0.5),
        (across(0.25), 0, 5.0 / 32.0),
        (across(-0.25), 4, 5.0 / 32.0),
        (across(0.5), 0, 0.0),
        (across(-0.7), 4, 0.0),
        (past_its_side(0.0625), 4, 5.0 / 32.0),
        (past_its_side(0.125), 4, 0.0),
        (across(0.0), 9, 0.0),
    ];
    for (place, belonging, share) in cases {
        let point = turn * place + glam::vec3(3.0, 1.0, -7.0);
        let start = format!("BelongingBlend({belonging}u, {belonging}u, 0.0)");
        let blend = format!("blend_at_opening({start}, {opening}, input.xyz)");
        let other = if belonging == 4 { 0 } else { 4 };
        let [own, beyond, third] =
            [belonging, other, 17].map(|held| format!("belonging_share({blend}, {held}u)"));
        let expression = format!("vec4<f32>({own}, {beyond}, {third}, 0.0)");
        let results = evaluate(&context, &expression, &[point.extend(0.0).to_array()]);
        let case = format_args!("{place} of belonging {belonging}");
        // WGSL floor about 2.3e-6, past the rectangle's side: the point's f32
        // place near 7 m, 2.4e-7 a component, through the turned product,
        // times the edge's steepness of 4 and 1 − smoothstep's slope of 0.5625
        // there; about 6e-7 across the rectangle. The third share is a
        // `select` of 0.
        assert_close(results[0][0], 1.0 - share, 1e-5, case);
        assert_close(results[0][1], share, 1e-5, case);
        assert_eq!(results[0][2], 0.0, "{case}");
    }
}

/// Each corner in turn holds the one Probe of the point's belonging, the opposite one that of
/// the belonging past its Opening, and the rest a third's.
#[test]
fn a_cage_has_the_shares_of_the_belongings_its_usable_probes_are_of() {
    let Some(context) = gpu_context() else {
        return;
    };
    let cases = [
        (4, 0, 0.5, [1.0, 0.5, 0.5, 0.0]),
        (0, 4, 0.5, [1.0, 0.5, 0.5, 0.0]),
        (4, 0, 0.25, [1.0, 0.75, 0.25, 0.0]),
        (4, 4, 0.0, [1.0, 1.0, 1.0, 0.0]),
    ];
    for (corner, (own, beyond, beyond_share, expected)) in
        (0..8).flat_map(|corner| cases.map(|case| (corner, case)))
    {
        let mut held = [17; 8];
        (held[corner], held[7 - corner]) = (own, beyond);
        let held = held.map(|held| format!("{held}u")).join(", ");
        let share = |own_depth: f32, beyond_depth: f32| {
            let mut depths = [1.0; 8];
            (depths[corner], depths[7 - corner]) = (own_depth, beyond_depth);
            let moments = depths
                .map(|depth| format!("vec2<f32>({depth:?}, 1.0)"))
                .join(", ");
            format!(
                "usable_share(BelongingBlend({own}u, {beyond}u, {beyond_share:?}), \
                 array<u32, 8>({held}), array<vec2<f32>, 8>({moments}))"
            )
        };
        let [both, own_alone, beyond_alone, neither] =
            [(1.0, 1.0), (1.0, -1.0), (-1.0, 1.0), (-1.0, -1.0)]
                .map(|(own_depth, beyond_depth)| share(own_depth, beyond_depth));
        let expression = format!("vec4<f32>({both}, {own_alone}, {beyond_alone}, {neither})");
        let results = evaluate(&context, &expression, &[[0.0; 4]]);
        // WGSL floor 0: 0.5, 0.25, 0.75 and their sums are exact.
        assert_eq!(
            results[0], expected,
            "corner {corner}, {own} beside {beyond}"
        );
    }
}

#[test]
fn a_point_blends_at_the_nearest_opening() {
    let Some(context) = gpu_context() else {
        return;
    };
    let opening = |centre_z: f32, beyond: u32| {
        format!(
            "InteriorOpeningData(mat3x3<f32>(vec3<f32>(1.0, 0.0, 0.0), vec3<f32>(0.0, 1.0, 0.0), \
             vec3<f32>(0.0, 0.0, 1.0)), vec3<f32>(0.0, 0.0, {centre_z:?}), 1u, vec2<f32>(1.0), {beyond}u, 25.0)"
        )
    };
    let nearest = |first: String, second: String| {
        let start = "BelongingBlend(1u, 1u, 0.0)";
        let blend = format!(
            "blend_at_opening(blend_at_opening({start}, {first}, input.xyz), {second}, input.xyz)"
        );
        let expression = format!("vec4<f32>(f32({blend}.beyond_belonging))");
        evaluate(&context, &expression, &[[0.0; 4]])[0][0]
    };
    let (near, far) = (opening(0.2, 5), opening(-0.4, 6));
    // WGSL floor 0: the two shares compared, 1 − smoothstep at 0.2 and at 0.4,
    // 0.352 and 0.216, lie far apart.
    assert_eq!(nearest(near.clone(), far.clone()), 5.0);
    assert_eq!(nearest(far, near), 5.0);
}

/// A cell of the Light grid is two spacings wide and holds its lower faces, the
/// first from half a spacing below its Cascade's lowest Probe; a Cascade's 16
/// by 8 by 16 cells follow the finer ones', by X within Y within Z.
#[test]
fn a_point_lies_in_the_cell_of_the_light_grid_that_holds_it() {
    let Some(context) = gpu_context() else {
        return;
    };
    const NONE: u32 = u32::MAX;
    // Cascade, spacing, metres from its lowest Probe, cell.
    let cases = [
        (0, 1.0, [0.0, 0.0, 0.0], 0),
        (0, 1.0, [-0.5, -0.5, -0.5], 0),
        (0, 1.0, [1.4375, 0.0, 0.0], 0),
        (0, 1.0, [1.5, 0.0, 0.0], 1),
        (0, 1.0, [0.0, 1.5, 0.0], 16),
        (0, 1.0, [0.0, 0.0, 1.5], 128),
        (0, 1.0, [31.4375, 15.4375, 31.4375], 2_047),
        (0, 1.0, [-0.5625, 4.0, 4.0], NONE),
        (0, 1.0, [4.0, -0.5625, 4.0], NONE),
        (0, 1.0, [4.0, 4.0, -0.5625], NONE),
        (0, 1.0, [31.5, 4.0, 4.0], NONE),
        (0, 1.0, [4.0, 15.5, 4.0], NONE),
        (0, 1.0, [4.0, 4.0, 31.5], NONE),
        (1, 3.0, [4.5, 0.0, 0.0], 2_048 + 1),
        (2, 8.0, [100.0, 60.0, 20.0], 2 * 2_048 + (128 + 4 * 16 + 6)),
        (3, 24.0, [-13.0, 0.0, 0.0], NONE),
        (3, 24.0, [755.0, 371.0, 755.0], 4 * 2_048 - 1),
        (3, 24.0, [756.0, 371.0, 755.0], NONE),
    ];
    for (cascade, spacing, [x, y, z], cell) in cases {
        let call = format!("light_grid_cell({cascade}u, input.xyz, {spacing:?})");
        let matches = format!("vec4<f32>(f32({call} == {cell}u))");
        let results = evaluate(&context, &matches, &[[x, y, z, 0.0]]);
        // WGSL floor 0 where the divisions, by the spacing and by 2, round
        // correctly or are taken as reciprocals, as 4.5 × f32(1/3) and 756 ×
        // f32(1/24) round to 1.5 and 31.5: the cases at 1.5, −0.5,
        // 15.5 and 31.5 m of a 1 m spacing, 4.5 m of 3, 60 m of 8 and 756 m of
        // 24 lie on a cell's face, which a division 1 ULP low, as the spec's
        // 2.5 ULP allows, moves a cell down. The rest lie 1/48 of a cell or
        // more from one.
        assert_eq!(results[0][0], 1.0, "Cascade {cascade}: ({x}, {y}, {z})");
    }
}

/// RGB9E5's 1 and its largest, 65,408, unpack from their known words, and
/// Bounce colours to what Rust packed, within half a step of each channel,
/// an emissive past the largest to it.
#[test]
fn a_bounce_colour_unpacks_to_what_rust_packed() {
    let Some(context) = gpu_context() else {
        return;
    };
    let largest = glam::Vec3::splat(65_408.0);
    let packed = |diffuse_colour: [f32; 3], emissive: [f32; 3]| {
        let mut colour = BounceColour::default();
        (colour.diffuse_colour, colour.emissive) = (diffuse_colour.into(), emissive.into());
        let emissive = colour.emissive.min(largest);
        (colour.packed(), colour.diffuse_colour, emissive)
    };
    let cases = [
        ([u32::MAX, u32::MAX], glam::Vec3::ONE, largest),
        ([2047, 0x8402_0100], glam::Vec3::X, glam::Vec3::ONE),
        ([0xffc0_0000, 0x8002_0000], glam::Vec3::Z, glam::Vec3::Y),
        packed([0.65, 0.04, 0.2], [0.0; 3]),
        packed([0.18; 3], [0.25, 0.5, 1.0]),
        packed([0.0, 1.0, 0.5], [100.0, 12_000.0, 500.0]),
        packed([1.0; 3], [511.9, 1.0, 0.0]),
        packed([1.0; 3], [1e-9, 0.0, 0.0]),
        packed([1.0; 3], [3e-5, 2e-5, 1e-5]),
        packed([1.0; 3], [100_000.0, 70_000.0, 65_000.0]),
    ];
    // Each word as two 16-bit integers, which f32 holds exactly.
    let halves = |word: u32| [(word & 0xffff) as f32, (word >> 16) as f32];
    let inputs = cases.map(|([first, second], ..)| {
        let ([first_low, first_high], [second_low, second_high]) = (halves(first), halves(second));
        [[first_low, second_low, first_high, second_high]]
    });
    let unpacked = ["diffuse_colour", "emissive"].map(|field| {
        let words = "vec2<u32>(inputs[0].xy) | (vec2<u32>(inputs[0].zw) << vec2<u32>(16u))";
        let expression = format!("vec4<f32>(unpack_bounce_colour({words}).{field}, 0.0)");
        evaluate_cases::<1>(&context, &expression, &inputs, &[])
            .into_iter()
            .map(|result| glam::Vec4::from(result).truncate())
            .collect::<Vec<_>>()
    });
    for (case, ([_, emissive_word], diffuse_colour, emissive)) in cases.into_iter().enumerate() {
        let diffuse_steps =
            (unpacked[0][case] - diffuse_colour) * glam::vec3(2047.0, 2047.0, 1023.0);
        let emissive_step = f32::exp2((emissive_word >> 27) as f32 - 24.0);
        let emissive_steps = (unpacked[1][case] - emissive) / emissive_step;
        for steps in [diffuse_steps, emissive_steps] {
            let colours = (unpacked[0][case], unpacked[1][case]);
            // WGSL floor half a step, the store's own quantising, and the 2.5
            // ULP division by 2,047 or 1,023, 3e-4 of a step; `ldexp` and the
            // integer products are exact.
            assert!(steps.abs().max_element() < 0.51, "case {case}: {colours:?}");
        }
    }
}

/// ADR 0014's precision bar: 0.25 px at 1440p and a 45° vertical field of
/// view, for a point 0.3 m from the camera, is 0.043 mm. WGSL floors of what
/// the assertions measure against the f64 reference, the chain's roundings
/// plus the two offsets' rounding to f32, 32u each per axis:
/// `camera_relative_position`, 256.6u per axis in its written order,
/// 2.65e-5 m, and 448.9u in the worst other order, (offset + local position)
/// − camera offset and the anchor term last, 4.63e-5 m, over this by the
/// u·|x| model; the cases' partial sums, none past 256 m, hold any order to
/// 320.25u per axis, 3.31e-5 m, and the written order under round toward
/// zero to 384.5u, 3.97e-5 m (over this if a GPU both reorders and rounds
/// toward zero); `point_light_position`, with no local position, 128.3u per
/// axis, 1.32e-5 m (2.0e-5 under round toward zero), and 128.6u in the worst
/// other order, 1.33e-5 m (2.0e-5).
const PRECISION_BAR: f64 = 4.3e-5;

/// Camera coordinates on each axis for the precision oracles: cell corners,
/// points either side of them, and the 100 km edge.
const PRECISION_COORDINATES: [f64; 8] = [
    -100_000.0,
    -54_321.987_654,
    -64.000_01,
    0.0,
    0.3,
    63.999_99,
    12_345.678_9,
    99_999.999,
];

/// A point 0.3 m from the camera, anywhere within 100 km of the origin, is
/// composed from its Instance's anchor and offset, the camera's, and its f32
/// position relative to the Instance; it lands within the precision bar of
/// its f64 position relative to the camera. The GPU runs one evaluation
/// order; every other order the compiler may choose is summed on the CPU.
/// The point's position relative to its pivot arrives rotated and rounded,
/// so error from rotating it, fused into the sum or not, is outside this
/// oracle (ADR 0014 measures it separately).
/// The same points composed from f32 World positions miss the bar.
#[test]
fn camera_relative_position_meets_the_precision_bar_within_100_km() {
    let Some(context) = gpu_context() else {
        return;
    };
    let mut directions = Vec::new();
    for x in [-1.0, 0.0, 1.0] {
        for y in [-1.0, 0.0, 1.0] {
            for z in [-1.0, 0.0, 1.0] {
                if [x, y, z] != [0.0; 3] {
                    directions.push(glam::DVec3::new(x, y, z).normalize());
                }
            }
        }
    }
    // Vertices up to 128 m from their pivot, the most a rotated cooked Mesh holds.
    let local_positions = [
        glam::Vec3::ZERO,
        glam::Vec3::new(100.0, -50.25, 20.125),
        glam::Vec3::new(-127.9, 3.3, 64.7),
    ];

    let mut cases = Vec::new();
    for x in PRECISION_COORDINATES {
        for y in PRECISION_COORDINATES {
            for z in PRECISION_COORDINATES {
                let camera = glam::DVec3::new(x, y, z);
                for direction in &directions {
                    for local_position in local_positions {
                        cases.push(Case::new(camera, direction * 0.3, local_position));
                    }
                }
            }
        }
    }
    let inputs: Vec<[[f32; 4]; 5]> = cases.iter().map(Case::test_vectors).collect();
    let results = evaluate_cases(
        &context,
        "vec4<f32>(camera_relative_position(vec3<i32>(inputs[0].xyz), inputs[1].xyz, \
         vec3<i32>(inputs[2].xyz), inputs[3].xyz, inputs[4].xyz), 0.0)",
        &inputs,
        &[],
    );

    let mut world_space_error: f64 = 0.0;
    for (case, result) in cases.iter().zip(results) {
        let gpu = glam::Vec3::from_slice(&result).as_dvec3();
        let error = gpu.distance(case.camera_relative);
        assert!(
            error <= PRECISION_BAR,
            "{case:?}: GPU composes {gpu}, {error} m from the f64 reference"
        );
        let error = case.worst_error_in_any_order();
        assert!(
            error <= PRECISION_BAR,
            "{case:?}: some evaluation order lands {error} m from the f64 reference"
        );
        world_space_error = world_space_error.max(case.world_space_error());
    }
    assert!(
        world_space_error > PRECISION_BAR,
        "f32 World positions met the bar ({world_space_error} m), so the oracle cannot fail"
    );
}

/// A point light 0.3 m from the camera, anywhere within 100 km of the
/// origin, lands within the precision bar of its f64 position relative to
/// the camera, composed from its own anchor and offset and the camera's.
/// Each case places the light as an Instance's pivot with no local
/// position. Its range and intensity hold values no position holds, so a
/// field read in place of another moves the light.
#[test]
fn point_light_position_meets_the_precision_bar_within_100_km() {
    let Some(context) = gpu_context() else {
        return;
    };
    let mut cases = Vec::new();
    for x in PRECISION_COORDINATES {
        for y in PRECISION_COORDINATES {
            for z in PRECISION_COORDINATES {
                let camera = glam::DVec3::new(x, y, z);
                for direction in [glam::DVec3::X, glam::DVec3::NEG_Y, glam::DVec3::ONE] {
                    cases.push(Case::new(
                        camera,
                        direction.normalize() * 0.3,
                        glam::Vec3::ZERO,
                    ));
                }
            }
        }
    }
    let inputs: Vec<[[f32; 4]; 4]> = cases
        .iter()
        .map(|case| {
            let [anchor, offset, camera_anchor, camera_offset, _] = case.test_vectors();
            [anchor, offset, camera_anchor, camera_offset]
        })
        .collect();
    let results = evaluate_cases(
        &context,
        "vec4<f32>(point_light_position(LightData(vec3<i32>(inputs[0].xyz), 25.0, \
         inputs[1].xyz, 1u, vec3<f32>(7.0, 11.0, 13.0)), vec3<i32>(inputs[2].xyz), \
         inputs[3].xyz), 0.0)",
        &inputs,
        &[],
    );

    for (case, result) in cases.iter().zip(results) {
        let gpu = glam::Vec3::from_slice(&result).as_dvec3();
        let error = gpu.distance(case.camera_relative);
        assert!(
            error <= PRECISION_BAR,
            "{case:?}: GPU places the light at {gpu}, {error} m from the f64 reference"
        );
    }
}

/// A segment of a ray meets a box where some point of it lies in the box,
/// its faces included. The cases, each against the box from -1 to 1 on
/// every axis unless it names another, hold their answer as a literal: rays
/// through it, short of it, past it and away from it; rays parallel to a
/// pair of faces, outside, inside and along a face; rays from inside; a ray
/// that clears a corner although each axis alone overlaps, which only the
/// cross axes find, and one that cuts it; and directional lights' rays,
/// which run to f32's largest distance.
#[test]
fn a_segment_meets_a_box_where_some_point_of_it_lies_in_the_box() {
    let Some(context) = gpu_context() else {
        return;
    };
    let unit_box = ([-1.0, -1.0, -1.0], [1.0, 1.0, 1.0]);
    let diagonal = glam::Vec3::ONE.normalize().to_array();
    let rising = glam::Vec3::new(1.0, 1.0, 0.0).normalize().to_array();
    let unbounded = f32::MAX;
    // Origin, direction, start and end distances, box, and the answer.
    type Case = ([f32; 3], [f32; 3], f32, f32, ([f32; 3], [f32; 3]), bool);
    let cases: [(&str, Case); 19] = [
        (
            "through",
            ([-5.0, 0.0, 0.0], [1.0, 0.0, 0.0], 0.0, 10.0, unit_box, true),
        ),
        (
            "ends short",
            ([-5.0, 0.0, 0.0], [1.0, 0.0, 0.0], 0.0, 3.0, unit_box, false),
        ),
        (
            "ends on the face",
            ([-5.0, 0.0, 0.0], [1.0, 0.0, 0.0], 0.0, 4.0, unit_box, true),
        ),
        (
            "starts past",
            (
                [-5.0, 0.0, 0.0],
                [1.0, 0.0, 0.0],
                7.0,
                10.0,
                unit_box,
                false,
            ),
        ),
        (
            "box behind",
            ([5.0, 0.0, 0.0], [1.0, 0.0, 0.0], 0.0, 10.0, unit_box, false),
        ),
        (
            "box behind, unbounded",
            (
                [5.0, 0.0, 0.0],
                [1.0, 0.0, 0.0],
                0.0,
                unbounded,
                unit_box,
                false,
            ),
        ),
        (
            "towards, unbounded",
            (
                [-1000.0, 0.5, 0.0],
                [1.0, 0.0, 0.0],
                0.0,
                unbounded,
                unit_box,
                true,
            ),
        ),
        (
            "parallel outside",
            (
                [-5.0, 2.0, 0.0],
                [1.0, 0.0, 0.0],
                0.0,
                10.0,
                unit_box,
                false,
            ),
        ),
        (
            "parallel outside, unbounded",
            (
                [-5.0, 0.0, 1.5],
                [1.0, 0.0, 0.0],
                0.0,
                unbounded,
                unit_box,
                false,
            ),
        ),
        (
            "parallel inside",
            (
                [-5.0, 0.5, -0.5],
                [1.0, 0.0, 0.0],
                0.0,
                10.0,
                unit_box,
                true,
            ),
        ),
        (
            "along a face",
            ([-5.0, 1.0, 0.0], [1.0, 0.0, 0.0], 0.0, 10.0, unit_box, true),
        ),
        (
            "from inside",
            (
                [0.25, -0.5, 0.75],
                [0.0, 1.0, 0.0],
                0.0,
                0.1,
                unit_box,
                true,
            ),
        ),
        (
            "from inside, unbounded",
            ([0.0, 0.0, 0.0], diagonal, 0.0, unbounded, unit_box, true),
        ),
        (
            "diagonal through",
            ([-5.0, -5.0, -5.0], diagonal, 0.0, 20.0, unit_box, true),
        ),
        (
            "clears a corner",
            ([-5.0, -2.5, 0.0], rising, 0.0, 20.0, unit_box, false),
        ),
        (
            "cuts a corner",
            ([-5.0, -3.5, 0.0], rising, 0.0, 20.0, unit_box, true),
        ),
        (
            "flat box",
            (
                [2.0, 3.0, 0.0],
                [0.0, -1.0, 0.0],
                0.0,
                5.0,
                ([1.0, 0.0, -1.0], [3.0, 0.0, 1.0]),
                true,
            ),
        ),
        (
            "far box",
            (
                [1990.0, 30.0, -1500.0],
                [0.0, 1.0, 0.0],
                0.5,
                40.0,
                ([1980.0, 26.0, -1510.0], [2000.0, 59.0, -1490.0]),
                true,
            ),
        ),
        (
            "far box, ends short",
            (
                [1990.0, 5.0, -1500.0],
                [0.0, 1.0, 0.0],
                0.5,
                20.0,
                ([1980.0, 26.0, -1510.0], [2000.0, 59.0, -1490.0]),
                false,
            ),
        ),
    ];

    let inputs: Vec<[[f32; 4]; 4]> = cases
        .iter()
        .map(
            |(_, (origin, direction, start, end, (box_min, box_max), _))| {
                let vector = |xyz: [f32; 3], w: f32| [xyz[0], xyz[1], xyz[2], w];
                [
                    vector(*origin, *start),
                    vector(*direction, *end),
                    vector(*box_min, 0.0),
                    vector(*box_max, 0.0),
                ]
            },
        )
        .collect();
    let results = evaluate_cases(
        &context,
        "vec4<f32>(select(0.0, 1.0, segment_meets_box(inputs[0].xyz, inputs[1].xyz, \
         inputs[0].w, inputs[1].w, inputs[2].xyz, inputs[3].xyz)), 0.0, 0.0, 0.0)",
        &inputs,
        &[],
    );

    for ((name, (.., expected)), result) in cases.iter().zip(results) {
        // WGSL floor: a verdict flips only where a case's exact margin from
        // the separating boundary is under about 24 × 2⁻²⁴ times its largest
        // coordinate from the box's centre, below 6e-5 box units here and
        // 1.4e-3 for the ray from 1000 away. Every margin is at least 1, or
        // the case lies exactly on a face, where the deciding comparison is
        // exact.
        assert_eq!(result[0] == 1.0, *expected, "{name}");
    }
}

/// A grid of 70 columns, three words a row, and 5 rows, across a light along
/// no axis, at 4 cells a metre: a point placed at a cell's centre, anywhere
/// along the light, finds that cell's word and bit, the last column of a row
/// in its third word and a column past 31 in its second; a point a cell past
/// any side of the grid finds no bit.
#[test]
fn footprint_bit_finds_the_cell_a_line_along_the_light_crosses() {
    let Some(context) = gpu_context() else {
        return;
    };
    let direction = glam::vec3(1.0, 2.0, 3.0).normalize();
    let first_axis = direction.any_orthonormal_vector();
    let second_axis = direction.cross(first_axis);
    let cells_per_metre = 4.0;
    let [first_offset, second_offset] = [7.5, -3.25];
    // Column, row, and the cell's word and bit; no bit off the grid.
    let cells: [(i32, i32, [u32; 2]); 10] = [
        (0, 0, [0, 1]),
        (1, 0, [0, 2]),
        (31, 0, [0, 1 << 31]),
        (32, 0, [1, 1]),
        (69, 0, [2, 1 << 5]),
        (40, 4, [13, 1 << 8]),
        (-1, 2, [0, 0]),
        (70, 2, [0, 0]),
        (10, -1, [0, 0]),
        (10, 5, [0, 0]),
    ];
    let placement = [
        (first_axis * cells_per_metre)
            .extend(first_offset)
            .to_array(),
        (second_axis * cells_per_metre)
            .extend(second_offset)
            .to_array(),
        [70.0, 5.0, 0.0, 0.0],
    ];
    let cases: Vec<([i32; 2], f32, [[f32; 4]; 4])> = cells
        .iter()
        .flat_map(|&(column, row, _)| {
            [-1000.0, 0.0, 250.0].map(move |along| {
                let position = first_axis
                    * ((column as f32 + 0.5 - first_offset) / cells_per_metre)
                    + second_axis * ((row as f32 + 0.5 - second_offset) / cells_per_metre)
                    + direction * along;
                (
                    [column, row],
                    along,
                    [
                        placement[0],
                        placement[1],
                        placement[2],
                        position.extend(0.0).to_array(),
                    ],
                )
            })
        })
        .collect();
    let inputs: Vec<[[f32; 4]; 4]> = cases.iter().map(|(.., inputs)| *inputs).collect();
    let results = evaluate_cases(
        &context,
        "vec4<f32>(vec2<f32>(footprint_bit(FootprintPlacement(inputs[0], inputs[1], \
         vec2<u32>(inputs[2].xy)), inputs[3].xyz)), 0.0, 0.0)",
        &inputs,
        &[],
    );

    for ((cell, along, _), result) in cases.iter().zip(results) {
        let expected = cells
            .iter()
            .find(|(column, row, _)| [*column, *row] == *cell)
            .map(|(.., bit)| *bit);
        // Each word and bit is a power of two or under 2^24, which f32 holds.
        let found = [result[0] as u32, result[1] as u32];
        // WGSL floor: a cell centre lies half a cell from its edges, and its
        // coordinates, at most 4,000 cells from the origin along the light,
        // round by a few times 2^-24 of that, under 0.01 of a cell.
        assert_eq!(
            Some(found),
            expected,
            "cell {cell:?}, {along} m along the light"
        );
    }
}

/// A point at `camera + camera_relative`, drawn at `local_position` from its
/// Instance's pivot, both placed as the renderer places them.
#[derive(Debug)]
struct Case {
    camera: glam::DVec3,
    camera_relative: glam::DVec3,
    local_position: glam::Vec3,
    pivot: glam::DVec3,
}

impl Case {
    fn new(camera: glam::DVec3, camera_relative: glam::DVec3, local_position: glam::Vec3) -> Self {
        let pivot = camera + camera_relative - local_position.as_dvec3();
        Self {
            camera,
            camera_relative,
            local_position,
            pivot,
        }
    }

    /// Instance anchor, Instance offset, camera anchor, camera offset, local
    /// position; anchors are small integers, exact in f32.
    fn test_vectors(&self) -> [[f32; 4]; 5] {
        let (anchor, offset) = anchor_and_offset(self.pivot);
        let (camera_anchor, camera_offset) = anchor_and_offset(self.camera);
        let anchor = anchor.map(|cell| cell as f32);
        let camera_anchor = camera_anchor.map(|cell| cell as f32);
        [
            anchor,
            offset,
            camera_anchor,
            camera_offset,
            self.local_position.to_array(),
        ]
        .map(|vector| glam::Vec3::from_array(vector).extend(0.0).to_array())
    }

    /// The largest distance from the f64 reference of any order and grouping
    /// in which f32 can sum the composition's four terms, per axis.
    fn worst_error_in_any_order(&self) -> f64 {
        let (anchor, offset) = anchor_and_offset(self.pivot);
        let (camera_anchor, camera_offset) = anchor_and_offset(self.camera);
        let worst_per_axis = glam::DVec3::from_array(std::array::from_fn(|axis| {
            // Exact: the anchor difference times 64 is a small integer.
            let anchor_term = (anchor[axis] - camera_anchor[axis]) as f32 * ANCHOR_CELL_SIZE as f32;
            let terms = [
                anchor_term,
                offset[axis],
                -camera_offset[axis],
                self.local_position[axis],
            ];
            sums_in_every_order(&terms)
                .into_iter()
                .map(|sum| (f64::from(sum) - self.camera_relative[axis]).abs())
                .fold(0.0, f64::max)
        }));
        worst_per_axis.length()
    }

    /// The distance from the f64 reference of the point composed from f32
    /// World positions, as before anchors.
    fn world_space_error(&self) -> f64 {
        let composed = self.pivot.as_vec3() + self.local_position - self.camera.as_vec3();
        composed.as_dvec3().distance(self.camera_relative)
    }
}

/// Every f32 sum of `terms` a compiler free to reorder and regroup can
/// produce: each step adds any two remaining terms.
fn sums_in_every_order(terms: &[f32]) -> Vec<f32> {
    if terms.len() == 1 {
        return terms.to_vec();
    }
    let mut sums = Vec::new();
    for first in 0..terms.len() {
        for second in first + 1..terms.len() {
            let mut remaining: Vec<f32> = terms
                .iter()
                .enumerate()
                .filter(|&(index, _)| index != first && index != second)
                .map(|(_, &term)| term)
                .collect();
            remaining.push(terms[first] + terms[second]);
            sums.extend(sums_in_every_order(&remaining));
        }
    }
    sums
}

#[test]
fn a_thin_primitive_draws_a_pixel_wide_where_it_is_narrower() {
    let Some(context) = gpu_context() else {
        return;
    };
    let radius_pixel_width_and_drawn_radius_metres: [[f32; 3]; 7] = [
        [0.015, 0.012, 0.015],
        [0.015, 0.0225, 0.015],
        [0.015, 0.03, 0.02],
        [0.015, 0.06, 0.04],
        [0.015, 0.12, 0.08],
        [0.025, 0.03, 0.025],
        [0.025, 0.06, 0.04],
    ];
    let cases = radius_pixel_width_and_drawn_radius_metres;
    let inputs = cases.map(|[radius, pixel, _]| [radius, pixel, 0.0, 0.0]);
    let results = evaluate(
        &context,
        "vec4<f32>(thin_drawn_radius(input.x, input.y))",
        &inputs,
    );
    for ([radius, pixel, expected], result) in cases.into_iter().zip(results) {
        // WGSL floor 2.5e-8: the halving is exact, one 2.5 ULP division at
        // most 0.08 (ULP 2⁻²⁷) and the literals' half ULP.
        assert!(
            (result[0] - expected).abs() < 1e-6,
            "a radius of {radius} m under a pixel of {pixel} m draws at {}, not {expected}",
            result[0]
        );
    }
}

#[test]
fn a_thin_primitive_keeps_the_samples_nearest_its_coverage() {
    let Some(context) = gpu_context() else {
        return;
    };
    let cases: [(f32, u32); 12] = [
        (0.0, 0b0000),
        (0.124, 0b0000),
        (0.125, 0b0001),
        (0.25, 0b0001),
        (0.374, 0b0001),
        (0.375, 0b1001),
        (0.5, 0b1001),
        (0.625, 0b1011),
        (0.874, 0b1011),
        (0.875, 0b1111),
        (1.0, 0b1111),
        (3.0, 0b1111),
    ];
    let inputs = cases.map(|(coverage, _)| [coverage, 0.0, 0.0, 0.0]);
    let results = evaluate(
        &context,
        "vec4<f32>(f32(thin_kept_samples(input.x)))",
        &inputs,
    );
    for ((coverage, expected), result) in cases.into_iter().zip(results) {
        // WGSL floor 0: × 4 and + 0.5 are exact at the thresholds 0.125,
        // 0.375, 0.625 and 0.875, and 0.124, 0.374 and 0.874 land 0.004 of a
        // count, over 2¹⁴ ULP, under the next, past any rounding.
        assert_eq!(
            result[0] as u32, expected,
            "a coverage of {coverage} keeps samples {:04b}, not {expected:04b}",
            result[0] as u32
        );
    }
}

/// An Instance whose bounds cover under a pixel's area keeps the larger of
/// that share of its samples and the square of the sphere about them over
/// four pixels, so a sliver's samples follow its length, and none under an
/// eighth. It is scaled across the view until the area its bounds draw times
/// that coverage is the area they truly cover, a pixel's but for a sliver, at
/// any angle; stopped where the sphere is four pixels across, it keeps more
/// samples instead. Each case's coverage and scale are literals: a face of
/// area `a` and normal `n` covers `a |n · centre| / depth³` a metre along the
/// view axis, and a pixel there 1e-6 m² in all but two cases; scaled across
/// the view by s, the part of `n · centre` along the view axis grows by s²
/// and the rest by s, so the cube aside, half its share each, draws
/// s (s + 1) / 2 of it, the turned cube aside, which shows one face square to
/// its ray and another edge on, draws s² of it, and the sliver aside draws
/// s (0.04 s + 0.0004) of a pixel.
#[test]
fn a_small_instance_keeps_its_bounds_share_of_a_pixel_and_scales_to_one() {
    let Some(context) = gpu_context() else {
        return;
    };
    const IDENTITY: [[f32; 3]; 3] = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    const EIGHTH_TURN_SINE: f32 = std::f32::consts::FRAC_1_SQRT_2;
    const TURNED: [[f32; 3]; 3] = [
        [EIGHTH_TURN_SINE, 0.0, -EIGHTH_TURN_SINE],
        [0.0, 1.0, 0.0],
        [EIGHTH_TURN_SINE, 0.0, EIGHTH_TURN_SINE],
    ];
    const AHEAD: [f32; 3] = [0.0, 0.0, -1000.0];
    const ASIDE: [f32; 3] = [1000.0, 0.0, -1000.0];
    const PIXEL_SIZE_PER_METRE: f32 = 0.001;
    // Each case: the bounds' centre, with the view axis -Z, and half extent,
    // then the coverage, the scale and the samples kept.
    type Case = ([f32; 3], [f32; 3], f64, f64, u32);
    let check = |rotation_scale: [[f32; 3]; 3], pixel_size_per_metre: f32, cases: &[Case]| {
        let [first, second, third] = rotation_scale;
        let inputs: Vec<_> = (cases.iter())
            .map(|&(centre, half_extent, ..)| {
                [
                    [centre[0], centre[1], centre[2], -centre[2]],
                    [first[0], first[1], first[2], half_extent[0]],
                    [second[0], second[1], second[2], half_extent[1]],
                    [third[0], third[1], third[2], half_extent[2]],
                    [pixel_size_per_metre, 0.0, 0.0, -1.0],
                ]
            })
            .collect();
        let small_instance = "small_instance_coverage(
            inputs[0].xyz,
            mat3x3<f32>(inputs[1].xyz, inputs[2].xyz, inputs[3].xyz),
            vec3<f32>(inputs[1].w, inputs[2].w, inputs[3].w),
            inputs[4].yzw,
            inputs[0].w,
            inputs[4].x
        )";
        let expression = format!(
            "vec4<f32>({small_instance}.coverage, {small_instance}.scale, \
             f32(thin_kept_samples({small_instance}.coverage)), 0.0)"
        );
        let results = evaluate_cases(&context, &expression, &inputs, &[]);
        for (&(centre, half_extent, coverage, scale, samples), result) in cases.iter().zip(results)
        {
            let case = format!(
                "bounds of half extent {half_extent:?} at {centre:?}, turned by \
                 {rotation_scale:?}, under a pixel of {pixel_size_per_metre} m a metre away"
            );
            // WGSL floor about 3.1e-6 at u = 2⁻²³: the area share takes about
            // 25u of the coverage (cross, the split along the view, dots, the
            // pixel's area, two 2.5 ULP divisions), and over the drawn share,
            // where the sphere stops the scale, about 45u (the sphere's 14u
            // and `inverseSqrt`'s 2 ULP, squared, and the drawn share's sums):
            // 45u of the sheared case's 0.5625, which sits on that stop, and
            // its literal's 1.3e-7.
            assert_close(
                result[0],
                coverage,
                4e-6,
                format_args!("the coverage of {case}"),
            );
            // WGSL floor about 6.3e-6: `sqrt`'s 4.5 ULP, as WGSL inherits it
            // from 1/`inverseSqrt` [ref:wgsl-2026-float-accuracy], a sum and a
            // 2.5 ULP division, 15u of a scale up to 3.53, half the coverage's
            // error, and the literals'.
            assert_close(result[1], scale, 1e-5, format_args!("the scale of {case}"));
            assert_eq!(result[2] as u32, samples, "the samples kept of {case}");
            let drawn_share = |scale: f64| {
                let centre = glam::DVec3::from_array(centre.map(f64::from));
                let across_view = glam::DVec3::new(scale, scale, 1.0);
                let half_axes: [glam::DVec3; 3] = std::array::from_fn(|axis| {
                    glam::DVec3::from_array(rotation_scale[axis].map(f64::from))
                        * f64::from(half_extent[axis])
                        * across_view
                });
                let pixel_metres = f64::from(pixel_size_per_metre) * -centre.z;
                (0..3)
                    .map(|face| 4.0 * centre.dot(half_axes[face].cross(half_axes[(face + 1) % 3])))
                    .map(f64::abs)
                    .sum::<f64>()
                    / (-centre.z * pixel_metres * pixel_metres)
            };
            if samples != 0 && coverage < 1.0 {
                let mean_coverage = drawn_share(f64::from(result[1])) * coverage;
                // WGSL floor about 3.7e-6: twice the scale's relative error,
                // up to 55u with half the coverage's, of a mean up to 0.5,
                // and the coverage literals' 3.9e-7.
                assert!(
                    (mean_coverage - drawn_share(1.0)).abs() <= 1e-5,
                    "the mean coverage of {case} is {mean_coverage}, not {}",
                    drawn_share(1.0)
                );
            }
        }
    };
    let sliver_scale = 1.0 / 0.250_05f64.sqrt();
    let sliver_aside_coverage = 0.0404 / (sliver_scale * (0.04 * sliver_scale + 0.0004));
    check(
        IDENTITY,
        PIXEL_SIZE_PER_METRE,
        &[
            (AHEAD, [0.5; 3], 1.0, 1.0, 0b1111),
            (AHEAD, [0.25; 3], 0.25, 2.0, 0b0001),
            (AHEAD, [0.18; 3], 0.1296, 2.777_778, 0b0001),
            (
                AHEAD,
                [0.175; 3],
                0.1225,
                2.0 * std::f64::consts::SQRT_2,
                0b0000,
            ),
            (AHEAD, [0.0; 3], 0.0, 1.0, 0b0000),
            (ASIDE, [0.25; 3], 0.5, (17f64.sqrt() - 1.0) / 2.0, 0b1001),
            (AHEAD, [1.0, 0.01, 0.01], 0.250_05, 1.999_8, 0b0001),
            (
                ASIDE,
                [1.0, 0.01, 0.01],
                sliver_aside_coverage,
                sliver_scale,
                0b0001,
            ),
            (AHEAD, [2.0, 0.01, 0.01], 1.0, 1.0, 0b1111),
            ([0.0, 0.0, -10.0], [0.5; 3], 1.0, 1.0, 0b1111),
            ([0.0, 0.0, 1000.0], [0.25; 3], 1.0, 1.0, 0b1111),
            ([1.0, 0.0, 0.0], [0.25; 3], 1.0, 1.0, 0b1111),
        ],
    );
    // A power of two a pixel, so the eighth is exact.
    let eighth_aside = (
        [1024.0, 0.0, -1024.0],
        [0.125; 3],
        0.125,
        (65f64.sqrt() - 1.0) / 2.0,
        0b0001,
    );
    check(IDENTITY, 1.0 / 1024.0, &[eighth_aside]);
    let turned_cube = (AHEAD, [0.25; 3], 0.353_553, 1.681_793, 0b0001);
    let turned_aside = (ASIDE, [0.25; 3], 0.353_553, 1.681_793, 0b0001);
    check(TURNED, PIXEL_SIZE_PER_METRE, &[turned_cube, turned_aside]);
    let whole_cube = (AHEAD, [0.5; 3], 0.25, 2.0, 0b0001);
    check(IDENTITY, 2.0 * PIXEL_SIZE_PER_METRE, &[whole_cube]);
    const SCALED: [[f32; 3]; 3] = [[2.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 0.5]];
    let scaled_box = (AHEAD, [0.125, 0.25, 0.5], 0.25, 2.0, 0b0001);
    check(SCALED, PIXEL_SIZE_PER_METRE, &[scaled_box]);
    const SHEARED: [[f32; 3]; 3] = [[1.0, 0.0, 0.0], [1.0, 1e-3, 0.0], [1.0, 0.0, 1e-3]];
    let sheared_box = (AHEAD, [0.5; 3], 0.5625, 4.0 / 3.0, 0b1001);
    check(SHEARED, PIXEL_SIZE_PER_METRE, &[sheared_box]);
}

/// Each case's mask is a literal: the classes' upper bounds are 6.25, 12.5,
/// 25, 50, 100, 200 and 400 mm, bits 1 to 7.
#[test]
fn a_shadow_ray_includes_the_width_classes_whose_upper_bound_its_receivers_pixel_is_within() {
    let Some(context) = gpu_context() else {
        return;
    };
    let cases: [(f32, u32); 17] = [
        (0.0005, 0b1111_1111),
        (0.003125, 0b1111_1111),
        (0.004, 0b1111_1111),
        (0.00625, 0b1111_1111),
        (0.007, 0b1111_1101),
        (0.0125, 0b1111_1101),
        (0.025, 0b1111_1001),
        (0.03, 0b1111_0001),
        (0.05, 0b1111_0001),
        (0.0501, 0b1110_0001),
        (0.1, 0b1110_0001),
        (0.147, 0b1100_0001),
        (0.2, 0b1100_0001),
        (0.21, 0b1000_0001),
        (0.4, 0b1000_0001),
        (0.41, 0b0000_0001),
        (5.0, 0b0000_0001),
    ];
    let inputs = cases.map(|(pixel_metres, _)| [pixel_metres, 0.0, 0.0, 0.0]);
    let results = evaluate(
        &context,
        "vec4<f32>(f32(shadow_ray_mask(input.x)))",
        &inputs,
    );
    for ((pixel_metres, expected), result) in cases.into_iter().zip(results) {
        // WGSL floor 0: the halving is exact and the product by 320 rounds
        // once; each of the seven cases on a class bound, 0.00625 to 0.4 m,
        // is 0.25u over it as an f32, which rounding to nearest or toward
        // zero takes to the bound exactly; the rest is integer.
        assert_eq!(
            result[0] as u32, expected,
            "a pixel of {pixel_metres} m traces mask {:08b}, not {expected:08b}",
            result[0] as u32
        );
    }
}

/// The culling pass draws the coarsest LOD whose LOD error, times its
/// Instance's scale, is under the threshold times the distance: each case
/// holds its LOD as a literal, over a chain whose errors double from 1 cm,
/// with a pixel of a 1440-row target as the threshold, 0.575 mm a metre
/// away, unless it names another. An error equal to what the threshold
/// allows is not under it, and no distance draws a LOD the chain lacks.
#[test]
fn the_selected_lod_is_the_coarsest_whose_scaled_error_is_under_the_threshold() {
    let Some(context) = gpu_context() else {
        return;
    };
    let doubling: [f32; 8] = [0.0, 0.01, 0.02, 0.04, 0.08, 0.16, 0.32, 0.64];
    let whole_metres: [f32; 8] = [0.0, 1.0, 2.0, 4.0, 8.0, 16.0, 32.0, 64.0];
    let pixel: f32 = 0.000575;
    // LODs in the chain, its errors, scale, distance, threshold, and the LOD.
    let cases = [
        (8.0, doubling, 1.0, 10.0, pixel, 0.0),
        (8.0, doubling, 1.0, 20.0, pixel, 1.0),
        (8.0, doubling, 1.0, 100.0, pixel, 3.0),
        (8.0, doubling, 2.0, 100.0, pixel, 2.0),
        (8.0, doubling, 0.5, 100.0, pixel, 4.0),
        (8.0, doubling, 1.0, 10.0, 2.0 * pixel, 1.0),
        (8.0, doubling, 1.0, 10_000.0, pixel, 7.0),
        (3.0, doubling, 1.0, 10_000.0, pixel, 2.0),
        (1.0, doubling, 1.0, 10_000.0, pixel, 0.0),
        (0.0, doubling, 1.0, 10_000.0, pixel, 0.0),
        (8.0, doubling, 1.0, 0.0, pixel, 0.0),
        (8.0, whole_metres, 1.0, 2.0, 0.5, 0.0),
        (8.0, whole_metres, 1.0, 2.5, 0.5, 1.0),
        (8.0, whole_metres, 2.0, 4.0, 0.5, 0.0),
        (8.0, whole_metres, 2.0, 5.0, 0.5, 1.0),
    ];

    let inputs = cases.map(|(lod_count, errors, scale, distance, threshold, _)| {
        let [first, second]: [[f32; 4]; 2] = bytemuck::cast(errors);
        [[lod_count, scale, distance, threshold], first, second]
    });
    let results = evaluate_cases(
        &context,
        "vec4<f32>(f32(selected_lod(
            u32(inputs[0].x),
            array<f32, MESH_MAX_LODS>(
                inputs[1].x, inputs[1].y, inputs[1].z, inputs[1].w,
                inputs[2].x, inputs[2].y, inputs[2].z, inputs[2].w
            ),
            inputs[0].y,
            inputs[0].z,
            inputs[0].w
        )))",
        &inputs,
        &[],
    );

    for ((lod_count, errors, scale, distance, threshold, expected), result) in
        cases.into_iter().zip(results)
    {
        // WGSL floor 0: two correctly rounded products and an exact
        // comparison. The four cases on a boundary multiply dyadic values,
        // exactly, so equality holds bit for bit, fused or not; every other
        // case lies at least 13% from its boundary.
        assert_eq!(
            result[0], expected,
            "{lod_count} LODs of errors {errors:?} at scale {scale}, {distance} m away, \
             under {threshold} m a metre"
        );
    }
}

/// Every Layer of texture-wall's albedo Channel, its neutral default then its
/// 10,000 Textures of one 4 × 4 shape with three mips, decodes in WGSL to the
/// Texture class and slice the CPU placed it in.
#[test]
fn every_layer_of_texture_wall_decodes_to_the_class_and_slice_it_was_placed_in() {
    let Some(context) = gpu_context() else {
        return;
    };
    let neutral = TextureShape::of(&MaterialPool::neutral_texture(MaterialChannel::Albedo));
    let wall = TextureShape {
        width: 4,
        height: 4,
        mip_level_count: 3,
        ..neutral
    };
    let mut table = ClassTable::new(CLASSES_PER_CHANNEL);
    let placements: Vec<ClassAndSlice> = std::iter::once(neutral)
        .chain(std::iter::repeat_n(wall, TEXTURE_WALL_TEXTURES as usize))
        .map(|shape| table.place(shape).expect("a free Texture class"))
        .collect();
    let inputs: Vec<[f32; 4]> = placements
        .iter()
        .map(|placement| [placement.layer() as f32, 0.0, 0.0, 0.0])
        .collect();
    let results = evaluate(
        &context,
        "vec4<f32>(vec2<f32>(layer_class_and_slice(u32(input.x))), 0.0, 0.0)",
        &inputs,
    );

    assert_eq!(placements[0].layer(), MaterialPool::DEFAULT_LAYER);
    for (placement, result) in placements.iter().zip(results) {
        // WGSL floor 0: Layers stay below 2^24, so f32 carries them exactly,
        // and the class and slice are a u32 division and remainder.
        assert_eq!(
            [result[0], result[1]],
            [placement.class as f32, placement.slice as f32],
            "Layer {}",
            placement.layer()
        );
    }
}

/// The atmosphere's extinction at `altitude_km`, per km, in f64: Rayleigh
/// and Mie falling off exponentially, ozone a tent about its centre.
pub(super) fn sky_extinction(altitude_km: f64) -> [f64; 3] {
    let rayleigh = (-altitude_km / f64::from(sky_pass::RAYLEIGH_SCALE_HEIGHT_KM)).exp();
    let mie = (-altitude_km / f64::from(sky_pass::MIE_SCALE_HEIGHT_KM)).exp();
    let ozone = (1.0
        - (altitude_km - f64::from(sky_pass::OZONE_CENTRE_KM)).abs()
            / f64::from(sky_pass::OZONE_HALF_WIDTH_KM))
    .max(0.0);
    std::array::from_fn(|channel| {
        f64::from(sky_pass::RAYLEIGH_SCATTERING_PER_KM[channel]) * rayleigh
            + f64::from(sky_pass::MIE_EXTINCTION_PER_KM) * mie
            + f64::from(sky_pass::OZONE_ABSORPTION_PER_KM[channel]) * ozone
    })
}

/// From `radius` at `zenith_cosine`, the distance to the sphere of
/// `sphere_radius` along the ray, the far crossing if `far`, in f64.
pub(super) fn sphere_crossing(
    radius: f64,
    zenith_cosine: f64,
    sphere_radius: f64,
    far: bool,
) -> f64 {
    let discriminant =
        radius * radius * (zenith_cosine * zenith_cosine - 1.0) + sphere_radius * sphere_radius;
    let sign = if far { 1.0 } else { -1.0 };
    -radius * zenith_cosine + sign * discriminant.sqrt()
}

/// The optical depth from `radius` at `zenith_cosine` to the top of the atmosphere by
/// the midpoint rule over `steps`, in f64.
pub(super) fn optical_depth(radius: f64, zenith_cosine: f64, steps: u32) -> [f64; 3] {
    let length = sphere_crossing(
        radius,
        zenith_cosine,
        f64::from(sky_pass::TOP_RADIUS_KM),
        true,
    );
    let step_length = length / f64::from(steps);
    (0..steps).fold([0.0; 3], |sum, step| {
        let distance = (f64::from(step) + 0.5) * step_length;
        let sample_radius =
            (distance * distance + 2.0 * radius * zenith_cosine * distance + radius * radius)
                .sqrt();
        let extinction = sky_extinction(sample_radius - f64::from(sky_pass::PLANET_RADIUS_KM));
        std::array::from_fn(|channel| sum[channel] + extinction[channel] * step_length)
    })
}

/// The medium's extinction at the ground, at the ozone layer's centre and
/// 60 km up is its three components' as f64 sums them. WGSL floor about 4e-6
/// relative, 60 km up: an exponential 3 + 2|x| ULP off
/// [ref:wgsl-2026-float-accuracy], 18 ULP at Rayleigh's x = −7.5, and the
/// division that gives x.
#[test]
fn sky_medium_sums_rayleigh_mie_and_ozone() {
    let Some(context) = gpu_context() else {
        return;
    };
    let ground = f64::from(sky_pass::PLANET_RADIUS_KM);
    let altitudes = [0.0, 25.0, 60.0];
    let inputs = altitudes.map(|altitude| [(ground + altitude) as f32, 0.0, 0.0, 0.0]);
    let results = evaluate(
        &context,
        "vec4<f32>(sky_medium(input.x).extinction, 0.0)",
        &inputs,
    );
    for (altitude, result) in altitudes.into_iter().zip(results) {
        let expected = sky_extinction(altitude);
        for channel in 0..3 {
            let error = (f64::from(result[channel]) / expected[channel] - 1.0).abs();
            assert!(
                error < 1e-5,
                "{altitude} km: {result:?}, expected {expected:?}"
            );
        }
    }
}

/// Each phase function integrates to 1 over the sphere, 2π ∫ p(μ) dμ for μ
/// from −1 to 1 by the midpoint rule over 4,096 steps, and peaks forward at
/// its closed form: Rayleigh's 3/(8π), Cornette and Shanks's
/// 3/(8π) (1 − g²)/(2 + g²) · 2/(1 − g)³. WGSL floor about 5e-6 relative at
/// Mie's peak, where 1 + g² − 2g is 0.04, a difference of terms near 1.6 that
/// carries their roundings.
#[test]
fn sky_phase_functions_integrate_to_one_and_peak_forward() {
    let Some(context) = gpu_context() else {
        return;
    };
    let steps = 4096;
    let cosines: Vec<f64> = (0..steps)
        .map(|step| -1.0 + 2.0 * (f64::from(step) + 0.5) / f64::from(steps))
        .chain([1.0])
        .collect();
    let inputs: Vec<[f32; 4]> = cosines
        .iter()
        .map(|&cosine| [cosine as f32, 0.0, 0.0, 0.0])
        .collect();
    let results = evaluate(
        &context,
        "vec4<f32>(sky_rayleigh_phase(input.x), sky_mie_phase(input.x), 0.0, 0.0)",
        &inputs,
    );
    let (integrated, peak) = results.split_at(steps as usize);
    let asymmetry = f64::from(sky_pass::MIE_ASYMMETRY);
    let rayleigh_peak = 3.0 / (8.0 * std::f64::consts::PI);
    let mie_peak = rayleigh_peak * (1.0 - asymmetry * asymmetry) / (2.0 + asymmetry * asymmetry)
        * 2.0
        / (1.0 - asymmetry).powi(3);
    for (channel, name, expected_peak) in [(0, "Rayleigh", rayleigh_peak), (1, "Mie", mie_peak)] {
        let integral = integrated
            .iter()
            .map(|result| f64::from(result[channel]))
            .sum::<f64>()
            * std::f64::consts::TAU
            * 2.0
            / f64::from(steps);
        assert!(
            (integral - 1.0).abs() < 1e-4,
            "{name} integrates to {integral}"
        );
        let peak = f64::from(peak[0][channel]);
        assert!(
            (peak / expected_peak - 1.0).abs() < 1e-5,
            "{name} peaks at {peak}, expected {expected_peak}"
        );
    }
}

/// From inside the atmosphere a ray reaches its top, or the ground where it
/// meets it, at the distances the spheres give in f64: straight up, along
/// the horizon, straight down and grazing. WGSL floor about 12 m, to the
/// ground from 1 km up at a cosine of −0.05: the discriminant sums squares near
/// 4e7 km², where an f32 steps by 4 km², and its root there is 297 km.
#[test]
fn sky_rays_cross_the_atmosphere_and_meet_the_ground_where_the_spheres_do() {
    let Some(context) = gpu_context() else {
        return;
    };
    let ground = f64::from(sky_pass::PLANET_RADIUS_KM);
    let top = f64::from(sky_pass::TOP_RADIUS_KM);
    let cases = [
        (ground + 0.001, 1.0),
        (ground, 0.0),
        (ground + 1.0, -1.0),
        (ground + 1.0, -0.05),
        (ground + 1.0, -0.01),
        (ground + 50.0, 0.3),
    ];
    let inputs =
        cases.map(|(radius, zenith_cosine)| [radius as f32, zenith_cosine as f32, 0.0, 0.0]);
    let results = evaluate(
        &context,
        "vec4<f32>(sky_distance_to_top(input.x, input.y), sky_distance_in_atmosphere(input.x, input.y), \
         f32(sky_ray_meets_ground(input.x, input.y)), 0.0)",
        &inputs,
    );
    for ((radius, zenith_cosine), result) in cases.into_iter().zip(results) {
        let to_top = sphere_crossing(radius, zenith_cosine, top, true);
        let meets_ground = zenith_cosine < 0.0
            && radius * radius * (zenith_cosine * zenith_cosine - 1.0) + ground * ground >= 0.0;
        let in_atmosphere = if meets_ground {
            sphere_crossing(radius, zenith_cosine, ground, false)
        } else {
            to_top
        };
        let case = format!("radius {radius} km, zenith_cosine {zenith_cosine}: {result:?}");
        assert!(
            (f64::from(result[0]) - to_top).abs() < 0.015,
            "{case}, to the top {to_top}"
        );
        assert!(
            (f64::from(result[1]) - in_atmosphere).abs() < 0.015,
            "{case}, in it {in_atmosphere}"
        );
        assert_eq!(result[2], f32::from(u8::from(meets_ground)), "{case}");
    }
}

/// The optical depth to the top of the atmosphere is the midpoint rule's
/// over its 256 steps, as f64 sums them, from the ground and 50 km up, from
/// straight up to the horizon; that rule is within 0.3% of 20,000 steps',
/// 0.29% straight up from the ground, where a step spans a third of Mie's
/// 1.2 km scale height.
/// WGSL floor under 3e-3 relative, from the ground: a root as far off as WGSL
/// allows, 4.5 ULP [ref:wgsl-2026-float-accuracy], moves each sample 2 to
/// 3 m against that scale height; 3.1e-4 where each operation only rounds
/// toward zero [ref:msl-4.1-rounding].
#[test]
fn sky_optical_depth_is_the_midpoint_rules_through_the_medium() {
    let Some(context) = gpu_context() else {
        return;
    };
    let ground = f64::from(sky_pass::PLANET_RADIUS_KM);
    let cases: Vec<(f64, f64)> = [ground + 0.001, ground + 50.0]
        .into_iter()
        .flat_map(|radius| [1.0, 0.5, 0.1, 0.0].map(|zenith_cosine| (radius, zenith_cosine)))
        .collect();
    let inputs: Vec<[f32; 4]> = cases
        .iter()
        .map(|&(radius, zenith_cosine)| [radius as f32, zenith_cosine as f32, 0.0, 0.0])
        .collect();
    let results = evaluate(
        &context,
        "vec4<f32>(sky_optical_depth(input.x, input.y), 0.0)",
        &inputs,
    );
    for ((radius, zenith_cosine), result) in cases.into_iter().zip(results) {
        let expected = optical_depth(radius, zenith_cosine, sky_pass::TRANSMITTANCE_SAMPLES);
        let fine = optical_depth(radius, zenith_cosine, 20_000);
        for channel in 0..3 {
            let error = (f64::from(result[channel]) / expected[channel] - 1.0).abs();
            assert!(
                error < 3e-3,
                "radius {radius}, zenith_cosine {zenith_cosine}: {result:?}, expected {expected:?}"
            );
            assert!((expected[channel] / fine[channel] - 1.0).abs() < 3e-3);
        }
    }
}

/// The transmittance table's coordinates and the ray each holds round-trip
/// at every eighth texel's centre, and the radius a row holds is
/// √(ρ² + R²) at ρ = H v, H the horizon's distance from the top, in f64.
/// From the ground, straight up is the first column and the horizon the
/// last, and the first row is the ground and the last the top.
/// Both tolerances ask more of an adapter than WGSL does: a root 4.5 ULP off
/// [ref:wgsl-2026-float-accuracy] moves the radius by 3 m, and that the
/// coordinate by 5.2e-3 near the ground. The floor of a correctly rounded root
/// is 0.7 m and 2.4e-5.
#[test]
fn sky_transmittance_coordinates_round_trip() {
    let Some(context) = gpu_context() else {
        return;
    };
    let [width, height] = sky_pass::TRANSMITTANCE_SIZE;
    let uvs: Vec<[f32; 2]> = (0..width)
        .step_by(8)
        .flat_map(|column| {
            (0..height).step_by(8).map(move |row| {
                [
                    (column as f32 + 0.5) / width as f32,
                    (row as f32 + 0.5) / height as f32,
                ]
            })
        })
        .collect();
    let inputs: Vec<[f32; 4]> = uvs.iter().map(|&[u, v]| [u, v, 0.0, 0.0]).collect();
    let results = evaluate(
        &context,
        "vec4<f32>(sky_transmittance_uv(sky_transmittance_radius_and_zenith_cosine(input.xy).x, \
         sky_transmittance_radius_and_zenith_cosine(input.xy).y), sky_transmittance_radius_and_zenith_cosine(input.xy))",
        &inputs,
    );
    let ground = f64::from(sky_pass::PLANET_RADIUS_KM);
    let top = f64::from(sky_pass::TOP_RADIUS_KM);
    let horizon = (top * top - ground * ground).sqrt();
    for ([u, v], result) in uvs.into_iter().zip(results) {
        assert!(
            (result[0] - u).abs() < 2e-4 && (result[1] - v).abs() < 2e-4,
            "({u}, {v}) round-trips to {result:?}"
        );
        let unit = (f64::from(v) - 0.5 / f64::from(height)) / (1.0 - 1.0 / f64::from(height));
        let radius = ((horizon * unit).powi(2) + ground * ground).sqrt();
        assert!(
            (f64::from(result[2]) - radius).abs() < 1e-3,
            "({u}, {v}): radius {}",
            result[2]
        );
    }
    let corners = evaluate(
        &context,
        "vec4<f32>(sky_transmittance_uv(input.x, input.y), sky_transmittance_uv(input.z, input.w))",
        &[
            [ground as f32, 1.0, top as f32, 0.0],
            [ground as f32, 0.0, ground as f32, 1.0],
        ],
    );
    let (first_column, last_column) = (0.5 / width as f32, 1.0 - 0.5 / width as f32);
    let (first_row, last_row) = (0.5 / height as f32, 1.0 - 0.5 / height as f32);
    let expected = [
        [first_column, first_row, first_column, last_row],
        [last_column, first_row, first_column, first_row],
    ];
    for (corner, expected) in corners.into_iter().zip(expected) {
        for (actual, expected) in corner.into_iter().zip(expected) {
            assert!(
                (actual - expected).abs() < 2e-4,
                "{corner:?}, expected {expected:?}"
            );
        }
    }
}

/// The sky-view table's coordinates and the direction each holds
/// round-trip at every sixth texel's centre a metre above the ground, and
/// its middle row lies on the horizon, which dips 5.6e-4 rad below level
/// there and the rows crowd toward, so level reads v = 0.4907. WGSL floor:
/// none this tight, as acos may be 4096 ULP off, 4.9e-4 rad
/// [ref:wgsl-2026-float-accuracy]. At the horizon v moves by the root of the
/// zenith's error, so the 1e-3 there asks an adapter's acos of the horizon's
/// cosine and of its negative to agree within 6e-6 rad.
#[test]
fn sky_view_coordinates_round_trip_with_the_horizon_across_the_middle() {
    let Some(context) = gpu_context() else {
        return;
    };
    let [width, height] = sky_pass::SKY_VIEW_SIZE;
    let radius = sky_pass::PLANET_RADIUS_KM + 0.001;
    let uvs: Vec<[f32; 2]> = (0..width)
        .step_by(6)
        .flat_map(|column| {
            (0..height).step_by(6).map(move |row| {
                [
                    (column as f32 + 0.5) / width as f32,
                    (row as f32 + 0.5) / height as f32,
                ]
            })
        })
        .collect();
    let inputs: Vec<[f32; 4]> = uvs.iter().map(|&[u, v]| [u, v, radius, 0.0]).collect();
    let results = evaluate(
        &context,
        "vec4<f32>(sky_view_uv(input.z, sky_view_zenith_and_azimuth_cosines(input.z, input.xy).x, \
         sky_view_zenith_and_azimuth_cosines(input.z, input.xy).y), sky_view_zenith_and_azimuth_cosines(input.z, input.xy))",
        &inputs,
    );
    for ([u, v], result) in uvs.into_iter().zip(results) {
        assert!(
            (result[0] - u).abs() < 2e-4 && (result[1] - v).abs() < 2e-4,
            "({u}, {v}) round-trips to {result:?}"
        );
    }
    let ground = f64::from(sky_pass::PLANET_RADIUS_KM);
    let horizon_cosine = -(f64::from(radius).powi(2) - ground * ground).sqrt() / f64::from(radius);
    let horizon = evaluate(
        &context,
        "vec4<f32>(sky_view_uv(input.z, input.x, 1.0), 0.0, 0.0)",
        &[[horizon_cosine as f32, 0.0, radius, 0.0]],
    );
    let middle = sky_texture_middle(height);
    assert!(
        (horizon[0][1] - middle).abs() < 1e-3,
        "the horizon at v = {}",
        horizon[0][1]
    );
}

/// The texture coordinate of a table's middle, unit 0.5, as texel centres
/// space it over `size` rows.
fn sky_texture_middle(size: u32) -> f32 {
    0.5 / size as f32 + 0.5 * (1.0 - 1.0 / size as f32)
}

/// The azimuth's cosine about +Y ignores height, and falls back to 1 where
/// either direction is vertical. WGSL floor about 1.6e-6: two roots 4.5 ULP
/// off [ref:wgsl-2026-float-accuracy] and a division 2.5 ULP off.
#[test]
fn sky_azimuth_cosine_measures_about_up_and_takes_one_when_vertical() {
    let Some(context) = gpu_context() else {
        return;
    };
    let cases = [
        ([1.0, 0.0, 0.0], [1.0, 5.0, 0.0], 1.0),
        ([1.0, 0.0, 0.0], [0.0, 0.3, 2.0], 0.0),
        ([1.0, -1.0, 1.0], [-1.0, 0.0, -1.0], -1.0),
        ([0.0, 1.0, 0.0], [1.0, 0.0, 0.0], 1.0),
    ];
    let cases_input: Vec<[[f32; 4]; 2]> = cases
        .iter()
        .map(|&(direction, sun, _)| {
            let [x, y, z] = direction;
            let [sun_x, sun_y, sun_z] = sun;
            [[x, y, z, 0.0], [sun_x, sun_y, sun_z, 0.0]]
        })
        .collect();
    let results = evaluate_cases::<2>(
        &context,
        "vec4<f32>(sky_azimuth_cosine(inputs[0].xyz, inputs[1].xyz))",
        &cases_input,
        &[],
    );
    for ((direction, sun, expected), result) in cases.into_iter().zip(results) {
        assert!(
            (result[0] - expected).abs() < 2e-6,
            "{direction:?} from {sun:?}: {}",
            result[0]
        );
    }
}

/// The sun disc above the atmosphere gives the luminous solar constant over
/// its solid angle inside it, about 1.97e9 cd/m², and nothing outside or
/// where the ground hides it: f64's figure to 1e-5. WGSL floor about 6e-7, two
/// products and a 2.5 ULP division, as naga folds the constant half angle's
/// sine; a sine at run time may be 2⁻¹¹ off, a fifth of this one
/// [ref:wgsl-2026-float-accuracy]. The camera stands a metre above the ground
/// at any altitude below it, and at its altitude above.
#[test]
fn sky_sun_disc_luminance_spreads_the_solar_constant_over_the_disc() {
    let Some(context) = gpu_context() else {
        return;
    };
    let angular_radius = f64::from(sky_pass::SUN_ANGULAR_RADIUS);
    let inside = f64::from(sky_pass::TOP_OF_ATMOSPHERE_ILLUMINANCE)
        / (2.0 * std::f64::consts::PI * (1.0 - angular_radius.cos()));
    let ground = sky_pass::PLANET_RADIUS_KM + 0.001;
    let cases = [
        (0.0, 0.5, inside),
        (0.9 * angular_radius, 0.5, inside),
        (1.1 * angular_radius, 0.5, 0.0),
        (1.5, 0.5, 0.0),
        (0.0, -0.5, 0.0),
    ];
    let inputs: Vec<[f32; 4]> = (cases.iter())
        .map(|&(angle, zenith_cosine, _)| [angle.cos() as f32, ground, zenith_cosine, 0.0])
        .collect();
    let results = evaluate(
        &context,
        "vec4<f32>(sky_sun_disc_luminance(input.x, input.y, input.z))",
        &inputs,
    );
    for ((angle, zenith_cosine, expected), result) in cases.into_iter().zip(results) {
        let actual = f64::from(result[0]);
        assert!(
            (actual - expected).abs() <= 1e-5 * expected,
            "{angle} rad from the centre at zenith cosine {zenith_cosine}: {actual}, \
             expected {expected}"
        );
    }
    let radii = evaluate(
        &context,
        "vec4<f32>(sky_camera_radius(input.x), sky_camera_radius(input.y), 0.0, 0.0)",
        &[[-0.5, 2.0, 0.0, 0.0]],
    );
    assert_eq!(radii[0][0], sky_pass::PLANET_RADIUS_KM + 0.001);
    assert_eq!(radii[0][1], sky_pass::PLANET_RADIUS_KM + 2.0);
}

/// The aerial perspective lookup reads each slice's far end, the distance
/// its texels hold, at the centre of its texels, (slice + 0.5) / 32 deep,
/// with all of its air; a point nearer than the first slice's end reads the
/// first texels with a share of their air in proportion to its distance, and
/// one past the volume's range its last texels. f64's figures
/// to 3e-6: WGSL's floor is about 2.7e-6 relative, at the first slice, where
/// half a slice taken off doubles the error of a root 4.5 ULP off
/// [ref:wgsl-2026-float-accuracy] of a 2.5 ULP division.
#[test]
fn the_aerial_perspective_lookup_finds_each_slice_at_its_texels_centre() {
    let Some(context) = gpu_context() else {
        return;
    };
    let [_, _, slices] = sky_pass::AERIAL_PERSPECTIVE_SIZE;
    let range = f64::from(sky_pass::AERIAL_PERSPECTIVE_RANGE_KM);
    let slice_ends = evaluate(
        &context,
        "vec4<f32>(sky_aerial_perspective_slice_distance(u32(input.x)), \
         sky_aerial_perspective_depth_and_weight(sky_aerial_perspective_slice_distance(u32(input.x))), 0.0)",
        &(0..slices)
            .map(|slice| [slice as f32, 0.0, 0.0, 0.0])
            .collect::<Vec<_>>(),
    );
    for (slice, result) in (0..slices).zip(slice_ends) {
        let unit = f64::from(slice + 1) / f64::from(slices);
        let expected = [
            range * unit * unit,
            (f64::from(slice) + 0.5) / f64::from(slices),
            1.0,
        ];
        for (actual, expected) in result.into_iter().zip(expected) {
            assert!(
                (f64::from(actual) - expected).abs() <= 3e-6 * expected,
                "slice {slice}: {result:?}, expected {expected:?}"
            );
        }
    }
    let first_end = range / f64::from(slices * slices);
    let first_texels = 0.5 / f64::from(slices);
    let last_texels = (f64::from(slices) - 0.5) / f64::from(slices);
    let cases = [
        (0.0, [first_texels, 0.0]),
        (first_end / 4.0, [first_texels, 0.25]),
        (first_end * 0.81, [first_texels, 0.81]),
        (range * 1.25, [last_texels, 1.0]),
    ];
    let results = evaluate(
        &context,
        "vec4<f32>(sky_aerial_perspective_depth_and_weight(input.x), 0.0, 0.0)",
        &cases.map(|(distance, _)| [distance as f32, 0.0, 0.0, 0.0]),
    );
    for ((distance, expected), result) in cases.into_iter().zip(results) {
        for channel in 0..2 {
            assert!(
                (f64::from(result[channel]) - expected[channel]).abs() <= 3e-6,
                "{distance} km: {result:?}, expected {expected:?}"
            );
        }
    }
}

/// The screen coordinates of a clip-space point are its own divided by w,
/// 0 to 1 from the top left, so the centre of each of the aerial
/// perspective volume's texels, whose ray the sky pass builds through clip
/// (2u − 1, 1 − 2v), reads back at its own (u, v) at any depth and w: to
/// 1e-6, a division and a fused multiply-add.
#[test]
fn the_aerial_perspective_volume_holds_a_points_ray_at_its_screen_coordinates() {
    let Some(context) = gpu_context() else {
        return;
    };
    let [width, height, _] = sky_pass::AERIAL_PERSPECTIVE_SIZE;
    let centres: Vec<[f64; 2]> = [(0, 0), (5, 27), (16, 16), (31, 31)]
        .map(|(column, row)| {
            [
                (f64::from(column) + 0.5) / f64::from(width),
                (f64::from(row) + 0.5) / f64::from(height),
            ]
        })
        .into();
    let homogeneous_w = 2.5;
    let inputs: Vec<[f32; 4]> = (centres.iter())
        .map(|&[u, v]| {
            [
                ((2.0 * u - 1.0) * homogeneous_w) as f32,
                ((1.0 - 2.0 * v) * homogeneous_w) as f32,
                0.3,
                homogeneous_w as f32,
            ]
        })
        .collect();
    let results = evaluate(
        &context,
        "vec4<f32>(sky_screen_uv(input), 0.0, 0.0)",
        &inputs,
    );
    for (centre, result) in centres.into_iter().zip(results) {
        for axis in 0..2 {
            assert!(
                (f64::from(result[axis]) - centre[axis]).abs() <= 1e-6,
                "{centre:?}: {result:?}"
            );
        }
    }
}

/// Through air that keeps the share T of a surface's light and scatters L
/// relative to the sun above the atmosphere, a surface's luminance S reads
/// S (1 − w + w T) + w L E for the share w of the air taken, E the luminous
/// solar constant: f64's figure to 1e-6 relative, WGSL's floor about six
/// roundings. With no air taken, S stays bit for bit.
#[test]
fn the_air_between_keeps_its_share_of_a_surface_and_adds_its_own() {
    let Some(context) = gpu_context() else {
        return;
    };
    let cases: [[[f32; 4]; 2]; 4] = [
        [[1000.0, 2000.0, 3000.0, 1.0], [0.01, 0.02, 0.04, 0.9]],
        [[1000.0, 2000.0, 3000.0, 0.25], [0.01, 0.02, 0.04, 0.9]],
        [[50.0, 5.0, 0.5, 1.0], [0.001, 0.002, 0.003, 0.2]],
        [[1234.5, 0.0, 65504.0, 0.0], [0.01, 0.02, 0.04, 0.9]],
    ];
    let results = evaluate_cases(
        &context,
        "vec4<f32>(sky_through_air(inputs[0].xyz, inputs[1], inputs[0].w), 0.0)",
        &cases,
        &[],
    );
    let solar_constant = f64::from(sky_pass::TOP_OF_ATMOSPHERE_ILLUMINANCE);
    for ([surface, air], result) in cases.into_iter().zip(results) {
        let weight = f64::from(surface[3]);
        let kept = 1.0 - weight + weight * f64::from(air[3]);
        for channel in 0..3 {
            let expected = f64::from(surface[channel]) * kept
                + weight * f64::from(air[channel]) * solar_constant;
            assert!(
                (f64::from(result[channel]) - expected).abs() <= 1e-6 * expected,
                "{surface:?} through {air:?}: {result:?}, expected {expected}"
            );
        }
        if weight == 0.0 {
            assert_eq!(result[..3], surface[..3]);
        }
    }
}

/// A headless context, or `None` after saying so on a machine without a GPU
/// adapter, where GPU tests skip.
pub(super) fn gpu_context() -> Option<GpuContext> {
    match pollster::block_on(GpuContext::headless()) {
        Ok(context) => Some(context),
        Err(error) if error.is::<wgpu::RequestAdapterError>() => {
            // Not `eprintln!`, which libtest captures from passing tests.
            writeln!(std::io::stderr(), "skipped: no GPU adapter: {error}").ok();
            None
        }
        Err(error) => panic!("headless GPU context failed: {error:#}"),
    }
}

/// The compute kernel appended to the shared shader parts, so it calls the
/// functions the passes run. `EXPRESSION`, `VECTORS_PER_CASE` and
/// `WORKGROUP_SIZE` stand for the expression under test, the test vectors
/// each case holds and the constant below; `test_vertices` stands in for the
/// vertex Arena.
const KERNEL: &str = "
@group(0) @binding(0) var<storage, read> test_vectors: array<array<vec4<f32>, VECTORS_PER_CASE>>;
@group(0) @binding(1) var<storage, read_write> test_results: array<vec4<f32>>;
@group(0) @binding(2) var<storage, read> test_vertices: array<CookedVertex>;

@compute @workgroup_size(WORKGROUP_SIZE)
fn evaluate_test_vectors(@builtin(global_invocation_id) invocation: vec3<u32>) {
    let index = invocation.x;
    if index < arrayLength(&test_vectors) {
        let inputs = test_vectors[index];
        let input = inputs[0];
        test_results[index] = EXPRESSION;
    }
}
";

/// Invocations per workgroup.
const WORKGROUP_SIZE: u32 = 64;

/// Evaluates `expression`, WGSL of type `vec4<f32>` that reads its test
/// vector as `input` and may call any function of the shared parts, once per
/// element of `inputs` in one compute dispatch; returns the results in order.
fn evaluate(context: &GpuContext, expression: &str, inputs: &[[f32; 4]]) -> Vec<[f32; 4]> {
    evaluate_cases::<1>(context, expression, bytemuck::cast_slice(inputs), &[])
}

/// As `evaluate`, for cases of `VECTORS` test vectors each, which
/// `expression` reads as `inputs[0]` to `inputs[VECTORS - 1]`, and
/// `vertices`, if any, which it reads as `test_vertices`.
fn evaluate_cases<const VECTORS: usize>(
    context: &GpuContext,
    expression: &str,
    cases: &[[[f32; 4]; VECTORS]],
    vertices: &[CookedVertex],
) -> Vec<[f32; 4]> {
    let device = &context.device;
    let kernel = KERNEL
        .replace("WORKGROUP_SIZE", &WORKGROUP_SIZE.to_string())
        .replace("VECTORS_PER_CASE", &VECTORS.to_string())
        .replace("EXPRESSION", expression);
    let source = format!("{}\n{kernel}", shaders::SHARED.source());
    let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("Shader Function Harness"),
        source: wgpu::ShaderSource::Wgsl(source.into()),
    });
    let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
        label: Some("Shader Function Harness Pipeline"),
        layout: None,
        module: &module,
        entry_point: Some("evaluate_test_vectors"),
        compilation_options: Default::default(),
        cache: None,
    });

    let input_buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("Test Vectors"),
        size: size_of_val(cases) as wgpu::BufferAddress,
        usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    context
        .queue
        .write_buffer(&input_buffer, 0, bytemuck::cast_slice(cases));
    let size = (cases.len() * size_of::<[f32; 4]>()) as wgpu::BufferAddress;
    let output_buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("Test Results"),
        size,
        usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
        mapped_at_creation: false,
    });
    let read_back_buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("Test Results Read-back"),
        size,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    // As the vertex Arena holds them.
    let test_vertices = (!vertices.is_empty()).then(|| {
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Test Vertices"),
            size: size_of_val(vertices) as wgpu::BufferAddress,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        context
            .queue
            .write_buffer(&buffer, 0, bytemuck::cast_slice(vertices));
        buffer
    });
    let mut entries = vec![
        wgpu::BindGroupEntry {
            binding: 0,
            resource: input_buffer.as_entire_binding(),
        },
        wgpu::BindGroupEntry {
            binding: 1,
            resource: output_buffer.as_entire_binding(),
        },
    ];
    entries.extend(test_vertices.as_ref().map(|buffer| wgpu::BindGroupEntry {
        binding: 2,
        resource: buffer.as_entire_binding(),
    }));
    let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("Shader Function Harness Bind Group"),
        layout: &pipeline.get_bind_group_layout(0),
        entries: &entries,
    });

    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("Shader Function Harness Encoder"),
    });
    {
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor::default());
        pass.set_pipeline(&pipeline);
        pass.set_bind_group(0, &bind_group, &[]);
        pass.dispatch_workgroups((cases.len() as u32).div_ceil(WORKGROUP_SIZE), 1, 1);
    }
    encoder.copy_buffer_to_buffer(&output_buffer, 0, &read_back_buffer, 0, size);
    context.queue.submit(std::iter::once(encoder.finish()));

    let (sender, receiver) = std::sync::mpsc::channel();
    read_back_buffer.map_async(wgpu::MapMode::Read, .., move |result| {
        sender.send(result).ok();
    });
    device
        .poll(wgpu::PollType::wait_indefinitely())
        .expect("GPU poll failed");
    receiver
        .recv()
        .expect("the map callback ran")
        .expect("map the read-back buffer");
    let results = read_back_buffer
        .get_mapped_range(..)
        .expect("read the mapped results");
    bytemuck::cast_slice(&results).to_vec()
}
