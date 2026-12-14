//! Goldens: each Reference scene with a Golden frame
//! (`ReferenceScene::golden_frames`) matches its committed images in
//! `tests/goldens/<key>/`: `<scene>.png` at its first, and
//! `<scene>-frame-<n>.png` at each later one. The key is the backend, plus
//! `-cpu` on a software driver: `metal` is recorded on the M4 Pro, and
//! `vulkan-cpu` on CI's lavapipe (the Mesa pinned in `.github/workflows/ci.yml`).
//! Each scene shifted by 100 km must also match its origin Golden, and each
//! with culling off must match its capture with culling on, so culling
//! removes no visible Instance, as each lit with every light at every pixel
//! must match it lit through Froxel lists, both with shadow rays off, so no
//! list misses a light that reaches its Froxel. Every scene takes both checks
//! at its checked frames (`ReferenceScene::checked_frames`), with the Probes
//! off, whose light neither culling nor the Froxel lists change.
//! Each scene with LOD 0 forced must match its Golden too, or, where LOD
//! selection changes the image, the LOD 0 Golden beside it,
//! `<golden>-lod-0.png`: selection changes nothing an Instance at LOD 0 draws.
//! The helmet scene has no Golden frame, since its source is fetched, and
//! takes those two checks where it is fetched.
//! A Golden is a reviewed capture from `praxis::golden_captures`, along the
//! route the lit and shifted captures compared with it take too, since the
//! Chunks a frame requests and where its Probes rest depend on the route to
//! it; so it catches regressions, not errors already present when it was
//! recorded.
//!
//! `PRAXIS_UPDATE_GOLDENS=1 cargo test --test goldens` rewrites the current
//! key's Goldens and prints the scenes whose image changed. Without the
//! variable the test only compares; on a mismatch it writes a difference
//! image and the capture under `target/tmp/golden-differences/<key>/`, and a
//! scene with no Golden yet writes its capture there. With
//! `PRAXIS_REQUIRE_GOLDENS=1`, as on CI, a missing adapter or Golden directory
//! fails instead of skipping. `PRAXIS_GOLDENS_SCENES` names the scenes to
//! compare, comma-separated, each as `<scene>` or one of its checked frames
//! as `<scene>@<frame>`; CI's Goldens shards (`scripts/ci-test-shard.sh`)
//! split every scene and frame between them, each once. A Golden frame
//! named alone is still drawn after the scene's Golden frames before it,
//! along the route its Golden was recorded on.
//!
//! `README.md` shows each scene's Metal Golden by linking it, and a test here
//! fails when its links and the scenes checked disagree.

use std::io::Write;
use std::path::Path;
use std::time::Instant;

use praxis::gpu::GpuContext;
use praxis::{ReferenceScene, RenderSwitches};

/// The capture command's default size.
const WIDTH: u32 = 640;
const HEIGHT: u32 = 360;

/// The 100 km check (ADR 0014): each scene, shifted with its camera by this
/// much, matches its origin Golden, so no World position reaches the GPU in
/// f32. The shift is whole 64 m anchor cells (1563 of them), so the shifted
/// scene keeps its offsets and composes bit for bit as at the origin; a
/// shift within a cell rounds offsets differently, which the shader-function
/// oracle bounds instead.
const FAR_SHIFT: glam::DVec3 = glam::DVec3::new(100_032.0, 0.0, 100_032.0);

/// Pixels per frame that may differ between culling on and off on a
/// software driver. lavapipe resolves one sample of `town`'s frame 1200
/// differently depending on which triangles the frame's draw holds: drawing
/// more Instances than culling does can bring the difference back, which a
/// missing Instance could not.
const SOFTWARE_UNCULLED_PIXELS: usize = 1;

/// Pixels per frame that may differ between culling on and off on a
/// hardware driver: none. The depth passes, which write the surface normals,
/// and the lit pass each read a flat input, so the M4 Pro merges neither's
/// fragments, and every sample's normals come from the triangle the lit pass
/// shades there, whichever draws hold the culling phases' Instances
/// (ADR 0019).
const HARDWARE_UNCULLED_PIXELS: usize = 0;

