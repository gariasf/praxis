use std::time::Duration;

use crate::camera::Camera;
use crate::gpu::GpuContext;
use crate::render::instance::anchor_and_offset;
use crate::render::probes::{
    CASCADE_SPACINGS_METRES, CascadePlace, IRRADIANCE_BYTES, PROBE_COUNTS, depth_moments_by_probe,
    irradiance_by_probe,
};
use crate::render::shadow_mask_pass::SHADOW_MASK_LIGHTS;
use crate::render::{FRAMES_IN_FLIGHT, RenderSwitches};
use crate::scenes::ReferenceScene;
use crate::state::State;
use crate::stats::FrameStats;

mod lookup_shift;
mod wall_residual;

pub use lookup_shift::{
    LOOKUP_SHIFT_CAPTURE_SIZE, LOOKUP_SHIFT_FRAMES, LOOKUP_SHIFTS_MILLIMETRES,
    share_off_by_more_than,
};
pub use wall_residual::{
    PixelRectangle, WALL_REGION_CAPTURE_SIZE, WALL_REGIONS, WallRegion, WallResidual, wall_residual,
};

/// 8-bit UNORM like the window's surface: the tonemapping pass writes both
/// sRGB-encoded. RGBA order makes the read-back bytes the image's pixels.
pub(crate) const TARGET_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

/// Where the Goldens live, relative to the repository root: one directory
/// per `golden_key`, one PNG per scene.
pub const GOLDEN_DIRECTORY: &str = "tests/goldens";

/// The Golden directory's name for an adapter: its backend, plus `-cpu` on
/// a software rasterizer, which rounds differently from hardware on the
/// same API.
pub fn golden_key(backend: wgpu::Backend, device_type: wgpu::DeviceType) -> String {
    match device_type {
        wgpu::DeviceType::Cpu => format!("{}-cpu", backend.to_str()),
        _ => backend.to_str().to_owned(),
    }
}

/// The largest channel difference, in 8-bit steps, that still matches.
/// Measured noise on the M4 Pro (Metal) and on CI's lavapipe: 20 captures of
/// each of the first two Golden scenes, `pbr-sweep` and `uv-grid`, each in
/// its own process, were byte-identical, so the noise is 0.
/// One step above it absorbs a driver rounding a value on the other side of
/// .5; any larger difference in any pixel fails.
pub const GOLDEN_TOLERANCE: u8 = 1;

/// How two captures of equal size differ.
#[derive(Debug, PartialEq)]
pub struct ImageDifference {
    /// Pixels with a channel that differs by more than `GOLDEN_TOLERANCE`.
    pub differing_pixels: usize,
    pub max_channel_delta: u8,
}

/// Compares two RGBA8 images of equal size channel by channel.
pub fn compare_images(expected: &[u8], actual: &[u8]) -> ImageDifference {
    assert_eq!(expected.len(), actual.len(), "images differ in size");
    let mut difference = ImageDifference {
        differing_pixels: 0,
        max_channel_delta: 0,
    };
    for (expected_pixel, actual_pixel) in expected
        .as_chunks::<4>()
        .0
        .iter()
        .zip(actual.as_chunks::<4>().0)
    {
        let pixel_delta = channel_delta(expected_pixel, actual_pixel);
        difference.max_channel_delta = difference.max_channel_delta.max(pixel_delta);
        if pixel_delta > GOLDEN_TOLERANCE {
            difference.differing_pixels += 1;
        }
    }
    difference
}

/// `actual`, an RGBA8 image the size of `expected`, dimmed to a third, with
/// every pixel beyond `GOLDEN_TOLERANCE` in opaque red.
pub fn difference_image(expected: &[u8], actual: &[u8]) -> Vec<u8> {
    assert_eq!(expected.len(), actual.len(), "images differ in size");
    expected
        .as_chunks::<4>()
        .0
        .iter()
        .zip(actual.as_chunks::<4>().0)
        .flat_map(|(expected_pixel, actual_pixel)| {
            if channel_delta(expected_pixel, actual_pixel) > GOLDEN_TOLERANCE {
                [255, 0, 0, 255]
            } else {
                [
                    actual_pixel[0] / 3,
                    actual_pixel[1] / 3,
                    actual_pixel[2] / 3,
                    255,
                ]
            }
        })
        .collect()
}

/// How a frame's shadow mask differs from the same frame's with LOD 0
/// forced.
#[derive(Debug, PartialEq)]
pub struct ShadowMaskDifference {
    /// Pixels whose nearest surface the two masks hide other lights from.
    pub differing_pixels: usize,
    /// The frame's mask as an RGBA8 image, rows top first: each of those
    /// pixels in opaque red, any other dark where its first light is hidden.
    pub image: Vec<u8>,
}

/// How `actual` differs from `expected`, two shadow masks of equal size,
/// each its first layer as `read_back` copies it. The Froxel slice above a
/// word's light bits is not compared.
fn shadow_mask_difference(expected: &[u8], actual: &[u8]) -> ShadowMaskDifference {
    assert_eq!(expected.len(), actual.len(), "shadow masks differ in size");
    let light_bits = (1u64 << SHADOW_MASK_LIGHTS) - 1;
    let mut differing_pixels = 0;
    let image = expected
        .as_chunks::<8>()
        .0
        .iter()
        .zip(actual.as_chunks::<8>().0)
        .flat_map(|(expected_word, actual_word)| {
            let hidden = u64::from_le_bytes(*actual_word) & light_bits;
            if u64::from_le_bytes(*expected_word) & light_bits != hidden {
                differing_pixels += 1;
                [255, 0, 0, 255]
            } else if hidden & 1 == 1 {
                [64, 64, 64, 255]
            } else {
                [192, 192, 192, 255]
            }
        })
        .collect();
    ShadowMaskDifference {
        differing_pixels,
        image,
    }
}

