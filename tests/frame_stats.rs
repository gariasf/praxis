use std::io::Write;
use std::time::Duration;

use praxis::cooked::{
    AssetId, AssetKind, AssetName, AssetSource, COOKED_CACHE_DIRECTORY, CookedCache,
};
use praxis::gpu::GpuContext;
use praxis::{GpuMemoryKind, ReferenceScene};

/// town's Instances and their triangles, as its generator places them
/// (`src/scenes/town.rs`).
const TOWN_INSTANCES: u32 = 205_671;
const TOWN_TRIANGLES: u32 = 11_008_780;
/// The Instances within `world`'s Load radius of its first camera, as its
/// generator places them (`src/scenes/world.rs`), and its 10,000 birds of
/// 24 triangles, and their triangles.
const WORLD_INSTANCES: u32 = 164_332;
const WORLD_TRIANGLES: u32 = 1_779_800;
/// The Far proxies of the 224 Chunks within `world`'s View distance of its
/// first camera, less the 8 within its Load radius, with their triangles as
/// cooked, and the ground past the View distance, two triangles.
const WORLD_FAR_FIELD_INSTANCES: u32 = 224 - 8 + 1;
const WORLD_FAR_FIELD_TRIANGLES: u32 = 396_018 + 2;

/// Frames per capture: one second at 60 Hz.
const FRAME_COUNT: usize = 60;