const UPDATE_GOLDENS_VARIABLE: &str = "PRAXIS_UPDATE_GOLDENS";
const REQUIRE_GOLDENS_VARIABLE: &str = "PRAXIS_REQUIRE_GOLDENS";
const SCENES_VARIABLE: &str = "PRAXIS_GOLDENS_SCENES";

fn variable_is_set(name: &str) -> bool {
    std::env::var_os(name).is_some_and(|value| value == "1")
}

/// Skips the test, or fails it when `PRAXIS_REQUIRE_GOLDENS=1`, so a CI
/// runner that lost its driver cannot pass by comparing nothing.
fn skip(reason: &str) {
    assert!(
        !variable_is_set(REQUIRE_GOLDENS_VARIABLE),
        "{reason}, and {REQUIRE_GOLDENS_VARIABLE}=1"
    );
    // Not `eprintln!`, which libtest captures from passing tests.
    writeln!(std::io::stderr(), "skipped: {reason}").ok();
}

#[test]
fn reference_scenes_match_their_goldens() {
    let scenes = compared_scenes(std::env::var(SCENES_VARIABLE).ok().as_deref());
    let context = match pollster::block_on(GpuContext::headless()) {
        Ok(context) => context,
        Err(error) if error.is::<wgpu::RequestAdapterError>() => {
            skip(&format!("no GPU adapter: {error}"));
            return;
        }
        Err(error) => panic!("headless GPU context failed: {error:#}"),
    };
    let key = praxis::golden_key(context.backend(), context.device_type());
    let software = context.device_type() == wgpu::DeviceType::Cpu;
    // Each capture takes a device of its own (`fresh_context`).
    drop(context);
    let unculled_pixels_allowed = if software {
        SOFTWARE_UNCULLED_PIXELS
    } else {
        HARDWARE_UNCULLED_PIXELS
    };
    let golden_directory = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join(praxis::GOLDEN_DIRECTORY)
        .join(&key);

    if variable_is_set(UPDATE_GOLDENS_VARIABLE) {
        update_goldens(&golden_directory);
        return;
    }
    if !golden_directory.exists() {
        skip(&format!(
            "no Goldens for {key}; record them with \
             {UPDATE_GOLDENS_VARIABLE}=1 cargo test --test goldens"
        ));
        return;
    }

    let difference_directory = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("golden-differences")
        .join(&key);
    let mut failures = Vec::new();
    let helmet_is_fetched = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join(praxis::DEFAULT_MODEL)
        .exists();
    let probes_off = RenderSwitches {
        probes: false,
        ..RenderSwitches::default()
    };
    for (scene, frames) in scenes {
        if scene == ReferenceScene::Helmet && !helmet_is_fetched {
            writeln!(std::io::stderr(), "skipped helmet: assets not fetched").ok();
            continue;
        }
        let started = Instant::now();
        let frames = frames.as_slice();
        let culled = capture_frames(scene, glam::DVec3::ZERO, frames, probes_off);
        let unculled = capture_frames(
            scene,
            glam::DVec3::ZERO,
            frames,
            RenderSwitches {
                culling: false,
                ..probes_off
            },
        );
        // With shadow rays off, as M3 judges the Froxel lists.
        let unshadowed = RenderSwitches {
            shadow_rays: false,
            ..probes_off
        };
        let froxel_lit = capture_frames(scene, glam::DVec3::ZERO, frames, unshadowed);
        let brute_force = capture_frames(
            scene,
            glam::DVec3::ZERO,
            frames,
            RenderSwitches {
                froxel_lights: false,
                ..unshadowed
            },
        );
        for (index, frame) in frames.iter().enumerate() {
            let suffix = if scene.checked_frames().len() == 1 {
                String::new()
            } else {
                format!("-frame-{frame}")
            };
            failures.extend(mismatch(
                &culled[index],
                &unculled[index],
                &format!("{}-unculled{suffix}", scene.name()),
                unculled_pixels_allowed,
                &difference_directory,
            ));
            failures.extend(mismatch(
                &froxel_lit[index],
                &brute_force[index],
                &format!("{}-brute-force{suffix}", scene.name()),
                0,
                &difference_directory,
            ));
        }
        let golden_frames: Vec<u32> = scene
            .golden_frames()
            .iter()
            .copied()
            .filter(|frame| frames.contains(frame))
            .collect();
        let Some(&last_frame) = golden_frames.last() else {
            print_seconds(scene, frames, started);
            continue;
        };
        let golden_frames = golden_frames.as_slice();
        let route = route_to(scene, last_frame);
        // Matches `praxis::golden_captures`, which draws the first Golden
        // frame on a device of its own.
        let golden_captures_route: Vec<u32> = (route.iter().copied())
            .filter(|frame| {
                golden_frames.contains(frame) || scene.golden_frames().first() != Some(frame)
            })
            .collect();
        let lit = captures_along(&golden_captures_route, golden_frames, |route| {
            golden_captures(scene, route, glam::DVec3::ZERO)
        });
        let shifted = captures_along(&golden_captures_route, golden_frames, |route| {
            golden_captures(scene, route, FAR_SHIFT)
        });
        let lod_0 = captures_along(&route, golden_frames, |route| {
            capture_frames(scene, glam::DVec3::ZERO, route, lod_0_forced())
        });
        for (((&frame, lit), shifted), lod_0) in
            golden_frames.iter().zip(&lit).zip(&shifted).zip(&lod_0)
        {
            let label = golden_label(scene, frame);
            let golden_path = golden_directory.join(format!("{label}.png"));
            if !golden_path.exists() {
                // Saved so a Golden for a machine one cannot run locally (CI's
                // lavapipe) can be taken from the job's artifact.
                std::fs::create_dir_all(&difference_directory).expect("difference directory");
                let actual_path = difference_directory.join(format!("{label}-actual.png"));
                lit.save(&actual_path).expect("write capture");
                failures.push(format!(
                    "{label}: no Golden at {}; capture {}",
                    golden_path.display(),
                    actual_path.display()
                ));
                continue;
            }
            let golden = image::open(&golden_path)
                .unwrap_or_else(|error| {
                    panic!("Golden {} unreadable: {error}", golden_path.display())
                })
                .into_rgba8();
            failures.extend(mismatch(&golden, lit, &label, 0, &difference_directory));
            failures.extend(mismatch(
                &golden,
                shifted,
                &format!("{label}-100km"),
                0,
                &difference_directory,
            ));
            let lod_0_label = lod_0_label(&label);
            let lod_0_golden = image::open(golden_directory.join(format!("{lod_0_label}.png")))
                .map_or(golden, image::DynamicImage::into_rgba8);
            failures.extend(mismatch(
                &lod_0_golden,
                lod_0,
                &lod_0_label,
                0,
                &difference_directory,
            ));
        }
        print_seconds(scene, frames, started);
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// Prints how long `scene`'s checks at `frames` took since `started`.
fn print_seconds(scene: ReferenceScene, frames: &[u32], started: Instant) {
    writeln!(
        std::io::stderr(),
        "{} at {frames:?}: {:.0} s",
        scene.name(),
        started.elapsed().as_secs_f64()
    )
    .ok();
}

/// Compares `actual` with `golden`; on more than `allowed_pixels` differing,
/// writes the difference image and the capture under `directory` as
/// `<label>-difference.png` and `<label>-actual.png`, and describes it.
fn mismatch(
    golden: &image::RgbaImage,
    actual: &image::RgbaImage,
    label: &str,
    allowed_pixels: usize,
    directory: &Path,
) -> Option<String> {
    assert_eq!(
        golden.dimensions(),
        actual.dimensions(),
        "{label} Golden size differs from the capture"
    );
    let difference = praxis::compare_images(golden.as_raw(), actual.as_raw());
    if difference.differing_pixels <= allowed_pixels {
        return None;
    }
    std::fs::create_dir_all(directory).expect("difference directory");
    let difference_path = directory.join(format!("{label}-difference.png"));
    let difference_pixels = praxis::difference_image(golden.as_raw(), actual.as_raw());
    image::RgbaImage::from_raw(actual.width(), actual.height(), difference_pixels)
        .expect("a difference image is the capture's size")
        .save(&difference_path)
        .expect("write difference image");
    actual
        .save(directory.join(format!("{label}-actual.png")))
        .expect("write capture");
    Some(format!(
        "{label}: {} pixels differ by more than {} (max channel delta {}); difference image {}",
        difference.differing_pixels,
        praxis::GOLDEN_TOLERANCE,
        difference.max_channel_delta,
        difference_path.display()
    ))
}

/// A device of its own for one capture, so no capture runs pipelines its
/// device has built before. On the RTX 2070 SUPER under Vulkan, a device that
/// builds the shadow mask pass's pipelines again, from the same shader,
/// sometimes evaluates their floating-point expressions with other rounding
/// for some of the draws that follow: a comparison within that rounding of
/// its threshold goes the other way, and a few pixels of the frame with it.
/// Drawing two frames of `town` 16 times each in every `State`, 15 of 480
/// `State`s on shared devices gave a frame two shadow masks from the same
/// depths, normals and uniforms, none of them its device's first `State`;
/// none of 72,010 draws on six fresh devices did, the longest-lived drawing
/// for 11 minutes. With the floating-point sums, products, quotients and dot
/// products of the pass's shader decorated `NoContraction`, none of 576
/// `State`s did, beside 17 of 576 without it.
/// Vulkan lets an implementation rearrange floating-point operations unless
/// they carry the decoration (Vulkan specification, appendix SPIR-V
/// Environment, Evaluation of Expressions
/// [ref:vulkan-spirv-evaluation-of-expressions]), and naga writes it for no
/// WGSL, so the engine cannot hold the driver to one rounding. Under DX12,
/// none of 96 captures on shared devices differed. Here it would make two
/// captures differ by which of them it hit, whatever culling and the Froxel
/// lists do.
fn fresh_context() -> GpuContext {
    pollster::block_on(GpuContext::headless())
        .unwrap_or_else(|error| panic!("headless GPU context failed: {error:#}"))
}

/// `frames`, Golden frames of `scene`, as `praxis::golden_captures` renders
/// them, moved with its camera by `shift`, at the Goldens' size.
fn golden_captures(
    scene: ReferenceScene,
    frames: &[u32],
    shift: glam::DVec3,
) -> Vec<image::RgbaImage> {
    praxis::golden_captures(
        scene,
        frames,
        shift,
        WIDTH,
        HEIGHT,
        RenderSwitches::default(),
    )
    .expect("capture failed")
    .into_iter()
    .map(|pixels| image::RgbaImage::from_raw(WIDTH, HEIGHT, pixels).expect("WIDTH × HEIGHT pixels"))
    .collect()
}

/// The Golden frames of `scene` up to `last_frame`, which `update_goldens`
/// draws on one route with LOD 0 forced.
fn route_to(scene: ReferenceScene, last_frame: u32) -> Vec<u32> {
    (scene.golden_frames().iter().copied())
        .filter(|&frame| frame <= last_frame)
        .collect()
}

/// The captures of `frames` among those `capture` returns, one per frame of
/// `route`.
fn captures_along(
    route: &[u32],
    frames: &[u32],
    capture: impl FnOnce(&[u32]) -> Vec<image::RgbaImage>,
) -> Vec<image::RgbaImage> {
    (route.iter().zip(capture(route)))
        .filter(|(frame, _)| frames.contains(frame))
        .map(|(_, capture)| capture)
        .collect()
}

/// The name of `scene`'s Golden at `frame`, without its extension: its
/// first Golden frame's is the scene's name.
fn golden_label(scene: ReferenceScene, frame: u32) -> String {
    if scene.golden_frames().first() == Some(&frame) {
        scene.name().to_owned()
    } else {
        format!("{}-frame-{frame}", scene.name())
    }
}

/// Every Instance drawing LOD 0.
fn lod_0_forced() -> RenderSwitches {
    RenderSwitches {
        forced_lod: Some(0),
        ..RenderSwitches::default()
    }
}

/// The name of the LOD 0 Golden beside the Golden named `label`, which a
/// scene has only where LOD selection changes its image.
fn lod_0_label(label: &str) -> String {
    format!("{label}-lod-0")
}

/// The pixels `praxis::capture_frames` renders of `scene`, moved with its
/// camera by `shift`, at `frames`, at the Goldens' size, as `switches` set,
/// on a device of its own.
fn capture_frames(
    scene: ReferenceScene,
    shift: glam::DVec3,
    frames: &[u32],
    switches: RenderSwitches,
) -> Vec<image::RgbaImage> {
    praxis::capture_frames(
        &fresh_context(),
        scene,
        shift,
        WIDTH,
        HEIGHT,
        frames,
        switches,
    )
    .expect("capture failed")
    .into_iter()
    .map(|pixels| image::RgbaImage::from_raw(WIDTH, HEIGHT, pixels).expect("WIDTH × HEIGHT pixels"))
    .collect()
}

/// The README's link to a scene's Golden, relative to the repository root.
const README_GOLDEN_PREFIX: &str = "tests/goldens/metal/";

/// The scenes `selection` names, each with the checked frames it names, in
/// `ReferenceScene::ALL`'s order: a comma-separated list of scene names,
/// each naming every checked frame of its scene, or of `<scene>@<frame>`,
/// naming one. With none, every scene and frame.
fn compared_scenes(selection: Option<&str>) -> Vec<(ReferenceScene, Vec<u32>)> {
    let named: Vec<(ReferenceScene, Option<u32>)> = match selection {
        None => ReferenceScene::ALL
            .into_iter()
            .map(|scene| (scene, None))
            .collect(),
        Some(selection) => selection.split(',').map(selection_entry).collect(),
    };
    ReferenceScene::ALL
        .into_iter()
        .filter_map(|scene| {
            let frames: Vec<u32> = scene
                .checked_frames()
                .iter()
                .copied()
                .filter(|&frame| {
                    named.iter().any(|&(named_scene, named_frame)| {
                        named_scene == scene && named_frame.is_none_or(|named| named == frame)
                    })
                })
                .collect();
            (!frames.is_empty()).then_some((scene, frames))
        })
        .collect()
}

/// The scene one entry of `PRAXIS_GOLDENS_SCENES` names, and its frame if
/// it names one.
fn selection_entry(entry: &str) -> (ReferenceScene, Option<u32>) {
    let (name, frame) = match entry.split_once('@') {
        Some((name, frame)) => (
            name,
            Some(frame.parse().unwrap_or_else(|error| {
                panic!("{SCENES_VARIABLE} names no frame in {entry:?}: {error}")
            })),
        ),
        None => (entry, None),
    };
    let scene = ReferenceScene::from_name(name)
        .unwrap_or_else(|| panic!("{SCENES_VARIABLE} names no Reference scene: {name:?}"));
    if let Some(frame) = frame {
        assert!(
            scene.checked_frames().contains(&frame),
            "{SCENES_VARIABLE} names {frame}, not a checked frame of {name}"
        );
    }
    (scene, frame)
}

#[test]
fn a_selection_names_scenes_with_every_checked_frame_or_one() {
    let every_scene = compared_scenes(None);
    assert_eq!(
        every_scene
            .iter()
            .map(|(scene, _)| *scene)
            .collect::<Vec<_>>(),
        ReferenceScene::ALL
    );
    assert!(every_scene.contains(&(ReferenceScene::World, vec![59, 300, 599, 1500])));
    assert_eq!(
        compared_scenes(Some("world@1500,town,world@300")),
        [
            (
                ReferenceScene::Town,
                vec![59, 300, 500, 700, 900, 1200, 1500, 1800]
            ),
            (ReferenceScene::World, vec![300, 1500]),
        ]
    );
    for unknown in [
        "",
        "!world",
        "world,",
        "no-such-scene",
        "world@60",
        "world@",
    ] {
        assert!(
            std::panic::catch_unwind(|| compared_scenes(Some(unknown))).is_err(),
            "{unknown:?}"
        );
    }
}

/// The selection each Goldens shard of CI's test script compares, from its
/// lines `  goldens-<n>) goldens_shard '<selection>' ;;`.
fn ci_goldens_selections(script: &str) -> Vec<&str> {
    script
        .lines()
        .filter(|line| line.starts_with("  goldens-"))
        .map(|line| {
            let (_, quoted) = line
                .split_once(") goldens_shard '")
                .unwrap_or_else(|| panic!("a Goldens shard with no selection: {line}"));
            let (selection, _) = quoted
                .split_once('\'')
                .expect("the selection's closing quote");
            selection
        })
        .collect()
}

#[test]
fn ci_goldens_shards_compare_every_scene_and_frame_once() {
    let script = std::fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("scripts/ci-test-shard.sh"),
    )
    .expect("CI's test script");
    let selections = ci_goldens_selections(&script);
    assert!(selections.len() > 1, "{selections:?}");
    let pairs = |selection| {
        compared_scenes(selection)
            .into_iter()
            .flat_map(|(scene, frames)| frames.into_iter().map(move |frame| (scene, frame)))
    };
    let mut compared: Vec<_> = selections
        .into_iter()
        .flat_map(|selection| pairs(Some(selection)))
        .collect();
    compared.sort_by_key(|&(scene, frame)| (scene.name(), frame));
    let mut every: Vec<_> = pairs(None).collect();
    every.sort_by_key(|&(scene, frame)| (scene.name(), frame));
    assert_eq!(compared, every);
    for scene in ReferenceScene::ALL {
        for frame in scene.golden_frames() {
            assert!(
                scene.checked_frames().contains(frame),
                "{} checks no Golden frame {frame}",
                scene.name()
            );
        }
    }
}

/// The Reference scenes with a Golden frame.
fn scenes_with_goldens() -> impl Iterator<Item = ReferenceScene> {
    ReferenceScene::ALL
        .into_iter()
        .filter(|scene| !scene.golden_frames().is_empty())
}

/// What disagrees between `readme` and the scenes with a Golden: a scene
/// the README does not show by one of its Goldens, or shows more than once,
/// a file it shows that is no scene's Golden, and a linked Golden absent
/// from `root`. A link counts only as the prefix, a Golden's name and `.png`.
fn readme_disagreements(readme: &str, root: &Path) -> Vec<String> {
    let linked: Vec<&str> = readme
        .split(README_GOLDEN_PREFIX)
        .skip(1)
        .filter_map(|after_prefix| {
            let name_length = after_prefix
                .find(|character: char| !(character.is_ascii_alphanumeric() || character == '-'))
                .unwrap_or(after_prefix.len());
            let (golden, rest) = after_prefix.split_at(name_length);
            (!golden.is_empty() && rest.starts_with(".png")).then_some(golden)
        })
        .collect();
    let scene_shown_by = |golden: &str| {
        scenes_with_goldens()
            .find(|&scene| {
                (scene.golden_frames().iter()).any(|&frame| golden_label(scene, frame) == golden)
            })
            .map(ReferenceScene::name)
    };
    let mut disagreements = Vec::new();
    for scene in scenes_with_goldens().map(ReferenceScene::name) {
        match linked
            .iter()
            .filter(|golden| scene_shown_by(golden) == Some(scene))
            .count()
        {
            0 => disagreements.push(format!("README.md does not show a Golden of {scene}")),
            1 => {}
            _ => disagreements.push(format!("README.md shows {scene} more than once")),
        }
    }
    for golden in &linked {
        if scene_shown_by(golden).is_none() {
            disagreements.push(format!(
                "README.md shows {golden}, which is no scene's Golden"
            ));
        }
        let path = root.join(format!("{README_GOLDEN_PREFIX}{golden}.png"));
        if !path.exists() {
            disagreements.push(format!(
                "README.md links {}, which is absent",
                path.display()
            ));
        }
    }
    disagreements
}

#[test]
fn readme_shows_each_scene_golden() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let readme = std::fs::read_to_string(root.join("README.md")).expect("README.md");
    let disagreements = readme_disagreements(&readme, root);
    assert!(disagreements.is_empty(), "{}", disagreements.join("\n"));
}

