//! The window's Late frames and Sustained lateness, and what made them so. A
//! [`FrameMonitor`] records the frames the window shell presents, joins each
//! one's GPU stats as they are read back, then judges it by the display's
//! refresh and the frames around it, and hands what it finds over a bounded
//! channel to a thread of its own, the reporter: no frame writes a line or
//! allocates for one. The reporter also watches the redraw in progress, and
//! reports a Stall by the phase it is in while it lasts, and, given a
//! directory, writes the frames before a Late frame there for Perfetto.

mod dump;

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU8, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, SyncSender, TrySendError, sync_channel};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use crate::render::FRAMES_IN_FLIGHT;
use crate::render::readback::SLOT_COUNT;
use crate::stats::{FrameStats, GpuFrameStats};
use dump::{DumpWriter, FrameDumps};

const RECORDS: usize = 128;
const MAX_SPANS: usize = 96;
const QUIET_FRAMES: u32 = 60;

/// A Late frame's interval is over this many refresh periods, as JankStats,
/// which times a frame's rendering, calls it jank past twice the refresh
/// [ref:androidx-jankstats-jank], and over this many median intervals.
const LATE_PERIODS: f64 = 2.0;
const LATE_MEDIANS: f64 = 1.5;
/// One Late frame line is written in this time at most, and the next counts
/// those held back, as Linux's rate limit counts the messages it suppressed
/// [ref:linux-ratelimit-suppressed].
const LATE_LINE_PERIOD: Duration = Duration::from_secs(1);

/// Sustained lateness starts when the median interval of the frames presented
/// in the last `RECENT_TIME` is over `SUSTAINED_PERIODS` refresh periods, and
/// ends once it has stayed at or under `RECOVERED_PERIODS` for
/// `RECOVERED_TIME`. The median is judged only over at least
/// `SUSTAINED_FRAMES`, so one long frame alone is none.
const RECENT_TIME: Duration = Duration::from_secs(2);
const SUSTAINED_FRAMES: usize = 10;
const SUSTAINED_PERIODS: f64 = 1.05;
const RECOVERED_PERIODS: f64 = 1.02;
const RECOVERED_TIME: Duration = Duration::from_secs(5);
/// Two seconds at 1 kHz.
const RECENT_CAPACITY: usize = 2048;

/// A CPU or GPU frame within this fraction of the interval binds it.
const BOUND_FRACTION: f64 = 0.2;
/// An acquire longer than this waited for the display or the GPU.
const WAITED_ACQUIRE: Duration = Duration::from_micros(500);

const LISTED_CAUSES: usize = 3;
const CHANNEL_LINES: usize = 8;

/// A redraw in progress this long is a Stall, as Apple samples a main thread
/// unresponsive for one second [ref:apple-hang-backtrace-at-one-second], and
/// this long a long one.
const STALL: Duration = Duration::from_secs(1);
const LONG_STALL: Duration = Duration::from_secs(5);
const LOOK_PERIOD: Duration = Duration::from_millis(100);

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Phase {
    Acquire,
    Update,
    Render,
    Present,
}

const PHASES: [Phase; 4] = [Phase::Acquire, Phase::Update, Phase::Render, Phase::Present];

impl Phase {
    fn name(self) -> &'static str {
        match self {
            Phase::Acquire => "acquire",
            Phase::Update => "update",
            Phase::Render => "render",
            Phase::Present => "present",
        }
    }
}

/// The redraw in progress, as the main thread says: the count of redraws
/// begun and ended is odd while one is, as Chromium's GPU watchdog is armed
/// while its counter is [ref:chromium-gpu-watchdog-odd-counter].
#[derive(Default)]
struct Progress {
    count: AtomicU64,
    phase: AtomicU8,
}

/// The reporter's view of the redraws in progress at its looks.
#[derive(Default)]
struct StallWatch {
    watched: Option<Watched>,
    /// The count of the last redraw reported, until its end line is written.
    reported: Option<u64>,
}

struct Watched {
    count: u64,
    first_seen: Instant,
    lines_written: u8,
}

impl StallWatch {
    /// The line due at a look that finds the progress count at `count`, in
    /// `phase`.
    fn look(&mut self, count: u64, phase: Phase, now: Instant) -> Option<Line> {
        if count.is_multiple_of(2) {
            self.watched = None;
            return None;
        }
        let watched = match &mut self.watched {
            Some(watched) if watched.count == count => watched,
            watched => {
                *watched = Some(Watched {
                    count,
                    first_seen: now,
                    lines_written: 0,
                });
                return None;
            }
        };
        let stuck = now - watched.first_seen;
        let lines_due = u8::from(stuck >= STALL) + u8::from(stuck >= LONG_STALL);
        if lines_due <= watched.lines_written {
            return None;
        }
        watched.lines_written = lines_due;
        self.reported = Some(count);
        Some(Line::Stall {
            redraw: count / 2,
            phase,
            stuck,
            is_long: lines_due == 2,
        })
    }

    /// Whether the redraw `count` ends was reported; its end line is
    /// written only then.
    fn ended(&mut self, count: u64) -> bool {
        self.reported
            .take_if(|reported| *reported == count)
            .is_some()
    }
}

type Causes = [Option<(Span, u32)>; LISTED_CAUSES];

#[derive(Clone, Copy)]
struct Record {
    number: u64,
    presented: Instant,
    acquire: Duration,
    update: Duration,
    render: Duration,
    present: Duration,
    cpu_frame: Duration,
    uploaded_bytes: u64,
    chunks_loaded: u32,
    dropped_time: Duration,
    holding: bool,
    heap_allocations: u64,
    /// Since the present before its own; `None` where the frame is quiet.
    interval: Option<Duration>,
    /// The interruptions before it: it is judged by its own epoch's medians.
    epoch: u32,
    /// The display's as the frame was presented.
    refresh_period: Duration,
    /// `None` until its GPU stats are in, and for good if they were skipped.
    gpu_frame: Option<Duration>,
    /// Microseconds by span, 0 for one the frame did not run.
    times: [u32; MAX_SPANS],
}

/// A system or CPU stage, or a Timed pass, as both can share a name.
#[derive(Clone, Copy, PartialEq)]
struct Span {
    is_pass: bool,
    name: &'static str,
}

enum Line {
    LateFrame(Report),
    SustainedLateness(Report),
    LatenessEnded {
        frame: u64,
        lasted: Duration,
        dropped: u32,
    },
    Stall {
        redraw: u64,
        phase: Phase,
        stuck: Duration,
        is_long: bool,
    },
    StallEnded {
        count: u64,
        length: Duration,
        phase_times: [Duration; PHASES.len()],
    },
}