#[test]
fn capture_reports_the_pbr_sweep_frame_stats() {
    let context = match pollster::block_on(GpuContext::headless()) {
        Ok(context) => context,
        Err(error) if error.is::<wgpu::RequestAdapterError>() => {
            // Not `eprintln!`, which libtest captures from passing tests.
            writeln!(std::io::stderr(), "skipped: no GPU adapter: {error}").ok();
            return;
        }
        Err(error) => panic!("headless GPU context failed: {error:#}"),
    };

    let (_, frames) = praxis::capture(
        &context,
        ReferenceScene::PbrSweep,
        glam::DVec3::ZERO,
        160,
        90,
        praxis::RenderSwitches {
            probes: false,
            ..praxis::RenderSwitches::default()
        },
    )
    .expect("capture failed");
    assert_eq!(frames.len(), FRAME_COUNT);
    let last = frames.last().expect("no frame stats");

    // 60 Hz frames run one or two Ticks each, under the cap.
    assert!(frames.iter().all(|frame| frame.dropped_time.is_zero()));
    // Two rows of five spheres in one indirect draw: the depth pre-pass and
    // phase two's depth pass draw a phase each with one call, and the lit
    // pass both with one; each is followed by a call per phase it draws for
    // Thin Primitives and small Instances; then the tonemapping pass's one
    // triangle.
    assert_eq!(last.draw_calls, 8);
    // A slot per sphere, none freed.
    assert_eq!(last.instance_slots_in_use, 10);
    // Every frame writes the 144-byte camera and 32-byte light uniforms and
    // the sun and four point lights, 48 bytes each; only the first also
    // writes the ten 128-byte Instances and the 4-byte count of Instance
    // slots in use, submits the static TLAS's build, which uploads their ten
    // entries, each as its backend's instance record, and streams the
    // Chunks: the sphere Mesh's bytes in the Arenas, which the cook's
    // simplifier leaves a few apart between machines, its 236-byte Mesh
    // table entry and ten 80-byte Materials.
    let entry_bytes = match context.backend() {
        wgpu::Backend::Metal => 72,
        _ => 64,
    };
    let streamed_bytes = last.arena_bytes_in_use + 236 + 10 * 80;
    assert_eq!(
        frames[0].uploaded_bytes,
        10 * 128 + 144 + 32 + 5 * 48 + 4 + 10 * entry_bytes + streamed_bytes
    );
    assert_eq!(last.uploaded_bytes, 144 + 32 + 5 * 48);
    // The sphere's triangles: 48 × 24 quads of two triangles but one at each
    // pole.
    let triangles = 48 * 24 * 2 - 2 * 48;
    // Its BLAS, of the 25 rings of 49 vertices less the two the cook's weld
    // drops (below), at the adapter's compacted fraction of the bytes its
    // driver gives, rounded to a whole byte; the two static TLASes' 264,720
    // Instances each and the dynamic TLAS's 10,000 at theirs.
    let input = context.device().create_buffer(&wgpu::BufferDescriptor {
        label: Some("Frame Stats Size Query Input"),
        size: 64,
        usage: wgpu::BufferUsages::TLAS_INPUT,
        mapped_at_creation: false,
    });
    let sphere_blas_bytes = praxis::blas_bytes(
        context.device(),
        &input,
        wgpu::AccelerationStructureFlags::PREFER_FAST_TRACE
            | wgpu::AccelerationStructureFlags::ALLOW_COMPACTION,
        &wgpu::BlasTriangleGeometrySizeDescriptor {
            vertex_format: wgpu::VertexFormat::Float32x3,
            vertex_count: 25 * 49 - 2,
            index_format: Some(wgpu::IndexFormat::Uint32),
            index_count: Some(triangles as u32 * 3),
            flags: wgpu::AccelerationStructureGeometryFlags::OPAQUE,
        },
    );
    let tlas_bytes = |max_instances| {
        praxis::tlas_bytes(
            context.device(),
            &input,
            &wgpu::CreateTlasDescriptor {
                label: None,
                max_instances,
                flags: wgpu::AccelerationStructureFlags::PREFER_FAST_TRACE,
                update_mode: wgpu::AccelerationStructureUpdateMode::Build,
            },
        )
    };
    let compacted_blas_fraction = praxis::compacted_blas_fraction(&context.adapter_info());
    let acceleration_structure_bytes = (sphere_blas_bytes as f64 * compacted_blas_fraction).round()
        as u64
        + 2 * tlas_bytes(264_720)
        + tlas_bytes(10_000);
    // GPU memory by kind. The geometry Arenas: the Mesh pool's five, each its
    // share of the 80 MiB Budget in whole 4-byte words. The Resident tails: five
    // 1×1 neutral Textures, one per Channel (the spheres sample no other), RGBA8
    // but the normal Channel's RGBA16F, each a mip of 64 KiB or less; so nothing
    // in the texture pool.
    let geometry_arenas = 55_197_040 + 10_905_188 + 922_744 + 11_156_848 + 5_704_252;
    let resident_tails = 4 * 4 + 8;
    // The render targets: the 160×90 Depth32Float texture at 4 samples, its
    // 4x RGBA16F colour, which Apple GPUs keep in tile memory, so it counts
    // nothing on Metal, the RGBA16F HDR target it resolves into, the
    // R32Float depth pyramid from 80×45 down to 1×1 (80×45, 40×22, 20×11,
    // 10×5, 5×2, 2×1, 1×1), the shadow mask of two u32s a pixel for each of
    // two surfaces, a u32 a pixel of the samples that show the second, the
    // list of second surfaces, a u32 a pixel after its count, the
    // directional verdicts, a u32 a pixel, the list of shadow edges, as the
    // second surfaces', the surface normals' 4 bytes at each of 4
    // samples a pixel, and the contact term's: its R32Float depth chain of
    // 4 levels from 160×90 (160×90, 80×45, 40×22, 20×11), two u32s at each
    // of 80×45 found and 160×45 filtered across rows, and an f32 a pixel.
    let multisampled_color = match context.backend() {
        wgpu::Backend::Metal => 0,
        _ => 160 * 90 * 4 * 8,
    };
    let render_targets = 160 * 90 * 4 * 4
        + multisampled_color
        + 160 * 90 * 8
        + (3600 + 880 + 220 + 50 + 10 + 2 + 1) * 4
        + 2 * 160 * 90 * 8
        + 160 * 90 * 4
        + (160 * 90 + 1) * 4
        + 160 * 90 * 4
        + (160 * 90 + 1) * 4
        + 160 * 90 * 4 * 4
        + (14_400 + 3600 + 880 + 220) * 4
        + 80 * 45 * 8
        + 160 * 45 * 8
        + 160 * 90 * 4;
    // Staging: three slots of the first frame's 1700 uploaded bytes rounded
    // up to 2048. The load's staging is gone.
    let staging = 3 * 2048;
    // The scene and pass buffers: the Mesh table of 16,371 Meshes of 236
    // bytes, 222 Materials of 80 bytes and 285 Far proxies' Materials
    // beside them, the camera and light uniforms, the
    // light buffer of 4,893 lights of 48 bytes, 488,448 Instances of 128
    // bytes, the culling pass's 4-byte Instance slot count and 16-byte
    // offsets for each slot and block of 256 slots, of the phase's records
    // and of its Thin Primitives' packed indices, and visibility bit for
    // each slot, the frame's draw of 2^20 Meshlet records of 12 bytes, 2^25
    // packed indices of 4 bytes and 112 bytes of both phases' indirect
    // arguments, counts, phase two's offsets, the phase's dispatch and each
    // phase's Thin Primitives' arguments, and its 112-byte stand-in, the
    // shadow mask
    // pass's 4-byte overflow count and its two 12-byte dispatches and
    // stand-in, the tonemapping pass's 64×64 R8 dither mask, the Froxel
    // pass's lists, 32 × 18 × 32 of 128 u32s, and its 16 bytes of light
    // counts, the dynamic TLAS's markers' 4-byte result and its footprint's
    // 48-byte placement and grid of a bit for each of 1,024² cells, the
    // bend pass's 4,096 bends of 20 bytes, and the sky pass's 80-byte uniform,
    // its 32 bytes of the light at the ground and its 256 × 64, 32 × 32,
    // 192 × 108 and 32 × 32 × 32 tables of 8-byte texels.
    let scene_and_pass_buffers = 16_371 * 236
        + (222 + 285) * 80
        + 144
        + 32
        + 4893 * 48
        + 488_448 * 128
        + 4
        + (488_448 + 1908 + 2) * 16
        + 488_448 / 8
        + (1 << 20) * 12
        + (1 << 25) * 4
        + 112
        + 112
        + 4
        + 12
        + 12
        + 12
        + 64 * 64
        + 32 * 18 * 32 * 128 * 4
        + 16
        + 4
        + 48
        + 1024 * 1024 / 8
        + 4096 * 20
        + 80
        + 32
        + (256 * 64 + 32 * 32 + 192 * 108 + 32 * 32 * 32) * 8;
    let by_kind = [
        (GpuMemoryKind::GeometryArenas, geometry_arenas),
        (GpuMemoryKind::TexturePool, 0),
        (GpuMemoryKind::ResidentTails, resident_tails),
        (GpuMemoryKind::RenderTargets, render_targets),
        (
            GpuMemoryKind::AccelerationStructures,
            acceleration_structure_bytes,
        ),
        (GpuMemoryKind::Staging, staging),
        (GpuMemoryKind::SceneAndPassBuffers, scene_and_pass_buffers),
        (GpuMemoryKind::Probes, 0),
    ];
    for (kind, bytes) in by_kind {
        assert_eq!(
            last.gpu_memory_bytes_by_kind[kind as usize],
            bytes,
            "{}",
            kind.name()
        );
    }
    assert_eq!(
        last.gpu_memory_bytes,
        by_kind.iter().map(|&(_, bytes)| bytes).sum::<u64>()
    );
    // One UV sphere in the Arenas: its triangles of three u32s, and 25 rings
    // of 49 vertices of 28 bytes, less the one vertex at each pole that only
    // a dropped triangle used, which the cook's weld drops; and every LOD's
    // Meshlets as its Blob holds them, 20 bytes each, with a u32 per triangle
    // and per Meshlet vertex; and its one Primitive's 8-byte entry in its
    // Primitive table.
    let sphere = CookedCache::new(COOKED_CACHE_DIRECTORY)
        .mesh(AssetId::new(
            AssetSource::Scene(ReferenceScene::PbrSweep.name()),
            AssetKind::Mesh,
            AssetName::Name("sphere"),
        ))
        .expect("capture cooked the sphere");
    let meshlets = || {
        sphere
            .lods()
            .flat_map(|(_, _, primitives)| primitives)
            .flat_map(|primitive| &primitive.meshlets)
    };
    let meshlet_vertices: usize = meshlets().map(|meshlet| meshlet.vertices.len()).sum();
    let meshlet_triangles: usize = meshlets().map(|meshlet| meshlet.triangles.len()).sum();
    assert_eq!(
        last.arena_bytes_in_use,
        (25 * 49 - 2) * 28
            + triangles * 3 * 4
            + meshlets().count() as u64 * 20
            + meshlet_vertices as u64 * 4
            + meshlet_triangles as u64 * 4
            + 8
    );

    let timed: Vec<&str> = last
        .cpu_times
        .iter()
        .map(|(name, _)| name.as_str())
        .collect();
    for name in [
        "fly_camera",
        "propagate_world_transforms",
        "clear_just_pressed",
        "prepare_frame",
        "upload",
        "dynamic_tlas",
        "encode",
        "dynamic_tlas_submit",
        "submit",
    ] {
        assert!(timed.contains(&name), "no CPU time for {name}: {timed:?}");
    }
    // The systems and stages run one after another inside the frame.
    let summed: Duration = last.cpu_times.iter().map(|(_, time)| *time).sum();
    assert!(
        summed <= last.cpu_frame_time,
        "{summed:?} of system and stage time in a {:?} frame",
        last.cpu_frame_time
    );

    // Timestamp queries are in the Capability floor, so every frame read
    // back its passes' GPU time, none skipped: Metal reads a timestamp
    // resolved before its pass's submission completed as 0. The frame spans
    // its passes; nothing moves and nothing bends, so no frame builds the
    // dynamic TLAS, runs the bend pass or refits BLASes, the Probes are off,
    // so none updates them, and the scene has no sky: these take no time.
    // Phase two's pass over its Meshlet records appends nothing and its depth
    // pass draws nothing in a frame whose phase one drew every visible
    // Instance, and NVIDIA times an empty pass at 0.
    for (frame, stats) in frames.iter().enumerate() {
        assert_eq!(stats.gpu_readbacks_skipped, 0, "frame {frame}");
        let Some(gpu) = stats.gpu else {
            panic!("frame {frame} read back no GPU stats");
        };
        let passes: Vec<&str> = gpu.pass_times.iter().map(|&(pass, _)| pass).collect();
        assert_eq!(
            passes,
            [
                "dynamic_tlas_build",
                "bend_pass",
                "blas_refit",
                "culling_phase_one_slots",
                "culling_phase_one_triangles",
                "froxel_pass",
                "depth_prepass",
                "depth_pyramid_pass",
                "culling_phase_two_slots",
                "culling_phase_two_triangles",
                "phase_two_depth_pass",
                "shadow_mask_pass",
                "contact_pass",
                "sky_pass",
                "lit_pass",
                "tonemapping_pass",
                "probe_update"
            ],
            "frame {frame}"
        );
        for (pass, time) in gpu.pass_times {
            let idle = [
                "dynamic_tlas_build",
                "bend_pass",
                "blas_refit",
                "sky_pass",
                "probe_update",
            ];
            let runs = !idle.contains(&pass);
            let may_be_empty = ["culling_phase_two_triangles", "phase_two_depth_pass"]
                .contains(&pass)
                && gpu.phase_two_triangles_drawn == 0;
            assert!(
                (Duration::ZERO < time || may_be_empty) == runs
                    && time <= gpu.frame_time
                    // Under a second from frame 1 on: frame 0 can time
                    // first-use work such as shader compilation. On lavapipe
                    // it read 5.8 s, its compute passes seconds each, in the
                    // first of twenty runs on a fresh CI runner, and under
                    // 0.2 s in the other nineteen. A wrong tick period would
                    // misread every frame alike.
                    && (frame == 0 || gpu.frame_time < Duration::from_secs(1)),
                "frame {frame}: {pass} took {time:?} of {:?} on the GPU",
                gpu.frame_time
            );
        }
    }

    // wgpu allocates for every command encoder, so a count of 0 would mean
    // the allocator is not counting.
    assert!(last.heap_allocations > 0, "no heap allocations counted");

    let printed = last.to_string();
    assert!(printed.lines().count() <= 5, "over 5 lines:\n{printed}");
}