fn channel_delta(expected: &[u8], actual: &[u8]) -> u8 {
    expected
        .iter()
        .zip(actual)
        .map(|(expected_channel, actual_channel)| expected_channel.abs_diff(*actual_channel))
        .max()
        .unwrap_or(0)
}

/// Frames of its path a capture draws; the last one is read back.
pub(crate) const FRAME_COUNT: u32 = 60;

/// Renders `scene`, moved with its camera by `shift`, into a `width` ×
/// `height` offscreen texture for `FRAME_COUNT` frames, the last held for the
/// Probes where they are on, as `switches` set, and returns the last one's
/// RGBA8 pixels, rows top first, with every frame's stats, held ones' included,
/// and its GPU stats.
/// Time and camera are injected (the scene's frame delta and its camera path
/// by frame) and nothing reads the wall clock or input, so equal arguments
/// give equal images on one machine.
pub fn capture(
    context: &GpuContext,
    scene: ReferenceScene,
    shift: glam::DVec3,
    width: u32,
    height: u32,
    switches: RenderSwitches,
) -> anyhow::Result<(Vec<u8>, Vec<FrameStats>)> {
    let last_frame = FRAME_COUNT - 1;
    let (mut pixels, frame_stats, _) = render_frames(
        context,
        scene,
        shift,
        &|frame| scene.camera_at(frame, shift),
        width,
        height,
        0..FRAME_COUNT,
        &[last_frame],
        ReadBack::Target,
        scene.frame_delta(),
        RenderSwitches {
            wait_for_static_tlas: true,
            ..switches
        },
        FrameWait::Block,
        ..,
        ProbeHold::UntilConverged,
    )?;
    Ok((pixels.remove(0), frame_stats))
}

/// The pixels of each of `frames`, in ascending order, of `scene` rendered
/// as `capture` renders its last frame. Only frame 0, whose camera anchors
/// the static TLAS, and each of `frames` and the frame before it are drawn,
/// so each frame's culling reads the depth of the frame before, as in an
/// unbroken run; the World runs through the others undrawn, so a frame far
/// along the camera path costs its Ticks, not its draws. With the Probes on,
/// each of `frames` is then drawn again, nothing moving, until they converge.
pub fn capture_frames(
    context: &GpuContext,
    scene: ReferenceScene,
    shift: glam::DVec3,
    width: u32,
    height: u32,
    frames: &[u32],
    switches: RenderSwitches,
) -> anyhow::Result<Vec<Vec<u8>>> {
    read_frames(
        context,
        scene,
        shift,
        width,
        height,
        frames,
        switches,
        ReadBack::Target,
    )
}

/// The pixels of `frames`, Golden frames of `scene` in ascending order,
/// moved with its camera by `shift`, as `switches` set: its first Golden
/// frame as `capture` renders it, drawing every frame, then the later ones
/// together as `capture_frames` does, since the Chunks a frame requests,
/// and where its moved Probes rest, depend on the route to it. Each run takes a device of its own, as every
/// capture the Goldens test compares does.
pub fn golden_captures(
    scene: ReferenceScene,
    frames: &[u32],
    shift: glam::DVec3,
    width: u32,
    height: u32,
    switches: RenderSwitches,
) -> anyhow::Result<Vec<Vec<u8>>> {
    let Some(first_golden_frame) = scene.golden_frames().first() else {
        anyhow::bail!("{} has no Golden frame", scene.name());
    };
    anyhow::ensure!(
        frames
            .iter()
            .all(|frame| scene.golden_frames().contains(frame)),
        "{frames:?} are not all Golden frames of {}",
        scene.name()
    );
    let context = || pollster::block_on(GpuContext::headless());
    let mut captures = Vec::new();
    let later = match frames.split_first() {
        Some((first, later)) if first == first_golden_frame => {
            captures.push(capture(&context()?, scene, shift, width, height, switches)?.0);
            later
        }
        _ => frames,
    };
    if !later.is_empty() {
        captures.extend(capture_frames(
            &context()?,
            scene,
            shift,
            width,
            height,
            later,
            switches,
        )?);
    }
    Ok(captures)
}

/// How the shadow mask of each of `frames` of `scene`, rendered as
/// `capture_frames` renders them, differs from the same frame's with LOD 0
/// forced.
pub fn shadow_mask_differences(
    context: &GpuContext,
    scene: ReferenceScene,
    width: u32,
    height: u32,
    frames: &[u32],
) -> anyhow::Result<Vec<ShadowMaskDifference>> {
    let masks = |forced_lod| {
        read_frames(
            context,
            scene,
            glam::DVec3::ZERO,
            width,
            height,
            frames,
            RenderSwitches {
                forced_lod,
                ..RenderSwitches::default()
            },
            ReadBack::ShadowMask,
        )
    };
    let (lod_zero, selected) = (masks(Some(0))?, masks(None)?);
    Ok(lod_zero
        .iter()
        .zip(&selected)
        .map(|(lod_zero, selected)| shadow_mask_difference(lod_zero, selected))
        .collect())
}