struct Report {
    record: Record,
    gpu_frame: Option<Duration>,
    interval: Duration,
    bound: &'static str,
    causes: Causes,
    held_back: u32,
    worst_held_back: Duration,
    dropped: u32,
    /// Whether the ring went to a frame dump, which the reporter writes.
    dumped: bool,
}

struct Lateness {
    began: Instant,
    recovered_since: Option<Instant>,
}

pub(crate) struct FrameMonitor {
    lines: Option<SyncSender<Line>>,
    reporter: Option<JoinHandle<()>>,
    progress: Arc<Progress>,
    /// The progress count, which only this thread writes.
    redraw_count: u64,
    /// When the redraw in progress, or the last, entered each phase.
    phases_entered: [Option<Instant>; PHASES.len()],
    refresh_period: Duration,
    last_presented: Option<Instant>,
    last_number: Option<u64>,
    epoch: u32,
    quiet_left: u32,
    /// By frame number.
    records: Vec<Option<Record>>,
    spans: Vec<Span>,
    last_line: Option<Instant>,
    held_back: u32,
    worst_held_back: Duration,
    dropped: u32,
    /// Presented and interval, of the judged frames presented in the last
    /// `RECENT_TIME`.
    recent_intervals: VecDeque<(Instant, Duration)>,
    recent_epoch: Option<u32>,
    /// When the first frame judged in `recent_epoch` began.
    recent_began: Option<Instant>,
    lateness: Option<Lateness>,
    dumps: Option<FrameDumps>,
}

impl FrameMonitor {
    /// With `dump_directory`, writes the ring there at a Late frame.
    pub(crate) fn start(
        refresh_period: Duration,
        dump_directory: Option<PathBuf>,
    ) -> std::io::Result<Self> {
        Self::start_with(refresh_period, Line::log, dump_directory)
    }

    fn start_with(
        refresh_period: Duration,
        write: fn(&Line),
        dump_directory: Option<PathBuf>,
    ) -> std::io::Result<Self> {
        let (lines, received) = sync_channel(CHANNEL_LINES);
        let mut monitor = Self::new(refresh_period, lines);
        let mut writer = None;
        if let Some(directory) = dump_directory {
            std::fs::create_dir_all(&directory).map_err(|error| {
                let message = format!("frame dumps directory {}: {error}", directory.display());
                std::io::Error::new(error.kind(), message)
            })?;
            let dumps = FrameDumps::new();
            writer = Some(dumps.writer(directory));
            monitor.dumps = Some(dumps);
        }
        let progress = Arc::clone(&monitor.progress);
        let reporter = std::thread::Builder::new()
            .name("Frame Reporter".to_owned())
            .spawn(move || report(&received, &progress, write, writer.as_ref()))?;
        monitor.reporter = Some(reporter);
        Ok(monitor)
    }

    fn new(refresh_period: Duration, lines: SyncSender<Line>) -> Self {
        Self {
            lines: Some(lines),
            reporter: None,
            progress: Arc::default(),
            redraw_count: 0,
            phases_entered: [None; PHASES.len()],
            refresh_period,
            last_presented: None,
            last_number: None,
            epoch: 0,
            quiet_left: QUIET_FRAMES,
            records: vec![None; RECORDS],
            spans: Vec::with_capacity(MAX_SPANS),
            last_line: None,
            held_back: 0,
            worst_held_back: Duration::ZERO,
            dropped: 0,
            recent_intervals: VecDeque::with_capacity(RECENT_CAPACITY),
            recent_epoch: None,
            recent_began: None,
            lateness: None,
            dumps: None,
        }
    }

    /// Judges the frames after it by `refresh_period`, as those of a
    /// display that refreshes at another rate.
    pub(crate) fn set_refresh_period(&mut self, refresh_period: Duration) {
        if refresh_period != self.refresh_period {
            self.refresh_period = refresh_period;
            self.interrupt();
        }
    }

    /// Makes the next frames quiet: the time since the last one presented
    /// is not theirs.
    pub(crate) fn interrupt(&mut self) {
        self.last_presented = None;
        self.epoch += 1;
        self.quiet_left = QUIET_FRAMES;
    }

    /// A redraw begins `at`, in its acquire.
    pub(crate) fn redraw_began(&mut self, at: Instant) {
        self.phases_entered = [Some(at), None, None, None];
        self.progress
            .phase
            .store(Phase::Acquire as u8, Ordering::Relaxed);
        self.redraw_count += 1;
        self.progress
            .count
            .store(self.redraw_count, Ordering::Release);
    }

    pub(crate) fn redraw_entered(&mut self, phase: Phase, at: Instant) {
        self.phases_entered[phase as usize] = Some(at);
        self.progress.phase.store(phase as u8, Ordering::Relaxed);
    }

    /// The redraw in progress ends `at`; one a Stall long sends its end
    /// line, which the reporter writes if it reported the Stall.
    pub(crate) fn redraw_ended(&mut self, at: Instant) {
        let count = self.redraw_count;
        self.redraw_count += 1;
        self.progress
            .count
            .store(self.redraw_count, Ordering::Release);
        let Some(began) = self.phases_entered[0] else {
            return;
        };
        if at - began < STALL {
            return;
        }
        let mut phase_times = [Duration::ZERO; PHASES.len()];
        let mut next = at;
        for (time, entered) in phase_times.iter_mut().zip(self.phases_entered).rev() {
            if let Some(entered) = entered {
                *time = next - entered;
                next = entered;
            }
        }
        // The reporter may not write it, so the count it would clear stays.
        let dropped = self.dropped;
        let ended = Line::StallEnded {
            count,
            length: at - began,
            phase_times,
        };
        if self.send(ended) {
            self.dropped = dropped;
        }
    }

    pub(crate) fn finish(&mut self) {
        if let Some(last) = self.last_number.take() {
            for number in (last + 1).saturating_sub(SLOT_COUNT)..=last {
                self.judge_due(number);
            }
        }
        drop(self.lines.take());
        if let Some(reporter) = self.reporter.take() {
            reporter.join().ok();
        }
    }