#[test]
fn the_contact_term_switch_leaves_out_the_contact_pass_alone() {
    let context = match pollster::block_on(GpuContext::headless()) {
        Ok(context) => context,
        Err(error) if error.is::<wgpu::RequestAdapterError>() => {
            writeln!(std::io::stderr(), "skipped: no GPU adapter: {error}").ok();
            return;
        }
        Err(error) => panic!("headless GPU context failed: {error:#}"),
    };
    let (_, frames) = praxis::capture(
        &context,
        ReferenceScene::PbrSweep,
        glam::DVec3::ZERO,
        160,
        90,
        praxis::RenderSwitches {
            probes: false,
            contact_term: false,
            ..praxis::RenderSwitches::default()
        },
    )
    .expect("capture failed");
    for (frame, stats) in frames.iter().enumerate() {
        let Some(gpu) = stats.gpu else {
            panic!("frame {frame} read back no GPU stats");
        };
        let time = |name: &str| {
            let timed = gpu.pass_times.iter().find(|&&(pass, _)| pass == name);
            timed.map(|&(_, time)| time).expect("a timed pass")
        };
        assert_eq!(time("contact_pass"), Duration::ZERO, "frame {frame}");
        assert!(time("shadow_mask_pass") > Duration::ZERO, "frame {frame}");
    }
}