/// What the finest Cascade's Probes hold, each at each texel of its octahedral
/// maps, row by row: its irradiance, linear RGB in lux, and its depth moments,
/// in its spacing of 1 m and square, the mean negative where the Probe is
/// disabled.
/// The Probes run along X, then Z, then Y.
pub struct ProbeCapture {
    /// The World position of the first Probe's grid point.
    pub first_probe: glam::DVec3,
    pub irradiance: Vec<Vec<[f32; 3]>>,
    pub depth_moments: Vec<Vec<[f32; 2]>>,
}

impl ProbeCapture {
    /// What `texels`, read back as `ReadBack::Probes` of one Cascade, hold in a
    /// frame seen from `camera`.
    pub(crate) fn new(texels: &[u8], camera: Camera) -> ProbeCapture {
        let (anchor, offset) = anchor_and_offset(camera.position);
        let place = CascadePlace::about(anchor, offset, CASCADE_SPACINGS_METRES[0]);
        let (irradiance, depth_moments) = texels.split_at(IRRADIANCE_BYTES);
        ProbeCapture {
            first_probe: place.first_probe(),
            irradiance: irradiance_by_probe(irradiance, place),
            depth_moments: depth_moments_by_probe(depth_moments, place),
        }
    }

    /// The index of the Probe at World position `point`, if one stands there.
    pub fn probe_at(&self, point: glam::DVec3) -> Option<usize> {
        let grid = (point - self.first_probe) / f64::from(CASCADE_SPACINGS_METRES[0]);
        let counts = glam::UVec3::from(PROBE_COUNTS).as_dvec3();
        let inside = grid.cmpge(glam::DVec3::ZERO).all() && grid.cmplt(counts).all();
        let [column, level, row] = grid.to_array().map(|index| index as usize);
        let [across, _, deep] = PROBE_COUNTS.map(|count| count as usize);
        (inside && grid == grid.round()).then(|| (level * deep + row) * across + column)
    }
}

/// What the Probes hold after each of `frames`, in ascending order, of
/// `scene`, with every frame up to the last drawn once, as each updates them,
/// and none held for them to converge.
pub fn capture_probes(
    context: &GpuContext,
    scene: ReferenceScene,
    shift: glam::DVec3,
    width: u32,
    height: u32,
    frames: &[u32],
) -> anyhow::Result<Vec<ProbeCapture>> {
    let last = frames.last().copied().unwrap_or_default();
    let (texels, _, _) = render_frames(
        context,
        scene,
        shift,
        &|frame| scene.camera_at(frame, shift),
        width,
        height,
        0..=last,
        frames,
        ReadBack::Probes { cascade_count: 1 },
        scene.frame_delta(),
        RenderSwitches {
            probes: true,
            wait_for_static_tlas: true,
            ..RenderSwitches::default()
        },
        FrameWait::Block,
        ..,
        ProbeHold::Never,
    )?;
    Ok((frames.iter().zip(&texels))
        .map(|(&frame, texels)| ProbeCapture::new(texels, scene.camera_at(frame, shift)))
        .collect())
}

/// What `source` names of each of `frames`, as `capture_frames` renders
/// them.
#[expect(clippy::too_many_arguments)]
fn read_frames(
    context: &GpuContext,
    scene: ReferenceScene,
    shift: glam::DVec3,
    width: u32,
    height: u32,
    frames: &[u32],
    switches: RenderSwitches,
    source: ReadBack,
) -> anyhow::Result<Vec<Vec<u8>>> {
    let mut drawn: Vec<u32> = std::iter::once(0)
        .chain(
            frames
                .iter()
                .flat_map(|&frame| [frame.saturating_sub(1), frame]),
        )
        .collect();
    drawn.dedup();
    let (pixels, _, _) = render_frames(
        context,
        scene,
        shift,
        &|frame| scene.camera_at(frame, shift),
        width,
        height,
        drawn,
        frames,
        source,
        scene.frame_delta(),
        RenderSwitches {
            wait_for_static_tlas: true,
            ..switches
        },
        FrameWait::Block,
        ..,
        match source {
            ReadBack::Target => ProbeHold::UntilConverged,
            ReadBack::ShadowMask | ReadBack::Probes { .. } => ProbeHold::Never,
        },
    )?;
    Ok(pixels)
}