    /// `marks`: the redraw's start, then the ends of its acquire, update, render and present.
    pub(crate) fn frame_presented(
        &mut self,
        number: u64,
        marks: [Instant; 5],
        counters: &FrameStats,
        gpu_frames: &[GpuFrameStats],
        cpu_times: impl FnOnce(&mut dyn FnMut(&'static str, Duration)),
    ) {
        let [began, acquired, updated, rendered, presented] = marks;
        self.last_number = Some(number);
        let last_presented = self.last_presented.replace(presented);
        let interval = last_presented
            .filter(|_| self.quiet_left == 0)
            .map(|last| presented - last);
        self.quiet_left = self.quiet_left.saturating_sub(1);

        let mut times = [0; MAX_SPANS];
        let spans = &mut self.spans;
        cpu_times(&mut |name, time| add_time(spans, &mut times, false, name, time));
        self.records[slot(number)] = Some(Record {
            number,
            presented,
            acquire: acquired - began,
            update: updated - acquired,
            render: rendered - updated,
            present: presented - rendered,
            cpu_frame: counters.cpu_frame_time,
            uploaded_bytes: counters.uploaded_bytes,
            chunks_loaded: counters.chunks_loaded,
            dropped_time: counters.dropped_time,
            holding: counters.holding,
            heap_allocations: counters.heap_allocations,
            interval,
            epoch: self.epoch,
            refresh_period: self.refresh_period,
            gpu_frame: None,
            times,
        });
        for gpu_frame in gpu_frames {
            if let Some(dumps) = &mut self.dumps {
                dumps.read_back(gpu_frame);
            }
            let record = self.records[slot(gpu_frame.frame)].as_mut();
            if let Some(record) = record.filter(|record| record.number == gpu_frame.frame) {
                record.gpu_frame = Some(gpu_frame.frame_time);
                for (name, time) in gpu_frame.pass_times {
                    add_time(&mut self.spans, &mut record.times, true, name, time);
                }
            }
        }
        // This frame takes the readback slot of the one `SLOT_COUNT` before
        // it: its GPU stats are in, were skipped, or come too late to judge by.
        if let Some(due) = number.checked_sub(SLOT_COUNT) {
            self.judge_due(due);
        }
    }

    fn judge_due(&mut self, number: u64) {
        if let Some(record) = self.record(number).copied()
            && let Some(interval) = record.interval
        {
            self.judge(record, interval);
        }
    }

    fn record(&self, number: u64) -> Option<&Record> {
        let record = self.records[slot(number)].as_ref();
        record.filter(|record| record.number == number)
    }

    fn judge(&mut self, record: Record, interval: Duration) {
        self.follow_lateness(&record, interval);
        let seconds = interval.as_secs_f64();
        if seconds <= LATE_PERIODS * record.refresh_period.as_secs_f64() {
            return;
        }
        let median = self.median_of(record.epoch, |kept| kept.interval.map(micros));
        if seconds <= LATE_MEDIANS * f64::from(median) / 1e6 {
            return;
        }
        if self.lateness.is_some()
            && self.is_recent_full(record.presented)
            && self.is_recent_median_over(seconds / LATE_MEDIANS)
        {
            return;
        }
        let since_last = self.last_line.map(|last| record.presented - last);
        if since_last.is_some_and(|since| since < LATE_LINE_PERIOD) {
            self.held_back += 1;
            self.worst_held_back = self.worst_held_back.max(interval);
            return;
        }
        let dumps = self.dumps.as_mut();
        let dumped = dumps.is_some_and(|dumps| dumps.fill(&record, &self.records, &self.spans));
        let report = Report {
            held_back: self.held_back,
            worst_held_back: self.worst_held_back,
            dumped,
            ..self.report(record, interval)
        };
        if self.send(Line::LateFrame(report)) {
            self.last_line = Some(record.presented);
            self.held_back = 0;
            self.worst_held_back = Duration::ZERO;
            if let Some(dumps) = self.dumps.as_mut().filter(|_| dumped) {
                dumps.made(record.presented);
            }
        }
    }

    fn follow_lateness(&mut self, record: &Record, interval: Duration) {
        if self.recent_epoch != Some(record.epoch) {
            self.recent_epoch = Some(record.epoch);
            self.recent_began = record.presented.checked_sub(interval);
            if let Some(lateness) = &mut self.lateness {
                lateness.recovered_since = None;
            }
        }
        if self.recent_intervals.len() == RECENT_CAPACITY {
            self.recent_intervals.pop_front();
        }
        self.recent_intervals
            .push_back((record.presented, interval));
        while let Some(&(presented, _)) = self.recent_intervals.front()
            && record.presented.duration_since(presented) >= RECENT_TIME
        {
            self.recent_intervals.pop_front();
        }
        if !self.is_recent_full(record.presented) {
            return;
        }

        let limit = match self.lateness {
            None => SUSTAINED_PERIODS,
            Some(_) => RECOVERED_PERIODS,
        };
        let is_over = self.is_recent_median_over(limit * record.refresh_period.as_secs_f64());
        match &mut self.lateness {
            None if is_over => {
                self.lateness = Some(Lateness {
                    began: record.presented,
                    recovered_since: None,
                });
                let report = self.report(*record, self.recent_median());
                self.send(Line::SustainedLateness(report));
            }
            None => {}
            Some(lateness) if is_over => lateness.recovered_since = None,
            Some(lateness) => {
                let since = *lateness.recovered_since.get_or_insert(record.presented);
                if record.presented - since >= RECOVERED_TIME {
                    let lasted = since - lateness.began;
                    self.lateness = None;
                    self.send(Line::LatenessEnded {
                        frame: record.number,
                        lasted,
                        dropped: self.dropped,
                    });
                }
            }
        }
    }

    /// Whether the recent intervals are enough to judge by at `newest`.
    fn is_recent_full(&self, newest: Instant) -> bool {
        let time = self.recent_began.map(|began| newest - began);
        self.recent_intervals.len() >= SUSTAINED_FRAMES
            && time.is_some_and(|time| time >= RECENT_TIME)
    }

    /// Whether the recent intervals' lower median is over `limit` seconds:
    /// more than half of them are.
    fn is_recent_median_over(&self, limit: f64) -> bool {
        let over = self.recent_intervals.iter();
        let over = over.filter(|(_, interval)| interval.as_secs_f64() > limit);
        2 * over.count() > self.recent_intervals.len()
    }

    fn recent_median(&self) -> Duration {
        let mut intervals = [0; RECENT_CAPACITY];
        let count = self.recent_intervals.len();
        for (kept, (_, interval)) in intervals.iter_mut().zip(&self.recent_intervals) {
            *kept = micros(*interval);
        }
        Duration::from_micros(u64::from(lower_median(&mut intervals[..count])))
    }

    fn report(&self, record: Record, interval: Duration) -> Report {
        // Its acquire may have waited for the GPU to finish a frame in flight
        // before it.
        let first = record.number.saturating_sub(FRAMES_IN_FLIGHT as u64);
        let gpu = (first..=record.number)
            .filter_map(|number| self.record(number))
            .filter(|kept| kept.epoch == record.epoch && kept.gpu_frame.is_some())
            .max_by_key(|kept| kept.gpu_frame);
        let gpu_frame = gpu.and_then(|gpu| gpu.gpu_frame);
        Report {
            record,
            gpu_frame,
            interval,
            bound: bound(&record, gpu_frame, interval),
            causes: self.causes(&record, gpu),
            held_back: 0,
            worst_held_back: Duration::ZERO,
            dropped: self.dropped,
            dumped: false,
        }
    }

    /// Whether the reporter took `line`; one it had no room for is counted.
    fn send(&mut self, line: Line) -> bool {
        let Some(lines) = &self.lines else {
            return false;
        };
        match lines.try_send(line) {
            Ok(()) => {
                self.dropped = 0;
                true
            }
            Err(TrySendError::Full(_)) => {
                self.dropped += 1;
                false
            }
            // The reporter panicked: nothing writes lines any more.
            Err(TrySendError::Disconnected(_)) => false,
        }
    }

    fn causes(&self, record: &Record, gpu: Option<&Record>) -> Causes {
        let mut causes = [None; LISTED_CAUSES];
        for (index, &span) in self.spans.iter().enumerate() {
            // A frame whose GPU stats are not in holds no time of any pass.
            let median = self.median_of(record.epoch, |kept| {
                (!span.is_pass || kept.gpu_frame.is_some()).then_some(kept.times[index])
            });
            let timed = if span.is_pass { gpu } else { Some(record) };
            let excess = timed.map_or(0, |timed| timed.times[index].saturating_sub(median));
            let is_larger =
                |listed: &Option<(Span, u32)>| listed.is_none_or(|(_, most)| most < excess);
            if let Some(place) = causes.iter().position(is_larger).filter(|_| excess > 0) {
                causes[place..].rotate_right(1);
                causes[place] = Some((span, excess));
            }
        }
        causes
    }

    /// The lower median over `epoch`'s frames that were not quiet; 0 of none.
    fn median_of(&self, epoch: u32, value: impl Fn(&Record) -> Option<u32>) -> u32 {
        let mut values = [0; RECORDS];
        let mut count = 0;
        let judged = self.records.iter().flatten();
        let judged = judged.filter(|kept| kept.epoch == epoch && kept.interval.is_some());
        for value in judged.filter_map(value) {
            values[count] = value;
            count += 1;
        }
        lower_median(&mut values[..count])
    }
}

impl Drop for FrameMonitor {
    fn drop(&mut self) {
        self.finish();
    }
}

/// Writes the lines `received`, the dumps they made, and the Stalls the
/// progress shows at a look every `LOOK_PERIOD`, until the monitor is gone.
fn report(
    received: &Receiver<Line>,
    progress: &Progress,
    write: fn(&Line),
    writer: Option<&DumpWriter>,
) {
    let mut watch = StallWatch::default();
    loop {
        match received.recv_timeout(LOOK_PERIOD) {
            Ok(Line::StallEnded { count, .. }) if !watch.ended(count) => {}
            Ok(line) => {
                write(&line);
                line.write_dump(writer);
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
        let count = progress.count.load(Ordering::Acquire);
        let phase = PHASES[usize::from(progress.phase.load(Ordering::Relaxed))];
        if let Some(line) = watch.look(count, phase, Instant::now()) {
            write(&line);
        }
    }
}

fn slot(number: u64) -> usize {
    (number % RECORDS as u64) as usize
}

fn add_time(
    spans: &mut Vec<Span>,
    times: &mut [u32; MAX_SPANS],
    is_pass: bool,
    name: &'static str,
    time: Duration,
) {
    let span = Span { is_pass, name };
    let listed = spans.iter().position(|listed| *listed == span);
    let index = listed.unwrap_or(spans.len());
    if index == MAX_SPANS {
        return;
    }
    if listed.is_none() {
        spans.push(span);
    }
    times[index] = times[index].saturating_add(micros(time));
}

/// 0 of none.
fn lower_median(values: &mut [u32]) -> u32 {
    match values.len() {
        0 => 0,
        count => *values.select_nth_unstable((count - 1) / 2).1,
    }
}

fn micros(time: Duration) -> u32 {
    u32::try_from(time.as_micros()).unwrap_or(u32::MAX)
}

fn bound(record: &Record, gpu_frame: Option<Duration>, interval: Duration) -> &'static str {
    let is_near =
        |time: Duration| time.as_secs_f64() >= (1.0 - BOUND_FRACTION) * interval.as_secs_f64();
    match (gpu_frame.is_some_and(is_near), is_near(record.cpu_frame)) {
        (true, true) => "gpu and cpu",
        (true, false) => "gpu",
        (false, true) => "cpu",
        (false, false) if record.acquire > WAITED_ACQUIRE => "present",
        (false, false) => "unknown",
    }
}

fn milliseconds(time: Duration) -> String {
    format!("{:.1}", time.as_secs_f64() * 1e3)
}

impl Line {
    fn write_dump(&self, writer: Option<&DumpWriter>) {
        if let (Line::LateFrame(report), Some(writer)) = (self, writer)
            && report.dumped
        {
            writer.write(report.record.number);
        }
    }

    fn log(&self) {
        match self {
            Line::LateFrame(report) => report.log("Late frame"),
            Line::SustainedLateness(report) => report.log("Sustained lateness"),
            Line::LatenessEnded {
                frame,
                lasted,
                dropped,
            } => tracing::info!(
                frame,
                lasted_s = %format_args!("{:.1}", lasted.as_secs_f64()),
                lines_dropped = (*dropped > 0).then_some(*dropped),
                "Sustained lateness ended"
            ),
            Line::Stall {
                redraw,
                phase,
                stuck,
                is_long,
            } => {
                let stuck_s = format_args!("{:.1}", stuck.as_secs_f64());
                let phase = phase.name();
                if *is_long {
                    tracing::error!(redraw, phase = %phase, stuck_s = %stuck_s, "Stall");
                } else {
                    tracing::warn!(redraw, phase = %phase, stuck_s = %stuck_s, "Stall");
                }
            }
            Line::StallEnded {
                count,
                length,
                phase_times,
            } => {
                let [acquire, update, render, present] = phase_times.map(milliseconds);
                tracing::info!(
                    redraw = count / 2,
                    length_s = %format_args!("{:.1}", length.as_secs_f64()),
                    acquire_ms = %acquire,
                    update_ms = %update,
                    render_ms = %render,
                    present_ms = %present,
                    "Stall ended"
                );
            }
        }
    }
}

impl Report {
    /// `interval_ms` is the frame's interval in a Late frame line, the recent
    /// intervals' median in a Sustained lateness line.
    fn log(&self, message: &str) {
        let record = &self.record;
        let periods = self.interval.as_secs_f64() / record.refresh_period.as_secs_f64();
        let held_back = (self.held_back > 0).then_some(self.held_back);
        let worst = held_back.map(|_| milliseconds(self.worst_held_back));
        tracing::warn!(
            frame = record.number,
            interval_ms = %milliseconds(self.interval),
            refresh_periods = %format_args!("{periods:.2}"),
            bound = %self.bound,
            causes = %self.causes_text(),
            cpu_ms = %milliseconds(record.cpu_frame),
            gpu_ms = %self.gpu_frame.map_or("n/a".to_owned(), milliseconds),
            acquire_ms = %milliseconds(record.acquire),
            update_ms = %milliseconds(record.update),
            render_ms = %milliseconds(record.render),
            present_ms = %milliseconds(record.present),
            uploaded_bytes = record.uploaded_bytes,
            chunks_loaded = record.chunks_loaded,
            dropped_ms = %milliseconds(record.dropped_time),
            holding = record.holding,
            heap_allocations = record.heap_allocations,
            held_back,
            worst_held_back_ms = worst.map(tracing::field::display),
            lines_dropped = (self.dropped > 0).then_some(self.dropped),
            "{message}"
        );
    }

    fn causes_text(&self) -> String {
        let named = self.causes.iter().flatten().map(|(span, excess)| {
            let side = if span.is_pass { "gpu" } else { "cpu" };
            let excess = milliseconds(Duration::from_micros(u64::from(*excess)));
            format!("{side}.{} +{excess} ms", span.name)
        });
        named.collect::<Vec<_>>().join(", ")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;
    use std::sync::Mutex;
    use std::sync::mpsc::Receiver;

    use serde_json::Value;

    use crate::assets::pools::tests::logged;
    use crate::render::TIMED_PASSES;
    use crate::stats::FrameRecorder;

    const SIXTY_HZ: Duration = Duration::from_nanos(16_666_667);
    const NO_LINES: [&str; 0] = [];

    const fn millis(count: u64) -> Duration {
        Duration::from_millis(count)
    }

    #[derive(Clone, Copy)]
    struct Frame {
        interval: Duration,
        acquire: Duration,
        cpu: Duration,
        gpu: Option<Duration>,
        cpu_times: [(&'static str, Duration); 2],
        pass_times: [(&'static str, Duration); 2],
    }

    const fn after(interval: Duration) -> Frame {
        Frame {
            interval,
            acquire: millis(1),
            cpu: millis(2),
            gpu: Some(millis(5)),
            cpu_times: [("upload", millis(1)), ("encode", millis(1))],
            pass_times: [("lit_pass", millis(3)), ("depth_prepass", millis(1))],
        }
    }

    const ON_TIME: Frame = after(Duration::from_micros(16_670));

    /// Each frame's GPU stats are read back `SLOT_COUNT` frames later.
    struct Window {
        monitor: FrameMonitor,
        lines: Receiver<Line>,
        now: Instant,
        frames: Vec<Frame>,
        writer: Option<DumpWriter>,
    }

    impl Window {
        fn on(refresh_period: Duration) -> Self {
            let (sender, lines) = sync_channel(CHANNEL_LINES);
            Self {
                monitor: FrameMonitor::new(refresh_period, sender),
                lines,
                now: Instant::now(),
                frames: Vec::with_capacity(4096),
                writer: None,
            }
        }

        fn dumping(directory: &Path) -> Self {
            let mut window = Self::on(SIXTY_HZ);
            let dumps = FrameDumps::new();
            window.writer = Some(dumps.writer(directory.to_owned()));
            window.monitor.dumps = Some(dumps);
            window
        }

        fn present(&mut self, frame: Frame) {
            self.now += frame.interval;
            let number = self.frames.len() as u64;
            self.frames.push(frame);
            let counters = FrameStats {
                cpu_frame_time: frame.cpu,
                uploaded_bytes: 4096,
                ..FrameStats::default()
            };
            let updated = self.now - millis(1);
            let acquired = updated - millis(1);
            let began = acquired - frame.acquire;
            let marks = [began, acquired, updated, self.now, self.now];
            let read_back = number.checked_sub(SLOT_COUNT).and_then(|number| {
                let frame = &self.frames[number as usize];
                let mut pass_times = [("", Duration::ZERO); TIMED_PASSES.len()];
                pass_times[..2].copy_from_slice(&frame.pass_times);
                Some(GpuFrameStats {
                    frame: number,
                    frame_time: frame.gpu?,
                    pass_times,
                    ..GpuFrameStats::default()
                })
            });
            let read_back = read_back.as_slice();
            let monitor = &mut self.monitor;
            monitor.frame_presented(number, marks, &counters, read_back, |visit| {
                for (name, time) in frame.cpu_times {
                    visit(name, time);
                }
            });
        }

        fn run(&mut self, count: usize, frame: Frame) -> Vec<String> {
            (0..count).for_each(|_| self.present(frame));
            let lines = self.lines.try_iter();
            let writer = self.writer.as_ref();
            let written = |line: Line| {
                line.log();
                line.write_dump(writer);
            };
            lines.map(|line| logged(|| written(line)).1).collect()
        }

        fn once(&mut self, frame: Frame) -> Vec<String> {
            self.run(1, frame);
            self.run(20, ON_TIME)
        }
    }

    fn steady_window() -> Window {
        let mut window = Window::on(SIXTY_HZ);
        assert_eq!(window.run(300, ON_TIME), NO_LINES);
        window
    }

    fn assert_line(lines: &[String], fields: &[&str]) {
        assert_eq!(lines.len(), 1, "{lines:?}");
        for field in fields {
            assert!(lines[0].contains(field), "no {field}: {}", lines[0]);
        }
    }

    #[test]
    fn frames_at_or_near_the_refresh_are_no_line() {
        assert_eq!(steady_window().run(1_000, ON_TIME), NO_LINES);
        assert_eq!(steady_window().once(after(millis(30))), NO_LINES);
        let mut window = Window::on(SIXTY_HZ);
        for _ in 0..200 {
            assert_eq!(window.run(9, ON_TIME), NO_LINES);
            assert_eq!(window.run(1, after(millis(20))), NO_LINES);
        }
    }

    #[test]
    fn one_long_frame_is_one_late_frame_line() {
        let mut window = steady_window();
        let lines = window.once(after(millis(50)));
        assert_line(&lines, &["WARN", "Late frame", "frame=300 "]);
        assert_line(&lines, &["interval_ms=50.0", "refresh_periods=3.00"]);
        assert_line(&lines, &["uploaded_bytes=4096"]);
        assert!(!lines[0].contains("held_back"), "{}", lines[0]);
        assert_eq!(window.run(300, ON_TIME), NO_LINES);
    }

    #[test]
    fn sixty_late_frames_in_a_second_are_one_line_and_the_next_carries_the_count() {
        let period = Duration::from_nanos(4_166_667);
        let mut window = Window::on(period);
        assert_eq!(window.run(300, after(period)), NO_LINES);
        let mut lines = Vec::new();
        for late in 0..60 {
            let interval = if late == 30 { 12 } else { 9 };
            lines.extend(window.run(1, after(millis(interval))));
            lines.extend(window.run(1, after(period)));
        }
        lines.extend(window.run(20, after(period)));
        assert_line(&lines, &["Late frame"]);
        assert!(!lines[0].contains("held_back"), "{}", lines[0]);

        assert_eq!(window.run(500, after(period)), NO_LINES);
        let mut lines = window.run(1, after(millis(9)));
        lines.extend(window.run(20, after(period)));
        assert_line(&lines, &["held_back=59", "worst_held_back_ms=12.0"]);

        assert_eq!(window.run(500, after(period)), NO_LINES);
        let mut lines = window.run(1, after(millis(9)));
        lines.extend(window.run(20, after(period)));
        assert_line(&lines, &["Late frame"]);
        assert!(!lines[0].contains("held_back"), "{}", lines[0]);
    }

    #[test]
    fn a_late_frame_names_its_bound_and_the_spans_that_grew_the_most_in_order() {
        let late = after(millis(50));
        let mut cases = [
            ("gpu", late),
            ("cpu", late),
            ("gpu and cpu", late),
            ("present", late),
            ("unknown", late),
        ];
        (cases[0].1.gpu, cases[2].1.gpu) = (Some(millis(45)), Some(millis(45)));
        (cases[1].1.cpu, cases[2].1.cpu) = (millis(45), millis(45));
        cases[3].1.acquire = millis(30);
        cases[4].1.acquire = Duration::from_micros(100);
        for (bound, frame) in cases {
            let lines = steady_window().once(frame);
            assert_line(&lines, &[&format!("bound={bound} causes=")]);
        }

        let slow = Frame {
            cpu_times: [("upload", millis(1)), ("encode", millis(6))],
            pass_times: [("lit_pass", millis(20)), ("depth_prepass", millis(9))],
            ..late
        };
        assert_line(
            &steady_window().once(slow),
            &["causes=gpu.lit_pass +17.0 ms, gpu.depth_prepass +8.0 ms, cpu.encode +5.0 ms"],
        );
    }

    #[test]
    fn a_frame_whose_gpu_stats_were_skipped_is_reported() {
        let skipped = Frame {
            gpu: None,
            ..after(millis(16))
        };
        let mut window = steady_window();
        window.run(FRAMES_IN_FLIGHT, skipped);
        let late = Frame {
            cpu: millis(45),
            interval: millis(50),
            ..skipped
        };
        assert_line(&window.once(late), &["bound=cpu", "gpu_ms=n/a"]);

        let mut window = steady_window();
        window.run(80, skipped);
        let slow = Frame {
            pass_times: [("lit_pass", millis(20)), ("depth_prepass", millis(1))],
            ..after(millis(50))
        };
        assert_line(&window.once(slow), &["causes=gpu.lit_pass +17.0 ms"]);
    }

    #[test]
    fn a_late_frame_that_waited_for_a_frame_in_flight_is_bound_by_its_gpu_frame() {
        let mut window = steady_window();
        // Its acquire, two frames later, waits for this one's passes.
        window.run(
            1,
            Frame {
                gpu: Some(millis(60)),
                pass_times: [("lit_pass", millis(55)), ("depth_prepass", millis(1))],
                ..ON_TIME
            },
        );
        window.run(1, ON_TIME);
        let waited = Frame {
            acquire: millis(55),
            ..after(millis(60))
        };
        let lines = window.once(waited);
        assert_line(&lines, &["frame=302 ", "gpu_ms=60.0"]);
        assert_line(&lines, &["bound=gpu causes=gpu.lit_pass +52.0 ms"]);
    }

    #[test]
    fn the_reporter_has_written_every_line_when_its_monitor_is_dropped() {
        static WRITTEN: Mutex<Vec<u64>> = Mutex::new(Vec::new());
        let mut window = steady_window();
        let write = |line: &Line| {
            if let Line::LateFrame(report) = line {
                WRITTEN.lock().unwrap().push(report.record.number);
            }
        };
        window.monitor = FrameMonitor::start_with(SIXTY_HZ, write, None).unwrap();
        window.run(300, ON_TIME);
        window.once(after(millis(50)));
        drop(window);
        assert_eq!(*WRITTEN.lock().unwrap(), [600]);
    }

    #[test]
    fn the_frames_after_startup_and_an_interruption_are_quiet() {
        let mut window = Window::on(SIXTY_HZ);
        window.run(QUIET_FRAMES as usize - 1, ON_TIME);
        assert_eq!(window.once(after(millis(500))), NO_LINES, "startup");
        window.run(300, ON_TIME);
        window.monitor.interrupt();
        // Judged by its own medians from then on, not those of the frames
        // before, so a steady 40 ms is no Late frame.
        assert_line(&window.run(300, after(millis(40))), &["Sustained lateness"]);
        assert_line(
            &window.once(after(millis(90))),
            &["Late frame", "interval_ms=90.0"],
        );
    }

    #[test]
    fn a_steady_interval_past_the_refresh_is_one_sustained_lateness_line() {
        let mut window = steady_window();
        let lines = window.run(600, after(Duration::from_micros(18_300)));
        assert_line(&lines, &["WARN", "Sustained lateness", "interval_ms=18.3"]);
        assert_line(&lines, &["refresh_periods=1.10", "bound=present"]);
        let between = after(Duration::from_micros(17_200));
        assert_eq!(
            window.run(600, between),
            NO_LINES,
            "not yet back at the refresh"
        );

        let mut window = steady_window();
        let uneven =
            [18_300, 18_300, 25_000].map(|microseconds| after(Duration::from_micros(microseconds)));
        let lines: Vec<_> = (0..200)
            .flat_map(|_| uneven.map(|frame| window.run(1, frame)))
            .flatten()
            .collect();
        assert_line(&lines, &["Sustained lateness", "interval_ms=18.3"]);
    }

    #[test]
    fn sustained_lateness_waits_for_two_seconds_of_frames_after_an_interruption() {
        let mut window = steady_window();
        window.monitor.interrupt();
        let late = after(Duration::from_micros(18_300));
        assert_eq!(window.run(QUIET_FRAMES as usize + 100, late), NO_LINES);
        assert_line(&window.run(20, late), &["Sustained lateness"]);
    }

    #[test]
    fn a_frame_no_later_than_the_recent_ones_is_no_late_frame_while_lateness_lasts() {
        let mut window = steady_window();
        let lines = window.run(900, after(millis(40)));
        let started = lines
            .iter()
            .position(|line| line.contains("Sustained lateness"));
        assert_eq!(
            started.map(|started| started + 1),
            Some(lines.len()),
            "{lines:?}"
        );
        assert!(lines.len() > 1, "a Late frame before it: {lines:?}");

        assert_line(
            &window.once(after(millis(3_000))),
            &["Late frame", "interval_ms=3000.0"],
        );
    }

    #[test]
    fn sustained_lateness_ends_with_its_duration_once_the_refresh_holds_for_five_seconds() {
        let mut window = steady_window();
        let late = after(Duration::from_micros(18_300));
        window.run(300, late);
        // Late again before five seconds: the five start over.
        assert_eq!(window.run(240, ON_TIME), NO_LINES);
        assert_eq!(window.run(150, late), NO_LINES);
        assert_eq!(window.run(300, ON_TIME), NO_LINES);
        let lines = window.run(120, ON_TIME);
        assert_line(
            &lines,
            &["INFO", "Sustained lateness ended", "lasted_s=12.1"],
        );
        assert_eq!(window.run(600, ON_TIME), NO_LINES);
    }

    #[test]
    fn one_long_frame_alone_is_no_sustained_lateness() {
        let mut window = steady_window();
        assert_line(&window.once(after(millis(6_200))), &["Late frame"]);
        assert_eq!(window.run(600, ON_TIME), NO_LINES);
    }

    #[test]
    fn a_new_refresh_period_judges_the_frames_after_it() {
        let mut window = steady_window();
        window.monitor.set_refresh_period(SIXTY_HZ);
        assert_line(&window.once(after(millis(50))), &["Late frame"]);
        window.run(300, ON_TIME);
        // Judged after the change, by the refresh it was presented at.
        window.present(after(millis(30)));
        window.monitor.set_refresh_period(SIXTY_HZ / 2);
        assert_eq!(window.run(QUIET_FRAMES as usize, ON_TIME), NO_LINES);
        assert_line(
            &window.run(300, ON_TIME),
            &["Sustained lateness", "refresh_periods=2.00"],
        );
    }

    #[test]
    fn the_frames_still_due_are_judged_as_the_monitor_finishes() {
        let mut window = steady_window();
        window.run(1, after(millis(50)));
        window.monitor.finish();
        assert_line(&window.run(0, ON_TIME), &["interval_ms=50.0", "gpu_ms=n/a"]);
    }

    #[test]
    fn lines_past_the_channels_room_are_dropped_and_counted() {
        let mut window = steady_window();
        for _ in 0..CHANNEL_LINES + 3 {
            window.present(after(millis(50)));
            (0..72).for_each(|_| window.present(ON_TIME));
        }
        assert_eq!(window.lines.try_iter().count(), CHANNEL_LINES);
        window.monitor.redraw_began(window.now);
        window.monitor.redraw_ended(window.now + millis(2_000));
        assert_eq!(window.lines.try_iter().count(), 1, "an end line");
        assert_line(&window.once(after(millis(50))), &["lines_dropped=3"]);
        window.run(72, ON_TIME);
        let lines = window.once(after(millis(50)));
        assert!(!lines[0].contains("lines_dropped"), "{}", lines[0]);
    }

    #[test]
    fn judging_a_frame_allocates_nothing_with_lines_sent_and_one_held_back() {
        let mut window = steady_window();
        window.monitor.dumps = Some(FrameDumps::new());
        let mut recorder = FrameRecorder::new();
        recorder.begin();
        for _ in 0..2 {
            window.present(after(millis(50)));
            (0..20).for_each(|_| window.present(ON_TIME));
        }
        let held_back = window.monitor.held_back;
        (0..300).for_each(|_| window.present(after(Duration::from_micros(18_300))));
        recorder.end();
        assert_eq!(recorder.counters.heap_allocations, 0);
        assert_eq!((held_back, window.lines.try_iter().count()), (1, 2));
    }

    fn dump_directory(name: &str) -> std::path::PathBuf {
        let name = format!("praxis-frame-dumps-{}-{name}", std::process::id());
        let directory = std::env::temp_dir().join(name);
        std::fs::remove_dir_all(&directory).ok();
        std::fs::create_dir_all(&directory).unwrap();
        directory
    }

    fn dumps_in(directory: &Path) -> usize {
        std::fs::read_dir(directory).unwrap().count()
    }

    #[test]
    fn a_late_frame_dumps_the_ring_as_slices_and_counter_tracks() {
        let directory = dump_directory("ring");
        let mut window = Window::dumping(&directory);
        window.run(300, ON_TIME);
        assert_line(
            &window.once(after(millis(50))),
            &["Late frame", "frame=300 "],
        );
        let name = format!("praxis-{}-late-frame-300.json", std::process::id());
        let file = std::fs::read(directory.join(name)).unwrap();
        let trace: Value = serde_json::from_slice(&file).unwrap();
        std::fs::remove_dir_all(&directory).unwrap();

        let events = trace["traceEvents"].as_array().unwrap();
        let named = |name: &'static str| events.iter().filter(move |event| event["name"] == name);
        let frames: Vec<&Value> = events
            .iter()
            .filter(|event| event["name"].as_str().unwrap().starts_with("frame "))
            .collect();
        let last = 300 + SLOT_COUNT;
        let numbers: Vec<u64> = frames
            .iter()
            .map(|frame| frame["args"]["frame"].as_u64().unwrap())
            .collect();
        assert_eq!(
            numbers,
            (last + 1 - RECORDS as u64..=last).collect::<Vec<_>>()
        );
        let microseconds = |event: &Value, field| event[field].as_f64().unwrap();
        for pair in frames.windows(2) {
            let end = microseconds(pair[0], "ts") + microseconds(pair[0], "dur");
            assert!(end <= microseconds(pair[1], "ts") + 1e-3, "{pair:?}");
        }
        for (phase, time) in [
            ("acquire", 1_000.0),
            ("update", 1_000.0),
            ("render", 1_000.0),
        ] {
            let phases: Vec<&Value> = named(phase).collect();
            assert_eq!(phases.len(), RECORDS, "{phase}");
            for (slice, frame) in phases.iter().zip(&frames) {
                let start = microseconds(slice, "ts");
                let end = start + microseconds(slice, "dur");
                assert!((microseconds(slice, "dur") - time).abs() < 1e-3, "{slice}");
                assert!(start >= microseconds(frame, "ts") - 1e-3, "{slice} {frame}");
                let frame_end = microseconds(frame, "ts") + microseconds(frame, "dur");
                assert!(end <= frame_end + 1e-3, "{slice} {frame}");
            }
        }
        assert_eq!(named("present").count(), RECORDS);

        let values = |name: &'static str, key: &str| -> Vec<u64> {
            let counters = named(name).filter(|event| event["ph"] == "C");
            counters
                .map(|event| event["args"][key].as_u64().unwrap())
                .collect()
        };
        assert_eq!(values("cpu.upload", "us"), [1_000; RECORDS]);
        assert_eq!(values("cpu.encode", "us"), [1_000; RECORDS]);
        assert_eq!(values("uploaded_bytes", "bytes"), [4096; RECORDS]);
        assert_eq!(values("chunks_loaded", "chunks"), [0; RECORDS]);
        let read_back = RECORDS - SLOT_COUNT as usize;
        assert_eq!(values("gpu.lit_pass", "us"), vec![3_000; read_back]);
        assert_eq!(values("gpu.depth_prepass", "us"), vec![1_000; read_back]);

        let trigger = frames[frames.len() - 1 - SLOT_COUNT as usize];
        assert_eq!(trigger["args"]["trigger"], "Late frame");
        assert_eq!(trigger["args"]["frame"], 300);
        let gpu = &trigger["args"]["gpu"];
        assert_eq!(gpu["frame_time_us"], 5_000);
        let first_pass = &gpu["pass_times"][0];
        assert_eq!(
            (&first_pass["pass"], &first_pass["us"]),
            (&"lit_pass".into(), &3_000.into())
        );
    }

    #[test]
    fn dumps_are_ten_seconds_apart_and_stop_at_twenty_with_a_line() {
        let directory = dump_directory("gap");
        let mut window = Window::dumping(&directory);
        window.run(300, ON_TIME);
        let mut lines = Vec::new();
        // A Late frame every 6.05 s: every other one is dumped.
        for _ in 0..4 {
            lines.extend(window.once(after(millis(50))));
            lines.extend(window.run(340, ON_TIME));
        }
        assert_eq!(dumps_in(&directory), 2);
        // Then every 10.4 s.
        for _ in 0..30 {
            lines.extend(window.once(after(millis(50))));
            lines.extend(window.run(600, ON_TIME));
        }
        assert_eq!(dumps_in(&directory), 20);
        std::fs::remove_dir_all(&directory).unwrap();
        let late_frames = lines.iter().filter(|line| line.contains("Late frame"));
        assert_eq!(late_frames.count(), 34);
        let stopped = lines
            .iter()
            .filter(|line| line.contains("Frame dumps stopped"));
        assert_eq!(stopped.count(), 1, "{lines:?}");
    }

    #[test]
    fn a_monitor_given_no_directory_dumps_nothing() {
        let mut window = steady_window();
        window.present(after(millis(50)));
        (0..20).for_each(|_| window.present(ON_TIME));
        let lines: Vec<Line> = window.lines.try_iter().collect();
        assert!(matches!(
            lines[..],
            [Line::LateFrame(Report { dumped: false, .. })]
        ));
    }

    /// The lines of a watch that looks every `LOOK_PERIOD` for `time` while
    /// the count and phase hold.
    fn watch_lines(
        watch: &mut StallWatch,
        now: &mut Instant,
        count: u64,
        phase: Phase,
        time: Duration,
    ) -> Vec<String> {
        let mut lines = Vec::new();
        let end = *now + time;
        while *now < end {
            *now += LOOK_PERIOD;
            if let Some(line) = watch.look(count, phase, *now) {
                lines.push(logged(|| line.log()).1);
            }
        }
        lines
    }

    #[test]
    fn the_time_between_frames_is_no_stall() {
        let mut watch = StallWatch::default();
        let mut now = Instant::now();
        let lines = watch_lines(&mut watch, &mut now, 2, Phase::Present, millis(10_000));
        assert_eq!(lines, NO_LINES);
    }

    #[test]
    fn a_stuck_frame_is_a_warning_at_one_second_and_an_error_at_five_and_no_more() {
        let mut watch = StallWatch::default();
        let mut now = Instant::now();
        let stuck = |watch: &mut StallWatch, now: &mut Instant, time| {
            watch_lines(watch, now, 7, Phase::Render, millis(time))
        };
        assert_eq!(stuck(&mut watch, &mut now, 1_000), NO_LINES);
        let warning = stuck(&mut watch, &mut now, 100);
        assert_line(
            &warning,
            &["WARN", "Stall", "redraw=3 ", "phase=render", "stuck_s=1.0"],
        );
        assert_eq!(stuck(&mut watch, &mut now, 3_900), NO_LINES);
        let error = stuck(&mut watch, &mut now, 100);
        assert_line(
            &error,
            &["ERROR", "Stall", "redraw=3 ", "phase=render", "stuck_s=5.0"],
        );
        assert_eq!(stuck(&mut watch, &mut now, 60_000), NO_LINES);
        assert!(watch.ended(7));
        assert!(!watch.ended(7), "one end line");
    }

    #[test]
    fn a_frame_that_starts_and_ends_between_two_looks_is_never_a_stall() {
        let mut watch = StallWatch::default();
        let mut now = Instant::now();
        for count in [1, 3, 5, 6, 7, 8, 9] {
            let lines = watch_lines(&mut watch, &mut now, count, Phase::Update, LOOK_PERIOD);
            assert_eq!(lines, NO_LINES);
            now += millis(4_000);
        }
        assert!(!watch.ended(9));
    }

    #[test]
    fn a_stall_ends_with_its_length_and_each_phase_time() {
        let mut window = steady_window();
        let began = window.now;
        let mut redraw = |phase_times: [u64; PHASES.len()]| {
            let mut at = began;
            window.monitor.redraw_began(at);
            for (phase, time) in PHASES.into_iter().zip(phase_times) {
                if phase != Phase::Acquire {
                    window.monitor.redraw_entered(phase, at);
                }
                at += millis(time);
            }
            window.monitor.redraw_ended(at);
            let lines = window.lines.try_iter();
            lines
                .map(|line| logged(|| line.log()).1)
                .collect::<Vec<_>>()
        };
        assert_eq!(redraw([1, 2, 900, 3]), NO_LINES, "under a second");
        let lines = redraw([1, 2, 7_000, 3]);
        assert_line(
            &lines,
            &[
                "INFO",
                "Stall ended",
                "redraw=1 ",
                "length_s=7.0",
                "acquire_ms=1.0 update_ms=2.0 render_ms=7000.0 present_ms=3.0",
            ],
        );
    }
}