/// On, the near rays hold two targets of 8 bytes for each 8 × 8 pixels of a
/// frame, and no pass reads what they find, so its image stays as it is.
#[test]
fn the_near_rays_switch_adds_their_two_targets_and_moves_no_pixel() {
    let context = match pollster::block_on(GpuContext::headless()) {
        Ok(context) => context,
        Err(error) if error.is::<wgpu::RequestAdapterError>() => {
            writeln!(std::io::stderr(), "skipped: no GPU adapter: {error}").ok();
            return;
        }
        Err(error) => panic!("headless GPU context failed: {error:#}"),
    };
    let captured = |near_rays| {
        let switches = praxis::RenderSwitches {
            near_rays,
            ..praxis::RenderSwitches::default()
        };
        let scene = ReferenceScene::PbrSweep;
        let (pixels, frames) =
            praxis::capture(&context, scene, glam::DVec3::ZERO, 160, 90, switches)
                .expect("capture failed");
        let bytes = frames.last().expect("a frame").gpu_memory_bytes_by_kind;
        (pixels, bytes[GpuMemoryKind::RenderTargets as usize])
    };
    let ((pixels_off, bytes_off), (pixels_on, bytes_on)) = (captured(false), captured(true));
    assert_eq!(bytes_on - bytes_off, 2 * 20 * 12 * 8);
    assert!(pixels_on == pixels_off);
}

