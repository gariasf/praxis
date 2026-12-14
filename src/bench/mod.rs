mod counters;
mod history;
mod provenance;
mod report;
mod stability;

pub use history::{
    GitHubIssues, IssueTracker, NextRun, Publication, ReleaseBuild, Suspect, bisect,
    check_experiment_name, file_regressions, import_baselines, next_run, publish,
    publish_experiment, publish_night, rerecord_baselines, suspects, unrecorded_scenes,
};
pub use provenance::{BenchStart, Checkout, Provenance};
#[cfg(test)]
pub(crate) use report::grouped;
pub use report::report;
pub use stability::{Stability, stability};

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::Duration;

use anyhow::Context;

pub use counters::{Counter, Counters};

use counters::CounterRule;

use crate::capture::{FrameWait, ProbeHold, ReadBack, capture, render_frames};
use crate::gpu::GpuContext;
use crate::render::acceleration_structures::DYNAMIC_TLAS_BUILD;
use crate::render::culling_pass::CullingPhase;
use crate::render::main_pass::LIT_PASS;
use crate::render::{
    BLAS_COMPACTION, BLAS_REFIT, DYNAMIC_TLAS_RECORDING, DYNAMIC_TLAS_SUBMIT, RenderSwitches,
    TIMED_PASSES,
};
use crate::scenes::ReferenceScene;
use crate::scenes::world::{BENCH_SEGMENT_FRAMES, TRAVERSAL_FRAMES, traversal_camera_at};
use crate::stats::{FrameStats, GpuFrameStats, GpuMemoryBudgets, GpuMemoryKind};
use crate::time::SIXTY_HERTZ;

/// The Baselines `compare` reads, `<adapter key>/<scene>.json`: the reference
/// machine's (ADR 0013), CI's lavapipe for counters only, and the comparison
/// adapter's. Keyed by adapter and backend, so no run compares with another
/// machine's or another API's.
pub const BASELINE_DIRECTORY: &str = "bench/baselines";

/// The Budgets `compare` reads: ADR 0013's numbers.
pub const BUDGETS_PATH: &str = "bench/budgets.json";

/// A bench run's render size and frame counts. A run compares only with a
/// Baseline of the same size: every metric when both measured as many
/// frames, though counters on the counter frames where the Baseline's
/// measured frames streamed, and the counter frames' counters otherwise.
#[derive(Clone, Copy, Debug)]
pub struct Configuration {
    pub width: u32,
    pub height: u32,
    /// Frames rendered before measuring, while the first frames' allocations
    /// and the GPU's clocks settle; the counter frames among them are counted.
    pub warm_up_frames: u32,
    pub measured_frames: u32,
    /// Whether the run measures `Aliasing`, which costs two more captures.
    pub aliasing: bool,
}

impl Configuration {
    /// ADR 0013 judges Budgets at 1440p. With the warm-up, as many frames as
    /// one run can time on the GPU.
    pub const REFERENCE: Self = Self {
        width: 2560,
        height: 1440,
        warm_up_frames: 248,
        measured_frames: 1800,
        aliasing: true,
    };

    /// lavapipe renders on the CPU, so `--ci` benches at the Goldens' size
    /// and for fewer frames, and without `Aliasing`, whose render at three
    /// times the Goldens' size it is too slow for: `compare --ci` reads
    /// counters only.
    pub const CI: Self = Self {
        width: 640,
        height: 360,
        warm_up_frames: 248,
        measured_frames: 256,
        aliasing: false,
    };

    /// The reference size, rendering the counter frames and no more: the
    /// verify command's bench, whose `compare --ci` reads counters only.
    pub const COUNTERS: Self = Self {
        width: Self::REFERENCE.width,
        height: Self::REFERENCE.height,
        warm_up_frames: COUNTER_FRAMES.start,
        measured_frames: COUNTER_FRAMES.end - COUNTER_FRAMES.start,
        aliasing: true,
    };

    /// `CI`'s size, rendering the counter frames and no more: CI's
    /// configuration, which it benches every scene with (`--ci-counters`).
    pub const CI_COUNTERS: Self = Self {
        width: Self::CI.width,
        height: Self::CI.height,
        aliasing: Self::CI.aliasing,
        ..Self::COUNTERS
    };

    /// This configuration for `scene`: the reference configuration runs the
    /// world's bench segment, the warm-up included, which outlasts the
    /// others' runs; any other is as it is.
    pub fn for_scene(self, scene: ReferenceScene) -> Self {
        let frames = |configuration: Self| {
            let Self {
                width,
                height,
                warm_up_frames,
                measured_frames,
                aliasing: _,
            } = configuration;
            (width, height, warm_up_frames, measured_frames)
        };
        let reference = frames(self) == frames(Self::REFERENCE);
        if scene == ReferenceScene::World && reference {
            Self {
                measured_frames: BENCH_SEGMENT_FRAMES - self.warm_up_frames,
                ..self
            }
        } else {
            self
        }
    }
}

/// The frames whose counters every run also records, whatever its length:
/// counters repeat exactly on every run, so runs of different lengths
/// compare on these. By the eighth frame the Scene's uploads and the first
/// frames' allocations are over. Baselines record the frames, so
/// moving them refuses every Baseline until it is re-recorded.
const COUNTER_FRAMES: std::ops::Range<u32> = 8..72;

/// The frames a run waits for the Chunk streamer to report Settled: up to
/// the end of the counter frames, so their counters repeat whatever the IO
/// pool's timing, though the world streams in them. Later frames, which the
/// reference and CI configurations time, stream as a game does.
const SETTLED_FRAMES: std::ops::RangeTo<u32> = ..COUNTER_FRAMES.end;

/// The Baseline directory of `adapter` on `backend`: the adapter's name in
/// lowercase, each run of other characters a hyphen (`Apple M4 Pro` is
/// `apple-m4-pro`), then the backend's name unless it is Vulkan or Metal,
/// which lead the engine's backend order, so an adapter runs on one of them
/// unless `WGPU_BACKEND` asks for another
/// (`NVIDIA GeForce RTX 2070 SUPER` on DX12 is
/// `nvidia-geforce-rtx-2070-super-dx12`).
pub fn baseline_directory(adapter: &str, backend: &str) -> PathBuf {
    let default_backend = [wgpu::Backend::Vulkan, wgpu::Backend::Metal]
        .iter()
        .any(|default| default.to_str() == backend);
    PathBuf::from(BASELINE_DIRECTORY)
        .join(adapter_key(adapter, (!default_backend).then_some(backend)))
}

/// `adapter`'s name in lowercase, each run of other characters a hyphen,
/// then `backend` when given.
fn adapter_key(adapter: &str, backend: Option<&str>) -> String {
    adapter
        .to_lowercase()
        .split(|character: char| !character.is_ascii_alphanumeric())
        .chain(backend)
        .filter(|word| !word.is_empty())
        .collect::<Vec<_>>()
        .join("-")
}

/// A time warns above this ratio to its Baseline and fails above
/// `FAIL_RATIO`; a counter fails on any increase, as it is the same on every
/// run. Both ratios sit above the noise of GPU medians over repeated runs
/// on the M4 Pro under the owner's usual load, where counters read
/// identical; CPU medians of tens of microseconds move by more, hence the
/// floor below (measured: `docs/performance.md`, Measurements behind the
/// code).
const WARN_RATIO: f64 = 1.05;
const FAIL_RATIO: f64 = 1.10;

/// CPU frames of tens of microseconds move by more than the ratios between
/// runs, so a CPU time fails only when it also grows by more than this.
const CPU_NOISE_FLOOR_MICROSECONDS: f64 = 10.0;

/// Likewise for a GPU time, a pass's or the frame's: a short pass moves by
/// more than the ratios between runs on the M4 Pro (measured:
/// `docs/performance.md`, Measurements behind the code).
const GPU_PASS_NOISE_FLOOR_MICROSECONDS: f64 = 20.0;

/// The steady-state cost of one Reference scene: medians over the measured
/// frames, plus p95, p99 and maximum for times, and the counter frames'
/// counters. Bench
/// output and Baselines share this form.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Measurements {
    pub scene: String,
    pub adapter: String,
    /// wgpu's name for the backend the adapter ran on (`vulkan`, `dx12`).
    pub backend: String,
    /// `debug` or `release`: allocations differ between the two.
    pub profile: String,
    pub width: u32,
    pub height: u32,
    pub measured_frames: u32,
    pub cpu_frame_microseconds: Spread,
    /// The measured frames whose CPU frame took over twice their median.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cpu_frame_hitches: Option<u64>,
    /// The dynamic TLAS's build on the CPU: its recording and its submit
    /// (ADR 0020), and with the crowd's refit or rebuild form the BLAS
    /// updates' recording and their submission's.
    pub dynamic_tlas_cpu_microseconds: Spread,
    /// Each frame's dynamic TLAS build, plus the span from the start of its
    /// first pass to the end of its last.
    pub gpu_frame_microseconds: Spread,
    /// The measured frames whose GPU frame took over twice their median.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gpu_frame_hitches: Option<u64>,
    /// ADR 0019's gate, with shadow rays off: from the start of culling
    /// phase one to the latest end of the passes up to the lit pass.
    pub gate_microseconds: Spread,
    /// Each frame's GPU frame with shadow rays on, less the same frame's
    /// with them off.
    pub shadow_ray_microseconds: Spread,
    /// With the Probes on, the GPU frame with their update frozen: the
    /// update costs the GPU frame's median less this one's. Absent with the
    /// Probes off.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub frozen_probes_gpu_frame_microseconds: Option<Spread>,
    /// The lit pass's wait (Frame stats), with shadow rays off, as the
    /// gate: with the span of the passes before it and the lit pass's own
    /// time it makes up the gate. Absent from Baselines recorded before
    /// results carried it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lit_pass_wait_microseconds: Option<Spread>,
    /// Each pass the gate spans with shadow rays off, from culling phase
    /// one to the lit pass, its own GPU time in those frames: with the lit
    /// pass's wait they make up the gate. Absent from Baselines recorded
    /// before results carried them.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub gate_pass_microseconds: BTreeMap<String, Spread>,
    /// Both culling phases' per-slot stages (`offset_slots`, `offset_blocks`
    /// and `append_records`), each frame's the sum of the two phases' passes
    /// over the Instance slots in use, apart from `append_triangles`. Absent
    /// from Baselines recorded before results carried it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub culling_per_slot_microseconds: Option<Spread>,
    /// Each pass's own GPU time, by pass.
    pub gpu_pass_microseconds: BTreeMap<String, Spread>,
    /// Each ECS system's and renderer stage's CPU time (Frame stats), by
    /// name: a frame's is the sum of its runs, none in a frame that ran
    /// none, so one that few frames run has a median of 0.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub cpu_time_microseconds: BTreeMap<String, Spread>,
    /// Of the measured frames' `gpu_memory_bytes`, each kind's median, by
    /// its name. Absent from Baselines recorded before results carried it.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub gpu_memory_bytes_by_kind: BTreeMap<String, u64>,
    #[serde(flatten)]
    pub counters: Counters,
    pub counter_frames: CounterFrames,
    /// The measured frames' Fast travel, when one's hold ended in them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fast_travel_hold: Option<FastTravelSpan>,
    /// The measured frames' Fast travel's Far field's fill, when it ended in
    /// them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub far_field_fill: Option<FastTravelSpan>,
    /// The most frames a newly loaded Chunk's Instances waited to be traced
    /// in the measured frames, when a static TLAS build brought one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub frames_until_traced: Option<u32>,
    /// The waits for BLAS compaction, over the measured frames that waited.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blas_compaction_microseconds: Option<Spread>,
    /// Measured unless the run skipped it.
    #[serde(flatten)]
    pub aliasing: Option<Aliasing>,
    /// Absent from Baselines recorded before results carried it, and from
    /// a run outside a git checkout. `compare` reads only its load average,
    /// to print beside a CPU time it fails.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provenance: Option<Provenance>,
}

impl Measurements {
    /// A Baseline from its JSON; one that another version of the bench
    /// recorded is refused with a message to re-record it.
    pub fn from_baseline_json(json: &[u8]) -> anyhow::Result<Self> {
        serde_json::from_slice(json).context("not in this bench's form: re-record it")
    }
}

/// The aliasing of the Goldens' frame, which is among `COUNTER_FRAMES`:
/// the scene captured at the Goldens' size against the same frame captured
/// at three times it and box-filtered 3x3 in linear light. The reference is
/// the engine's own render, so this measures aliasing (specular sparkle,
/// shimmering edges, terminator steps), not bias. Each pixel's error is the
/// root mean square of its three channels' differences in linear light; the
/// counters are the root mean square of every pixel's error and the 99th
/// percentile pixel error, in millionths, so they compare as integers.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Aliasing {
    pub aliasing_rmse: u64,
    pub aliasing_p99: u64,
}

impl Aliasing {
    /// The aliasing of `image`, RGBA8 sRGB-encoded rows of `width` pixels,
    /// against `supersampled`, the same frame at three times its width and
    /// height.
    pub fn between(image: &[u8], supersampled: &[u8], width: usize) -> Self {
        assert_eq!(
            image.len() * 9,
            supersampled.len(),
            "the supersampled image is not three times the size"
        );
        let linear = linear_table();
        let squared_errors: Vec<f64> = image
            .as_chunks::<4>()
            .0
            .iter()
            .zip(box_filtered(supersampled, width, &linear))
            .map(|(color, filtered)| {
                (0..3)
                    .map(|channel| (linear[color[channel] as usize] - filtered[channel]).powi(2))
                    .sum::<f64>()
                    / 3.0
            })
            .collect();
        let millionths = |value: f64| (value * 1e6).round() as u64;
        let mean = squared_errors.iter().sum::<f64>() / squared_errors.len() as f64;
        Self {
            aliasing_rmse: millionths(mean.sqrt()),
            aliasing_p99: millionths(percentile(squared_errors, 0.99).sqrt()),
        }
    }

    fn named(&self) -> [(&'static str, u64); 2] {
        [
            ("aliasing_rmse", self.aliasing_rmse),
            ("aliasing_p99", self.aliasing_p99),
        ]
    }
}

/// Each 8-bit sRGB value in linear light: the sRGB EOTF, ≤ at the knee
/// [ref:khronos-dfs-srgb-eotf].
fn linear_table() -> [f64; 256] {
    std::array::from_fn(|value| {
        let encoded = value as f64 / 255.0;
        if encoded <= 0.04045 {
            encoded / 12.92
        } else {
            ((encoded + 0.055) / 1.055).powf(2.4)
        }
    })
}

/// `supersampled`, RGBA8 sRGB-encoded rows of three times `width` pixels,
/// box-filtered 3x3 in linear light by `linear`, `linear_table`'s: each
/// pixel's three channels, rows of `width`.
fn box_filtered(supersampled: &[u8], width: usize, linear: &[f64; 256]) -> Vec<[f64; 3]> {
    let supersampled_width = width * 3;
    let pixels = supersampled.len() / 4 / 9;
    (0..pixels)
        .map(|pixel| {
            let (column, row) = (pixel % width, pixel / width);
            let mut filtered = [0.0; 3];
            for block_row in row * 3..row * 3 + 3 {
                let start = (block_row * supersampled_width + column * 3) * 4;
                for sample in supersampled[start..start + 12].as_chunks::<4>().0 {
                    for channel in 0..3 {
                        filtered[channel] += linear[sample[channel] as usize] / 9.0;
                    }
                }
            }
            filtered
        })
        .collect()
}

/// `scene`'s `Aliasing`, captured as its Golden is, as `switches` set.
fn measure_aliasing(
    context: &GpuContext,
    scene: ReferenceScene,
    switches: RenderSwitches,
) -> anyhow::Result<Aliasing> {
    // CI benches at the Goldens' size.
    let (width, height) = (Configuration::CI.width, Configuration::CI.height);
    let capture = |scale| {
        let (pixels, _) = capture(
            context,
            scene,
            glam::DVec3::ZERO,
            width * scale,
            height * scale,
            switches,
        )?;
        anyhow::Ok(pixels)
    };
    Ok(Aliasing::between(
        &capture(1)?,
        &capture(3)?,
        width as usize,
    ))
}

/// The counters of `COUNTER_FRAMES` alone, which every run renders.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct CounterFrames {
    pub frames: std::ops::Range<u32>,
    #[serde(flatten)]
    pub counters: Counters,
}

/// A span of the Fast travels in some frames, their hold, their Far field's
/// fill or their Probes' fill: the longest one's time and the frames all of
/// them took.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct FastTravelSpan {
    pub milliseconds: f64,
    pub frames: u32,
}