#[test]
fn readme_disagreements_name_missing_repeated_unchecked_and_absent_goldens() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let readme = std::fs::read_to_string(root.join("README.md")).expect("README.md");
    let town_link = format!("{README_GOLDEN_PREFIX}town.png");
    let without_town: String = readme
        .lines()
        .filter(|line| !line.contains(&town_link))
        .map(|line| format!("{line}\n"))
        .collect();
    let with_helmet = format!("{readme}\n![helmet]({README_GOLDEN_PREFIX}helmet.png)\n");
    let with_town_twice = format!("{readme}\n![town]({README_GOLDEN_PREFIX}town.png)\n");
    let with_two_frames_of_house = format!("{readme}\n![house]({README_GOLDEN_PREFIX}house.png)\n");

    assert_eq!(
        readme_disagreements(&without_town, root),
        ["README.md does not show a Golden of town"]
    );
    assert_eq!(
        readme_disagreements(&with_town_twice, root),
        ["README.md shows town more than once"]
    );
    assert_eq!(
        readme_disagreements(&with_two_frames_of_house, root),
        ["README.md shows house more than once"]
    );
    assert_eq!(
        readme_disagreements(&with_helmet, root),
        [
            "README.md shows helmet, which is no scene's Golden".to_owned(),
            format!(
                "README.md links {}, which is absent",
                root.join(format!("{README_GOLDEN_PREFIX}helmet.png"))
                    .display()
            ),
        ]
    );
}