/// Four Cascades of 32 × 16 × 32 Probes, under their own kind, within its
/// Budget: a Probe's irradiance, 8 × 8 texels of RGBA16F, its depth moments,
/// 16 × 16 of RG16F, each inside a gutter a texel wide, and its u32 of state,
/// 34,406,400 bytes a Cascade; its irradiance's gradient, a map like the
/// irradiance's, 13,107,200 bytes a Cascade; what the gradient is summed from:
/// the 378 edges of 32 bytes between the rays' cells, a u32 for each of the up
/// to 197 edges that each of the 64 irradiance texels has room to weigh, and a
/// `vec4<f32>` for each of those texels in each of the update's 2,048 slots;
/// their update's 8-byte uniform; the Cascades' of 128 bytes each; its 128 rays'
/// directions; its 2,048 slots and where each Cascade's next start; what the
/// frame's 262,144 rays found, 16 bytes each; its five u32 counts: of hits
/// whose fetched triangle misses their point, of Probes disabled, of
/// lights past a Light grid cell's 31 and past a hit's 4, and of Probes moved;
/// the Light grid's 16 × 8 × 16 cells a Cascade, each 128 bytes, its 31 lights
/// and their count;
/// and 64 bytes for each of the 64 boxes of Interior volumes and 80 for each
/// of their 64 Openings. Every frame holds house's two volumes and updates 2,048 Probes
/// of one Cascade with those rays, timed: first each Cascade's cycle of 8 in
/// turn, the finest's one longer, as its first traces the static
/// TLAS before its first build, then of every 16 frames the finest's in 12, the
/// next one's in 2 and each wider one's in 1. The last frame is then held, its
/// frames counted, one update each, until each Cascade has had 64, and no Tick
/// runs in them: room A, whose lamp would come on, stays dark, no pixel over
/// the dither's step and the haze's, which the sky's tables give the air
/// before its walls as if it stood in the open. On house,
/// whose walls are boxes scaled apart along each axis and whose door is a
/// Moving Instance, no hit fetches a triangle that misses its point; with the
/// switch off, none.
#[test]
fn the_probes_switch_counts_four_cascades_and_each_frame_updates_as_many_probes_of_one() {
    let context = match pollster::block_on(GpuContext::headless()) {
        Ok(context) => context,
        Err(error) if error.is::<wgpu::RequestAdapterError>() => {
            writeln!(std::io::stderr(), "skipped: no GPU adapter: {error}").ok();
            return;
        }
        Err(error) => panic!("headless GPU context failed: {error:#}"),
    };
    let captured = |probes| {
        let switches = praxis::RenderSwitches {
            probes,
            ..praxis::RenderSwitches::default()
        };
        let scene = ReferenceScene::House;
        praxis::capture(&context, scene, glam::DVec3::ZERO, 160, 90, switches)
            .expect("capture failed")
    };
    let ((_, off), (held_pixels, on)) = (captured(false), captured(true));
    let (last_off, last_on) = (off.last().unwrap(), on.last().unwrap());
    let probes_bytes = 4 * 34_406_400
        + 4 * 13_107_200
        + 378 * 32
        + 197 * 64 * 4
        + 2_048 * 64 * 16
        + 8
        + 4 * 128
        + 128 * 16
        + (2_048 + 4) * 4
        + 262_144 * 16
        + 4 * 5
        + 4 * 16 * 8 * 16 * (31 + 1) * 4
        + 64 * 64
        + 64 * 80;
    let bytes_of = |stats: &praxis::FrameStats, kind: GpuMemoryKind| {
        stats.gpu_memory_bytes_by_kind[kind as usize]
    };
    assert_eq!(bytes_of(last_on, GpuMemoryKind::Probes), probes_bytes);
    let budget = praxis::bench::Budgets::checked_in()
        .gpu_memory_bytes_by_kind
        .probes;
    assert!(probes_bytes <= budget, "{probes_bytes} over {budget}");
    for kind in GpuMemoryKind::ALL {
        if ![GpuMemoryKind::Probes, GpuMemoryKind::Staging].contains(&kind) {
            assert_eq!(
                bytes_of(last_on, kind),
                bytes_of(last_off, kind),
                "{kind:?}"
            );
        }
    }
    let update_time = |stats: &praxis::FrameStats| {
        let gpu = stats.gpu.expect("every frame read back its GPU stats");
        let pass_time = gpu
            .pass_times
            .into_iter()
            .find(|&(pass, _)| pass == "probe_update");
        pass_time.expect("the Probe update is a Timed pass").1
    };
    for stats in &on {
        assert_eq!(stats.probe_rays_traced, 262_144);
        assert_eq!(stats.probes_updated.iter().sum::<u32>(), 2_048);
        assert!(update_time(stats) > Duration::ZERO);
        let gpu = stats.gpu.expect("every frame read back its GPU stats");
        assert_eq!(gpu.probe_hits_off_their_triangle, 0, "frame {}", gpu.frame);
    }
    let updates_of = |frames: &[praxis::FrameStats], cascade: usize| {
        let updated = |stats: &&praxis::FrameStats| stats.probes_updated[cascade] > 0;
        frames.iter().filter(updated).count()
    };
    assert_eq!(
        [0, 1, 2, 3].map(|cascade| updates_of(&on[..33], cascade)),
        [9, 8, 8, 8]
    );
    assert_eq!(
        [0, 1, 2, 3].map(|cascade| updates_of(&on[33..49], cascade)),
        [12, 2, 1, 1]
    );
    let hold_counts: Vec<u32> = on.iter().map(|stats| stats.probe_hold_frames).collect();
    assert_eq!(hold_counts[..60], [0; 60]);
    assert_eq!(hold_counts[60..], (1..=256).collect::<Vec<_>>());
    assert_eq!(
        [0, 1, 2, 3].map(|cascade| updates_of(&on[60..], cascade)),
        [64; 4]
    );
    let brightest = (held_pixels
        .as_chunks::<4>()
        .0
        .iter()
        .flat_map(|pixel| &pixel[..3]))
    .max();
    assert!(brightest <= Some(&2), "{brightest:?}");
    assert!(off.iter().all(|stats| stats.probe_hold_frames == 0) && off.len() == 60);
    let disabled = |stats: &praxis::FrameStats| stats.gpu.unwrap().probes_disabled;
    assert_eq!((disabled(&on[0]), disabled(last_off)), (0, 0));
    let finest = (on.iter().rev()).find(|stats| stats.probes_updated[0] > 0);
    let finest_disabled = disabled(finest.expect("a frame updates the finest"));
    assert!(finest_disabled > 6_000, "{finest_disabled}");
    for stats in on.iter().chain(&off) {
        let volumes = (stats.interior_volumes, stats.interior_volumes_refused);
        assert_eq!(volumes, (2, 0));
    }
    for stats in &off {
        assert_eq!((stats.probes_updated, stats.probe_rays_traced), ([0; 4], 0));
        assert_eq!(update_time(stats), Duration::ZERO);
    }
}