impl FastTravelSpan {
    /// The holds that ended in `frames`, each from its jump until every
    /// Chunk within the Load radius loaded.
    fn hold(frames: &[FrameStats]) -> Option<Self> {
        Self::of(
            frames,
            |stats| stats.fast_travel_hold,
            |stats| stats.holding,
        )
    }

    /// The fills that ended in `frames`, each from its hold's end until
    /// every Far proxy within the View distance was Resident.
    fn fill(frames: &[FrameStats]) -> Option<Self> {
        let time = |stats: &FrameStats| stats.far_field_fill;
        Self::of(frames, time, |stats| stats.far_field_filling)
    }

    /// The fills that ended in `frames`, each from its hold's end until no
    /// Cascade was unfilled.
    fn probes_fill(frames: &[FrameStats]) -> Option<Self> {
        Self::of(
            frames,
            |stats| stats.probes_fill,
            |stats| stats.probes_filling,
        )
    }

    fn of(
        frames: &[FrameStats],
        time: impl Fn(&FrameStats) -> Option<Duration>,
        counted: impl Fn(&FrameStats) -> bool,
    ) -> Option<Self> {
        let longest = frames.iter().filter_map(time).max()?;
        Some(Self {
            milliseconds: longest.as_secs_f64() * 1e3,
            frames: frames.iter().filter(|stats| counted(stats)).count() as u32,
        })
    }
}

/// What `traverse` measured of the world's traversal: the CPU and GPU
/// frames after the reference warm-up, and over every frame its Late
/// Chunks, Late Far proxies, late mips, peak GPU memory in all and of each kind, refusals,
/// Chunks not loaded, Fast travel's hold and fills, the frames drawn with
/// unfilled Probes, and the most frames a newly loaded Chunk's Instances
/// waited to be traced.
#[derive(Debug)]
pub struct Traversal {
    pub frames: usize,
    pub cpu_frame_microseconds: Spread,
    pub gpu_frame_microseconds: Spread,
    pub late_chunks: u64,
    pub late_far_proxies: u64,
    pub late_mips: u64,
    pub peak_gpu_memory_bytes: u64,
    /// Each kind's peak, in `GpuMemoryKind::ALL`'s order, whatever frame
    /// it fell on.
    pub peak_gpu_memory_bytes_by_kind: [u64; GpuMemoryKind::COUNT],
    pub meshes_refused: u64,
    pub materials_refused: u64,
    pub textures_refused: u64,
    /// The most Renderables and Placements one frame refused a slot.
    pub renderables_refused: u64,
    /// The most lights one frame had no room for.
    pub lights_refused: u64,
    pub chunks_not_loaded: u64,
    pub fast_travel_hold: Option<FastTravelSpan>,
    pub far_field_fill: Option<FastTravelSpan>,
    pub probes_fill: Option<FastTravelSpan>,
    pub frames_drawn_with_unfilled_probes: u64,
    pub frames_until_traced: Option<u32>,
}

impl Traversal {
    /// The Traversal of `frames`, of which the first `warm_up_frames` are
    /// not timed, each frame's GPU time as far as it was read back.
    fn of(frames: &[FrameStats], warm_up_frames: usize) -> Self {
        let microseconds = |time: Duration| time.as_secs_f64() * 1e6;
        let timed = &frames[warm_up_frames.min(frames.len())..];
        let total = |count: fn(&FrameStats) -> u32| frames.iter().map(count).map(u64::from).sum();
        let most = |count: fn(&FrameStats) -> u32| frames.iter().map(count).max().unwrap_or(0);
        Self {
            frames: frames.len(),
            cpu_frame_microseconds: spread(
                timed
                    .iter()
                    .map(|stats| microseconds(stats.cpu_frame_time))
                    .collect(),
            ),
            gpu_frame_microseconds: spread(
                timed
                    .iter()
                    .filter_map(|stats| stats.gpu)
                    .map(|gpu| microseconds(gpu.frame_time))
                    .collect(),
            ),
            late_chunks: total(|stats| stats.late_chunks),
            late_far_proxies: total(|stats| stats.late_far_proxies),
            late_mips: total(|stats| stats.late_mips),
            peak_gpu_memory_bytes: frames
                .iter()
                .map(|stats| stats.gpu_memory_bytes)
                .max()
                .unwrap_or(0),
            peak_gpu_memory_bytes_by_kind: GpuMemoryKind::ALL.map(|kind| {
                frames
                    .iter()
                    .map(|stats| stats.gpu_memory_bytes_by_kind[kind as usize])
                    .max()
                    .unwrap_or(0)
            }),
            meshes_refused: total(|stats| stats.meshes_refused),
            materials_refused: total(|stats| stats.materials_refused),
            textures_refused: total(|stats| stats.textures_refused),
            renderables_refused: most(|stats| stats.renderables_refused).into(),
            lights_refused: most(|stats| stats.lights_overflowed).into(),
            chunks_not_loaded: total(|stats| stats.chunks_not_loaded),
            fast_travel_hold: FastTravelSpan::hold(frames),
            far_field_fill: FastTravelSpan::fill(frames),
            probes_fill: FastTravelSpan::probes_fill(frames),
            frames_drawn_with_unfilled_probes: (frames.iter())
                .filter(|stats| stats.drawn_with_unfilled_probes)
                .count() as u64,
            frames_until_traced: most_frames_until_traced(frames),
        }
    }
}

/// The most frames a newly loaded Chunk's Instances waited to be traced in
/// `frames`, when a static TLAS build brought one.
fn most_frames_until_traced(frames: &[FrameStats]) -> Option<u32> {
    let waits = frames.iter().filter_map(|stats| stats.frames_until_traced);
    waits.max()
}

/// A time's median, p95, p99 and maximum over frames, by nearest rank; the
/// p99 and maximum are absent from Baselines and Bench records from before
/// results carried them.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Spread {
    pub median: f64,
    pub p95: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub p99: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub maximum: Option<f64>,
}

/// ADR 0013's per-frame limits on the reference machine, ADR 0019's gate
/// and the dynamic TLAS's ceilings.
#[derive(Debug, serde::Deserialize)]
pub struct Budgets {
    pub cpu_frame_microseconds: f64,
    /// The frame's dynamic TLAS build, plus the span from the start of its
    /// first pass to the end of its last.
    pub gpu_frame_microseconds: f64,
    /// The gate's median and p99, past which ADR 0019's visibility pre-pass and
    /// visibility buffer are prototyped.
    pub gate_microseconds: f64,
    /// Ceilings on the dynamic TLAS at its 10,000 Moving Instances (ADR
    /// 0020): its build's recording and submit on the CPU, and its build on
    /// the GPU, from the end of the frame before.
    pub dynamic_tlas_cpu_microseconds: f64,
    pub dynamic_tlas_gpu_microseconds: f64,
    /// A guard, not a Budget: the median of both culling phases' per-slot
    /// stages past which the decision to cull Instances with no hierarchy
    /// reopens (ADR 0013).
    pub culling_per_slot_microseconds: f64,
    /// The longest CPU frame and GPU frame allowed: one 60 Hz period.
    pub maximum_frame_microseconds: f64,
    pub gpu_memory_bytes: u64,
    /// The pools' capacities derive from these at device creation.
    pub gpu_memory_bytes_by_kind: GpuMemoryBudgets,
}