/// Renders `scene` as `capture` does, with its camera at `camera_at` each
/// frame of its path, drawing each of `drawn`, in ascending order, after
/// the World runs undrawn through the frames before it, each frame
/// advancing by `frame_delta`. While the Chunk streamer holds after the
/// camera arrives, and then while a Fast travel's Probes fill, the path
/// pauses: its frame is drawn again until the hold ends. The frames
/// `probe_hold` names are then held for the Probes. Returns what `source`
/// names of each of `read_back`, which `drawn` holds, as its holds left
/// it, with the stats of each frame rendered, held ones included, and the
/// scene's content hash, from the Blobs it loaded.
/// Up to `FRAMES_IN_FLIGHT` frames are in flight, as a window's swapchain
/// allows: the GPU stays busy, and the CPU never runs further ahead than a
/// window would. The CPU waits for the oldest frame as `wait` says, and on
/// each drawn frame `settled` holds for the Chunk streamer to report it
/// Settled; a load that fails on such a frame fails the render. A dev
/// launch cooks the Chunks that the other drawn frames reach before the
/// first frame.
#[expect(clippy::too_many_arguments)]
pub(crate) fn render_frames(
    context: &GpuContext,
    scene: ReferenceScene,
    shift: glam::DVec3,
    camera_at: &dyn Fn(u32) -> Camera,
    width: u32,
    height: u32,
    drawn: impl IntoIterator<Item = u32>,
    read_back: &[u32],
    source: ReadBack,
    frame_delta: Duration,
    switches: RenderSwitches,
    wait: FrameWait,
    settled: impl std::ops::RangeBounds<u32>,
    probe_hold: ProbeHold<'_>,
) -> anyhow::Result<(Vec<Vec<u8>>, Vec<FrameStats>, String)> {
    let mut pixels = Vec::with_capacity(read_back.len());
    let (frame_stats, scene_content_hash) = render_frames_into(
        context,
        scene,
        shift,
        camera_at,
        width,
        height,
        drawn,
        read_back,
        source,
        frame_delta,
        switches,
        wait,
        settled,
        probe_hold,
        &mut |texels| {
            pixels.push(texels);
            Ok(())
        },
    )?;
    Ok((pixels, frame_stats, scene_content_hash))
}

/// Renders as `render_frames` does, handing `read` what it reads back of
/// each of `read_back` as it reads it, in place of keeping them.
#[expect(clippy::too_many_arguments)]
pub(crate) fn render_frames_into(
    context: &GpuContext,
    scene: ReferenceScene,
    shift: glam::DVec3,
    camera_at: &dyn Fn(u32) -> Camera,
    width: u32,
    height: u32,
    drawn: impl IntoIterator<Item = u32>,
    read_back: &[u32],
    source: ReadBack,
    frame_delta: Duration,
    switches: RenderSwitches,
    wait: FrameWait,
    settled: impl std::ops::RangeBounds<u32>,
    probe_hold: ProbeHold<'_>,
    read: &mut dyn FnMut(Vec<u8>) -> anyhow::Result<()>,
) -> anyhow::Result<(Vec<FrameStats>, String)> {
    anyhow::ensure!(
        read_back.is_sorted_by(|earlier, later| earlier < later),
        "frames {read_back:?} are not in ascending order"
    );
    let max_dimension = context.device.limits().max_texture_dimension_2d;
    anyhow::ensure!(
        (1..=max_dimension).contains(&width) && (1..=max_dimension).contains(&height),
        "capture size {width}x{height} is outside 1 to {max_dimension} per side"
    );

    let mut state = State::new(
        context,
        TARGET_FORMAT,
        width,
        height,
        scene,
        shift,
        switches,
    )?;
    let target = context.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("Capture Target"),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: TARGET_FORMAT,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
        texture_binding_view_dimension: None,
    });
    let target_view = target.create_view(&wgpu::TextureViewDescriptor::default());
    let mut frames_read = 0;
    let drawn: Vec<u32> = drawn.into_iter().collect();
    let streamed = drawn.iter().filter(|&&frame| !settled.contains(&frame));
    (state.streaming).cook_ahead(streamed.map(|&frame| camera_at(frame).position))?;
    let mut frame_stats = Vec::with_capacity(drawn.len());
    let mut in_flight = std::collections::VecDeque::with_capacity(FRAMES_IN_FLIGHT);
    let mut next_frame = 0;
    for &frame in &drawn {
        for undrawn in next_frame..frame {
            place_camera(&mut state.simulation.world, camera_at(undrawn));
            state.simulation.simulate(frame_delta);
        }
        next_frame = frame + 1;
        place_camera(&mut state.simulation.world, camera_at(frame));
        let converges_probes = match probe_hold {
            ProbeHold::Never => false,
            ProbeHold::UntilConverged => read_back.contains(&frame),
            ProbeHold::Frames(held) => held.contains(&frame),
            #[cfg(test)]
            ProbeHold::FirstDrawn => drawn.first() == Some(&frame),
        };
        let mut advance_by = frame_delta;
        for held_frames in 0.. {
            anyhow::ensure!(
                held_frames < MAX_HELD_FRAMES,
                "the Chunk streamer or the Probes held frame {frame} of the camera path for {MAX_HELD_FRAMES} frames"
            );
            if in_flight.len() == FRAMES_IN_FLIGHT {
                let oldest = in_flight.pop_front().flatten();
                let timeout = match wait {
                    FrameWait::Block => None,
                    FrameWait::Spin => Some(Duration::ZERO),
                };
                loop {
                    match context.device.poll(wgpu::PollType::Wait {
                        submission_index: oldest.clone(),
                        timeout,
                    }) {
                        Ok(_) => break,
                        Err(wgpu::PollError::Timeout) => std::hint::spin_loop(),
                        Err(error) => return Err(error.into()),
                    }
                }
            }
            if settled.contains(&frame) {
                state.update_settled(advance_by)?;
            } else {
                state.update(advance_by);
            }
            in_flight.push_back(state.render(&target_view));
            frame_stats.push(state.frame_stats());
            add_gpu_stats(&mut frame_stats, &state);
            if (frame_stats.last()).is_some_and(|stats| stats.holding || stats.probes_filling) {
                continue;
            }
            if !(converges_probes && state.hold_for_probes()) {
                break;
            }
            advance_by = Duration::ZERO;
        }
        if read_back.contains(&frame) {
            let texels = match source {
                ReadBack::Target => self::read_back(context, &target)?,
                ReadBack::ShadowMask => self::read_back(context, state.shadow_mask())?,
                ReadBack::Probes { cascade_count } => {
                    let (Some(irradiance), Some(depth_moments)) =
                        (state.probe_irradiance(), state.probe_depth_moments())
                    else {
                        anyhow::bail!("the Probes are off");
                    };
                    let mut texels = Vec::new();
                    for cascade in 0..cascade_count {
                        texels.extend(read_back_layer(context, irradiance, cascade)?);
                        texels.extend(read_back_layer(context, depth_moments, cascade)?);
                    }
                    texels
                }
            };
            read(texels)?;
            frames_read += 1;
        }
    }
    anyhow::ensure!(
        frames_read == read_back.len(),
        "frames {read_back:?} to read back are not all drawn"
    );
    state.flush_gpu_frame_stats()?;
    add_gpu_stats(&mut frame_stats, &state);
    Ok((frame_stats, state.scene_content_hash()))
}