/// On every Reference scene, each frame reads back from the GPU the
/// Instances and triangles its draw held, which equal the scene's
/// closed-form counts, none overflowed: every Instance in use is drawn, at
/// LOD 0, forced, as a coarser LOD's triangles are the simplifier's count.
/// far-coplanar's tiles, town, `world`'s settlement and house's rooms lie
/// partly out of any one view, so all four are drawn with culling off, which
/// their Goldens compare with culling on: the frame's draw holds every tile,
/// the whole town, every Instance within `world`'s Load radius with the
/// Far proxies past it and the ground past them, and the whole house.
/// After the first frame, each frame writes the Instances of what moves
/// alone, town's and `world`'s 10,000 birds among them, and those of the
/// Chunks `world`'s camera leaves, and leaves no Moving Instance out of the
/// dynamic TLAS; town's birds fill it, each uploading its entry every
/// frame.
#[test]
fn each_reference_scene_draws_its_closed_form_instances_and_triangles() {
    let context = match pollster::block_on(GpuContext::headless()) {
        Ok(context) => context,
        Err(error) if error.is::<wgpu::RequestAdapterError>() => {
            // Not `eprintln!`, which libtest captures from passing tests.
            writeln!(std::io::stderr(), "skipped: no GPU adapter: {error}").ok();
            return;
        }
        Err(error) => panic!("headless GPU context failed: {error:#}"),
    };

    // A sphere: 48 × 24 quads of two triangles but one at each pole; a crowd
    // figure, 40 × 65 of them. A ground plane or a quad: two triangles.
    // SciFiHelmet's and NormalTangentTest's cooked Meshes: 70,074 and
    // 23,322 indices.
    let (sphere_triangles, plane_triangles) = (48 * 24 * 2 - 2 * 48, 2);
    let figure_triangles = 40 * 65 * 2 - 2 * 40;
    let (helmet_triangles, normal_tangent_triangles) = (23_358, 7_774);
    for scene in ReferenceScene::ALL {
        if scene == ReferenceScene::Helmet && !std::path::Path::new(praxis::DEFAULT_MODEL).exists()
        {
            writeln!(std::io::stderr(), "skipped helmet: assets not fetched").ok();
            continue;
        }
        let switches = praxis::RenderSwitches {
            culling: !matches!(
                scene,
                ReferenceScene::Town
                    | ReferenceScene::FarCoplanar
                    | ReferenceScene::World
                    | ReferenceScene::House
            ),
            forced_lod: Some(0),
            probes: false,
            ..praxis::RenderSwitches::default()
        };
        let (_, frames) = praxis::capture(&context, scene, glam::DVec3::ZERO, 160, 90, switches)
            .expect("capture failed");
        let (instances, triangles, moving) = match scene {
            // Ten sweep helmets and the textured one.
            ReferenceScene::Helmet => (11, 11 * helmet_triangles, 0),
            ReferenceScene::PbrSweep => (10, 10 * sphere_triangles, 0),
            ReferenceScene::UvGrid | ReferenceScene::Minification => (1, plane_triangles, 0),
            ReferenceScene::NormalTangent => (1, normal_tangent_triangles, 0),
            // Two planes of 32 × 32 tiles.
            ReferenceScene::FarCoplanar => (2_048, 2_048 * plane_triangles, 0),
            ReferenceScene::Orrery => (5, 5 * sphere_triangles, 5),
            ReferenceScene::TextureWall => (100, 100 * plane_triangles, 0),
            // One Mesh of a ground plane and a sphere.
            ReferenceScene::Shadows => (1, plane_triangles + sphere_triangles, 0),
            // The ground and 100 figures; their shadow proxies, 16 a figure,
            // move with the sway but are not drawn.
            ReferenceScene::Crowd => (101, plane_triangles + 100 * figure_triangles, 1_600),
            // Every Instance its generator places, and their triangles; its
            // birds circle.
            ReferenceScene::Town => (TOWN_INSTANCES, TOWN_TRIANGLES, 10_000),
            // Every Instance of the Chunks within its Load radius of the
            // camera, as its generator places them, and their triangles,
            // and its Far field's; its birds circle.
            ReferenceScene::World => (
                WORLD_INSTANCES + WORLD_FAR_FIELD_INSTANCES,
                WORLD_TRIANGLES + WORLD_FAR_FIELD_TRIANGLES,
                10_000,
            ),
            // Its yard, two balls, a table of five cuboids, 17 boxes and its
            // door, a cuboid that is a Moving Instance.
            ReferenceScene::House => (
                22,
                plane_triangles + 2 * sphere_triangles + 5 * 12 + 18 * 12,
                1,
            ),
        };
        // The 144-byte camera, 32-byte light and 80-byte sky uniforms, the sun and the
        // 1,024 lamps' lights of 48 bytes, each bird's 128-byte Instance
        // and its dynamic TLAS entry, as its backend's instance record, and
        // the birds' footprint along the sun: its 48-byte placement and a
        // bit for each of its 1,024² cells.
        let entry_bytes = match context.backend() {
            wgpu::Backend::Metal => 72,
            _ => 64,
        };
        let footprint_bytes = 48 + 1024 * 1024 / 8;
        let town_upload =
            144 + 32 + 80 + 1025 * 48 + 10_000 * (128 + entry_bytes) + footprint_bytes;
        for (frame, stats) in frames.iter().enumerate() {
            let Some(gpu) = stats.gpu else {
                panic!("{} frame {frame} read back no GPU stats", scene.name());
            };
            // world's camera flies on, and a Chunk it leaves past the Load
            // radius is written to draw nothing, so only its first frame is
            // closed-form.
            let closed_form = scene != ReferenceScene::World || frame == 0;
            if closed_form {
                assert_eq!(
                    (
                        gpu.instances_drawn,
                        gpu.triangles_drawn,
                        gpu.instances_overflowed
                    ),
                    (instances, triangles, 0),
                    "{} frame {frame}",
                    scene.name()
                );
            }
            assert_eq!(
                gpu.instances_overflowed,
                0,
                "{} frame {frame}: Instances overflowed",
                scene.name()
            );
            if frame > 0 {
                assert!(
                    stats.instances_written == moving
                        || !closed_form && stats.instances_written > moving,
                    "{} frame {frame}: {} Instances written",
                    scene.name(),
                    stats.instances_written
                );
                assert_eq!(
                    stats.moving_instances_left_out,
                    0,
                    "{} frame {frame}: Moving Instances left out",
                    scene.name()
                );
                if scene == ReferenceScene::Town {
                    assert_eq!(stats.uploaded_bytes, town_upload, "town frame {frame}");
                }
            }
        }
    }
}

