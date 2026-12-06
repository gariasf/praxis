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
//! A Golden is a reviewed capture from `praxis::capture`, so it catches
//! regressions, not errors already present when it was recorded.
//!
//! `PRAXIS_UPDATE_GOLDENS=1 cargo test --test goldens` rewrites the current
//! key's Goldens and prints the scenes whose image changed. Without the
//! variable the test only compares; on a mismatch it writes a difference
//! image and the capture under `target/tmp/golden-differences/<key>/`, and a
//! scene with no Golden yet writes its capture there. With
//! `PRAXIS_REQUIRE_GOLDENS=1`, as on CI, a missing adapter or Golden directory
//! fails instead of skipping. `PRAXIS_GOLDENS_SCENES` names the one scene to
//! compare, or after a `!` the one to leave out.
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

fn timed<T>(scene: ReferenceScene, set: &str, work: impl FnOnce() -> T) -> T {
    let start = Instant::now();
    let result = work();
    writeln!(
        std::io::stderr(),
        "goldens timing: {} {set}: {:.1} s",
        scene.name(),
        start.elapsed().as_secs_f64()
    )
    .ok();
    result
}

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
    for scene in scenes {
        if scene == ReferenceScene::Helmet && !helmet_is_fetched {
            writeln!(std::io::stderr(), "skipped helmet: assets not fetched").ok();
            continue;
        }
        let frames = scene.checked_frames();
        let culled = timed(scene, "checked culled", || {
            capture_frames(scene, glam::DVec3::ZERO, frames, probes_off)
        });
        let unculled = timed(scene, "checked unculled", || {
            capture_frames(
                scene,
                glam::DVec3::ZERO,
                frames,
                RenderSwitches {
                    culling: false,
                    ..probes_off
                },
            )
        });
        // With shadow rays off, as M3 judges the Froxel lists.
        let unshadowed = RenderSwitches {
            shadow_rays: false,
            ..probes_off
        };
        let froxel_lit = timed(scene, "checked froxel", || {
            capture_frames(scene, glam::DVec3::ZERO, frames, unshadowed)
        });
        let brute_force = timed(scene, "checked brute force", || {
            capture_frames(
                scene,
                glam::DVec3::ZERO,
                frames,
                RenderSwitches {
                    froxel_lights: false,
                    ..unshadowed
                },
            )
        });
        for (index, frame) in frames.iter().enumerate() {
            let suffix = if frames.len() == 1 {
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
        let golden_frames = scene.golden_frames();
        if golden_frames.is_empty() {
            continue;
        }
        if scene == ReferenceScene::World {
            for &frame in golden_frames {
                let label = golden_label(scene, frame);
                let golden = image::open(golden_directory.join(format!("{label}.png")))
                    .expect("world Golden")
                    .into_rgba8();
                let lit_alone = timed(scene, &format!("probe lit frame {frame}"), || {
                    capture_frames(
                        scene,
                        glam::DVec3::ZERO,
                        &[frame],
                        RenderSwitches::default(),
                    )
                });
                failures.extend(mismatch(
                    &golden,
                    &lit_alone[0],
                    &format!("probe-{label}-lit-alone"),
                    0,
                    &difference_directory,
                ));
                let shifted_alone = timed(scene, &format!("probe shifted frame {frame}"), || {
                    capture_frames(scene, FAR_SHIFT, &[frame], RenderSwitches::default())
                });
                failures.extend(mismatch(
                    &golden,
                    &shifted_alone[0],
                    &format!("probe-{label}-shifted-alone"),
                    0,
                    &difference_directory,
                ));
                let lod_0_alone = timed(scene, &format!("probe lod 0 frame {frame}"), || {
                    capture_frames(scene, glam::DVec3::ZERO, &[frame], lod_0_forced())
                });
                let lod_0_label = lod_0_label(&label);
                let lod_0_golden = image::open(golden_directory.join(format!("{lod_0_label}.png")))
                    .map_or(golden, image::DynamicImage::into_rgba8);
                failures.extend(mismatch(
                    &lod_0_golden,
                    &lod_0_alone[0],
                    &format!("probe-{lod_0_label}-alone"),
                    0,
                    &difference_directory,
                ));
            }
        }
        let lit = timed(scene, "lit", || {
            capture_frames(
                scene,
                glam::DVec3::ZERO,
                golden_frames,
                RenderSwitches::default(),
            )
        });
        let shifted = timed(scene, "shifted", || golden_captures(scene, FAR_SHIFT));
        let lod_0 = timed(scene, "lod 0", || {
            capture_frames(scene, glam::DVec3::ZERO, golden_frames, lod_0_forced())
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
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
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

/// A device of its own for one capture, so every capture starts from the
/// same device history. On the RTX 2070 SUPER under Vulkan, a device that
/// has run several earlier `State`s sometimes gives a pixel's shadow ray the
/// other verdict for a whole `State`: `town`'s pixel (564, 215) at frame 1500
/// turns from shadowed to lit. It never did in 368 captures on fresh devices;
/// on one device, 2 of 24 captures did, the 10th and 15th `State`s; under
/// DX12, none of 96 on shared devices did. The engine still does this on a
/// long-lived device. Here it would make two captures differ by which of
/// them it hit, whatever culling and the Froxel lists do.
fn fresh_context() -> GpuContext {
    pollster::block_on(GpuContext::headless())
        .unwrap_or_else(|error| panic!("headless GPU context failed: {error:#}"))
}

/// `scene`'s Golden frames as `praxis::golden_captures` renders them, moved
/// with its camera by `shift`, at the Goldens' size.
fn golden_captures(scene: ReferenceScene, shift: glam::DVec3) -> Vec<image::RgbaImage> {
    praxis::golden_captures(scene, shift, WIDTH, HEIGHT, RenderSwitches::default())
        .expect("capture failed")
        .into_iter()
        .map(|pixels| {
            image::RgbaImage::from_raw(WIDTH, HEIGHT, pixels).expect("WIDTH × HEIGHT pixels")
        })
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

fn compared_scenes(selection: Option<&str>) -> Vec<ReferenceScene> {
    let Some(selection) = selection else {
        return ReferenceScene::ALL.to_vec();
    };
    let left_out = selection.strip_prefix('!');
    let name = left_out.unwrap_or(selection);
    let named = ReferenceScene::from_name(name)
        .unwrap_or_else(|| panic!("{SCENES_VARIABLE} names no Reference scene: {name:?}"));
    ReferenceScene::ALL
        .into_iter()
        .filter(|&scene| (scene == named) != left_out.is_some())
        .collect()
}

#[test]
fn a_scene_and_all_but_it_are_every_scene_once() {
    assert_eq!(compared_scenes(None), ReferenceScene::ALL);
    let mut every_scene = compared_scenes(Some("!world"));
    assert!(!every_scene.contains(&ReferenceScene::World));
    assert_eq!(compared_scenes(Some("world")), [ReferenceScene::World]);
    every_scene.extend(compared_scenes(Some("world")));
    assert_eq!(every_scene.len(), ReferenceScene::ALL.len());
    for unknown in ["", "!", "!!world", "no-such-scene"] {
        assert!(std::panic::catch_unwind(|| compared_scenes(Some(unknown))).is_err());
    }
}

/// The Reference scenes with a Golden frame.
fn scenes_with_goldens() -> impl Iterator<Item = ReferenceScene> {
    ReferenceScene::ALL
        .into_iter()
        .filter(|scene| !scene.golden_frames().is_empty())
}

/// What disagrees between `readme` and the scenes with a Golden: a scene
/// the README does not show, or shows more than once, a Golden it shows of a
/// scene with none, and a linked Golden absent from `root`. A link counts
/// only as the prefix, a scene name and `.png`.
fn readme_disagreements(readme: &str, root: &Path) -> Vec<String> {
    let linked: Vec<&str> = readme
        .split(README_GOLDEN_PREFIX)
        .skip(1)
        .filter_map(|after_prefix| {
            let name_length = after_prefix
                .find(|character: char| !(character.is_ascii_alphanumeric() || character == '-'))
                .unwrap_or(after_prefix.len());
            let (scene, rest) = after_prefix.split_at(name_length);
            (!scene.is_empty() && rest.starts_with(".png")).then_some(scene)
        })
        .collect();
    let with_goldens: Vec<&str> = scenes_with_goldens().map(ReferenceScene::name).collect();
    let mut disagreements = Vec::new();
    for scene in &with_goldens {
        match linked
            .iter()
            .filter(|linked_scene| *linked_scene == scene)
            .count()
        {
            0 => disagreements.push(format!("README.md does not show the Golden of {scene}")),
            1 => {}
            _ => disagreements.push(format!("README.md shows {scene} more than once")),
        }
    }
    for scene in &linked {
        if !with_goldens.contains(scene) {
            disagreements.push(format!(
                "README.md shows {scene}, which has no Golden frame"
            ));
        }
        let path = root.join(format!("{README_GOLDEN_PREFIX}{scene}.png"));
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

    assert_eq!(
        readme_disagreements(&without_town, root),
        ["README.md does not show the Golden of town"]
    );
    assert_eq!(
        readme_disagreements(&with_town_twice, root),
        ["README.md shows town more than once"]
    );
    assert_eq!(
        readme_disagreements(&with_helmet, root),
        [
            "README.md shows helmet, which has no Golden frame".to_owned(),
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
        let captures = golden_captures(scene, glam::DVec3::ZERO);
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
