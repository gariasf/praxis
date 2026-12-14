use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::collections::BTreeSet;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use crate::render::TIMED_PASSES;
use crate::render::probes::CASCADE_COUNT;
use crate::render::readback::PassLog;

pub(crate) mod gpu_memory;

thread_local! {
    static PROBE_STAGES: std::cell::RefCell<Vec<(&'static str, Duration)>> = const { std::cell::RefCell::new(Vec::new()) };
    static PROBE_FAULTS: std::cell::RefCell<Vec<(&'static str, u64)>> = const { std::cell::RefCell::new(Vec::new()) };
}

#[derive(Clone, Copy)]
pub struct ProbeStart {
    time: Instant,
    faults: u64,
}

impl ProbeStart {
    pub fn now() -> Self {
        let faults = page_faults();
        Self {
            time: Instant::now(),
            faults,
        }
    }
}

pub fn probe(name: &'static str, started: ProbeStart) {
    let time = started.time.elapsed();
    let faults = page_faults().saturating_sub(started.faults);
    PROBE_STAGES.with(|stages| stages.borrow_mut().push((name, time)));
    PROBE_FAULTS.with(|counts| counts.borrow_mut().push((name, faults)));
}

pub fn probe_count(name: &'static str, count: u64) {
    PROBE_FAULTS.with(|counts| counts.borrow_mut().push((name, count)));
}

/// The process's page faults so far, every thread's.
#[cfg(unix)]
pub fn page_faults() -> u64 {
    unsafe extern "C" {
        fn getrusage(who: i32, usage: *mut [i64; 18]) -> i32;
    }
    let mut usage = [0_i64; 18];
    // SAFETY: `struct rusage` is two 16-byte timevals and 14 longs; the
    // minor faults (`ru_minflt`) are its ninth word.
    unsafe { getrusage(0, &mut usage) };
    usage[8] as u64
}

#[cfg(windows)]
pub fn page_faults() -> u64 {
    #[repr(C)]
    struct ProcessMemoryCounters {
        size: u32,
        page_fault_count: u32,
        rest: [usize; 8],
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetCurrentProcess() -> isize;
        fn K32GetProcessMemoryInfo(
            process: isize,
            counters: *mut ProcessMemoryCounters,
            size: u32,
        ) -> i32;
    }
    let mut counters = ProcessMemoryCounters {
        size: std::mem::size_of::<ProcessMemoryCounters>() as u32,
        page_fault_count: 0,
        rest: [0; 8],
    };
    // SAFETY: PROCESS_MEMORY_COUNTERS, sized in its first field.
    unsafe { K32GetProcessMemoryInfo(GetCurrentProcess(), &mut counters, counters.size) };
    u64::from(counters.page_fault_count)
}

pub use gpu_memory::{Charge, Counted, GpuMemory, GpuMemoryBudgets, GpuMemoryKind};

/// What one frame cost.
#[derive(Clone, Debug, Default)]
pub struct FrameStats {
    /// Wall-clock time on the CPU of each ECS system and renderer stage the
    /// frame ran, in run order.
    pub cpu_times: Vec<(String, Duration)>,
    /// Wall-clock time from the start of `update` to the end of `render`.
    pub cpu_frame_time: Duration,
    /// What the GPU measured of the frame, read back a few frames after it:
    /// `None` until then, and for good if its readback was skipped.
    pub gpu: Option<GpuFrameStats>,
    pub draw_calls: u32,
    /// Bytes the frame uploads to the GPU: the camera and light uniforms,
    /// the light buffer, the bends, the Instances it wrote and the Instance
    /// slot count when it changed; with the Probes on, what their update
    /// writes: the Cascade it updates, the Cascades, the Interior volumes'
    /// boxes and their Openings; the
    /// dynamic footprint's placement and grid while the dynamic TLAS holds
    /// entries; the instance records of the dynamic
    /// TLAS's build and of the static TLAS's build it submits; the bytes its
    /// streamed loads of Chunks, Far proxies and mips write through the load
    /// staging, rows padded as staged; and the bytes that the moves of
    /// Textures between Texture classes staged since the frame before copy,
    /// whatever load made them. What loads outside the streamers, as a
    /// spawn's, write is not counted.
    pub uploaded_bytes: u64,
    /// The Instance slots in use: one past the highest slot taken, the slots
    /// each culling phase's pass over them scans.
    pub instance_slots_in_use: u32,
    /// Instances the frame wrote: those of new Renderables and of those whose
    /// World transform or Material changed, and those of Chunks' Placements
    /// newly loaded or rewritten (ADR 0003).
    pub instances_written: u32,
    /// Renderables, and Placements of Chunks, the full Instance buffer
    /// refused a slot, so not drawn.
    pub renderables_refused: u32,
    /// Lights the light buffer had no room for, so not drawn.
    pub lights_overflowed: u32,
    /// Interior volumes whose boxes the frame held, and those it had no room
    /// for, which keep no light their own.
    pub interior_volumes: u32,
    pub interior_volumes_refused: u32,
    /// Static Instances the static TLAS leaves out, as it is full, so they
    /// cast no shadow.
    pub static_instances_left_out: u32,
    /// Static Instances the static TLAS leaves out as small for their
    /// distance from the camera, so they cast no shadow.
    pub small_static_instances_left_out: u32,
    /// The static TLAS's worker's time on the build the frame submitted,
    /// apart from the frame's own: taking its entry changes, recording and
    /// finishing; zero when it submitted none.
    pub static_tlas_build_time: Duration,
    /// In a frame that binds a newly built static TLAS, the frames since the
    /// earliest static Instance change it brings that starts a build, as
    /// any but a Far proxy's does: how long a newly loaded Chunk's Instances
    /// waited to be traced.
    pub frames_until_traced: Option<u32>,
    /// Moving Instances the dynamic TLAS had no room for, so they cast no
    /// shadow.
    pub moving_instances_left_out: u32,
    /// Bends the bend pass had no room for, so their Meshes kept the shape
    /// they last took.
    pub bends_left_out: u32,
    /// Probes of each Cascade, finest first, that the frame's Probe update
    /// traced rays from, and the rays.
    pub probes_updated: [u32; CASCADE_COUNT],
    pub probe_rays_traced: u32,
    /// In a frame held for the Probes, drawn with nothing moving, the frames
    /// its hold has updated them in, this one included; 0 in any other.
    pub probe_hold_frames: u32,
    /// Bytes of the GPU buffers and textures the State created, its Pools
    /// included, summed by the engine on every backend (ADR 0013), and of
    /// its acceleration structures. The render target and
    /// capture's own buffers are the caller's, and the GPU stats
    /// readback's are left out, since they measure the frame rather than
    /// hold it.
    pub gpu_memory_bytes: u64,
    /// Of `gpu_memory_bytes`, each kind's, in `GpuMemoryKind::ALL`'s order;
    /// a compacted BLAS's is estimated, since wgpu gives no compacted size
    /// (ADR 0017).
    pub gpu_memory_bytes_by_kind: [u64; GpuMemoryKind::COUNT],
    /// Bytes of the Arenas that hold Meshes, which `gpu_memory_bytes`
    /// counts whole whatever they hold.
    pub arena_bytes_in_use: u64,
    /// wgpu's allocator report, a diagnostic only; Metal has none
    /// [ref:wgpu-hal-30-allocator-report-default].
    pub allocator_report_bytes: Option<u64>,
    /// Heap allocations and reallocations on the thread that ran the frame.
    pub heap_allocations: u64,
    /// Of `heap_allocations`, those the dynamic TLAS build made as its
    /// encoder finished: wgpu's work per Instance, and a scratch buffer whose
    /// allocator, under a random hash seed, grows its map in a frame no
    /// earlier frame predicts.
    pub tlas_build_allocations: u64,
    /// Simulated time the frame skipped past its Tick cap (ADR 0022): the
    /// game slowed by this much.
    pub dropped_time: Duration,
    /// Chunks the camera came within the Load radius of before they loaded.
    pub late_chunks: u32,
    /// Late Far proxies: Far proxies still not Resident as their Chunks came
    /// within the View distance.
    pub late_far_proxies: u32,
    /// Chunks whose loads the frame took.
    pub chunks_loaded: u32,
    /// Chunks the frame unloaded.
    pub chunks_unloaded: u32,
    /// Bytes of Blobs the IO pool read for the Chunks the frame loaded and
    /// the mips it streamed.
    pub bytes_read: u64,
    /// Meshes, Materials and Textures freed to make room for the frame's
    /// loads.
    pub pool_entries_freed: u32,
    /// Meshes the Mesh pool refused since the frame before.
    pub meshes_refused: u32,
    /// Materials the Material pool refused since the frame before.
    pub materials_refused: u32,
    /// Resident tails and mip moves the Material pool refused a Texture
    /// class since the frame before.
    pub textures_refused: u32,
    /// Chunks whose loads failed this frame, each requested again later.
    pub chunks_not_loaded: u32,
    /// Late mips: mips the frame's drawn Chunks or Renderables need, by
    /// their Textures' priority, that are not Resident.
    pub late_mips: u32,
    /// Whether the camera, since it last arrived, still waits for a Chunk
    /// within the Load radius to load, so its path pauses.
    pub holding: bool,
    /// On the frame a Fast travel's hold ends, its time from the jump.
    pub fast_travel_hold: Option<Duration>,
    /// Whether a Fast travel's hold has ended and its Far field's fill, until
    /// every Far proxy within the View distance is Resident, has not.
    pub far_field_filling: bool,
    /// On the frame a Fast travel's Far field's fill ends, its time from the
    /// end of its hold.
    pub far_field_fill: Option<Duration>,
    /// Whether a Fast travel's hold has ended and the fill of its Probes, reset
    /// as it ends, has not: the camera path still pauses.
    pub probes_filling: bool,
    /// On the frame a Fast travel's Probes' fill ends, its time from the end
    /// of its hold.
    pub probes_fill: Option<Duration>,
    /// Whether the frame, after a Fast travel, is drawn with a Cascade the
    /// lookup reads none of, while no hold pauses the camera path.
    pub drawn_with_unfilled_probes: bool,
    /// Readbacks of GPU stats the frame skipped, its own or an earlier
    /// frame's, as their ring slot was not ready and the main thread never
    /// waits on the GPU (ADR 0016).
    pub gpu_readbacks_skipped: u32,
    pub page_faults: u64,
    pub probe_faults: Vec<(&'static str, u64)>,
}

/// What the GPU measured of one frame, read back a few frames after it.
#[derive(Clone, Copy, Debug, Default)]
pub struct GpuFrameStats {
    /// The frame's number: how many frames its Renderer rendered before it.
    pub frame: u64,
    /// Which of `TIMED_PASSES` it ran, each with how it was timed and the
    /// submission it was recorded into.
    pub pass_log: PassLog,
    /// GPU time of each pass, between timestamps at its start and its end,
    /// in the order the passes ran, after the dynamic TLAS's build, between
    /// the markers around it: no time in a frame that does not build it, as
    /// for the bend pass in a frame that bends nothing.
    pub pass_times: [(&'static str, Duration); TIMED_PASSES.len()],
    /// The dynamic TLAS's build, from the end of the frame before's last
    /// pass, plus the span from the start of the first pass to the end of
    /// the last.
    pub frame_time: Duration,
    /// ADR 0019's gate: from the start of culling phase one to the latest
    /// end of the passes up to the lit pass.
    pub gate_time: Duration,
    /// How long after the latest end of the passes from culling phase one
    /// up to the lit pass it started; none when it starts beside them.
    pub lit_pass_wait: Duration,
    /// The Instances the frame's draw held, and their triangles.
    pub instances_drawn: u32,
    pub triangles_drawn: u32,
    /// Of those triangles, phase two's draw's: none where phase one drew
    /// every Instance phase two would find visible.
    pub phase_two_triangles_drawn: u32,
    /// Instances in use that the frame's draw had no room for, so not drawn.
    pub instances_overflowed: u32,
    /// Lights the Froxel lists had no room for, summed over Froxels: each
    /// lights nothing in a Froxel whose list it is missing from.
    pub froxel_lights_overflowed: u32,
    /// Lights that reach a pixel past the shadow mask's bits there, summed
    /// over pixels: each casts no shadow at those pixels.
    pub shadow_mask_lights_overflowed: u32,
    /// With the `probes` Render switch on, the Probe update's hits whose
    /// triangle, fetched and placed through their Instance, misses the point
    /// their ray reached by more than their shadow rays' offset, as a static
    /// Instance moved in place does until its build is bound; 0 with it off.
    pub probe_hits_off_their_triangle: u32,
    /// The Probes disabled, as the frame's Probe update started, of the
    /// Cascade it updated; 0 in a frame without one.
    pub probes_disabled: u32,
    /// The Probes the optimizer had moved off their grid points, as the
    /// frame's Probe update started, of the Cascade it updated; 0 in a frame
    /// without one.
    pub probes_moved: u32,
    /// With the `probes` Render switch on, the lights the Light grid's cells
    /// had no room for, summed over cells: each lights no hit in a cell whose
    /// list it is missing from; 0 with it off.
    pub light_grid_lights_overflowed: u32,
    /// With the `probes` Render switch on, the point lights that reach a hit
    /// of the Probe update's rays and that it faces, past those it traces a
    /// shadow ray toward, summed over hits: each lights nothing there; 0 with
    /// it off.
    pub probe_hit_lights_overflowed: u32,
    /// With the `count_point_lights` Render switch on, the pixels where the
    /// frame drew a surface at the first sample, and the point lights their
    /// Froxels list and whose range reaches that surface, summed over those
    /// pixels; 0 with it off.
    pub lit_pixels: u32,
    pub listed_point_lights: u32,
    pub reaching_point_lights: u32,
}

/// One line per group, each a label and then `key=value` pairs, so the text
/// is both compact and machine-readable.
impl std::fmt::Display for FrameStats {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let microseconds = |time: &Duration| time.as_secs_f64() * 1e6;
        write!(
            formatter,
            "cpu_us frame={:.1}",
            microseconds(&self.cpu_frame_time)
        )?;
        for (name, time) in &self.cpu_times {
            write!(formatter, " {name}={:.1}", microseconds(time))?;
        }
        writeln!(formatter)?;
        if let Some(gpu) = &self.gpu {
            write!(
                formatter,
                "gpu_us frame={:.1}",
                microseconds(&gpu.frame_time)
            )?;
            for (pass, time) in &gpu.pass_times {
                write!(formatter, " {pass}={:.1}", microseconds(time))?;
            }
            writeln!(formatter)?;
        }
        write!(formatter, "counts draw_calls={}", self.draw_calls)?;
        if let Some(gpu) = &self.gpu {
            write!(
                formatter,
                " instances_drawn={} triangles_drawn={} instances_overflowed={} froxel_lights_overflowed={} shadow_mask_lights_overflowed={}",
                gpu.instances_drawn,
                gpu.triangles_drawn,
                gpu.instances_overflowed,
                gpu.froxel_lights_overflowed,
                gpu.shadow_mask_lights_overflowed
            )?;
            // Counted only with the `count_point_lights` Render switch on.
            if gpu.lit_pixels > 0 {
                let per_lit_pixel = |lights: u32| f64::from(lights) / f64::from(gpu.lit_pixels);
                write!(
                    formatter,
                    " lit_pixels={} listed_point_lights_per_lit_pixel={:.2} reaching_point_lights_per_lit_pixel={:.2}",
                    gpu.lit_pixels,
                    per_lit_pixel(gpu.listed_point_lights),
                    per_lit_pixel(gpu.reaching_point_lights)
                )?;
            }
        }
        if !self.static_tlas_build_time.is_zero() {
            write!(
                formatter,
                " static_tlas_build_us={:.1}",
                microseconds(&self.static_tlas_build_time)
            )?;
        }
        if let Some(frames) = self.frames_until_traced {
            write!(formatter, " frames_until_traced={frames}")?;
        }
        writeln!(
            formatter,
            " uploaded_bytes={} instances_written={} renderables_refused={} lights_overflowed={} static_instances_left_out={} small_static_instances_left_out={} moving_instances_left_out={} bends_left_out={} interior_volumes_refused={} heap_allocations={} tlas_build_allocations={} dropped_us={:.1} gpu_readbacks_skipped={}",
            self.uploaded_bytes,
            self.instances_written,
            self.renderables_refused,
            self.lights_overflowed,
            self.static_instances_left_out,
            self.small_static_instances_left_out,
            self.moving_instances_left_out,
            self.bends_left_out,
            self.interior_volumes_refused,
            self.heap_allocations,
            self.tlas_build_allocations,
            microseconds(&self.dropped_time),
            self.gpu_readbacks_skipped
        )?;
        let allocator_report_bytes = self
            .allocator_report_bytes
            .map_or("none".to_owned(), |bytes| bytes.to_string());
        write!(formatter, "gpu_memory bytes={}", self.gpu_memory_bytes)?;
        for (kind, bytes) in GpuMemoryKind::ALL.iter().zip(self.gpu_memory_bytes_by_kind) {
            write!(formatter, " {}={bytes}", kind.name())?;
        }
        writeln!(
            formatter,
            " arena_bytes_in_use={} allocator_report_bytes={allocator_report_bytes}",
            self.arena_bytes_in_use
        )
    }
}

/// Measures the frame in progress for `State`, without allocating once the
/// first frames have sized its lists.
pub(crate) struct FrameRecorder {
    pub(crate) systems: SystemTimer,
    started: Instant,
    allocations_at_start: u64,
    tlas_build_allocations_at_start: u64,
    stages: Vec<(&'static str, Duration)>,
    faults_at_start: u64,
    /// The frame's counters, CPU frame time and heap allocations; `stats`
    /// adds the CPU times of its systems and stages, and `State` the GPU
    /// memory figures, so neither is written here.
    pub(crate) counters: FrameStats,
}

impl FrameRecorder {
    pub(crate) fn new() -> Self {
        Self {
            systems: SystemTimer::default(),
            started: Instant::now(),
            allocations_at_start: 0,
            tlas_build_allocations_at_start: 0,
            stages: Vec::new(),
            faults_at_start: 0,
            counters: FrameStats::default(),
        }
    }

    /// Starts measuring a frame.
    pub(crate) fn begin(&mut self) {
        self.systems.reset();
        self.stages.clear();
        PROBE_STAGES.with(|stages| stages.borrow_mut().clear());
        PROBE_FAULTS.with(|counts| counts.borrow_mut().clear());
        self.faults_at_start = page_faults();
        self.counters = FrameStats::default();
        self.allocations_at_start = thread_allocations();
        self.tlas_build_allocations_at_start = thread_tlas_build_allocations();
        self.started = Instant::now();
    }

    /// Records the CPU time of `stage`, which began at `started`, added to
    /// what the frame already recorded of it, and returns the time this call
    /// recorded.
    pub(crate) fn stage(&mut self, stage: &'static str, started: Instant) -> Duration {
        let time = started.elapsed();
        match self.stages.iter_mut().find(|(name, _)| *name == stage) {
            Some((_, recorded)) => *recorded += time,
            None => self.stages.push((stage, time)),
        }
        time
    }

    /// Ends the frame `begin` started.
    pub(crate) fn end(&mut self) {
        self.counters.cpu_frame_time = self.started.elapsed();
        self.counters.page_faults = page_faults().saturating_sub(self.faults_at_start);
        for (name, faults) in PROBE_FAULTS.with(|counts| std::mem::take(&mut *counts.borrow_mut())) {
            match (self.counters.probe_faults.iter_mut()).find(|(stage, _)| *stage == name) {
                Some((_, recorded)) => *recorded += faults,
                None => self.counters.probe_faults.push((name, faults)),
            }
        }
        for (name, time) in PROBE_STAGES.with(|stages| std::mem::take(&mut *stages.borrow_mut())) {
            match self.stages.iter_mut().find(|(stage, _)| *stage == name) {
                Some((_, recorded)) => *recorded += time,
                None => self.stages.push((name, time)),
            }
        }
        self.counters.heap_allocations = thread_allocations() - self.allocations_at_start;
        self.counters.tlas_build_allocations =
            thread_tlas_build_allocations() - self.tlas_build_allocations_at_start;
    }

    /// Visits the CPU time of each system and stage of the last frame
    /// measured, in run order, without copying a name.
    pub(crate) fn visit_cpu_times(&self, visit: &mut dyn FnMut(&'static str, Duration)) {
        let spans = self.systems.spans();
        for &(index, time) in &spans.runs {
            visit(spans.systems[index].name, time);
        }
        for &(stage, time) in &self.stages {
            visit(stage, time);
        }
    }

    /// The stats of the last frame measured.
    pub(crate) fn stats(&self) -> FrameStats {
        let stage_times = self
            .stages
            .iter()
            .map(|&(stage, time)| (stage.to_owned(), time));
        FrameStats {
            cpu_times: self
                .systems
                .times()
                .into_iter()
                .chain(stage_times)
                .collect(),
            ..self.counters.clone()
        }
    }
}

/// CPU time per ECS system, from the span that bevy_ecs's `trace` feature
/// enters around every system run. A span reports to the subscriber that was
/// the default when it was created, so the systems created inside
/// [`Self::scope`] report here, whatever the global subscriber filters.
#[derive(Clone, Default)]
pub(crate) struct SystemTimer(Arc<Mutex<SystemSpans>>);

#[derive(Default)]
struct SystemSpans {
    /// By span ID − 1.
    systems: Vec<SystemSpan>,
    /// The runs since `reset`, in run order: span index and CPU time.
    runs: Vec<(usize, Duration)>,
}

struct SystemSpan {
    name: &'static str,
    entered: Option<Instant>,
}

impl SystemTimer {
    /// Calls `create_systems` with this timer as the default subscriber;
    /// events logged meanwhile are dropped.
    pub(crate) fn scope<T>(&self, create_systems: impl FnOnce() -> T) -> T {
        tracing::subscriber::with_default(self.clone(), create_systems)
    }

    fn spans(&self) -> MutexGuard<'_, SystemSpans> {
        // Only timings are behind the lock; a panic elsewhere leaves them valid.
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn reset(&self) {
        self.spans().runs.clear();
    }

    fn times(&self) -> Vec<(String, Duration)> {
        let spans = self.spans();
        spans
            .runs
            .iter()
            .map(|&(index, time)| (spans.systems[index].name.to_owned(), time))
            .collect()
    }
}

impl tracing::Subscriber for SystemTimer {
    fn enabled(&self, metadata: &tracing::Metadata<'_>) -> bool {
        metadata.name() == "system" && metadata.target().starts_with("bevy_ecs")
    }

    fn max_level_hint(&self) -> Option<tracing::level_filters::LevelFilter> {
        Some(tracing::level_filters::LevelFilter::INFO)
    }

    fn new_span(&self, span: &tracing::span::Attributes<'_>) -> tracing::span::Id {
        let mut name = SystemName(String::new());
        span.record(&mut name);
        let mut spans = self.spans();
        spans.systems.push(SystemSpan {
            name: interned(name.0),
            entered: None,
        });
        tracing::span::Id::from_u64(spans.systems.len() as u64)
    }

    fn record(&self, _: &tracing::span::Id, _: &tracing::span::Record<'_>) {}

    fn record_follows_from(&self, _: &tracing::span::Id, _: &tracing::span::Id) {}

    fn event(&self, _: &tracing::Event<'_>) {}

    fn enter(&self, span: &tracing::span::Id) {
        self.spans().systems[span_index(span)].entered = Some(Instant::now());
    }

    fn exit(&self, span: &tracing::span::Id) {
        let mut spans = self.spans();
        let index = span_index(span);
        if let Some(entered) = spans.systems[index].entered.take() {
            spans.runs.push((index, entered.elapsed()));
        }
    }
}

/// `name` for as long as the process lives: one copy of each, and few, as the
/// systems of every State are the same.
fn interned(name: String) -> &'static str {
    static NAMES: Mutex<BTreeSet<&'static str>> = Mutex::new(BTreeSet::new());
    let mut names = NAMES.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(&name) = names.get(name.as_str()) {
        return name;
    }
    let name: &'static str = name.leak();
    names.insert(name);
    name
}

fn span_index(span: &tracing::span::Id) -> usize {
    span.into_u64() as usize - 1
}

/// A system span's `name` field without its module path or generic
/// arguments: `fly_camera`, not `praxis::camera::fly_camera`.
struct SystemName(String);

impl tracing::field::Visit for SystemName {
    fn record_str(&mut self, field: &tracing::field::Field, value: &str) {
        if field.name() == "name" {
            let path = value.split('<').next().unwrap_or(value);
            self.0 = path.rsplit("::").next().unwrap_or(path).to_owned();
        }
    }

    fn record_debug(&mut self, _: &tracing::field::Field, _: &dyn std::fmt::Debug) {}
}

thread_local! {
    static THREAD_ALLOCATIONS: Cell<u64> = const { Cell::new(0) };
    /// Of those, the ones made inside `counting_as_tlas_build`.
    static THREAD_TLAS_BUILD_ALLOCATIONS: Cell<u64> = const { Cell::new(0) };
    /// How many `counting_as_tlas_build` calls this thread is inside.
    static TLAS_BUILD_DEPTH: Cell<u32> = const { Cell::new(0) };
}

/// Heap allocations and reallocations made so far on this thread.
fn thread_allocations() -> u64 {
    THREAD_ALLOCATIONS.with(Cell::get)
}

/// Of `thread_allocations`, those made inside `counting_as_tlas_build`.
fn thread_tlas_build_allocations() -> u64 {
    THREAD_TLAS_BUILD_ALLOCATIONS.with(Cell::get)
}

/// Runs `work`, the dynamic TLAS build, counting the heap allocations it
/// makes on this thread among the frame's and apart, as the frame's
/// `tlas_build_allocations`.
pub(crate) fn counting_as_tlas_build<R>(work: impl FnOnce() -> R) -> R {
    struct Inside;
    impl Drop for Inside {
        fn drop(&mut self) {
            TLAS_BUILD_DEPTH.with(|depth| depth.set(depth.get() - 1));
        }
    }
    TLAS_BUILD_DEPTH.with(|depth| depth.set(depth.get() + 1));
    let _inside = Inside;
    work()
}

/// The system allocator, counting allocations per thread, so a frame's count
/// is the difference between two readings on the thread that runs it.
struct CountingAllocator;

impl CountingAllocator {
    fn count(&self) {
        // `try_with`, as an allocator must not panic. The counters have no
        // destructor, so they are never gone while their thread allocates.
        let _ = THREAD_ALLOCATIONS.try_with(|count| count.set(count.get() + 1));
        if TLAS_BUILD_DEPTH.try_with(Cell::get).unwrap_or(0) > 0 {
            let _ = THREAD_TLAS_BUILD_ALLOCATIONS.try_with(|count| count.set(count.get() + 1));
        }
    }
}

// SAFETY: every method passes its arguments unchanged to `System`, which
// upholds the `GlobalAlloc` contract; counting reads no allocated memory.
unsafe impl GlobalAlloc for CountingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        self.count();
        // SAFETY: the caller meets `alloc`'s contract, which `System` shares.
        unsafe { System.alloc(layout) }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        self.count();
        // SAFETY: as for `alloc`.
        unsafe { System.alloc_zeroed(layout) }
    }

    unsafe fn realloc(&self, pointer: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        self.count();
        // SAFETY: the caller meets `realloc`'s contract, which `System` shares.
        unsafe { System.realloc(pointer, layout, new_size) }
    }

    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        // SAFETY: the caller meets `dealloc`'s contract, which `System` shares.
        unsafe { System.dealloc(pointer, layout) }
    }
}

#[global_allocator]
static ALLOCATOR: CountingAllocator = CountingAllocator;

#[cfg(test)]
mod tests {
    use super::*;

    /// Allocations inside `counting_as_tlas_build`, nested or not, count
    /// once in the thread's total and once apart; those around it count in
    /// the total only.
    #[test]
    fn a_tlas_builds_allocations_count_in_the_total_and_apart() {
        let (total, apart) = (thread_allocations(), thread_tlas_build_allocations());
        let built = counting_as_tlas_build(|| {
            let outer = std::hint::black_box(vec![1u8; 64]);
            let inner = counting_as_tlas_build(|| std::hint::black_box(vec![2u8; 64]));
            [outer, inner]
        });
        assert_eq!(thread_allocations(), total + 2);
        assert_eq!(thread_tlas_build_allocations(), apart + 2);

        let around = std::hint::black_box(vec![3u8; 64]);
        assert_eq!(thread_allocations(), total + 3);
        assert_eq!(thread_tlas_build_allocations(), apart + 2);
        drop((built, around));
    }
}