/// The orrery's five spheres are Moving Instances: every frame writes their
/// Instances and uploads their dynamic TLAS entries, each as its backend's
/// instance record, which wgpu-core converts it to, and leaves none of them
/// out.
#[test]
fn the_orrerys_moving_instances_upload_their_dynamic_tlas_entries_every_frame() {
    let context = match pollster::block_on(GpuContext::headless()) {
        Ok(context) => context,
        Err(error) if error.is::<wgpu::RequestAdapterError>() => {
            // Not `eprintln!`, which libtest captures from passing tests.
            writeln!(std::io::stderr(), "skipped: no GPU adapter: {error}").ok();
            return;
        }
        Err(error) => panic!("headless GPU context failed: {error:#}"),
    };
    let (_, frames) = praxis::capture(
        &context,
        ReferenceScene::Orrery,
        glam::DVec3::ZERO,
        160,
        90,
        praxis::RenderSwitches {
            probes: false,
            ..praxis::RenderSwitches::default()
        },
    )
    .expect("capture failed");
    let last = frames.last().expect("no frame stats");
    // `MTLIndirectAccelerationStructureInstanceDescriptor`, or
    // `VkAccelerationStructureInstanceKHR`.
    let entry_bytes = match context.backend() {
        wgpu::Backend::Metal => 72,
        _ => 64,
    };
    assert_eq!(last.moving_instances_left_out, 0);
    // Every frame builds it: its entries are uploaded, its recording and its
    // submit are timed on the CPU, and its build on the GPU, within the
    // frame. The build's time starts at the end of the frame before, so a
    // build that finishes while that frame's passes still run reads 0, as
    // the Baseline's does.
    for (frame, stats) in frames.iter().enumerate() {
        // The 144-byte camera and 32-byte light uniforms, the sun and four
        // point lights, 48 bytes each, the five 128-byte Instances and their
        // entries, their footprint along the sun, a 48-byte placement and a
        // bit for each of its 1,024² cells, and on the first frame the
        // 4-byte Instance slot count and the grid Texture's move to its whole
        // chain's class: its Resident tail, mips 3 on of 2,048², in 16-byte
        // blocks, 64², 32², … 2² of them, then 1 at each of the last three
        // mips.
        let first_frame = if frame == 0 {
            4 + 16 * (4096 + 1024 + 256 + 64 + 16 + 4 + 3)
        } else {
            0
        };
        assert_eq!(
            stats.uploaded_bytes,
            144 + 32 + 5 * 48 + 5 * 128 + 5 * entry_bytes + 48 + 1024 * 1024 / 8 + first_frame,
            "frame {frame}"
        );
        let timed: Vec<&str> = stats
            .cpu_times
            .iter()
            .map(|(name, _)| name.as_str())
            .collect();
        for stage in ["dynamic_tlas", "dynamic_tlas_submit"] {
            assert!(
                timed.contains(&stage),
                "frame {frame}: no CPU time for {stage}"
            );
        }
        let Some(gpu) = stats.gpu else {
            panic!("frame {frame} read back no GPU stats");
        };
        let (pass, build) = gpu.pass_times[0];
        assert_eq!(pass, "dynamic_tlas_build", "frame {frame}");
        assert!(
            build <= gpu.frame_time,
            "frame {frame}: the build took {build:?} of {:?}",
            gpu.frame_time
        );
    }
}