impl Budgets {
    /// `BUDGETS_PATH` as this build was compiled with it.
    pub fn checked_in() -> Budgets {
        serde_json::from_str(include_str!("../../bench/budgets.json")).expect(
            "bench/budgets.json parses, as the_checked_in_gpu_memory_budgets_fit_the_whole checks",
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Statistic {
    Median,
    P95,
    P99,
    Maximum,
}

impl Statistic {
    fn name(self) -> &'static str {
        match self {
            Self::Median => "median",
            Self::P95 => "p95",
            Self::P99 => "p99",
            Self::Maximum => "maximum",
        }
    }

    fn of(self, spread: Spread) -> Option<f64> {
        match self {
            Self::Median => Some(spread.median),
            Self::P95 => Some(spread.p95),
            Self::P99 => spread.p99,
            Self::Maximum => spread.maximum,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum BudgetMetric {
    CpuFrame,
    GpuFrame,
    Gate,
    DynamicTlasCpu,
    DynamicTlasGpu,
    CullingPerSlot,
    GpuMemory,
    GpuMemoryOf(GpuMemoryKind),
}

impl BudgetMetric {
    fn name(self) -> &'static str {
        match self {
            Self::CpuFrame => "cpu_frame_microseconds",
            Self::GpuFrame => "gpu_frame_microseconds",
            Self::Gate => "gate_microseconds",
            Self::DynamicTlasCpu => "dynamic_tlas_cpu_microseconds",
            Self::DynamicTlasGpu => "dynamic_tlas_gpu_microseconds",
            Self::CullingPerSlot => "culling_per_slot_microseconds",
            Self::GpuMemory => Counter::GpuMemoryBytes.name(),
            Self::GpuMemoryOf(kind) => kind.name(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct BudgetRule {
    metric: BudgetMetric,
    statistic: Statistic,
}

impl BudgetRule {
    fn all() -> impl Iterator<Item = Self> {
        use BudgetMetric::{
            CpuFrame, CullingPerSlot, DynamicTlasCpu, DynamicTlasGpu, Gate, GpuFrame, GpuMemory,
            GpuMemoryOf,
        };
        use Statistic::{Maximum, Median, P95, P99};
        let rules = [
            (CpuFrame, Median),
            (CpuFrame, P95),
            (CpuFrame, P99),
            (CpuFrame, Maximum),
            (GpuFrame, Median),
            (GpuFrame, P99),
            (GpuFrame, Maximum),
            (Gate, Median),
            (Gate, P99),
            (DynamicTlasCpu, Median),
            (DynamicTlasGpu, Median),
            (CullingPerSlot, Median),
            (GpuMemory, Median),
        ];
        let kinds = GpuMemoryKind::ALL.map(|kind| (GpuMemoryOf(kind), Median));
        (rules.into_iter().chain(kinds)).map(|(metric, statistic)| Self { metric, statistic })
    }

    fn value(self, measurements: &Measurements) -> Option<f64> {
        let time = match self.metric {
            BudgetMetric::CpuFrame => Some(measurements.cpu_frame_microseconds),
            BudgetMetric::GpuFrame => Some(measurements.gpu_frame_microseconds),
            BudgetMetric::Gate => Some(measurements.gate_microseconds),
            BudgetMetric::DynamicTlasCpu => Some(measurements.dynamic_tlas_cpu_microseconds),
            BudgetMetric::DynamicTlasGpu => {
                let passes = &measurements.gpu_pass_microseconds;
                passes.get(DYNAMIC_TLAS_BUILD).copied()
            }
            BudgetMetric::CullingPerSlot => measurements.culling_per_slot_microseconds,
            BudgetMetric::GpuMemory => {
                return Some(measurements.counters[Counter::GpuMemoryBytes] as f64);
            }
            BudgetMetric::GpuMemoryOf(kind) => {
                let bytes = measurements.gpu_memory_bytes_by_kind.get(kind.name())?;
                return Some(*bytes as f64);
            }
        };
        self.statistic.of(time?)
    }

    fn bound(self, budgets: &Budgets) -> f64 {
        if self.statistic == Statistic::Maximum {
            return budgets.maximum_frame_microseconds;
        }
        match self.metric {
            BudgetMetric::CpuFrame => budgets.cpu_frame_microseconds,
            BudgetMetric::GpuFrame => budgets.gpu_frame_microseconds,
            BudgetMetric::Gate => budgets.gate_microseconds,
            BudgetMetric::DynamicTlasCpu => budgets.dynamic_tlas_cpu_microseconds,
            BudgetMetric::DynamicTlasGpu => budgets.dynamic_tlas_gpu_microseconds,
            BudgetMetric::CullingPerSlot => budgets.culling_per_slot_microseconds,
            BudgetMetric::GpuMemory => budgets.gpu_memory_bytes as f64,
            BudgetMetric::GpuMemoryOf(kind) => budgets.gpu_memory_bytes_by_kind.of(kind) as f64,
        }
    }

    fn is_time(self) -> bool {
        match self.metric {
            BudgetMetric::GpuMemory | BudgetMetric::GpuMemoryOf(_) => false,
            BudgetMetric::CpuFrame
            | BudgetMetric::GpuFrame
            | BudgetMetric::Gate
            | BudgetMetric::DynamicTlasCpu
            | BudgetMetric::DynamicTlasGpu
            | BudgetMetric::CullingPerSlot => true,
        }
    }

    fn is_guard(self) -> bool {
        self.metric == BudgetMetric::CullingPerSlot
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum CompareMode {
    /// Every metric, against a Baseline from this adapter.
    Local,
    /// Deterministic counters only: times depend on the machine and its load.
    Ci,
    /// `Ci`, and a judged counter of `Counters` that fell fails as one that rose does.
    Recording,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Verdict {
    Warn,
    Fail,
}

/// A metric that regressed against its Baseline or exceeds its Budget.
#[derive(Debug, PartialEq)]
pub struct Finding {
    pub metric: &'static str,
    pub verdict: Verdict,
    pub detail: String,
}

impl std::fmt::Display for Finding {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let verdict = match self.verdict {
            Verdict::Warn => "warn",
            Verdict::Fail => "FAIL",
        };
        write!(formatter, "{verdict} {} {}", self.metric, self.detail)
    }
}

/// Renders `scene` for `configuration`'s warm-up and measured frames, as
/// `switches` set, with the Probes on again with their update frozen, and
/// again with shadow rays off, and returns the measured frames' medians and
/// p95s, and the counter frames' counters. The world's run lasts as
/// `Configuration::for_scene` says.
pub fn run(
    context: &GpuContext,
    scene: ReferenceScene,
    configuration: Configuration,
    switches: RenderSwitches,
    start: &BenchStart,
) -> anyhow::Result<Measurements> {
    let configuration = configuration.for_scene(scene);
    let started = std::time::SystemTime::now();
    let busy_at_start = crate::preflight::busy_processes();
    let frame_count = configuration.warm_up_frames + configuration.measured_frames;
    anyhow::ensure!(
        frame_count >= COUNTER_FRAMES.end,
        "a run of {frame_count} frames stops before the counter frames {COUNTER_FRAMES:?} end"
    );
    let (frames, scene_content_hash) = render_run(context, scene, configuration, switches)?;
    probe_dump(
        scene,
        "main",
        &frames,
        configuration.warm_up_frames as usize,
    )?;
    let frozen_probes_frames = (switches.probes)
        .then(|| {
            let frozen = RenderSwitches {
                probe_update: false,
                ..switches
            };
            render_run(context, scene, configuration, frozen)
        })
        .transpose()?;
    let (frames_without_rays, _) = render_run(
        context,
        scene,
        configuration,
        RenderSwitches {
            shadow_rays: false,
            ..switches
        },
    )?;
    let adapter = context.adapter.get_info();
    let mut measurements = measure(
        scene,
        adapter.name.clone(),
        adapter.backend,
        configuration,
        &frames,
        &frames_without_rays,
    )?;
    measurements
        .gpu_pass_microseconds
        .retain(|pass, _| switches.can_time(pass));
    let aliasing = configuration
        .aliasing
        .then(|| measure_aliasing(context, scene, switches))
        .transpose()?;
    let measured_gpu_frames = |frames: &[FrameStats]| -> Vec<f64> {
        frames[configuration.warm_up_frames as usize..]
            .iter()
            .filter_map(|stats| stats.gpu)
            .map(|gpu| gpu.frame_time.as_secs_f64() * 1e6)
            .collect()
    };
    let gpu_frame_microseconds = measured_gpu_frames(&frames);
    let provenance = start.provenance(
        &adapter,
        scene_content_hash,
        &gpu_frame_microseconds,
        started,
        provenance::busy_during_scene(busy_at_start, crate::preflight::busy_processes()),
    );
    let frozen_probes_gpu_frame_microseconds = (frozen_probes_frames.as_ref())
        .map(|(frames, _)| {
            let measured_frames = frames.len() - configuration.warm_up_frames as usize;
            let frozen = measured_gpu_frames(frames);
            anyhow::ensure!(
                frozen.len() == measured_frames,
                "{} of the frozen Probes' measured frames read back no GPU stats",
                measured_frames - frozen.len()
            );
            Ok(spread(frozen))
        })
        .transpose()?;
    Ok(Measurements {
        aliasing,
        provenance,
        frozen_probes_gpu_frame_microseconds,
        ..measurements
    })
}

fn probe_dump(
    scene: ReferenceScene,
    run: &str,
    frames: &[FrameStats],
    warm_up_frames: usize,
) -> anyhow::Result<()> {
    let Ok(prefix) = std::env::var("PRAXIS_PROBE_FRAMES") else {
        return Ok(());
    };
    let mut rows = String::from(
        "frame,cpu_frame_us,gpu_frame_us,chunks_loaded,chunks_unloaded,bytes_read,uploaded_bytes,instances_written,pool_entries_freed,holding,far_field_filling,late_mips,late_chunks,static_instances_left_out,static_tlas_build_us,heap_allocations,texture_pool_bytes,acceleration_structure_bytes,gpu_memory_bytes,page_faults,stages,faults\n",
    );
    for (index, stats) in frames.iter().enumerate() {
        let stages: Vec<String> = (stats.cpu_times.iter())
            .map(|(stage, time)| format!("{stage}={:.1}", time.as_secs_f64() * 1e6))
            .collect();
        let faults: Vec<String> = (stats.probe_faults.iter())
            .map(|(stage, count)| format!("{stage}={count}"))
            .collect();
        rows += &format!(
            "{index},{:.1},{:.1},{},{},{},{},{},{},{},{},{},{},{},{:.1},{},{},{},{},{},{},{}\n",
            stats.cpu_frame_time.as_secs_f64() * 1e6,
            stats
                .gpu
                .as_ref()
                .map_or(0.0, |gpu| gpu.frame_time.as_secs_f64() * 1e6),
            stats.chunks_loaded,
            stats.chunks_unloaded,
            stats.bytes_read,
            stats.uploaded_bytes,
            stats.instances_written,
            stats.pool_entries_freed,
            stats.holding,
            stats.far_field_filling,
            stats.late_mips,
            stats.late_chunks,
            stats.static_instances_left_out,
            stats.static_tlas_build_time.as_secs_f64() * 1e6,
            stats.heap_allocations,
            stats.gpu_memory_bytes_by_kind[GpuMemoryKind::TexturePool as usize],
            stats.gpu_memory_bytes_by_kind[GpuMemoryKind::AccelerationStructures as usize],
            stats.gpu_memory_bytes,
            stats.page_faults,
            stages.join(" "),
            faults.join(" "),
        );
    }
    std::fs::write(format!("{prefix}-{}-{run}.csv", scene.name()), rows)?;
    let microseconds = |time: Duration| time.as_secs_f64() * 1e6;
    let stage_sums = |stats: &FrameStats| {
        let mut sums: Vec<(String, f64)> = Vec::new();
        for (stage, time) in &stats.cpu_times {
            match sums.iter_mut().find(|(name, _)| name == stage) {
                Some((_, sum)) => *sum += microseconds(*time),
                None => sums.push((stage.clone(), microseconds(*time))),
            }
        }
        sums
    };
    let measured = &frames[warm_up_frames.min(frames.len())..];
    let mut cpu: Vec<f64> = measured
        .iter()
        .map(|stats| microseconds(stats.cpu_frame_time))
        .collect();
    cpu.sort_by(f64::total_cmp);
    let median = cpu.get(cpu.len() / 2).copied().unwrap_or_default();
    let mut summary = format!(
        "{} {run}: {} measured frames, CPU frame median {median:.1} p99 {:.1} maximum {:.1}, frames over twice the median {}
",
        scene.name(),
        cpu.len(),
        cpu.get(cpu.len() * 99 / 100).copied().unwrap_or_default(),
        cpu.last().copied().unwrap_or_default(),
        cpu.iter().filter(|&&time| time > 2.0 * median).count(),
    );
    let mut maxima: Vec<(String, f64)> = Vec::new();
    for stats in measured {
        for (stage, time) in stage_sums(stats) {
            match maxima.iter_mut().find(|(name, _)| *name == stage) {
                Some((_, most)) => *most = most.max(time),
                None => maxima.push((stage, time)),
            }
        }
    }
    maxima.sort_by(|left, right| right.1.total_cmp(&left.1));
    summary += "stage maxima, us:";
    for (stage, most) in maxima.iter().take(16) {
        summary += &format!(" {stage}={most:.0}");
    }
    summary += "
slowest frames: frame cpu gpu | loaded unloaded instances_written uploaded_MiB far_field_filling holding page_faults | stages over 150 us | sub-stages' page faults over 50
";
    let mut order: Vec<usize> = (0..measured.len()).collect();
    order.sort_by(|&left, &right| {
        measured[right]
            .cpu_frame_time
            .cmp(&measured[left].cpu_frame_time)
    });
    for &index in order.iter().take(16) {
        let stats = &measured[index];
        let mut sums = stage_sums(stats);
        sums.sort_by(|left, right| right.1.total_cmp(&left.1));
        let stages: Vec<String> = (sums.iter())
            .filter(|(_, time)| *time >= 150.0)
            .map(|(stage, time)| format!("{stage}={time:.0}"))
            .collect();
        let mut faults = stats.probe_faults.clone();
        faults.sort_by(|left, right| right.1.cmp(&left.1));
        let faults: Vec<String> = (faults.iter())
            .filter(|(_, count)| *count >= 50)
            .map(|(stage, count)| format!("{stage}={count}"))
            .collect();
        summary += &format!(
            "{} {:.0} {:.0} | {} {} {} {} {} {} {} | {} | {}
",
            index + warm_up_frames,
            microseconds(stats.cpu_frame_time),
            stats
                .gpu
                .as_ref()
                .map_or(0.0, |gpu| microseconds(gpu.frame_time)),
            stats.chunks_loaded,
            stats.chunks_unloaded,
            stats.instances_written,
            stats.uploaded_bytes >> 20,
            stats.far_field_filling,
            stats.holding,
            stats.page_faults,
            stages.join(" "),
            faults.join(" "),
        );
    }
    std::fs::write(
        format!("{prefix}-{}-{run}-summary.txt", scene.name()),
        summary,
    )?;
    Ok(())
}

/// Renders the world's traversal, at the reference size and Hz as the bench
/// renders its segment, as `switches` set, and measures it.
pub fn traverse(context: &GpuContext, switches: RenderSwitches) -> anyhow::Result<Traversal> {
    let configuration = Configuration::REFERENCE;
    let (_, frames, _) = render_frames(
        context,
        ReferenceScene::World,
        glam::DVec3::ZERO,
        &traversal_camera_at,
        configuration.width,
        configuration.height,
        0..TRAVERSAL_FRAMES,
        &[],
        ReadBack::Target,
        SIXTY_HERTZ,
        switches,
        frame_wait(context),
        SETTLED_FRAMES,
        ProbeHold::Never,
    )?;
    let unread = frames.iter().filter(|stats| stats.gpu.is_none()).count();
    anyhow::ensure!(
        unread == 0,
        "{unread} of {} frames read back no GPU stats",
        frames.len()
    );
    Ok(Traversal::of(
        &frames,
        configuration.warm_up_frames as usize,
    ))
}

/// How a bench waits for the oldest frame in flight on `context`'s adapter:
/// a software rasterizer's threads would share the CPU with the spin.
fn frame_wait(context: &GpuContext) -> FrameWait {
    match context.adapter.get_info().device_type {
        wgpu::DeviceType::Cpu => FrameWait::Block,
        _ => FrameWait::Spin,
    }
}

/// Every frame's stats of one render of a `configuration` run of `scene` as
/// `switches` set, and the scene's content hash.
fn render_run(
    context: &GpuContext,
    scene: ReferenceScene,
    configuration: Configuration,
    switches: RenderSwitches,
) -> anyhow::Result<(Vec<FrameStats>, String)> {
    let wait = frame_wait(context);
    let (_, frames, scene_content_hash) = render_frames(
        context,
        scene,
        glam::DVec3::ZERO,
        &|frame| scene.camera_at(frame, glam::DVec3::ZERO),
        configuration.width,
        configuration.height,
        0..configuration.warm_up_frames + configuration.measured_frames,
        &[],
        ReadBack::Target,
        // ADR 0022 judges Budgets at 60 Hz.
        SIXTY_HERTZ,
        switches,
        wait,
        SETTLED_FRAMES,
        ProbeHold::Never,
    )?;
    Ok((frames, scene_content_hash))
}

/// The Measurements of `frames`, a `configuration` run of `scene` on
/// `adapter` through `backend`, and of `frames_without_rays`, the same run
/// with shadow rays off, which fail unless every frame of both read back
/// its GPU stats.
fn measure(
    scene: ReferenceScene,
    adapter: String,
    backend: wgpu::Backend,
    configuration: Configuration,
    frames: &[FrameStats],
    frames_without_rays: &[FrameStats],
) -> anyhow::Result<Measurements> {
    let gpu_stats = |frames: &[FrameStats]| {
        let gpu_frames: Vec<_> = frames.iter().filter_map(|stats| stats.gpu).collect();
        anyhow::ensure!(
            gpu_frames.len() == frames.len(),
            "{} of {} frames read back no GPU stats",
            frames.len() - gpu_frames.len(),
            frames.len()
        );
        Ok(gpu_frames)
    };
    let (gpu_frames, gpu_frames_without_rays) =
        (gpu_stats(frames)?, gpu_stats(frames_without_rays)?);
    let warm_up_frames = configuration.warm_up_frames as usize;
    let (measured, measured_gpu) = (&frames[warm_up_frames..], &gpu_frames[warm_up_frames..]);
    let measured_without_rays = &gpu_frames_without_rays[warm_up_frames..];
    let microseconds = |time: Duration| time.as_secs_f64() * 1e6;
    let pass_spreads = |frames: &[GpuFrameStats], passes: &[usize]| {
        passes
            .iter()
            .map(|&pass| {
                let times = frames
                    .iter()
                    .map(|gpu| microseconds(gpu.pass_times[pass].1));
                (TIMED_PASSES[pass].to_owned(), spread(times.collect()))
            })
            .collect::<BTreeMap<_, _>>()
    };
    let every_pass: Vec<usize> = (0..TIMED_PASSES.len()).collect();
    let gpu_pass_microseconds = pass_spreads(measured_gpu, &every_pass);
    let position_of = |name: &str| {
        let position = TIMED_PASSES.iter().position(|&pass| pass == name);
        position.expect("the gate's first and last passes and the culling phases' are timed")
    };
    let first_gate_pass = position_of(CullingPhase::One.slots_label());
    let gate_passes: Vec<usize> = (first_gate_pass..=position_of(LIT_PASS))
        .filter(|&pass| {
            measured_without_rays
                .iter()
                .any(|gpu| gpu.pass_log.get(pass).is_some())
        })
        .collect();
    let gate_pass_microseconds = pass_spreads(measured_without_rays, &gate_passes);
    let cpu_frame_times: Vec<f64> = (measured.iter())
        .map(|stats| microseconds(stats.cpu_frame_time))
        .collect();
    let gpu_frame_times: Vec<f64> = (measured_gpu.iter())
        .map(|gpu| microseconds(gpu.frame_time))
        .collect();
    Ok(Measurements {
        scene: scene.name().to_owned(),
        adapter,
        backend: backend.to_str().to_owned(),
        profile: if cfg!(debug_assertions) {
            "debug"
        } else {
            "release"
        }
        .to_owned(),
        width: configuration.width,
        height: configuration.height,
        measured_frames: configuration.measured_frames,
        cpu_frame_hitches: Some(hitches(&cpu_frame_times)),
        cpu_frame_microseconds: spread(cpu_frame_times),
        dynamic_tlas_cpu_microseconds: spread(
            measured
                .iter()
                .map(|stats| {
                    let stages = stats.cpu_times.iter().filter(|(stage, _)| {
                        [BLAS_REFIT, DYNAMIC_TLAS_RECORDING, DYNAMIC_TLAS_SUBMIT]
                            .contains(&stage.as_str())
                    });
                    stages.map(|&(_, time)| microseconds(time)).sum()
                })
                .collect(),
        ),
        gpu_frame_hitches: Some(hitches(&gpu_frame_times)),
        gpu_frame_microseconds: spread(gpu_frame_times),
        gate_microseconds: spread(
            measured_without_rays
                .iter()
                .map(|gpu| microseconds(gpu.gate_time))
                .collect(),
        ),
        shadow_ray_microseconds: spread(
            path_frame_times(frames, warm_up_frames)
                .zip(path_frame_times(frames_without_rays, warm_up_frames))
                .map(|(with, without)| microseconds(with) - microseconds(without))
                .collect(),
        ),
        frozen_probes_gpu_frame_microseconds: None,
        lit_pass_wait_microseconds: Some(spread(
            measured_without_rays
                .iter()
                .map(|gpu| microseconds(gpu.lit_pass_wait))
                .collect(),
        )),
        gate_pass_microseconds,
        culling_per_slot_microseconds: {
            let per_slot_passes = [CullingPhase::One, CullingPhase::Two]
                .map(|phase| position_of(phase.slots_label()));
            let frame_microseconds = measured_gpu.iter().map(|gpu| {
                let passes = per_slot_passes.iter();
                passes
                    .map(|&pass| microseconds(gpu.pass_times[pass].1))
                    .sum()
            });
            Some(spread(frame_microseconds.collect()))
        },
        gpu_pass_microseconds,
        cpu_time_microseconds: {
            let mut microseconds_by_name = BTreeMap::<&str, Vec<f64>>::new();
            for (frame, stats) in measured.iter().enumerate() {
                for (name, time) in &stats.cpu_times {
                    let frame_microseconds = microseconds_by_name
                        .entry(name)
                        .or_insert_with(|| vec![0.0; measured.len()]);
                    frame_microseconds[frame] += microseconds(*time);
                }
            }
            (microseconds_by_name.into_iter())
                .map(|(name, frame_microseconds)| (name.to_owned(), spread(frame_microseconds)))
                .collect()
        },
        gpu_memory_bytes_by_kind: GpuMemoryKind::ALL
            .iter()
            .map(|&kind| {
                let bytes = measured
                    .iter()
                    .map(|stats| stats.gpu_memory_bytes_by_kind[kind as usize] as f64);
                (
                    kind.name().to_owned(),
                    percentile(bytes.collect(), 0.5) as u64,
                )
            })
            .collect(),
        counters: Counters::of(measured),
        counter_frames: CounterFrames {
            frames: COUNTER_FRAMES,
            counters: Counters::of(
                &frames[COUNTER_FRAMES.start as usize..COUNTER_FRAMES.end as usize],
            ),
        },
        fast_travel_hold: FastTravelSpan::hold(measured),
        far_field_fill: FastTravelSpan::fill(measured),
        frames_until_traced: most_frames_until_traced(measured),
        blas_compaction_microseconds: {
            let waits: Vec<f64> = (measured.iter())
                .flat_map(|stats| &stats.cpu_times)
                .filter(|(stage, _)| stage == BLAS_COMPACTION)
                .map(|&(_, time)| microseconds(time))
                .collect();
            (!waits.is_empty()).then(|| spread(waits))
        },
        aliasing: None,
        provenance: None,
    })
}

/// The GPU frame times of `frames` after the first `warm_up_frames`, one a
/// camera path frame: a frame drawn again while its path paused for a hold,
/// a Fast travel's Probes' fill included, is left out, as the other run may
/// hold for other frames.
fn path_frame_times(
    frames: &[FrameStats],
    warm_up_frames: usize,
) -> impl Iterator<Item = Duration> + '_ {
    (warm_up_frames..frames.len())
        .filter(|&index| {
            index == 0 || !(frames[index - 1].holding || frames[index - 1].probes_filling)
        })
        .filter_map(|index| frames[index].gpu.map(|gpu| gpu.frame_time))
}

/// One line, `key=value` pairs after the scene name: the CPU frame's
/// median, p95, p99 and maximum, the dynamic TLAS's CPU median, the same
/// four of the GPU frame and the gate, the median and p95 of shadow-ray time
/// and, when measured, of the lit pass's wait and of both culling phases'
/// per-slot stages, each pass's median, the
/// counters, the aliasing figures when measured, then the Fast travel's
/// hold, the frames until traced and the BLAS compaction's waits, where the
/// measured frames had them.
impl std::fmt::Display for Measurements {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let write_spread = |formatter: &mut std::fmt::Formatter<'_>, spread: Spread| {
            write!(
                formatter,
                " median={:.1} p95={:.1}",
                spread.median, spread.p95
            )?;
            for (statistic, value) in [("p99", spread.p99), ("maximum", spread.maximum)] {
                if let Some(value) = value {
                    write!(formatter, " {statistic}={value:.1}")?;
                }
            }
            Ok(())
        };
        write!(formatter, "{} cpu_us", self.scene)?;
        write_spread(formatter, self.cpu_frame_microseconds)?;
        write!(
            formatter,
            " dynamic_tlas_cpu_us={:.1} gpu_us",
            self.dynamic_tlas_cpu_microseconds.median
        )?;
        write_spread(formatter, self.gpu_frame_microseconds)?;
        write!(formatter, " gate_us")?;
        write_spread(formatter, self.gate_microseconds)?;
        write!(
            formatter,
            " shadow_ray_us median={:.1} p95={:.1}",
            self.shadow_ray_microseconds.median, self.shadow_ray_microseconds.p95
        )?;
        if let Some(wait) = self.lit_pass_wait_microseconds {
            write!(
                formatter,
                " lit_pass_wait_us median={:.1} p95={:.1}",
                wait.median, wait.p95
            )?;
        }
        if let Some(per_slot) = self.culling_per_slot_microseconds {
            write!(
                formatter,
                " culling_per_slot_us median={:.1} p95={:.1}",
                per_slot.median, per_slot.p95
            )?;
        }
        for (pass, time) in &self.gpu_pass_microseconds {
            write!(formatter, " {pass}={:.1}", time.median)?;
        }
        let counters = Counter::ALL.map(|counter| (counter.name(), self.counters[counter]));
        let aliasing = self.aliasing.iter().flat_map(Aliasing::named);
        for (counter, value) in counters.into_iter().chain(aliasing) {
            write!(formatter, " {counter}={value}")?;
        }
        if let Some(hold) = self.fast_travel_hold {
            write!(
                formatter,
                " fast_travel_hold_ms={:.1} fast_travel_hold_frames={}",
                hold.milliseconds, hold.frames
            )?;
        }
        if let Some(fill) = self.far_field_fill {
            write!(
                formatter,
                " far_field_fill_ms={:.1} far_field_fill_frames={}",
                fill.milliseconds, fill.frames
            )?;
        }
        if let Some(frames) = self.frames_until_traced {
            write!(formatter, " frames_until_traced={frames}")?;
        }
        if let Some(waits) = self.blas_compaction_microseconds {
            write!(formatter, " blas_compaction_us")?;
            write_spread(formatter, waits)?;
        }
        Ok(())
    }
}

/// Compares `current` with its `baseline` and the Budgets. The CPU frame's,
/// the GPU frame's, each pass's, the gate's and shadow-ray time's medians
/// count against Baselines; counters count too, aliasing's included, but the
/// late mips, which depend on when the IO pool's reads land, the TLAS
/// build's allocations, which the heap allocations already hold, and the
/// Probes updated and their rays, the Probe update's fixed size, are
/// reported only. Against the Budgets, each rule of `BudgetRule::all`
/// counts; a p95 no rule names is reported only, as it moves with one slow frame.
/// Runs that measured as many frames compare their
/// measured frames' counters, unless the Baseline's measured frames streamed:
/// then their counter frames', and the measured frames' refusals as well.
/// Runs of other lengths compare their counter frames', and only with
/// `CompareMode::Ci` or `CompareMode::Recording`, as their times cover other
/// frames.
pub fn compare(
    current: &Measurements,
    baseline: &Measurements,
    budgets: &Budgets,
    mode: CompareMode,
) -> anyhow::Result<Vec<Finding>> {
    ensure_comparable(current, baseline)?;
    let (counters, baseline_counters) = compared_counters(current, baseline);
    let mut findings = Vec::new();
    let counter_fails = |current: u64, baseline: u64| match mode {
        CompareMode::Recording => current != baseline,
        CompareMode::Local | CompareMode::Ci => current > baseline,
    };
    for counter in Counter::ALL.into_iter().filter(|counter| counter.judged()) {
        let (current, baseline) = (counters[counter], baseline_counters[counter]);
        if counter_fails(current, baseline) {
            findings.push(Finding {
                metric: counter.name(),
                verdict: Verdict::Fail,
                detail: format!("{current} against Baseline {baseline}"),
            });
        }
    }
    if current.measured_frames == baseline.measured_frames
        && compares_counter_frames(current, baseline)
    {
        let refusals =
            (Counter::ALL.into_iter()).filter(|counter| counter.rule() == CounterRule::Most);
        for counter in refusals {
            let (value, baseline_value) = (current.counters[counter], baseline.counters[counter]);
            if counter_fails(value, baseline_value) {
                findings.push(Finding {
                    metric: counter.name(),
                    verdict: Verdict::Fail,
                    detail: format!(
                        "{value} in the measured frames against Baseline {baseline_value}"
                    ),
                });
            }
        }
    }
    for rule in BudgetRule::all().filter(|rule| !rule.is_time()) {
        check_budget(&mut findings, rule, current, budgets);
    }
    check_aliasing(&mut findings, current.aliasing, baseline.aliasing);
    if matches!(mode, CompareMode::Ci | CompareMode::Recording) {
        return Ok(findings);
    }

    anyhow::ensure!(
        current.measured_frames == baseline.measured_frames,
        "{} measured {} frames, its Baseline {}: compare times between runs of one length, \
         or counters only with --ci",
        current.scene,
        current.measured_frames,
        baseline.measured_frames
    );
    anyhow::ensure!(
        (&current.adapter, &current.backend) == (&baseline.adapter, &baseline.backend),
        "{} ran on {:?} through {}, its Baseline on {:?} through {}: compare times on the \
         Baseline's machine and backend, or counters only with --ci",
        current.scene,
        current.adapter,
        current.backend,
        baseline.adapter,
        baseline.backend
    );
    let cpu = current.cpu_frame_microseconds;
    check_regression(
        &mut findings,
        "cpu_frame_microseconds",
        cpu.median,
        baseline.cpu_frame_microseconds.median,
        CPU_NOISE_FLOOR_MICROSECONDS,
    );
    let passes = &current.gpu_pass_microseconds;
    let baseline_passes = &baseline.gpu_pass_microseconds;
    anyhow::ensure!(
        passes.keys().eq(baseline_passes.keys()),
        "{} timed passes {:?}, its Baseline {:?}: re-record the Baseline",
        current.scene,
        passes.keys().collect::<Vec<_>>(),
        baseline_passes.keys().collect::<Vec<_>>()
    );
    for ((pass, time), baseline_time) in passes.iter().zip(baseline_passes.values()) {
        let earlier = findings.len();
        let metric = "gpu_pass_microseconds";
        let (median, baseline_median) = (time.median, baseline_time.median);
        let noise_floor = GPU_PASS_NOISE_FLOOR_MICROSECONDS;
        check_regression(&mut findings, metric, median, baseline_median, noise_floor);
        for finding in &mut findings[earlier..] {
            finding.detail = format!("{pass} {}", finding.detail);
        }
    }
    let noise_floor = GPU_PASS_NOISE_FLOOR_MICROSECONDS;
    for (metric, current, baseline) in [
        (
            "gpu_frame_microseconds",
            current.gpu_frame_microseconds.median,
            baseline.gpu_frame_microseconds.median,
        ),
        (
            "gate_microseconds",
            current.gate_microseconds.median,
            baseline.gate_microseconds.median,
        ),
        (
            "shadow_ray_microseconds",
            current.shadow_ray_microseconds.median,
            baseline.shadow_ray_microseconds.median,
        ),
    ] {
        check_regression(&mut findings, metric, current, baseline, noise_floor);
    }
    for rule in BudgetRule::all().filter(|rule| rule.is_time()) {
        check_budget(&mut findings, rule, current, budgets);
    }
    // CPU times move with the machine's load where GPU times hold, so a
    // failed CPU line says what load each run started under.
    let load_averages = format!(
        "one-minute load average {}, its Baseline's {}",
        load_average(current),
        load_average(baseline)
    );
    for finding in &mut findings {
        if finding.verdict == Verdict::Fail && CPU_TIME_METRICS.contains(&finding.metric) {
            finding.detail = format!("{}; {load_averages}", finding.detail);
        }
    }
    Ok(findings)
}

/// Every counter and `Aliasing` metric of `current` that moved from
/// `baseline`, which must have run its scene in its profile at its size:
/// what `compare` in `CompareMode::Recording` fails against no Budget, and
/// each judged counter of the counter frames, which a Baseline also holds,
/// wherever `compares_counter_frames` left `compare` the measured frames'.
fn counters_moved(current: &Measurements, baseline: &Measurements) -> anyhow::Result<Vec<Finding>> {
    const NO_BUDGET: Budgets = Budgets {
        cpu_frame_microseconds: f64::INFINITY,
        gpu_frame_microseconds: f64::INFINITY,
        gate_microseconds: f64::INFINITY,
        dynamic_tlas_cpu_microseconds: f64::INFINITY,
        dynamic_tlas_gpu_microseconds: f64::INFINITY,
        culling_per_slot_microseconds: f64::INFINITY,
        maximum_frame_microseconds: f64::INFINITY,
        gpu_memory_bytes: u64::MAX,
        gpu_memory_bytes_by_kind: GpuMemoryBudgets::each(u64::MAX),
    };
    let mut findings = compare(current, baseline, &NO_BUDGET, CompareMode::Recording)?;
    findings.retain(|finding| finding.verdict == Verdict::Fail);
    if !compares_counter_frames(current, baseline) {
        let (counters, baseline_counters) = (
            &current.counter_frames.counters,
            &baseline.counter_frames.counters,
        );
        for counter in Counter::ALL.into_iter().filter(|counter| counter.judged()) {
            let (value, baseline_value) = (counters[counter], baseline_counters[counter]);
            if value != baseline_value {
                findings.push(Finding {
                    metric: counter.name(),
                    verdict: Verdict::Fail,
                    detail: format!(
                        "{value} in the counter frames against Baseline {baseline_value}"
                    ),
                });
            }
        }
    }
    Ok(findings)
}

/// The metrics that time the CPU.
const CPU_TIME_METRICS: [&str; 2] = ["cpu_frame_microseconds", "dynamic_tlas_cpu_microseconds"];

/// The one-minute load average `measurements` started under, or `unknown`.
fn load_average(measurements: &Measurements) -> String {
    measurements
        .provenance
        .as_ref()
        .and_then(|provenance| provenance.one_minute_load_average)
        .map_or_else(|| "unknown".to_owned(), |load| format!("{load:.2}"))
}

/// Fails unless `baseline` ran `current`'s scene in its profile at its size,
/// counting the same counter frames.
fn ensure_comparable(current: &Measurements, baseline: &Measurements) -> anyhow::Result<()> {
    anyhow::ensure!(
        (
            &current.scene,
            &current.profile,
            current.width,
            current.height
        ) == (
            &baseline.scene,
            &baseline.profile,
            baseline.width,
            baseline.height
        ),
        "{} ran {} at {}x{}, its Baseline is {} {} at {}x{}",
        current.scene,
        current.profile,
        current.width,
        current.height,
        baseline.scene,
        baseline.profile,
        baseline.width,
        baseline.height
    );
    anyhow::ensure!(
        current.counter_frames.frames == baseline.counter_frames.frames,
        "{} counted frames {:?}, its Baseline {:?}: re-record the Baseline",
        current.scene,
        current.counter_frames.frames,
        baseline.counter_frames.frames
    );
    Ok(())
}

/// The counters `current` and `baseline` compare: their counter frames',
/// which are Settled, as `compares_counter_frames` says, since counters
/// repeat only where no load's timing moves them; their measured frames'
/// otherwise.
fn compared_counters(current: &Measurements, baseline: &Measurements) -> (Counters, Counters) {
    if !compares_counter_frames(current, baseline) {
        (current.counters, baseline.counters)
    } else {
        (
            current.counter_frames.counters,
            baseline.counter_frames.counters,
        )
    }
}

/// Whether `current` and `baseline` compare their counter frames' counters
/// rather than their measured frames': when they measured other lengths, or
/// the Baseline's measured frames streamed. A run that streams where its
/// Baseline did not compares its measured frames, and fails.
fn compares_counter_frames(current: &Measurements, baseline: &Measurements) -> bool {
    current.measured_frames != baseline.measured_frames || baseline.counters.streamed()
}

/// Judges `current`'s aliasing against `baseline`'s by the ratios times
/// answer to, with no noise floor: on the M4 Pro two runs of every
/// Reference scene measured equal counters, so a rise past the ratios is a
/// change of the image. A run that skipped it passes, and one that measured it
/// against a Baseline without it fails.
fn check_aliasing(
    findings: &mut Vec<Finding>,
    current: Option<Aliasing>,
    baseline: Option<Aliasing>,
) {
    let Some(current) = current else {
        return;
    };
    let Some(baseline) = baseline else {
        findings.extend(current.named().map(|(metric, _)| Finding {
            metric,
            verdict: Verdict::Fail,
            detail: "measured, and its Baseline has no value: re-record the Baseline".to_owned(),
        }));
        return;
    };
    for ((metric, current), (_, baseline)) in current.named().into_iter().zip(baseline.named()) {
        let (current, baseline) = (current as f64, baseline as f64);
        check_regression(findings, metric, current, baseline, 0.0);
    }
}

/// Warns when the time `current` exceeds `baseline` by more than
/// `WARN_RATIO`, and fails above `FAIL_RATIO` when it also grew by more than
/// `noise_floor`. A time that did not grow passes, whatever its sign.
fn check_regression(
    findings: &mut Vec<Finding>,
    metric: &'static str,
    current: f64,
    baseline: f64,
    noise_floor: f64,
) {
    if current <= baseline {
        return;
    }
    // From a Baseline at or below zero, any growth is past every ratio.
    let ratio = if baseline > 0.0 {
        current / baseline
    } else {
        f64::INFINITY
    };
    let verdict = if ratio > FAIL_RATIO && current - baseline > noise_floor {
        Verdict::Fail
    } else if ratio > WARN_RATIO {
        Verdict::Warn
    } else {
        return;
    };
    findings.push(Finding {
        metric,
        verdict,
        detail: format!(
            "{current:.1} against Baseline {baseline:.1} ({:+.1}%)",
            (ratio - 1.0) * 100.0
        ),
    });
}

fn check_budget(
    findings: &mut Vec<Finding>,
    rule: BudgetRule,
    current: &Measurements,
    budgets: &Budgets,
) {
    let bound = rule.bound(budgets);
    let Some(value) = rule.value(current).filter(|&value| value > bound) else {
        return;
    };
    let detail = if rule.is_guard() {
        format!("{value:.1} over its guard of {bound:.1}: the culling decision reopens (ADR 0013)")
    } else if rule.statistic == Statistic::Median {
        format!("{value:.1} over Budget {bound:.1}")
    } else {
        format!(
            "{} {value:.1} over Budget {bound:.1}",
            rule.statistic.name()
        )
    };
    findings.push(Finding {
        metric: rule.metric.name(),
        verdict: Verdict::Fail,
        detail,
    });
}

fn spread(values: Vec<f64>) -> Spread {
    Spread {
        median: percentile(values.clone(), 0.5),
        p95: percentile(values.clone(), 0.95),
        p99: Some(percentile(values.clone(), 0.99)),
        maximum: Some(percentile(values, 1.0)),
    }
}

/// The nearest-rank percentile: the smallest value with at least `fraction`
/// of `values` at or below it.
fn percentile(mut values: Vec<f64>, fraction: f64) -> f64 {
    values.sort_by(f64::total_cmp);
    let rank = (fraction * values.len() as f64).ceil() as usize;
    values[rank.clamp(1, values.len()) - 1]
}

fn hitches(times: &[f64]) -> u64 {
    let median = percentile(times.to_vec(), 0.5);
    times.iter().filter(|&&time| time > 2.0 * median).count() as u64
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::readback::tests::RecordedFrame;
    use crate::stats::GpuFrameStats;

    /// A Chunk requested on a frame that does not wait for it loads on a
    /// later frame at the earliest.
    #[test]
    fn a_run_loads_every_chunk_of_its_scene_on_its_first_frame() {
        let Some(context) = crate::assets::pools::tests::gpu_context() else {
            return;
        };
        let scene = ReferenceScene::NormalTangent;
        let configuration = Configuration {
            width: 64,
            height: 36,
            warm_up_frames: COUNTER_FRAMES.start,
            measured_frames: 1,
            aliasing: false,
        };
        let (frames, _) = render_run(&context, scene, configuration, RenderSwitches::default())
            .expect("the scene renders");
        assert_eq!(
            frames[0].chunks_loaded as usize,
            scene.chunk_coordinates().len()
        );
    }

    #[test]
    fn the_world_runs_its_bench_segment_in_the_reference_configuration_alone() {
        let world = Configuration::REFERENCE.for_scene(ReferenceScene::World);
        assert_eq!(world.warm_up_frames + world.measured_frames, 3600);
        assert_eq!((world.width, world.height), (2560, 1440));
        for configuration in [
            Configuration::CI,
            Configuration::COUNTERS,
            Configuration::CI_COUNTERS,
        ] {
            let world = configuration.for_scene(ReferenceScene::World);
            assert_eq!(world.measured_frames, configuration.measured_frames);
        }
        let town = Configuration::REFERENCE.for_scene(ReferenceScene::Town);
        assert_eq!(town.measured_frames, 1800);
    }

    #[test]
    fn the_counter_frames_are_settled_and_the_timed_configurations_measure_after_them() {
        assert_eq!(SETTLED_FRAMES.end, COUNTER_FRAMES.end);
        for configuration in [Configuration::REFERENCE, Configuration::CI] {
            assert!(SETTLED_FRAMES.end <= configuration.warm_up_frames);
        }
    }

    #[test]
    fn the_bench_page_lists_every_counter_and_the_counter_frames_length() {
        let page = include_str!("../../docs/bench/index.html");
        let listed = page
            .lines()
            .find_map(|line| line.strip_prefix("const COUNTERS = "))
            .expect("the page declares COUNTERS on one line");
        let listed: Vec<&str> = serde_json::from_str(listed.trim_end_matches(';'))
            .expect("COUNTERS is an array of names");
        assert_eq!(listed, Counter::ALL.map(Counter::name));
        let counter_frame_count = format!("const COUNTER_FRAME_COUNT = {};", COUNTER_FRAMES.len());
        assert!(page.contains(&counter_frame_count), "{counter_frame_count}");
    }

    #[test]
    fn the_bench_page_judges_every_budget_rule_a_series_row_holds() {
        let page = include_str!("../../docs/bench/index.html");
        let listed = page
            .lines()
            .find_map(|line| line.strip_prefix("const BUDGET_RULES = "))
            .expect("the page declares BUDGET_RULES on one line");
        let listed: Vec<(&str, &str)> = serde_json::from_str(listed.trim_end_matches(';'))
            .expect("BUDGET_RULES is an array of metric and statistic pairs");
        let held_by_no_series_row = |metric| {
            matches!(
                metric,
                BudgetMetric::GpuMemoryOf(_) | BudgetMetric::CullingPerSlot
            )
        };
        let held: Vec<_> = BudgetRule::all()
            .filter(|rule| !held_by_no_series_row(rule.metric))
            .map(|rule| (rule.metric.name(), rule.statistic.name()))
            .collect();
        assert_eq!(listed, held);
    }

    fn baseline_counters() -> Counters {
        Counters::from_iter([
            (Counter::DrawCalls, 10),
            (Counter::InstancesDrawn, 10),
            (Counter::TrianglesDrawn, 22_080),
            (Counter::UploadedBytes, 1712),
            (Counter::GpuMemoryBytes, 1 << 30),
            (Counter::ArenaBytesInUse, 85_296),
            (Counter::HeapAllocations, 100),
            (Counter::InstanceSlotsInUse, 10),
        ])
    }

    pub(super) fn baseline() -> Measurements {
        Measurements {
            scene: "pbr-sweep".to_owned(),
            adapter: "Apple M4 Pro".to_owned(),
            backend: "metal".to_owned(),
            profile: "release".to_owned(),
            width: Configuration::REFERENCE.width,
            height: Configuration::REFERENCE.height,
            measured_frames: Configuration::REFERENCE.measured_frames,
            cpu_frame_microseconds: Spread {
                median: 1000.0,
                p95: 1200.0,
                p99: Some(1300.0),
                maximum: Some(2000.0),
            },
            dynamic_tlas_cpu_microseconds: Spread {
                median: 100.0,
                p95: 120.0,
                p99: None,
                maximum: None,
            },
            gpu_frame_microseconds: Spread {
                median: 2500.0,
                p95: 2600.0,
                p99: Some(2700.0),
                maximum: Some(3500.0),
            },
            gate_microseconds: Spread {
                median: 1500.0,
                p95: 1600.0,
                p99: Some(1700.0),
                maximum: Some(2500.0),
            },
            shadow_ray_microseconds: Spread {
                median: 500.0,
                p95: 600.0,
                p99: None,
                maximum: None,
            },
            frozen_probes_gpu_frame_microseconds: None,
            lit_pass_wait_microseconds: None,
            gate_pass_microseconds: BTreeMap::new(),
            culling_per_slot_microseconds: Some(Spread {
                median: 400.0,
                p95: 450.0,
                p99: Some(480.0),
                maximum: Some(900.0),
            }),
            cpu_time_microseconds: BTreeMap::new(),
            cpu_frame_hitches: None,
            gpu_frame_hitches: None,
            gpu_memory_bytes_by_kind: BTreeMap::new(),
            gpu_pass_microseconds: [("culling_pass", 100.0), ("main_pass", 2000.0)]
                .into_iter()
                .map(|(pass, median)| {
                    let p95 = median + 100.0;
                    (
                        pass.to_owned(),
                        Spread {
                            median,
                            p95,
                            p99: None,
                            maximum: None,
                        },
                    )
                })
                .collect(),
            counters: baseline_counters(),
            counter_frames: CounterFrames {
                frames: COUNTER_FRAMES,
                counters: baseline_counters(),
            },
            fast_travel_hold: None,
            far_field_fill: None,
            frames_until_traced: None,
            blas_compaction_microseconds: None,
            aliasing: None,
            provenance: None,
        }
    }

    /// The Provenance of a run of `checkout` on a quiet machine whose GPU
    /// frames spread `p95_over_median`, about their neighbours as about the
    /// run's median, steady below `QUIET_P95_OVER_MEDIAN`.
    pub(super) fn provenance(checkout: Checkout, p95_over_median: f64) -> Provenance {
        Provenance {
            checkout,
            driver: String::new(),
            driver_info: String::new(),
            harness_version: 1,
            scene_content_hash: "e3b0c442".to_owned(),
            gpu_load_percent: Some(3),
            one_minute_load_average: Some(0.75),
            other_processes: Some(Vec::new()),
            busy_processes: Some(Vec::new()),
            gpu_frame_p95_over_median: Some(p95_over_median),
            gpu_frame_p95_over_neighbours: Some(p95_over_median),
            quiet: true,
            started_unix_seconds: 1_793_448_000,
        }
    }

    const BUDGETS: Budgets = Budgets {
        cpu_frame_microseconds: 6000.0,
        gpu_frame_microseconds: 12000.0,
        gate_microseconds: 6000.0,
        dynamic_tlas_cpu_microseconds: 1100.0,
        dynamic_tlas_gpu_microseconds: 1000.0,
        culling_per_slot_microseconds: 1000.0,
        maximum_frame_microseconds: 16_667.0,
        gpu_memory_bytes: 8_000_000_000,
        gpu_memory_bytes_by_kind: GpuMemoryBudgets::each(1 << 30),
    };

    fn verdicts(
        current: &Measurements,
        baseline: &Measurements,
        mode: CompareMode,
    ) -> Vec<(&'static str, Verdict)> {
        compare(current, baseline, &BUDGETS, mode)
            .expect("comparable")
            .into_iter()
            .map(|finding| (finding.metric, finding.verdict))
            .collect()
    }

    #[test]
    fn the_baseline_compares_clean() {
        assert_eq!(verdicts(&baseline(), &baseline(), CompareMode::Local), []);
    }

    #[test]
    fn a_result_with_provenance_round_trips_and_compares_clean_with_a_baseline_without() {
        let current = Measurements {
            provenance: Some(provenance(
                Checkout {
                    source_hash: "4b825dc642cb6eb9a060e54bf8d69288fbee4904".to_owned(),
                    commit: "fa5bf2d1".to_owned(),
                    dirty: false,
                    branch: "main".to_owned(),
                },
                1.01,
            )),
            ..baseline()
        };
        let json = serde_json::to_vec(&current).expect("serializable");
        let parsed = Measurements::from_baseline_json(&json).expect("the current form");
        assert_eq!(parsed, current);
        let without = serde_json::to_string(&baseline()).expect("serializable");
        assert!(!without.contains("provenance"), "{without}");
        assert_eq!(verdicts(&current, &baseline(), CompareMode::Local), []);
    }

    #[test]
    fn provenance_round_trips_with_or_without_a_load_average() {
        let mut current = Measurements {
            provenance: Some(provenance(
                Checkout {
                    source_hash: "4b825dc642cb6eb9a060e54bf8d69288fbee4904".to_owned(),
                    commit: "fa5bf2d1".to_owned(),
                    dirty: false,
                    branch: "main".to_owned(),
                },
                1.01,
            )),
            ..baseline()
        };
        let serde_json::Value::Object(mut json) =
            serde_json::to_value(&current).expect("serializable")
        else {
            panic!("a result is a JSON object");
        };
        assert_eq!(json["provenance"]["one_minute_load_average"], 0.75);
        json["provenance"]
            .as_object_mut()
            .expect("an object")
            .remove("one_minute_load_average");
        let parsed = Measurements::from_baseline_json(&serde_json::to_vec(&json).unwrap())
            .expect("a record from before the load average");
        current.provenance.as_mut().unwrap().one_minute_load_average = None;
        assert_eq!(parsed, current);
    }

    /// A counter a Baseline lacks is written back as zero, so its lines are
    /// left out of the bytes compared.
    #[test]
    fn every_committed_baseline_parses_and_writes_back_its_own_bytes() {
        for entry in std::fs::read_dir(BASELINE_DIRECTORY).expect("Baselines") {
            for baseline in std::fs::read_dir(entry.unwrap().path()).unwrap() {
                let path = baseline.unwrap().path();
                if path
                    .extension()
                    .is_some_and(|extension| extension == "json")
                {
                    let json = std::fs::read_to_string(&path).unwrap();
                    let parsed = Measurements::from_baseline_json(json.as_bytes())
                        .unwrap_or_else(|error| panic!("{}: {error:#}", path.display()));
                    let written = serde_json::to_string_pretty(&parsed).unwrap() + "\n";
                    let recorded: serde_json::Value = serde_json::from_str(&json).unwrap();
                    let absent_counters: Vec<String> = (Counter::ALL.into_iter())
                        .filter(|counter| {
                            counter.absent_reads_as_none() && recorded.get(counter.name()).is_none()
                        })
                        .map(|counter| format!("\"{}\": 0", counter.name()))
                        .collect();
                    let mut kept_lines: Vec<&str> = Vec::new();
                    for line in written.lines() {
                        let field = line.trim_start().trim_end_matches(',');
                        if absent_counters.iter().any(|absent| absent == field) {
                            continue;
                        }
                        if line.trim_start().starts_with('}')
                            && let Some(last) = kept_lines.last_mut()
                        {
                            *last = last.trim_end_matches(',');
                        }
                        kept_lines.push(line);
                    }
                    assert!(
                        kept_lines.join("\n") + "\n" == json,
                        "{} writes back other bytes",
                        path.display()
                    );
                }
            }
        }
    }

    #[test]
    fn a_time_warns_above_5_percent_and_fails_above_10() {
        let mut current = baseline();
        current.cpu_frame_microseconds.median = 1060.0;
        current.gpu_pass_microseconds.insert(
            "main_pass".to_owned(),
            Spread {
                median: 2300.0,
                p95: 2400.0,
                p99: None,
                maximum: None,
            },
        );
        assert_eq!(
            verdicts(&current, &baseline(), CompareMode::Local),
            [
                ("cpu_frame_microseconds", Verdict::Warn),
                ("gpu_pass_microseconds", Verdict::Fail)
            ]
        );
    }

    #[test]
    fn exactly_5_percent_and_improvements_pass() {
        let mut current = baseline();
        current.cpu_frame_microseconds.median = 1050.0;
        current.gpu_pass_microseconds.insert(
            "main_pass".to_owned(),
            Spread {
                median: 1000.0,
                p95: 9000.0,
                p99: None,
                maximum: None,
            },
        );
        current.counters[Counter::HeapAllocations] = 90;
        assert_eq!(verdicts(&current, &baseline(), CompareMode::Local), []);
    }

    #[test]
    fn a_counter_fails_on_any_increase() {
        let mut current = baseline();
        current.counters[Counter::HeapAllocations] = 101;
        assert_eq!(
            verdicts(&current, &baseline(), CompareMode::Local),
            [("heap_allocations", Verdict::Fail)]
        );
    }

    #[test]
    fn late_mips_are_reported_not_judged() {
        let mut current = baseline();
        current.counters[Counter::LateMips] = 12;
        assert_eq!(verdicts(&current, &baseline(), CompareMode::Ci), []);
    }

    #[test]
    fn tlas_build_allocations_are_reported_not_judged() {
        let mut current = baseline();
        current.counters[Counter::TlasBuildAllocations] = 12;
        assert_eq!(verdicts(&current, &baseline(), CompareMode::Ci), []);
    }

    #[test]
    fn a_refusal_fails_on_any_increase_in_ci_too() {
        let mut current = baseline();
        current.counters[Counter::LightsOverflowed] = 1;
        current.counters[Counter::ShadowMaskLightsOverflowed] = 1;
        assert_eq!(
            verdicts(&current, &baseline(), CompareMode::Ci),
            [
                ("lights_overflowed", Verdict::Fail),
                ("shadow_mask_lights_overflowed", Verdict::Fail)
            ]
        );
    }

    #[test]
    fn a_recording_fails_a_counter_that_fell_where_the_gate_passes_it() {
        let mut current = baseline();
        current.counters[Counter::HeapAllocations] -= 1;
        for gate in [CompareMode::Local, CompareMode::Ci] {
            assert_eq!(verdicts(&current, &baseline(), gate), []);
        }
        assert_eq!(
            verdicts(&current, &baseline(), CompareMode::Recording),
            [("heap_allocations", Verdict::Fail)]
        );
        current.counters[Counter::HeapAllocations] += 2;
        assert_eq!(
            verdicts(&current, &baseline(), CompareMode::Recording),
            [("heap_allocations", Verdict::Fail)]
        );

        let mut baseline_refused = baseline();
        baseline_refused.counters[Counter::ChunksLoaded] = 39;
        baseline_refused.counters[Counter::LightsOverflowed] = 1;
        let mut streamed = baseline();
        streamed.counters[Counter::ChunksLoaded] = 40;
        assert_eq!(verdicts(&streamed, &baseline_refused, CompareMode::Ci), []);
        assert_eq!(
            verdicts(&streamed, &baseline_refused, CompareMode::Recording),
            [("lights_overflowed", Verdict::Fail)]
        );
    }

    #[test]
    fn a_recording_passes_slower_times_and_a_fall_of_the_counters_reported_only() {
        let mut slower = baseline();
        slower.cpu_frame_microseconds.median = 5000.0;
        slower.gpu_frame_microseconds.median = 50_000.0;
        assert_ne!(verdicts(&slower, &baseline(), CompareMode::Local), []);
        assert_eq!(verdicts(&slower, &baseline(), CompareMode::Recording), []);
        let mut baseline_late = baseline();
        baseline_late.counters[Counter::LateMips] = 12;
        baseline_late.counters[Counter::TlasBuildAllocations] = 12;
        assert_eq!(
            verdicts(&baseline(), &baseline_late, CompareMode::Recording),
            []
        );
    }

    /// The CPU frame, the GPU frame and the gate answer to their Budgets at
    /// the p99 too, though their Baselines compare medians alone.
    #[test]
    fn a_p99_over_its_budget_fails_with_its_median_within() {
        let mut slow_tail = baseline();
        slow_tail.cpu_frame_microseconds.p99 = Some(6100.0);
        slow_tail.gpu_frame_microseconds.p99 = Some(12_100.0);
        slow_tail.gate_microseconds.p99 = Some(6200.0);
        let findings = compare(&slow_tail, &slow_tail, &BUDGETS, CompareMode::Local).unwrap();
        let details: Vec<_> = findings
            .iter()
            .map(|finding| (finding.metric, finding.verdict, finding.detail.as_str()))
            .collect();
        assert_eq!(
            details,
            [
                (
                    "cpu_frame_microseconds",
                    Verdict::Fail,
                    "p99 6100.0 over Budget 6000.0; \
                     one-minute load average unknown, its Baseline's unknown"
                ),
                (
                    "gpu_frame_microseconds",
                    Verdict::Fail,
                    "p99 12100.0 over Budget 12000.0"
                ),
                (
                    "gate_microseconds",
                    Verdict::Fail,
                    "p99 6200.0 over Budget 6000.0"
                ),
            ]
        );
    }

    /// No CPU or GPU frame may last longer than one 60 Hz period; the gate's
    /// maximum is reported, not judged.
    #[test]
    fn a_maximum_over_16_667_microseconds_fails() {
        let mut one_slow_frame = baseline();
        one_slow_frame.cpu_frame_microseconds.maximum = Some(16_700.0);
        one_slow_frame.gpu_frame_microseconds.maximum = Some(20_000.0);
        one_slow_frame.gate_microseconds.maximum = Some(20_000.0);
        let findings = compare(
            &one_slow_frame,
            &one_slow_frame,
            &BUDGETS,
            CompareMode::Local,
        )
        .unwrap();
        let details: Vec<_> = findings
            .iter()
            .map(|finding| (finding.metric, finding.detail.as_str()))
            .collect();
        assert_eq!(
            details,
            [
                (
                    "cpu_frame_microseconds",
                    "maximum 16700.0 over Budget 16667.0; \
                     one-minute load average unknown, its Baseline's unknown"
                ),
                (
                    "gpu_frame_microseconds",
                    "maximum 20000.0 over Budget 16667.0"
                ),
            ]
        );
        let mut at_the_budget = baseline();
        at_the_budget.gpu_frame_microseconds.maximum = Some(16_667.0);
        assert_eq!(
            verdicts(&at_the_budget, &baseline(), CompareMode::Local),
            []
        );
    }

    /// Tails measured before results carried them pass unjudged.
    #[test]
    fn a_spread_without_tails_passes_its_budgets() {
        let mut untailed = baseline();
        for spread in [
            &mut untailed.cpu_frame_microseconds,
            &mut untailed.gpu_frame_microseconds,
            &mut untailed.gate_microseconds,
        ] {
            spread.p99 = None;
            spread.maximum = None;
        }
        assert_eq!(verdicts(&untailed, &untailed, CompareMode::Local), []);
    }

    #[test]
    fn ci_mode_ignores_times_and_fails_on_counters() {
        let mut current = baseline();
        current.adapter = "llvmpipe".to_owned();
        current.cpu_frame_microseconds.median = 5000.0;
        current.gpu_frame_microseconds.median = 50_000.0;
        current.counters[Counter::DrawCalls] = 11;
        current.counters[Counter::InstancesDrawn] += 1;
        current.counters[Counter::TrianglesDrawn] += 1;
        current.counters[Counter::InstancesOverflowed] += 1;
        current.counters[Counter::UploadedBytes] = 1712 * 2;
        current.counters[Counter::GpuMemoryBytes] = (1 << 30) + 1;
        current.counters[Counter::ArenaBytesInUse] += 1;
        assert_eq!(
            verdicts(&current, &baseline(), CompareMode::Ci),
            [
                ("draw_calls", Verdict::Fail),
                ("instances_drawn", Verdict::Fail),
                ("triangles_drawn", Verdict::Fail),
                ("instances_overflowed", Verdict::Fail),
                ("uploaded_bytes", Verdict::Fail),
                ("gpu_memory_bytes", Verdict::Fail),
                ("arena_bytes_in_use", Verdict::Fail)
            ]
        );
    }

    #[test]
    fn over_budget_fails_even_without_regression() {
        let mut current = baseline();
        current.cpu_frame_microseconds.median = 7000.0;
        let mut over_budget = baseline();
        over_budget.cpu_frame_microseconds.median = 6900.0;
        assert_eq!(
            verdicts(&current, &over_budget, CompareMode::Local),
            [("cpu_frame_microseconds", Verdict::Fail)]
        );
    }

    #[test]
    fn budgets_on_bytes_follow_the_counters_and_budgets_on_times_every_regression() {
        let mut current = baseline();
        current.counters[Counter::DrawCalls] = 11;
        let staging = ("staging".to_owned(), (1 << 30) + 1);
        current.gpu_memory_bytes_by_kind = [staging].into_iter().collect();
        current.cpu_frame_microseconds.median = 6100.0;
        current.gate_microseconds.median = 1700.0;
        let findings = compare(&current, &baseline(), &BUDGETS, CompareMode::Local).unwrap();
        let over_budget: Vec<_> = findings
            .iter()
            .map(|finding| (finding.metric, finding.detail.contains("over Budget")))
            .collect();
        assert_eq!(
            over_budget,
            [
                ("draw_calls", false),
                ("staging", true),
                ("cpu_frame_microseconds", false),
                ("gate_microseconds", false),
                ("cpu_frame_microseconds", true),
            ]
        );
    }

    /// Each kind of GPU memory answers to its own Budget, and runs without
    /// a kind's median are judged on the others.
    #[test]
    fn a_kind_over_its_gpu_memory_budget_fails() {
        let mut current = baseline();
        current.gpu_memory_bytes_by_kind = [("staging", (1 << 30) + 1), ("texture_pool", 1 << 30)]
            .into_iter()
            .map(|(kind, bytes)| (kind.to_owned(), bytes))
            .collect();
        assert_eq!(
            verdicts(&current, &baseline(), CompareMode::Ci),
            [("staging", Verdict::Fail)]
        );
        current.gpu_memory_bytes_by_kind = [("probes".to_owned(), (1 << 30) + 1)].into();
        assert_eq!(
            verdicts(&current, &baseline(), CompareMode::Ci),
            [("probes", Verdict::Fail)]
        );
    }

    /// The pools size themselves from the checked-in Budgets, whose kinds
    /// split the GPU memory Budget.
    #[test]
    fn the_checked_in_gpu_memory_budgets_fit_the_whole() {
        let budgets = Budgets::checked_in();
        let kinds: u64 = GpuMemoryKind::ALL
            .into_iter()
            .map(|kind| budgets.gpu_memory_bytes_by_kind.of(kind))
            .sum();
        assert!(
            kinds <= budgets.gpu_memory_bytes,
            "{kinds} over {}",
            budgets.gpu_memory_bytes
        );
    }

    /// The CPU frame answers to its 6 ms Budget at the p95 too, though its
    /// Baseline compares medians alone.
    #[test]
    fn a_cpu_frame_p95_over_budget_fails_with_its_median_within() {
        let mut slow_tail = baseline();
        slow_tail.cpu_frame_microseconds.p95 = 6210.0;
        let findings = compare(&slow_tail, &slow_tail, &BUDGETS, CompareMode::Local).unwrap();
        assert_eq!(
            findings,
            [Finding {
                metric: "cpu_frame_microseconds",
                verdict: Verdict::Fail,
                detail: "p95 6210.0 over Budget 6000.0; \
                         one-minute load average unknown, its Baseline's unknown"
                    .to_owned(),
            }]
        );
    }

    /// The GPU frame answers to its Baseline even when each pass stays
    /// under the warn ratio, and to the 12 ms Budget.
    #[test]
    fn the_gpu_frame_fails_against_its_baseline_and_over_its_budget() {
        let mut slower = baseline();
        slower.gpu_frame_microseconds.median = 2775.0;
        for time in slower.gpu_pass_microseconds.values_mut() {
            time.median *= 1.04;
        }
        assert_eq!(
            verdicts(&slower, &baseline(), CompareMode::Local),
            [("gpu_frame_microseconds", Verdict::Fail)]
        );
        slower.gpu_frame_microseconds.median = 2600.0;
        assert_eq!(verdicts(&slower, &baseline(), CompareMode::Local), []);
        let mut short = baseline();
        short.gpu_frame_microseconds.median = 150.0;
        let mut within_noise = short.clone();
        within_noise.gpu_frame_microseconds.median = 168.0;
        assert_eq!(
            verdicts(&within_noise, &short, CompareMode::Local),
            [("gpu_frame_microseconds", Verdict::Warn)]
        );
        let mut over_budget = baseline();
        over_budget.gpu_frame_microseconds.median = 12_500.0;
        assert_eq!(
            verdicts(&over_budget, &over_budget, CompareMode::Local),
            [("gpu_frame_microseconds", Verdict::Fail)]
        );
    }

    /// The gate answers to ADR 0019's 6 ms and to its Baseline, and
    /// shadow-ray time to its Baseline.
    #[test]
    fn the_gate_fails_over_6_ms_and_both_lines_against_their_baselines() {
        let mut slower = baseline();
        slower.gate_microseconds.median = 1700.0;
        slower.shadow_ray_microseconds.median = 600.0;
        assert_eq!(
            verdicts(&slower, &baseline(), CompareMode::Local),
            [
                ("gate_microseconds", Verdict::Fail),
                ("shadow_ray_microseconds", Verdict::Fail)
            ]
        );
        let mut over_budget = baseline();
        over_budget.gate_microseconds.median = 6100.0;
        assert_eq!(
            verdicts(&over_budget, &over_budget, CompareMode::Local),
            [("gate_microseconds", Verdict::Fail)]
        );
        assert_eq!(verdicts(&over_budget, &over_budget, CompareMode::Ci), []);
    }

    /// Both culling phases' per-slot stages answer to their guard at the
    /// median alone, whatever their Baseline, which may hold none; the
    /// failure names the guard and what passing it reopens.
    #[test]
    fn the_culling_phases_per_slot_stages_fail_past_their_guard() {
        let per_slot = |median| {
            let mut measurements = baseline();
            measurements.culling_per_slot_microseconds = Some(Spread {
                median,
                p95: 1900.0,
                p99: Some(2000.0),
                maximum: Some(5000.0),
            });
            measurements
        };
        let without_per_slot_time = Measurements {
            culling_per_slot_microseconds: None,
            ..baseline()
        };
        assert_eq!(
            verdicts(
                &per_slot(1000.0),
                &without_per_slot_time,
                CompareMode::Local
            ),
            []
        );
        assert_eq!(
            verdicts(&without_per_slot_time, &baseline(), CompareMode::Local),
            []
        );
        let findings = compare(
            &per_slot(1000.5),
            &without_per_slot_time,
            &BUDGETS,
            CompareMode::Local,
        )
        .expect("comparable");
        assert_eq!(
            findings,
            [Finding {
                metric: "culling_per_slot_microseconds",
                verdict: Verdict::Fail,
                detail: "1000.5 over its guard of 1000.0: the culling decision reopens (ADR 0013)"
                    .to_owned(),
            }]
        );
        assert_eq!(
            verdicts(&per_slot(1000.5), &without_per_slot_time, CompareMode::Ci),
            []
        );
    }

    /// The dynamic TLAS's CPU cost and its build answer to their ceilings,
    /// whatever their Baselines.
    #[test]
    fn the_dynamic_tlas_fails_over_its_ceilings() {
        let mut over = baseline();
        over.dynamic_tlas_cpu_microseconds.median = 1200.0;
        over.gpu_pass_microseconds.insert(
            DYNAMIC_TLAS_BUILD.to_owned(),
            Spread {
                median: 1100.0,
                p95: 1200.0,
                p99: None,
                maximum: None,
            },
        );
        assert_eq!(
            verdicts(&over, &over, CompareMode::Local),
            [
                ("dynamic_tlas_cpu_microseconds", Verdict::Fail),
                ("dynamic_tlas_gpu_microseconds", Verdict::Fail)
            ]
        );
        assert_eq!(verdicts(&over, &over, CompareMode::Ci), []);
    }

    /// Shadow-ray time is a difference of two runs, so near zero it can be
    /// negative: less of it is no regression, and more of it from below
    /// zero is judged by its growth.
    #[test]
    fn less_shadow_ray_time_passes_below_zero() {
        let mut none = baseline();
        none.shadow_ray_microseconds.median = -10.0;
        let mut current = none.clone();
        current.shadow_ray_microseconds.median = -40.0;
        assert_eq!(verdicts(&current, &none, CompareMode::Local), []);
        current.shadow_ray_microseconds.median = 600.0;
        assert_eq!(
            verdicts(&current, &none, CompareMode::Local),
            [("shadow_ray_microseconds", Verdict::Fail)]
        );
    }

    #[test]
    fn a_baseline_of_other_passes_is_refused_with_a_message_to_re_record_it() {
        let mut more_passes = baseline();
        let depth_prepass = Spread {
            median: 300.0,
            p95: 350.0,
            p99: None,
            maximum: None,
        };
        more_passes
            .gpu_pass_microseconds
            .insert("depth_prepass".to_owned(), depth_prepass);
        let error = compare(&more_passes, &baseline(), &BUDGETS, CompareMode::Local)
            .expect_err("other passes");
        assert!(error.to_string().contains("re-record"), "{error}");
    }

    /// The helmet's Baseline as recorded before GPU time was split by pass.
    const OLD_BASELINE: &str = r#"{
  "scene": "helmet",
  "adapter": "Apple M4 Pro",
  "profile": "release",
  "width": 2560,
  "height": 1440,
  "measured_frames": 1800,
  "cpu_frame_microseconds": { "median": 48.583, "p95": 106.042 },
  "gpu_main_pass_microseconds": { "median": 509.167, "p95": 641.458 },
  "draw_calls": 1,
  "uploaded_bytes": 288,
  "gpu_memory_bytes": 271864916,
  "arena_bytes_in_use": 844804,
  "heap_allocations": 98,
  "counter_frames": {
    "frames": { "start": 8, "end": 72 },
    "draw_calls": 1,
    "uploaded_bytes": 288,
    "gpu_memory_bytes": 271864916,
    "arena_bytes_in_use": 844804,
    "heap_allocations": 98
  }
}"#;

    #[test]
    fn a_baseline_in_the_old_form_is_refused_with_a_message_to_re_record_it() {
        let error =
            Measurements::from_baseline_json(OLD_BASELINE.as_bytes()).expect_err("the old form");
        assert!(format!("{error:#}").contains("re-record"), "{error:#}");
        let current = serde_json::to_vec(&baseline()).expect("serializable");
        let parsed = Measurements::from_baseline_json(&current).expect("the current form");
        assert_eq!(parsed, baseline());
    }

    #[test]
    fn a_failed_cpu_line_names_both_load_averages_or_unknown() {
        let mut current = baseline();
        current.cpu_frame_microseconds.median = 1200.0;
        current.dynamic_tlas_cpu_microseconds.median = 1200.0;
        current
            .gpu_pass_microseconds
            .get_mut("main_pass")
            .unwrap()
            .median = 2300.0;
        current.provenance = Some(Provenance {
            one_minute_load_average: Some(8.2),
            ..provenance(
                Checkout {
                    source_hash: "4b825dc642cb6eb9a060e54bf8d69288fbee4904".to_owned(),
                    commit: "fa5bf2d1".to_owned(),
                    dirty: false,
                    branch: "main".to_owned(),
                },
                1.01,
            )
        });
        let details = |current: &Measurements| -> Vec<String> {
            compare(current, &baseline(), &BUDGETS, CompareMode::Local)
                .expect("comparable")
                .iter()
                .map(ToString::to_string)
                .collect()
        };
        assert_eq!(
            details(&current),
            [
                "FAIL cpu_frame_microseconds 1200.0 against Baseline 1000.0 (+20.0%); \
                 one-minute load average 8.20, its Baseline's unknown",
                "FAIL gpu_pass_microseconds main_pass 2300.0 against Baseline 2000.0 (+15.0%)",
                "FAIL dynamic_tlas_cpu_microseconds 1200.0 over Budget 1100.0; \
                 one-minute load average 8.20, its Baseline's unknown",
            ]
        );
        current.provenance = None;
        assert!(
            details(&current)[0]
                .ends_with("one-minute load average unknown, its Baseline's unknown"),
            "{:?}",
            details(&current)
        );
        // A warning names neither.
        current.cpu_frame_microseconds.median = 1060.0;
        assert_eq!(
            details(&current)[0],
            "warn cpu_frame_microseconds 1060.0 against Baseline 1000.0 (+6.0%)"
        );
    }

    #[test]
    fn cpu_time_within_the_noise_floor_only_warns() {
        let mut small = baseline();
        small.cpu_frame_microseconds.median = 32.0;
        let mut current = small.clone();
        current.cpu_frame_microseconds.median = 42.0;
        assert_eq!(
            verdicts(&current, &small, CompareMode::Local),
            [("cpu_frame_microseconds", Verdict::Warn)]
        );
        current.cpu_frame_microseconds.median = 42.5;
        assert_eq!(
            verdicts(&current, &small, CompareMode::Local),
            [("cpu_frame_microseconds", Verdict::Fail)]
        );
    }

    #[test]
    fn a_pass_time_within_the_noise_floor_only_warns() {
        let culling = |median| Spread {
            median,
            p95: median,
            p99: None,
            maximum: None,
        };
        let mut current = baseline();
        current
            .gpu_pass_microseconds
            .insert("culling_pass".to_owned(), culling(115.0));
        assert_eq!(
            verdicts(&current, &baseline(), CompareMode::Local),
            [("gpu_pass_microseconds", Verdict::Warn)]
        );
        current
            .gpu_pass_microseconds
            .insert("culling_pass".to_owned(), culling(120.5));
        assert_eq!(
            verdicts(&current, &baseline(), CompareMode::Local),
            [("gpu_pass_microseconds", Verdict::Fail)]
        );
    }

    #[test]
    fn another_adapter_or_profile_is_refused_locally() {
        let mut other_adapter = baseline();
        other_adapter.adapter = "llvmpipe".to_owned();
        assert!(compare(&other_adapter, &baseline(), &BUDGETS, CompareMode::Local).is_err());
        let mut other_backend = baseline();
        other_backend.backend = "vulkan".to_owned();
        assert!(compare(&other_backend, &baseline(), &BUDGETS, CompareMode::Local).is_err());
        let mut debug = baseline();
        debug.profile = "debug".to_owned();
        assert!(compare(&debug, &baseline(), &BUDGETS, CompareMode::Ci).is_err());
    }

    /// Frames of a `configuration` run: draw calls 10, Instances and
    /// triangles drawn 5 and 15 and heap allocations 50 in the counter frames
    /// and more elsewhere, 3 Instances overflowed in frame 300 alone, a
    /// CPU time of 900 µs in the warm-up and 100 µs after it, 20 µs of it
    /// refitting BLASes, 30 µs recording the dynamic TLAS's build and 10 µs
    /// submitting it, and on the GPU
    /// a frame of 300 µs that neither bends nor builds, whose passes take
    /// 200 µs each, 150 µs of it the gate.
    fn frames(configuration: Configuration) -> Vec<FrameStats> {
        (0..configuration.warm_up_frames + configuration.measured_frames)
            .map(|frame| {
                let counted = COUNTER_FRAMES.contains(&frame);
                let warming_up = frame < configuration.warm_up_frames;
                let refused = |count| if frame == 300 { count } else { 0 };
                FrameStats {
                    cpu_frame_time: Duration::from_micros(if warming_up { 900 } else { 100 }),
                    cpu_times: [
                        ("prepare_frame", 50),
                        (BLAS_REFIT, 20),
                        (DYNAMIC_TLAS_RECORDING, 30),
                        (DYNAMIC_TLAS_SUBMIT, 10),
                    ]
                    .map(|(stage, time)| (stage.to_owned(), Duration::from_micros(time)))
                    .into(),
                    gpu: Some(GpuFrameStats {
                        frame: frame.into(),
                        pass_log: RecordedFrame::STILL.log(true),
                        pass_times: TIMED_PASSES.map(|pass| (pass, Duration::from_micros(200))),
                        frame_time: Duration::from_micros(300),
                        gate_time: Duration::from_micros(150),
                        lit_pass_wait: Duration::from_micros(40),
                        instances_drawn: if counted { 5 } else { 77 },
                        triangles_drawn: if counted { 15 } else { 231 },
                        phase_two_triangles_drawn: 0,
                        instances_overflowed: if frame == 300 { 3 } else { 0 },
                        froxel_lights_overflowed: refused(6),
                        shadow_mask_lights_overflowed: refused(7),
                        probe_hits_off_their_triangle: 0,
                        probes_disabled: 0,
                        probes_moved: 0,
                        light_grid_lights_overflowed: 0,
                        probe_hit_lights_overflowed: 0,
                        lit_pixels: 0,
                        listed_point_lights: 0,
                        reaching_point_lights: 0,
                    }),
                    draw_calls: if counted { 10 } else { 99 },
                    instance_slots_in_use: if counted { 12 } else { 4096 },
                    heap_allocations: if counted { 50 } else { 999 },
                    renderables_refused: refused(1),
                    lights_overflowed: refused(2),
                    static_instances_left_out: refused(3),
                    moving_instances_left_out: refused(4),
                    bends_left_out: refused(5),
                    late_chunks: u32::from(frame == 300 || frame == 301),
                    late_far_proxies: u32::from(frame == 302) * 3,
                    chunks_loaded: if matches!(frame, 10 | 300) { 2 } else { 0 },
                    chunks_unloaded: if frame == 300 { 3 } else { 0 },
                    bytes_read: if matches!(frame, 0 | 10 | 300) {
                        1000
                    } else {
                        0
                    },
                    pool_entries_freed: if frame == 300 { 4 } else { 0 },
                    late_mips: if frame == 300 { 5 } else { 0 },
                    gpu_memory_bytes_by_kind: if warming_up {
                        [9; GpuMemoryKind::COUNT]
                    } else {
                        [1, 2, 3, 4, 5, 6, 7, 8]
                    },
                    ..FrameStats::default()
                }
            })
            .collect()
    }

    /// `frames`, with shadow rays off: a GPU frame of 250 µs in the measured
    /// frames, of 900 µs in the warm-up, a gate of 140 µs and a lit pass's
    /// wait of 90 µs.
    fn frames_without_rays(configuration: Configuration) -> Vec<FrameStats> {
        let mut frames = frames(configuration);
        for (frame, stats) in frames.iter_mut().enumerate() {
            let gpu = stats.gpu.as_mut().expect("every frame has GPU stats");
            let warming_up = frame < configuration.warm_up_frames as usize;
            gpu.pass_log = RecordedFrame::STILL.log(false);
            gpu.frame_time = Duration::from_micros(if warming_up { 900 } else { 250 });
            gpu.gate_time = Duration::from_micros(140);
            gpu.lit_pass_wait = Duration::from_micros(90);
        }
        frames
    }

    #[test]
    fn every_run_counts_its_measured_frames_and_the_counter_frames() {
        let measurements = |configuration| {
            measure(
                ReferenceScene::PbrSweep,
                "Apple M4 Pro".to_owned(),
                wgpu::Backend::Metal,
                configuration,
                &frames(configuration),
                &frames_without_rays(configuration),
            )
            .expect("every frame read back its GPU stats")
        };
        let reference = measurements(Configuration::REFERENCE);
        let counted = |counters: Counters| {
            (
                counters[Counter::DrawCalls],
                counters[Counter::InstancesDrawn],
                counters[Counter::TrianglesDrawn],
                counters[Counter::InstancesOverflowed],
                counters[Counter::HeapAllocations],
            )
        };
        assert_eq!(counted(reference.counters), (99, 77, 231, 3, 999));
        assert_eq!(
            counted(reference.counter_frames.counters),
            (10, 5, 15, 0, 50)
        );
        let refusals = |counters: Counters| {
            [
                counters[Counter::RenderablesRefused],
                counters[Counter::LightsOverflowed],
                counters[Counter::StaticInstancesLeftOut],
                counters[Counter::MovingInstancesLeftOut],
                counters[Counter::BendsLeftOut],
                counters[Counter::FroxelLightsOverflowed],
                counters[Counter::ShadowMaskLightsOverflowed],
            ]
        };
        assert_eq!(reference.counters[Counter::InstanceSlotsInUse], 4096);
        assert_eq!(
            reference.counter_frames.counters[Counter::InstanceSlotsInUse],
            12
        );
        assert_eq!(refusals(reference.counters), [1, 2, 3, 4, 5, 6, 7]);
        assert_eq!(refusals(reference.counter_frames.counters), [0; 7]);
        let streamed = |counters: Counters| {
            [
                counters[Counter::LateChunks],
                counters[Counter::ChunksLoaded],
                counters[Counter::ChunksUnloaded],
                counters[Counter::BytesRead],
                counters[Counter::PoolEntriesFreed],
                counters[Counter::LateMips],
            ]
        };
        assert_eq!(streamed(reference.counters), [2, 2, 3, 1000, 4, 5]);
        assert_eq!(
            streamed(reference.counter_frames.counters),
            [0, 2, 0, 1000, 0, 0]
        );
        assert_eq!(reference.cpu_frame_microseconds.median, 100.0);
        assert_eq!(reference.dynamic_tlas_cpu_microseconds.median, 60.0);
        assert_eq!(reference.gpu_frame_microseconds.median, 300.0);
        // Both lines read the measured frames alone, the gate and the lit
        // pass's wait with rays off.
        assert_eq!(reference.gate_microseconds.median, 140.0);
        assert_eq!(
            reference.lit_pass_wait_microseconds,
            Some(Spread {
                median: 90.0,
                p95: 90.0,
                p99: Some(90.0),
                maximum: Some(90.0),
            })
        );
        assert_eq!(reference.shadow_ray_microseconds.median, 50.0);
        assert_eq!(
            reference.gpu_memory_bytes_by_kind,
            [
                ("geometry_arenas", 1),
                ("texture_pool", 2),
                ("resident_tails", 3),
                ("render_targets", 4),
                ("acceleration_structures", 5),
                ("staging", 6),
                ("scene_and_pass_buffers", 7),
                ("probes", 8),
            ]
            .map(|(kind, bytes)| (kind.to_owned(), bytes))
            .into()
        );
        assert_eq!(reference.gpu_pass_microseconds.len(), TIMED_PASSES.len());
        // The gate's passes with shadow rays off: culling phase one to the
        // lit pass, less the passes only shadow rays run.
        assert_eq!(
            reference
                .gate_pass_microseconds
                .keys()
                .map(String::as_str)
                .collect::<Vec<_>>(),
            [
                "culling_phase_one_slots",
                "culling_phase_one_triangles",
                "culling_phase_two_slots",
                "culling_phase_two_triangles",
                "depth_prepass",
                "depth_pyramid_pass",
                "froxel_pass",
                "lit_pass"
            ]
        );
        assert!(
            reference
                .gpu_pass_microseconds
                .values()
                .all(|pass| pass.median == 200.0)
        );
        let counters_only = measurements(Configuration::COUNTERS);
        assert_eq!(counters_only.counter_frames, reference.counter_frames);
    }

    /// Each measured frame's per-slot stages are its two phases' passes over
    /// the slots, summed before the median is taken, with shadow rays on:
    /// even frames take 100 and 500 µs, odd frames 300 and 100 µs, so the
    /// passes' own medians, 100 µs each, sum to another figure. Neither the
    /// warm-up nor `append_triangles` counts.
    #[test]
    fn the_culling_phases_per_slot_stages_are_summed_per_frame() {
        let configuration = Configuration::REFERENCE;
        let position = |name: &str| {
            let position = TIMED_PASSES.iter().position(|&pass| pass == name);
            position.expect("a Timed pass")
        };
        let mut frames = frames(configuration);
        for (frame, stats) in frames.iter_mut().enumerate() {
            let gpu = stats.gpu.as_mut().expect("every frame has GPU stats");
            let warming_up = frame < configuration.warm_up_frames as usize;
            let (phase_one, phase_two) = match (warming_up, frame % 2) {
                (true, _) => (9000, 9000),
                (false, 0) => (100, 500),
                (false, _) => (300, 100),
            };
            for (pass, microseconds) in [
                ("culling_phase_one_slots", phase_one),
                ("culling_phase_one_triangles", 7000),
                ("culling_phase_two_slots", phase_two),
                ("culling_phase_two_triangles", 7000),
            ] {
                gpu.pass_times[position(pass)].1 = Duration::from_micros(microseconds);
            }
        }
        let measurements = measure(
            ReferenceScene::PbrSweep,
            "Apple M4 Pro".to_owned(),
            wgpu::Backend::Metal,
            configuration,
            &frames,
            &frames_without_rays(configuration),
        )
        .expect("every frame read back its GPU stats");
        assert_eq!(
            measurements.culling_per_slot_microseconds,
            Some(Spread {
                median: 400.0,
                p95: 600.0,
                p99: Some(600.0),
                maximum: Some(600.0),
            })
        );
    }

    #[test]
    fn the_measured_frames_fast_travel_hold_and_fill_traced_frames_and_blas_compaction_are_measured()
     {
        let configuration = Configuration::REFERENCE;
        let mut frames = frames(configuration);
        let compaction = |stats: &mut FrameStats, microseconds| {
            let time = Duration::from_micros(microseconds);
            stats.cpu_times.push((BLAS_COMPACTION.to_owned(), time));
        };
        frames[5].fast_travel_hold = Some(Duration::from_secs(9));
        frames[5].holding = true;
        frames[6].frames_until_traced = Some(9);
        compaction(&mut frames[7], 9000);
        frames[400].holding = true;
        frames[401].holding = true;
        frames[402].fast_travel_hold = Some(Duration::from_millis(250));
        frames[5].far_field_fill = Some(Duration::from_secs(9));
        (frames[402].far_field_filling, frames[403].far_field_filling) = (true, true);
        frames[404].far_field_fill = Some(Duration::from_millis(120));
        frames[500].frames_until_traced = Some(2);
        frames[600].frames_until_traced = Some(4);
        compaction(&mut frames[700], 1000);
        compaction(&mut frames[701], 3000);
        let measurements = measure(
            ReferenceScene::World,
            "Apple M4 Pro".to_owned(),
            wgpu::Backend::Metal,
            configuration,
            &frames,
            &frames_without_rays(configuration),
        )
        .expect("every frame read back its GPU stats");
        assert_eq!(
            measurements.fast_travel_hold,
            Some(FastTravelSpan {
                milliseconds: 250.0,
                frames: 2
            })
        );
        assert_eq!(
            measurements.far_field_fill,
            Some(FastTravelSpan {
                milliseconds: 120.0,
                frames: 2
            })
        );
        assert_eq!(measurements.frames_until_traced, Some(4));
        let compaction = measurements.blas_compaction_microseconds;
        assert_eq!(compaction.map(|spread| spread.median), Some(1000.0));
        assert_eq!(compaction.and_then(|spread| spread.maximum), Some(3000.0));
        let still = measure(
            ReferenceScene::PbrSweep,
            "Apple M4 Pro".to_owned(),
            wgpu::Backend::Metal,
            configuration,
            &self::frames(configuration),
            &frames_without_rays(configuration),
        )
        .expect("every frame read back its GPU stats");
        let measured = (still.fast_travel_hold, still.far_field_fill);
        assert_eq!(measured, (None, None));
        assert_eq!(still.frames_until_traced, None);
        assert_eq!(still.blas_compaction_microseconds, None);
    }

    #[test]
    fn each_system_and_stage_is_timed_per_measured_frame_over_all_its_runs() {
        let configuration = Configuration::REFERENCE;
        let warm_up_frames = configuration.warm_up_frames as usize;
        let mut frames = frames(configuration);
        let ran = |stats: &mut FrameStats, name: &str, microseconds| {
            let time = Duration::from_micros(microseconds);
            stats.cpu_times.push((name.to_owned(), time));
        };
        ran(&mut frames[0], "load_scene", 5000);
        for stats in &mut frames[warm_up_frames..] {
            ran(stats, "spin", 30);
            ran(stats, "spin", 40);
        }
        for stats in &mut frames[warm_up_frames..warm_up_frames + 100] {
            ran(stats, "stream_chunks", 400);
        }
        let measurements = measure(
            ReferenceScene::World,
            "Apple M4 Pro".to_owned(),
            wgpu::Backend::Metal,
            configuration,
            &frames,
            &frames_without_rays(configuration),
        )
        .expect("every frame read back its GPU stats");
        let times = measurements.cpu_time_microseconds;
        let median_and_p95 = |name: &str| times.get(name).map(|time| (time.median, time.p95));
        assert_eq!(median_and_p95("prepare_frame"), Some((50.0, 50.0)));
        assert_eq!(median_and_p95("spin"), Some((70.0, 70.0)));
        assert_eq!(median_and_p95("stream_chunks"), Some((0.0, 400.0)));
        assert_eq!(median_and_p95("load_scene"), None);
    }

    #[test]
    fn a_measured_frame_over_twice_the_median_is_a_hitch() {
        let configuration = Configuration::REFERENCE;
        let warm_up_frames = configuration.warm_up_frames as usize;
        let mut frames = frames(configuration);
        for (frame, microseconds) in [(0, 201), (9, 5000), (500, 201), (1000, 200)] {
            frames[warm_up_frames + frame].cpu_frame_time = Duration::from_micros(microseconds);
        }
        for frame in [3, 700] {
            let gpu = frames[warm_up_frames + frame].gpu.as_mut();
            gpu.expect("every frame has GPU stats").frame_time = Duration::from_micros(601);
        }
        let measurements = measure(
            ReferenceScene::World,
            "Apple M4 Pro".to_owned(),
            wgpu::Backend::Metal,
            configuration,
            &frames,
            &frames_without_rays(configuration),
        )
        .expect("every frame read back its GPU stats");
        assert_eq!(measurements.cpu_frame_hitches, Some(3));
        assert_eq!(measurements.gpu_frame_hitches, Some(2));
    }

    /// The runs with and without shadow rays hold for different frames
    /// after one Fast travel, so their shadow-ray time pairs frames by
    /// their camera path's frame.
    #[test]
    fn shadow_ray_time_pairs_the_runs_frames_by_their_path_frame() {
        let configuration = Configuration::REFERENCE;
        let mut with_rays = frames(configuration);
        let mut without_rays = frames_without_rays(configuration);
        let drawn_again = |frames: &mut Vec<FrameStats>, holds: &[bool]| {
            frames[400].holding = true;
            for (offset, &holding) in holds.iter().enumerate() {
                let again = FrameStats {
                    holding,
                    ..frames[400].clone()
                };
                frames.insert(401 + offset, again);
            }
        };
        drawn_again(&mut with_rays, &[true, false]);
        (with_rays[401].holding, with_rays[401].probes_filling) = (false, true);
        drawn_again(&mut without_rays, &[false]);
        let slower = |frames: &mut Vec<FrameStats>, index: usize, microseconds| {
            let gpu = frames[index]
                .gpu
                .as_mut()
                .expect("every frame has GPU stats");
            gpu.frame_time = Duration::from_micros(microseconds);
        };
        slower(&mut with_rays, 403, 1300);
        slower(&mut without_rays, 402, 1250);
        let measurements = measure(
            ReferenceScene::World,
            "Apple M4 Pro".to_owned(),
            wgpu::Backend::Metal,
            configuration,
            &with_rays,
            &without_rays,
        )
        .expect("every frame read back its GPU stats");
        assert_eq!(measurements.shadow_ray_microseconds.maximum, Some(50.0));
    }

    #[test]
    fn a_traversal_times_frames_after_its_warm_up_and_counts_the_rest_over_every_frame() {
        let configuration = Configuration::REFERENCE;
        let mut frames = frames(configuration);
        frames[3].gpu_memory_bytes = 7_000_000_000;
        frames[1000].gpu_memory_bytes = 6_000_000_000;
        frames[1000].cpu_frame_time = Duration::from_micros(5000);
        frames[3].gpu_memory_bytes_by_kind[GpuMemoryKind::TexturePool as usize] = 40;
        frames[1000].gpu_memory_bytes_by_kind[GpuMemoryKind::Staging as usize] = 60;
        frames[1001].holding = true;
        frames[1002].fast_travel_hold = Some(Duration::from_millis(80));
        frames[1002].far_field_filling = true;
        frames[1003].far_field_fill = Some(Duration::from_millis(40));
        (frames[1002].probes_filling, frames[1003].probes_filling) = (true, true);
        frames[1004].probes_fill = Some(Duration::from_millis(550));
        frames[1700].drawn_with_unfilled_probes = true;
        frames[5].materials_refused = 2;
        frames[1003].materials_refused = 1;
        frames[6].meshes_refused = 1;
        frames[8].textures_refused = 2;
        frames[400].renderables_refused = 4;
        frames[7].chunks_not_loaded = 2;
        frames[1004].chunks_not_loaded = 1;
        frames[8].frames_until_traced = Some(7);
        frames[1500].frames_until_traced = Some(3);
        let traversal = Traversal::of(&frames, configuration.warm_up_frames as usize);
        assert_eq!(traversal.frames, 2048);
        assert_eq!(traversal.cpu_frame_microseconds.maximum, Some(5000.0));
        assert_eq!(traversal.cpu_frame_microseconds.p99, Some(100.0));
        assert_eq!(traversal.gpu_frame_microseconds.maximum, Some(300.0));
        assert_eq!((traversal.late_chunks, traversal.late_mips), (2, 5));
        assert_eq!(traversal.late_far_proxies, 3);
        assert!(traversal.to_string().contains("| Late Far proxies | 3 |"));
        assert_eq!(traversal.peak_gpu_memory_bytes, 7_000_000_000);
        assert_eq!(
            traversal.peak_gpu_memory_bytes_by_kind,
            [9, 40, 9, 9, 9, 60, 9, 9]
        );
        assert_eq!(
            (traversal.materials_refused, traversal.meshes_refused),
            (3, 1)
        );
        assert_eq!(traversal.textures_refused, 2);
        assert!(traversal.to_string().contains("| Textures refused | 2 |"));
        assert_eq!(
            (traversal.renderables_refused, traversal.lights_refused),
            (4, 2)
        );
        assert_eq!(traversal.chunks_not_loaded, 3);
        assert_eq!(
            traversal.fast_travel_hold,
            Some(FastTravelSpan {
                milliseconds: 80.0,
                frames: 1
            })
        );
        assert_eq!(
            traversal.far_field_fill,
            Some(FastTravelSpan {
                milliseconds: 40.0,
                frames: 1
            })
        );
        assert!(
            traversal
                .to_string()
                .contains("| Far-field fill, ms | 40.0 |")
        );
        assert_eq!(traversal.frames_until_traced, Some(7));
        assert!(
            traversal
                .to_string()
                .contains("| Frames until traced, most | 7 |")
        );
        assert_eq!(
            traversal.probes_fill,
            Some(FastTravelSpan {
                milliseconds: 550.0,
                frames: 2
            })
        );
        assert!(
            traversal
                .to_string()
                .contains("| Probes' fill, ms | 550.0 |")
        );
        assert_eq!(traversal.frames_drawn_with_unfilled_probes, 1);
        assert!(
            traversal
                .to_string()
                .contains("| Frames drawn with unfilled Probes | 1 |")
        );
    }

    #[test]
    fn a_run_with_a_frame_that_read_back_no_gpu_stats_fails() {
        let configuration = Configuration::COUNTERS;
        let without_rays = frames_without_rays(configuration);
        let mut frames = frames(configuration);
        frames[40].gpu = None;
        let scene = ReferenceScene::PbrSweep;
        let adapter = "Apple M4 Pro".to_owned();
        assert!(
            measure(
                scene,
                adapter.clone(),
                wgpu::Backend::Metal,
                configuration,
                &frames,
                &without_rays
            )
            .is_err()
        );
        assert!(
            measure(
                scene,
                adapter,
                wgpu::Backend::Metal,
                configuration,
                &without_rays,
                &frames
            )
            .is_err()
        );
    }

    #[test]
    fn a_run_of_another_length_compares_its_counter_frames() {
        let mut shorter = baseline();
        shorter.measured_frames = Configuration::COUNTERS.measured_frames;
        // Its measured frames are other frames than the Baseline's.
        shorter.counters[Counter::DrawCalls] += 1;
        assert_eq!(verdicts(&shorter, &baseline(), CompareMode::Ci), []);
        shorter.counter_frames.counters[Counter::UploadedBytes] += 1;
        assert_eq!(
            verdicts(&shorter, &baseline(), CompareMode::Ci),
            [("uploaded_bytes", Verdict::Fail)]
        );
        assert!(compare(&shorter, &baseline(), &BUDGETS, CompareMode::Local).is_err());
        let mut moved = baseline();
        moved.counter_frames.frames = 0..64;
        assert!(compare(&moved, &baseline(), &BUDGETS, CompareMode::Ci).is_err());
        moved.measured_frames = Configuration::COUNTERS.measured_frames;
        assert!(compare(&moved, &baseline(), &BUDGETS, CompareMode::Ci).is_err());
        let mut smaller = baseline();
        smaller.width /= 2;
        assert!(compare(&smaller, &baseline(), &BUDGETS, CompareMode::Ci).is_err());
    }

    #[test]
    fn a_run_whose_measured_frames_streamed_compares_its_counter_frames() {
        let mut streamed = baseline();
        streamed.counters[Counter::ChunksLoaded] = 40;
        streamed.counters[Counter::HeapAllocations] += 1;
        let mut baseline_streamed = baseline();
        baseline_streamed.counters[Counter::ChunksLoaded] = 39;
        assert_eq!(
            verdicts(&streamed, &baseline_streamed, CompareMode::Local),
            []
        );
        streamed.counter_frames.counters[Counter::HeapAllocations] += 1;
        assert_eq!(
            verdicts(&streamed, &baseline_streamed, CompareMode::Local),
            [("heap_allocations", Verdict::Fail)]
        );
        let mut still = baseline();
        still.counters[Counter::HeapAllocations] += 1;
        assert_eq!(
            verdicts(&still, &baseline(), CompareMode::Local),
            [("heap_allocations", Verdict::Fail)]
        );
        // A still scene's Baseline judges its measured frames, so a run that
        // starts streaming in them fails.
        let mut started_streaming = baseline();
        started_streaming.counters[Counter::ChunksLoaded] = 1;
        assert_eq!(
            verdicts(&started_streaming, &baseline(), CompareMode::Local),
            [("chunks_loaded", Verdict::Fail)]
        );
    }

    #[test]
    fn a_streamed_run_still_fails_on_a_refusal_in_its_measured_frames() {
        let mut baseline_streamed = baseline();
        baseline_streamed.counters[Counter::ChunksLoaded] = 39;
        let mut streamed = baseline_streamed.clone();
        streamed.counters[Counter::LateChunks] += 1;
        streamed.counters[Counter::RenderablesRefused] += 1;
        streamed.counters[Counter::InstancesOverflowed] += 1;
        assert_eq!(
            verdicts(&streamed, &baseline_streamed, CompareMode::Local),
            [
                ("instances_overflowed", Verdict::Fail),
                ("renderables_refused", Verdict::Fail)
            ]
        );
    }

    #[test]
    fn a_pool_refusal_or_a_chunk_not_loaded_in_one_measured_frame_fails() {
        let configuration = Configuration::REFERENCE;
        let measured = |frames: &[FrameStats]| {
            measure(
                ReferenceScene::PbrSweep,
                "Apple M4 Pro".to_owned(),
                wgpu::Backend::Metal,
                configuration,
                frames,
                &frames_without_rays(configuration),
            )
            .expect("every frame read back its GPU stats")
        };
        let baseline_streamed = measured(&frames(configuration));
        assert!(baseline_streamed.counters.streamed());
        let defects = [
            Counter::MeshesRefused,
            Counter::MaterialsRefused,
            Counter::TexturesRefused,
            Counter::ChunksNotLoaded,
        ];
        for counter in defects {
            let mut frames = frames(configuration);
            let stats = &mut frames[1000];
            *match counter {
                Counter::MeshesRefused => &mut stats.meshes_refused,
                Counter::MaterialsRefused => &mut stats.materials_refused,
                Counter::TexturesRefused => &mut stats.textures_refused,
                Counter::ChunksNotLoaded => &mut stats.chunks_not_loaded,
                _ => unreachable!("{counter:?} is not a defect counter"),
            } = 1;
            assert_eq!(
                verdicts(&measured(&frames), &baseline_streamed, CompareMode::Local),
                [(counter.name(), Verdict::Fail)]
            );
        }
    }

    #[test]
    fn a_probe_hit_with_no_room_for_a_light_in_one_measured_frame_fails() {
        let configuration = Configuration::REFERENCE;
        let measured = |frames: &[FrameStats]| {
            measure(
                ReferenceScene::PbrSweep,
                "Apple M4 Pro".to_owned(),
                wgpu::Backend::Metal,
                configuration,
                frames,
                &frames_without_rays(configuration),
            )
            .expect("every frame read back its GPU stats")
        };
        let baseline_streamed = measured(&frames(configuration));
        assert!(baseline_streamed.counters.streamed());
        let mut frames = frames(configuration);
        let gpu = frames[1000].gpu.as_mut().expect("GPU stats");
        gpu.probe_hit_lights_overflowed = 1;
        assert_eq!(
            verdicts(&measured(&frames), &baseline_streamed, CompareMode::Local),
            [("probe_hit_lights_overflowed", Verdict::Fail)]
        );
    }

    #[test]
    fn another_scenes_baseline_is_refused() {
        let mut other_scene = baseline();
        other_scene.scene = "uv-grid".to_owned();
        assert!(compare(&other_scene, &baseline(), &BUDGETS, CompareMode::Ci).is_err());
    }

    #[test]
    fn baseline_directories_are_keyed_by_adapter_and_any_backend_but_vulkan_or_metal() {
        assert_eq!(
            baseline_directory("Apple M4 Pro", "metal"),
            PathBuf::from("bench/baselines/apple-m4-pro")
        );
        assert_eq!(
            baseline_directory("llvmpipe (LLVM 20.1.2, 256 bits)", "vulkan"),
            PathBuf::from("bench/baselines/llvmpipe-llvm-20-1-2-256-bits")
        );
        assert_eq!(
            baseline_directory("NVIDIA GeForce RTX 2070 SUPER", "vulkan"),
            PathBuf::from("bench/baselines/nvidia-geforce-rtx-2070-super")
        );
        assert_eq!(
            baseline_directory("NVIDIA GeForce RTX 2070 SUPER", "dx12"),
            PathBuf::from("bench/baselines/nvidia-geforce-rtx-2070-super-dx12")
        );
    }

    /// An RGBA8 image of `width` by `height` pixels of grey `value`.
    fn grey(value: u8, width: usize, height: usize) -> Vec<u8> {
        [value, value, value, 255].repeat(width * height)
    }

    #[test]
    fn an_image_matching_its_supersampled_render_has_no_aliasing() {
        let aliasing = Aliasing::between(&grey(188, 2, 1), &grey(188, 6, 3), 2);
        assert_eq!(
            aliasing,
            Aliasing {
                aliasing_rmse: 0,
                aliasing_p99: 0
            }
        );
    }

    /// The 3x render is filtered in linear light: a block of three white and
    /// six black pixels averages to a third, where averaging the encoded
    /// bytes, to 85, would decode to 0.0908.
    #[test]
    fn the_supersampled_render_is_box_filtered_in_linear_light() {
        let mut supersampled = grey(0, 3, 3);
        supersampled[..3 * 4].copy_from_slice(&grey(255, 3, 1));
        let aliasing = Aliasing::between(&grey(0, 1, 1), &supersampled, 1);
        assert_eq!(aliasing.aliasing_rmse, 333_333);
        assert_eq!(aliasing.aliasing_p99, 333_333);
    }

    /// Of two pixels, one black against a white block (an error of 1 in each
    /// channel) and one exact: the RMSE is the root of half of 1, the 99th
    /// percentile the worse pixel. Alpha is no channel of the error.
    #[test]
    fn the_rmse_spans_every_pixel_and_the_p99_the_worst_ones() {
        let mut image = grey(255, 2, 1);
        image[..4].copy_from_slice(&[0, 0, 0, 0]);
        let aliasing = Aliasing::between(&image, &grey(255, 6, 3), 2);
        assert_eq!(
            aliasing,
            Aliasing {
                aliasing_rmse: 707_107,
                aliasing_p99: 1_000_000
            }
        );
    }

    const ALIASING: Aliasing = Aliasing {
        aliasing_rmse: 20_000,
        aliasing_p99: 150_000,
    };

    fn with_aliasing(aliasing: Option<Aliasing>) -> Measurements {
        Measurements {
            aliasing,
            ..baseline()
        }
    }

    #[test]
    fn aliasing_fails_past_its_tolerance_against_its_baseline() {
        let baseline = with_aliasing(Some(ALIASING));
        let mut current = baseline.clone();
        assert_eq!(verdicts(&current, &baseline, CompareMode::Ci), []);
        current.aliasing = Some(Aliasing {
            aliasing_rmse: 23_000,
            aliasing_p99: 160_000,
        });
        assert_eq!(
            verdicts(&current, &baseline, CompareMode::Ci),
            [
                ("aliasing_rmse", Verdict::Fail),
                ("aliasing_p99", Verdict::Warn)
            ]
        );
    }

    /// A run that skipped the aliasing counters compares the rest; a run that
    /// measured them against a Baseline without them fails until the
    /// Baseline is re-recorded.
    #[test]
    fn skipped_aliasing_passes_and_aliasing_without_a_baseline_fails() {
        let measured = with_aliasing(Some(ALIASING));
        let skipped = with_aliasing(None);
        assert_eq!(verdicts(&skipped, &measured, CompareMode::Ci), []);
        let findings = compare(&measured, &skipped, &BUDGETS, CompareMode::Ci).expect("comparable");
        assert_eq!(
            findings
                .iter()
                .map(|finding| (finding.metric, finding.verdict))
                .collect::<Vec<_>>(),
            [
                ("aliasing_rmse", Verdict::Fail),
                ("aliasing_p99", Verdict::Fail)
            ]
        );
        assert!(findings[0].detail.contains("re-record"), "{}", findings[0]);
    }

    #[test]
    fn aliasing_is_written_only_when_measured() {
        let skipped = serde_json::to_string(&with_aliasing(None)).expect("serializable");
        assert!(!skipped.contains("aliasing"), "{skipped}");
        let measured = with_aliasing(Some(ALIASING));
        let json = serde_json::to_vec(&measured).expect("serializable");
        let parsed = Measurements::from_baseline_json(&json).expect("the current form");
        assert_eq!(parsed, measured);
        let parsed = Measurements::from_baseline_json(skipped.as_bytes()).expect("skipped");
        assert_eq!(parsed.aliasing, None);
    }

    #[test]
    fn a_spread_holds_the_nearest_rank_median_p95_p99_and_maximum() {
        let values: Vec<f64> = (1..=200).rev().map(f64::from).collect();
        assert_eq!(
            spread(values),
            Spread {
                median: 100.0,
                p95: 190.0,
                p99: Some(198.0),
                maximum: Some(200.0),
            }
        );
        assert_eq!(spread(vec![7.0]).maximum, Some(7.0));
    }

    #[test]
    fn nearest_rank_percentiles() {
        let values: Vec<f64> = (1..=20).map(f64::from).collect();
        assert_eq!(percentile(values.clone(), 0.5), 10.0);
        assert_eq!(percentile(values.clone(), 0.95), 19.0);
        assert_eq!(percentile(vec![3.0, 1.0, 2.0], 0.5), 2.0);
        assert_eq!(percentile(vec![4.0], 0.95), 4.0);
    }
}