/// The frames a frame's holds may take, a minute at 60 Hz, before the render
/// fails.
const MAX_HELD_FRAMES: u32 = 3600;

/// Places `camera` in `world`, still teleported if the camera it replaces
/// teleported on a frame Chunk streaming has not run since.
fn place_camera(world: &mut bevy_ecs::world::World, mut camera: Camera) {
    camera.teleported |= world.resource::<Camera>().teleported;
    world.insert_resource(camera);
}

/// What `render_frames` reads back of a frame.
#[derive(Clone, Copy)]
pub(crate) enum ReadBack {
    /// The target's RGBA8 pixels.
    Target,
    /// The shadow mask's first layer, each pixel's nearest surface's word.
    ShadowMask,
    /// Of each of the `cascade_count` finest Cascades, finest first, the
    /// irradiance its Probes hold, then their depth moments, with the `probes`
    /// Render switch on.
    Probes { cascade_count: u32 },
}

/// Which frames `render_frames` holds for the Probes.
#[derive(Clone, Copy)]
pub(crate) enum ProbeHold<'frames> {
    /// Reads them as they lag the light of the frames before.
    Never,
    /// Draws it again with nothing moving until each Cascade has had its
    /// updates, with the Probes on.
    UntilConverged,
    /// Holds each of these frames, read back or not, as `UntilConverged`
    /// holds one.
    Frames(&'frames [u32]),
    /// Holds the first frame drawn as `UntilConverged` holds one, and none
    /// after it.
    #[cfg(test)]
    FirstDrawn,
}

/// How `render_frames` waits for the oldest frame in flight.
#[derive(Clone, Copy)]
pub(crate) enum FrameWait {
    /// Blocks, as a window does in `get_current_texture`.
    Block,
    /// Polls until the frame is done. Behind a GPU-bound frame, the M4 Pro
    /// runs a main thread that blocks markedly slower for the whole next
    /// frame (measured: `docs/performance.md`, Measurements behind the
    /// code), so its CPU times would measure the clock, not the work. Apple
    /// asks games not to busy-wait, which holds a P-core and spends thermal
    /// headroom [ref:apple-tech-talk-110147-busy-waits], so only the bench
    /// spins, on a hardware adapter.
    Spin,
}

/// Gives each frame of `frame_stats`, numbered from 0 as `state`'s drawn
/// frames are, the GPU stats `state` read back for it.
fn add_gpu_stats(frame_stats: &mut [FrameStats], state: &State) {
    for gpu in state.gpu_frame_stats() {
        frame_stats[gpu.frame as usize].gpu = Some(*gpu);
    }
}

/// Copies the pixels of `texture`'s first layer to the CPU, rows top first,
/// without the row padding the copy needs: 4 bytes a pixel of an RGBA8
/// texture, 8 of the shadow mask.
pub(crate) fn read_back(context: &GpuContext, texture: &wgpu::Texture) -> anyhow::Result<Vec<u8>> {
    read_back_layer(context, texture, 0)
}

/// Copies the pixels of layer `layer` of `texture` as `read_back` does the
/// first's.
pub(crate) fn read_back_layer(
    context: &GpuContext,
    texture: &wgpu::Texture,
    layer: u32,
) -> anyhow::Result<Vec<u8>> {
    let (width, height) = (texture.width(), texture.height());
    let pixel_bytes = texture
        .format()
        .block_copy_size(None)
        .ok_or_else(|| anyhow::anyhow!("{:?} has no one size to copy", texture.format()))?;
    let row_bytes = width * pixel_bytes;
    let padded_row_bytes = row_bytes.next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
    let buffer = context.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("Capture Read-back Buffer"),
        size: u64::from(padded_row_bytes) * u64::from(height),
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });

    let mut encoder = context
        .device
        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("Capture Read-back Encoder"),
        });
    encoder.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo {
            origin: wgpu::Origin3d {
                z: layer,
                ..wgpu::Origin3d::ZERO
            },
            ..texture.as_image_copy()
        },
        wgpu::TexelCopyBufferInfo {
            buffer: &buffer,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(padded_row_bytes),
                rows_per_image: None,
            },
        },
        wgpu::Extent3d {
            depth_or_array_layers: 1,
            ..texture.size()
        },
    );
    submit_and_map(context, encoder, &buffer)?;

    let mut pixels = Vec::with_capacity((row_bytes * height) as usize);
    for row in buffer
        .get_mapped_range(..)?
        .chunks_exact(padded_row_bytes as usize)
    {
        pixels.extend_from_slice(&row[..row_bytes as usize]);
    }
    Ok(pixels)
}