/// On the Reference scenes whose camera moves every frame, the first frame
/// writes every Instance and the camera's motion writes none after it
/// (ADR 0003).
#[test]
fn camera_motion_writes_no_instances() {
    let context = match pollster::block_on(GpuContext::headless()) {
        Ok(context) => context,
        Err(error) if error.is::<wgpu::RequestAdapterError>() => {
            // Not `eprintln!`, which libtest captures from passing tests.
            writeln!(std::io::stderr(), "skipped: no GPU adapter: {error}").ok();
            return;
        }
        Err(error) => panic!("headless GPU context failed: {error:#}"),
    };

    for (scene, instances) in [(ReferenceScene::PbrSweep, 10), (ReferenceScene::UvGrid, 1)] {
        let (_, frames) = praxis::capture(
            &context,
            scene,
            glam::DVec3::ZERO,
            160,
            90,
            praxis::RenderSwitches {
                probes: false,
                ..praxis::RenderSwitches::default()
            },
        )
        .expect("capture failed");
        let written: Vec<u32> = frames.iter().map(|frame| frame.instances_written).collect();
        assert_eq!(written[0], instances, "{}", scene.name());
        assert!(
            written[1..].iter().all(|&count| count == 0),
            "{} wrote Instances after its first frame: {written:?}",
            scene.name()
        );
    }
}

/// The pbr sweep loads its Chunk in its first frame, whose static Instances
/// the static TLAS's worker builds into the spare, which a capture waits
/// for: that frame submits the build and reports the worker's time on it,
/// and the next binds it, a frame after the Chunk loaded. No other frame
/// builds or binds one.
#[test]
fn a_chunk_loaded_in_the_first_frame_is_traced_from_the_second() {
    let context = match pollster::block_on(GpuContext::headless()) {
        Ok(context) => context,
        Err(error) if error.is::<wgpu::RequestAdapterError>() => {
            // Not `eprintln!`, which libtest captures from passing tests.
            writeln!(std::io::stderr(), "skipped: no GPU adapter: {error}").ok();
            return;
        }
        Err(error) => panic!("headless GPU context failed: {error:#}"),
    };
    let (_, frames) = praxis::capture(
        &context,
        ReferenceScene::PbrSweep,
        glam::DVec3::ZERO,
        160,
        90,
        praxis::RenderSwitches {
            probes: false,
            ..praxis::RenderSwitches::default()
        },
    )
    .expect("capture failed");
    let built: Vec<usize> = (0..frames.len())
        .filter(|&frame| !frames[frame].static_tlas_build_time.is_zero())
        .collect();
    assert_eq!(built, [0]);
    let traced: Vec<(usize, u32)> = frames
        .iter()
        .enumerate()
        .filter_map(|(frame, stats)| Some((frame, stats.frames_until_traced?)))
        .collect();
    assert_eq!(traced, [(1, 1)]);
}