/// Writes each scene's captures as its Goldens, and with LOD 0 forced as its
/// LOD 0 Goldens where they differ from those, removing the others, and
/// prints the Goldens whose pixels changed, or that were absent.
fn update_goldens(directory: &Path) {
    std::fs::create_dir_all(directory).expect("Golden directory");
    for scene in scenes_with_goldens() {
        let frames = scene.golden_frames();
        let captures = golden_captures(scene, frames, glam::DVec3::ZERO);
        let lod_0 = capture_frames(scene, glam::DVec3::ZERO, frames, lod_0_forced());
        for ((&frame, actual), lod_0) in frames.iter().zip(&captures).zip(&lod_0) {
            let label = golden_label(scene, frame);
            update_golden(directory, &label, Some(actual));
            let differs = lod_0.as_raw() != actual.as_raw();
            update_golden(directory, &lod_0_label(&label), differs.then_some(lod_0));
        }
    }
}

/// Writes `actual` as the Golden named `label` in `directory` and prints it,
/// unless it holds those pixels; with none, removes that Golden.
fn update_golden(directory: &Path, label: &str, actual: Option<&image::RgbaImage>) {
    let path = directory.join(format!("{label}.png"));
    let Some(actual) = actual else {
        if std::fs::remove_file(&path).is_ok() {
            writeln!(std::io::stderr(), "removed Golden {label}").ok();
        }
        return;
    };
    let unchanged =
        image::open(&path).is_ok_and(|golden| golden.into_rgba8().as_raw() == actual.as_raw());
    if unchanged {
        return;
    }
    actual.save(&path).expect("write Golden");
    writeln!(
        std::io::stderr(),
        "updated Golden {label}: {}",
        path.display()
    )
    .ok();
}