/// Submits `encoder` and waits until `buffer`, which it writes, is mapped for
/// reading.
pub(crate) fn submit_and_map(
    context: &GpuContext,
    encoder: wgpu::CommandEncoder,
    buffer: &wgpu::Buffer,
) -> anyhow::Result<()> {
    context.queue.submit(std::iter::once(encoder.finish()));
    let (sender, receiver) = std::sync::mpsc::channel();
    buffer.map_async(wgpu::MapMode::Read, .., move |result| {
        sender.send(result).ok();
    });
    context.device.poll(wgpu::PollType::wait_indefinitely())?;
    receiver.recv()??;
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use super::*;

    /// A frame allocates as often whenever the GPU finished the frames
    /// before it. wgpu retires a finished submission, and maps the buffers
    /// that waited on it, in the first submission or poll that finds it
    /// finished, which may fall in a frame or between two. The orrery,
    /// whose Moving Instances build the dynamic TLAS every frame, renders
    /// twice: once with the GPU's work retired by a poll between frames,
    /// once with it left finished for the next frame to retire, and once left
    /// finished with each frame but two after the warm-up pausing before its
    /// last submission, as when the CPU runs other threads mid-frame, so the
    /// GPU finishes the frame's dynamic TLAS build before that submission
    /// retires it.
    /// The dynamic TLAS build's own allocations are left out of the
    /// comparison: on Vulkan and DX12 its allocator grows a map in a frame
    /// its random hash seed picks, whenever the GPU finished.
    /// A run whose GPU had not finished a frame when the next began, as when
    /// other work holds the GPU, is not left finished, so it runs again
    /// with the wait doubled.
    #[test]
    fn a_frames_allocations_do_not_depend_on_when_the_gpu_finished() {
        const FRAMES: u32 = 24;
        const WARM_UP_FRAMES: usize = 8;
        // Far longer than a hardware GPU takes to render a frame of 64 × 64.
        const GPU_FINISH_WAIT: Duration = Duration::from_millis(100);
        // Up to 1.6 s a frame.
        const LEFT_FINISHED_ATTEMPTS: u32 = 5;
        // Far longer than a hardware GPU takes to build the orrery's dynamic TLAS.
        const SUBMIT_PAUSE: Duration = Duration::from_millis(20);
        // Unpaused after paused frames, the next frame's encoders swap roles anew.
        const UNPAUSED_FRAMES: std::ops::Range<u32> =
            WARM_UP_FRAMES as u32 + 4..WARM_UP_FRAMES as u32 + 6;
        let context = match pollster::block_on(GpuContext::headless()) {
            Ok(context) => context,
            Err(error) if error.is::<wgpu::RequestAdapterError>() => {
                // Not `eprintln!`, which libtest captures from passing tests.
                writeln!(std::io::stderr(), "skipped: no GPU adapter: {error}").ok();
                return;
            }
            Err(error) => panic!("headless GPU context failed: {error:#}"),
        };
        // A software rasterizer shares the test's CPU, and on CI's runner
        // can take longer than the longest wait to finish a frame.
        if context.adapter.get_info().device_type == wgpu::DeviceType::Cpu {
            writeln!(std::io::stderr(), "skipped: needs a hardware adapter").ok();
            return;
        }
        let scene = ReferenceScene::Orrery;
        // Each frame's work retired by a poll before the next frame, or, given
        // a wait, left finished for the next frame to retire after that wait;
        // `None` when the next frame did not retire it; with `pausing`, each
        // frame but `UNPAUSED_FRAMES` pauses before its last submission.
        let allocations = |left_finished_after: Option<Duration>, pausing: bool| {
            let mut state = State::new(
                &context,
                TARGET_FORMAT,
                64,
                64,
                scene,
                glam::DVec3::ZERO,
                RenderSwitches::default(),
            )
            .expect("the orrery loads");
            let target = context.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("Allocation Test Target"),
                size: wgpu::Extent3d {
                    width: 64,
                    height: 64,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: TARGET_FORMAT,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                view_formats: &[],
                texture_binding_view_dimension: None,
            });
            let view = target.create_view(&wgpu::TextureViewDescriptor::default());
            let mut allocations_per_frame = Vec::new();
            for frame in 0..FRAMES {
                match left_finished_after {
                    None => {
                        let wait = context.device.poll(wgpu::PollType::wait_indefinitely());
                        wait.expect("the frames before finish");
                    }
                    Some(finish_wait) => std::thread::sleep(finish_wait),
                }
                let pause = if pausing && !UNPAUSED_FRAMES.contains(&frame) {
                    SUBMIT_PAUSE
                } else {
                    Duration::ZERO
                };
                state.pause_before_frame_submit(pause);
                state
                    .simulation
                    .world
                    .insert_resource(scene.camera_at(frame, glam::DVec3::ZERO));
                state.update(scene.frame_delta());
                state.render(&view);
                // The frame before was retired by this one's poll or
                // submissions, so the GPU had finished it before they ran.
                if state.frames_completed() < u64::from(frame) {
                    writeln!(
                        std::io::stderr(),
                        "frame {frame} began before the GPU finished the frame before it"
                    )
                    .ok();
                    return None;
                }
                let stats = state.frame_stats();
                allocations_per_frame.push(stats.heap_allocations - stats.tlas_build_allocations);
            }
            Some(allocations_per_frame)
        };

        let retired = allocations(None, false).expect("a poll waits for every frame");
        let left_finished_allocations = |pausing| {
            (0..LEFT_FINISHED_ATTEMPTS)
                .find_map(|attempt| allocations(Some(GPU_FINISH_WAIT * 2u32.pow(attempt)), pausing))
                .expect("the GPU finishes each frame before the next within the longest wait")
        };
        let left_finished = left_finished_allocations(false);
        let paused = left_finished_allocations(true);
        assert_eq!(
            retired[WARM_UP_FRAMES..],
            left_finished[WARM_UP_FRAMES..],
            "heap allocations per frame but the dynamic TLAS build's, retired between frames {retired:?}, left finished {left_finished:?}"
        );
        assert_eq!(
            retired[WARM_UP_FRAMES..],
            paused[WARM_UP_FRAMES..],
            "heap allocations per frame but the dynamic TLAS build's, retired between frames {retired:?}, left finished with pauses before submitting {paused:?}"
        );
    }

    /// The camera jumps 4 km away from the scene's one Chunk, which
    /// unloads, then jumps back: a load that does not wait finishes on a
    /// later frame, so the hold lasts a frame at least.
    #[test]
    fn a_fast_travel_pauses_the_camera_path_until_its_hold_ends() {
        let Some(context) = crate::assets::pools::tests::gpu_context() else {
            return;
        };
        let scene = ReferenceScene::UvGrid;
        let path_frames_asked = std::cell::RefCell::new(Vec::new());
        let camera_at = |frame: u32| {
            path_frames_asked.borrow_mut().push(frame);
            let camera = scene.camera_at(frame, glam::DVec3::ZERO);
            let away = glam::DVec3::X * if frame == 1 { 4096.0 } else { 0.0 };
            Camera {
                position: camera.position + away,
                teleported: frame == 1 || frame == 2,
                ..camera
            }
        };
        let (_, frames, _) = render_frames(
            &context,
            scene,
            glam::DVec3::ZERO,
            &camera_at,
            64,
            36,
            0..4,
            &[],
            ReadBack::Target,
            scene.frame_delta(),
            RenderSwitches {
                probes: false,
                ..RenderSwitches::default()
            },
            FrameWait::Block,
            ..1,
            ProbeHold::Never,
        )
        .expect("the scene renders");
        let path_frames_asked = path_frames_asked.into_inner();
        assert_eq!(
            path_frames_asked[path_frames_asked.len() - 4..],
            [0, 1, 2, 3]
        );
        let holding: Vec<bool> = frames.iter().map(|stats| stats.holding).collect();
        let held = holding.iter().filter(|&&holding| holding).count();
        assert!(held > 0);
        let mut expected = vec![false; 4 + held];
        expected[2..2 + held].fill(true);
        assert_eq!(holding, expected);
        let holds_ended: Vec<usize> = (frames.iter().enumerate())
            .filter(|(_, stats)| stats.fast_travel_hold.is_some())
            .map(|(frame, _)| frame)
            .collect();
        assert_eq!(holds_ended, [1, 2 + held]);
    }

    /// The camera starts 4 km from the scene's one Chunk and jumps back to
    /// it on an undrawn frame: the next drawn frame still arrives, so it
    /// holds and counts no Late Chunk.
    #[test]
    fn a_fast_travel_on_an_undrawn_frame_arrives_on_the_next_drawn_frame() {
        let Some(context) = crate::assets::pools::tests::gpu_context() else {
            return;
        };
        let scene = ReferenceScene::UvGrid;
        let camera_at = |frame: u32| {
            let camera = scene.camera_at(frame, glam::DVec3::ZERO);
            let away = glam::DVec3::X * if frame == 0 { 4096.0 } else { 0.0 };
            Camera {
                position: camera.position + away,
                teleported: frame == 1,
                ..camera
            }
        };
        let (_, frames, _) = render_frames(
            &context,
            scene,
            glam::DVec3::ZERO,
            &camera_at,
            64,
            36,
            [0, 2, 3],
            &[],
            ReadBack::Target,
            scene.frame_delta(),
            RenderSwitches::default(),
            FrameWait::Block,
            ..1,
            ProbeHold::Never,
        )
        .expect("the scene renders");
        assert!(frames[1].holding);
        let late_chunks: u32 = frames.iter().map(|stats| stats.late_chunks).sum();
        assert_eq!(late_chunks, 0);
    }

    /// `world`'s bench path from the frame before its Fast travel, about 5 km,
    /// with the Probes on: from the end of the Chunks' hold the path pauses
    /// while the Probes fill anew, over the frame the static TLAS build of the
    /// hold's last Chunk takes to bind, then each Cascade's every Probe
    /// updated once, and no frame after the jump is drawn with a Cascade
    /// unfilled.
    #[cfg(feature = "cook")]
    #[test]
    fn a_fast_travel_on_world_holds_until_its_probes_are_filled() {
        use crate::render::probe_update_pass::PROBES_PER_FRAME;
        use crate::render::probes::{CASCADE_COUNT, PROBE_COUNT};

        let Some(context) = crate::assets::pools::tests::gpu_context() else {
            return;
        };
        let _world_states = crate::state::tests::one_world_test_at_a_time();
        let scene = ReferenceScene::World;
        let before_jump = crate::scenes::world::FAST_TRAVEL_FRAME - 1;
        let (_, frames, _) = render_frames(
            &context,
            scene,
            glam::DVec3::ZERO,
            &|frame| scene.camera_at(before_jump + frame, glam::DVec3::ZERO),
            64,
            36,
            0..4,
            &[],
            ReadBack::Target,
            scene.frame_delta(),
            RenderSwitches {
                probes: true,
                wait_for_static_tlas: true,
                ..RenderSwitches::default()
            },
            FrameWait::Block,
            ..1,
            ProbeHold::Never,
        )
        .expect("the scene renders");
        let hold_ended = (frames.iter())
            .position(|stats| stats.fast_travel_hold.is_some())
            .expect("the Chunks' hold ends");
        let updates_per_cascade = PROBE_COUNT.div_ceil(PROBES_PER_FRAME) as usize;
        let fill_ended = hold_ended + 1 + CASCADE_COUNT * updates_per_cascade;
        let frames_where = |counted: fn(&FrameStats) -> bool| -> Vec<usize> {
            (frames.iter().enumerate())
                .filter(|(_, stats)| counted(stats))
                .map(|(frame, _)| frame)
                .collect()
        };
        assert_eq!(
            frames_where(|stats| stats.probes_filling),
            Vec::from_iter(hold_ended..fill_ended)
        );
        assert_eq!(
            frames_where(|stats| stats.probes_fill.is_some()),
            [fill_ended]
        );
        assert_eq!(
            frames_where(|stats| stats.drawn_with_unfilled_probes),
            Vec::<usize>::new()
        );
    }

    /// `house`'s Golden frame in room B, lit by the sun through its window, with
    /// the Probes on: after the 160 frames before it, in which the camera walked
    /// in from the window and the sun turned, they lag its light; alone, after
    /// frame 0 and the frame before it, they start with almost none.
    #[test]
    fn a_golden_frame_of_house_alone_equals_it_after_the_frames_before_it() {
        let Some(context) = crate::assets::pools::tests::gpu_context() else {
            return;
        };
        const WIDTH: u32 = 160;
        const HEIGHT: u32 = 90;
        const ROOM_B_FRAME: u32 = 1320;
        let house = ReferenceScene::House;
        assert!(house.golden_frames().contains(&ROOM_B_FRAME));
        let switches = RenderSwitches {
            probes: true,
            wait_for_static_tlas: true,
            ..RenderSwitches::default()
        };
        let (shift, frames) = (glam::DVec3::ZERO, [ROOM_B_FRAME]);
        let alone = capture_frames(&context, house, shift, WIDTH, HEIGHT, &frames, switches)
            .expect("capture failed");
        let (after_frames, _, _) = render_frames(
            &context,
            house,
            shift,
            &|frame| house.camera_at(frame, shift),
            WIDTH,
            HEIGHT,
            ROOM_B_FRAME - 160..=ROOM_B_FRAME,
            &frames,
            ReadBack::Target,
            house.frame_delta(),
            switches,
            FrameWait::Block,
            ..,
            ProbeHold::UntilConverged,
        )
        .expect("capture failed");
        let difference = compare_images(&alone[0], &after_frames[0]);
        assert_eq!(difference.differing_pixels, 0, "{difference:?}");
    }

    #[test]
    fn compare_counts_pixels_beyond_tolerance_and_marks_them_red() {
        let expected = [90, 90, 90, 255].repeat(3);
        let mut actual = expected.clone();
        actual[4] = 90 + GOLDEN_TOLERANCE;
        actual[9] = 70;

        assert_eq!(
            compare_images(&expected, &actual),
            ImageDifference {
                differing_pixels: 1,
                max_channel_delta: 20,
            }
        );
        assert_eq!(
            difference_image(&expected, &actual),
            [[30, 30, 30, 255], [30, 30, 30, 255], [255, 0, 0, 255]].concat()
        );
    }

    /// Four pixels' words: no light hidden; the first hidden, under another
    /// Froxel slice; the last light's bit differing; the first's differing.
    #[test]
    fn shadow_masks_differ_where_the_lights_hidden_do_whatever_their_slice() {
        let last_light = 1u64 << (SHADOW_MASK_LIGHTS - 1);
        let slice = 1u64 << SHADOW_MASK_LIGHTS;
        let mask = |words: [u64; 4]| words.map(u64::to_le_bytes).concat();
        let expected = mask([0, 1, 1, 0]);
        let actual = mask([0, 1 | slice, 1 | last_light, 1]);

        let difference = shadow_mask_difference(&expected, &actual);
        assert_eq!(difference.differing_pixels, 2);
        assert_eq!(
            difference.image,
            [
                [192, 192, 192, 255],
                [64, 64, 64, 255],
                [255, 0, 0, 255],
                [255, 0, 0, 255]
            ]
            .concat()
        );
    }
}
