//! The window's Late frames and what made them so. A [`FrameMonitor`] records
//! the frames the window shell presents, joins each one's GPU stats as they
//! are read back, then judges it by the display's refresh and the frames
//! around it, and hands what it finds over a bounded channel to a thread of
//! its own, the reporter: no frame writes a line or allocates for one.

use std::sync::mpsc::{SyncSender, TrySendError, sync_channel};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use crate::render::FRAMES_IN_FLIGHT;
use crate::render::readback::SLOT_COUNT;
use crate::stats::{FrameStats, GpuFrameStats};

/// The frames kept, by whose medians a frame is judged.
const RECORDS: usize = 128;
/// The systems, stages and Timed passes that records time, at most.
const MAX_SPANS: usize = 96;
/// Frames not judged after startup, a reconfigured surface or redraws that
/// drew nothing.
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

/// The CPU or the GPU binds a frame whose interval its time is this close
/// to, and an acquire longer than the wait threshold waited.
const BOUND_FRACTION: f64 = 0.2;
const WAITED_ACQUIRE: Duration = Duration::from_micros(500);

/// The spans a line names, those that most exceed their medians.
const LISTED_CAUSES: usize = 3;
/// The lines the reporter can be behind by before more are dropped.
const CHANNEL_LINES: usize = 8;

/// The spans a line names, with the microseconds they exceeded their medians by.
type Causes = [Option<(Span, u32)>; LISTED_CAUSES];

/// What presenting a frame measured of it, and the counters that explain it.
#[derive(Clone, Copy)]
struct Record {
    /// How many frames the Renderer rendered before it.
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

/// A Late frame for the reporter, with the Late frames held back and the lines
/// dropped since the line before it.
struct Line {
    record: Record,
    gpu_frame: Option<Duration>,
    interval: Duration,
    refresh_period: Duration,
    bound: &'static str,
    causes: Causes,
    held_back: u32,
    worst_held_back: Duration,
    dropped: u32,
}

/// Judges the frames the window presents, and sends a line for each Late one.
pub(crate) struct FrameMonitor {
    lines: Option<SyncSender<Line>>,
    reporter: Option<JoinHandle<()>>,
    refresh_period: Duration,
    last_presented: Option<Instant>,
    epoch: u32,
    quiet_left: u32,
    /// By frame number.
    records: Vec<Option<Record>>,
    spans: Vec<Span>,
    last_line: Option<Instant>,
    held_back: u32,
    worst_held_back: Duration,
    dropped: u32,
}

impl FrameMonitor {
    /// A monitor of a display that refreshes every `refresh_period`, whose
    /// lines a thread of its own writes.
    pub(crate) fn start(refresh_period: Duration) -> std::io::Result<Self> {
        Self::start_with(refresh_period, Line::log)
    }

    fn start_with(refresh_period: Duration, write: fn(&Line)) -> std::io::Result<Self> {
        let (lines, received) = sync_channel(CHANNEL_LINES);
        let reporter = std::thread::Builder::new()
            .name("Frame Reporter".to_owned())
            .spawn(move || received.iter().for_each(|line| write(&line)))?;
        Ok(Self::new(refresh_period, lines, Some(reporter)))
    }

    fn new(
        refresh_period: Duration,
        lines: SyncSender<Line>,
        reporter: Option<JoinHandle<()>>,
    ) -> Self {
        Self {
            lines: Some(lines),
            reporter,
            refresh_period,
            last_presented: None,
            epoch: 0,
            quiet_left: QUIET_FRAMES,
            records: vec![None; RECORDS],
            spans: Vec::with_capacity(MAX_SPANS),
            last_line: None,
            held_back: 0,
            worst_held_back: Duration::ZERO,
            dropped: 0,
        }
    }

    /// Makes the next frames quiet: the time since the last one presented
    /// is not theirs.
    pub(crate) fn interrupt(&mut self) {
        self.last_presented = None;
        self.epoch += 1;
        self.quiet_left = QUIET_FRAMES;
    }

    /// Writes the lines still in the channel and ends the reporter.
    pub(crate) fn finish(&mut self) {
        drop(self.lines.take());
        if let Some(reporter) = self.reporter.take() {
            reporter.join().ok();
        }
    }

    /// Records frame `number` presented, whose redraw began at the first of
    /// `marks` and whose acquire, update, render and present ended at the
    /// others, the GPU stats read back as it was drawn and what `cpu_times`
    /// visits of its systems and stages, and judges the frame whose GPU
    /// stats are due by now.
    pub(crate) fn frame_presented(
        &mut self,
        number: u64,
        marks: [Instant; 5],
        counters: &FrameStats,
        gpu_frames: &[GpuFrameStats],
        cpu_times: impl FnOnce(&mut dyn FnMut(&'static str, Duration)),
    ) {
        let [began, acquired, updated, rendered, presented] = marks;
        let last_presented = self.last_presented.replace(presented);
        let interval = last_presented
            .filter(|_| self.quiet_left == 0)
            .map(|last| presented - last);
        self.quiet_left = self.quiet_left.saturating_sub(1);

        let mut times = [0; MAX_SPANS];
        let spans = &mut self.spans;
        cpu_times(&mut |name, time| add_time(spans, &mut times, Span { is_pass: false, name }, time));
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
            gpu_frame: None,
            times,
        });
        for gpu_frame in gpu_frames {
            let record = self.records[slot(gpu_frame.frame)].as_mut();
            if let Some(record) = record.filter(|record| record.number == gpu_frame.frame) {
                record.gpu_frame = Some(gpu_frame.frame_time);
                for (name, time) in gpu_frame.pass_times {
                    add_time(&mut self.spans, &mut record.times, Span { is_pass: true, name }, time);
                }
            }
        }
        // This frame takes the readback slot of the one `SLOT_COUNT` before
        // it: its GPU stats are in, were skipped, or come too late to judge by.
        if let Some(due) = number.checked_sub(SLOT_COUNT)
            && let Some(record) = self.record(due).copied()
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
        let seconds = interval.as_secs_f64();
        if seconds <= LATE_PERIODS * self.refresh_period.as_secs_f64() {
            return;
        }
        let median = self.median_of(record.epoch, |kept| kept.interval.map(micros));
        if seconds <= LATE_MEDIANS * f64::from(median) / 1e6 {
            return;
        }
        let since_last = self.last_line.map(|last| record.presented - last);
        if since_last.is_some_and(|since| since < LATE_LINE_PERIOD) {
            self.held_back += 1;
            self.worst_held_back = self.worst_held_back.max(interval);
            return;
        }
        // Its acquire may have waited for the GPU to finish a frame in flight
        // before it.
        let first = record.number.saturating_sub(FRAMES_IN_FLIGHT as u64);
        let gpu = (first..=record.number)
            .filter_map(|number| self.record(number))
            .filter(|kept| kept.epoch == record.epoch && kept.gpu_frame.is_some())
            .max_by_key(|kept| kept.gpu_frame);
        let gpu_frame = gpu.and_then(|gpu| gpu.gpu_frame);
        let line = Line {
            record,
            gpu_frame,
            interval,
            refresh_period: self.refresh_period,
            bound: bound(&record, gpu_frame, interval),
            causes: self.causes(&record, gpu),
            held_back: self.held_back,
            worst_held_back: self.worst_held_back,
            dropped: self.dropped,
        };
        let Some(lines) = &self.lines else { return };
        match lines.try_send(line) {
            Ok(()) => {
                self.last_line = Some(record.presented);
                (self.held_back, self.dropped) = (0, 0);
                self.worst_held_back = Duration::ZERO;
            }
            Err(TrySendError::Full(_)) => self.dropped += 1,
            // The reporter panicked: nothing writes lines any more.
            Err(TrySendError::Disconnected(_)) => {}
        }
    }

    /// The spans of `record` that most exceed their medians, its passes as
    /// `gpu` timed them.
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

    /// The lower median of what `value` gives of `epoch`'s frames kept that
    /// were not quiet; 0 of none.
    fn median_of(&self, epoch: u32, value: impl Fn(&Record) -> Option<u32>) -> u32 {
        let mut values = [0; RECORDS];
        let mut count = 0;
        let judged = self.records.iter().flatten();
        let judged = judged.filter(|kept| kept.epoch == epoch && kept.interval.is_some());
        for value in judged.filter_map(value) {
            values[count] = value;
            count += 1;
        }
        match count {
            0 => 0,
            _ => *values[..count].select_nth_unstable((count - 1) / 2).1,
        }
    }
}

impl Drop for FrameMonitor {
    fn drop(&mut self) {
        self.finish();
    }
}

fn slot(number: u64) -> usize {
    (number % RECORDS as u64) as usize
}

/// Adds `time` to what `times` holds of `span`, listing it if `spans` has room.
fn add_time(spans: &mut Vec<Span>, times: &mut [u32; MAX_SPANS], span: Span, time: Duration) {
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

fn micros(time: Duration) -> u32 {
    u32::try_from(time.as_micros()).unwrap_or(u32::MAX)
}

/// What a frame's interval was bound by: the GPU or the CPU whose time is
/// near it, else the present where its acquire waited, else unknown.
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
    fn log(&self) {
        let record = &self.record;
        let periods = self.interval.as_secs_f64() / self.refresh_period.as_secs_f64();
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
            "Late frame"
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
    use std::sync::Mutex;
    use std::sync::mpsc::Receiver;

    use crate::assets::pools::tests::logged;
    use crate::render::TIMED_PASSES;
    use crate::stats::FrameRecorder;

    const SIXTY_HZ: Duration = Duration::from_nanos(16_666_667);
    const NO_LINES: [&str; 0] = [];

    const fn millis(count: u64) -> Duration {
        Duration::from_millis(count)
    }

    /// A frame presented `interval` after the one before it, the GPU and the
    /// CPU far from binding it.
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
            cpu_times: [("upload", Duration::from_micros(500)), ("encode", millis(1))],
            pass_times: [("lit_pass", millis(3)), ("depth_prepass", millis(1))],
        }
    }

    const ON_TIME: Frame = after(Duration::from_micros(16_670));

    /// Frames presented to a monitor, each one's GPU stats read back
    /// `SLOT_COUNT` frames later.
    struct Window {
        monitor: FrameMonitor,
        lines: Receiver<Line>,
        now: Instant,
        frames: Vec<Frame>,
    }

    impl Window {
        fn on(refresh_period: Duration) -> Self {
            let (sender, lines) = sync_channel(CHANNEL_LINES);
            Self {
                monitor: FrameMonitor::new(refresh_period, sender, None),
                lines,
                now: Instant::now(),
                frames: Vec::with_capacity(4096),
            }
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
            let marks = [
                acquired - frame.acquire,
                acquired,
                updated,
                self.now,
                self.now,
            ];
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

        /// Presents `frame` `count` times, then the lines sent since the last call.
        fn run(&mut self, count: usize, frame: Frame) -> Vec<String> {
            (0..count).for_each(|_| self.present(frame));
            let lines = self.lines.try_iter();
            lines.map(|line| logged(|| line.log()).1).collect()
        }

        /// The lines of `frame` presented once among frames on time, and the
        /// frames after it.
        fn once(&mut self, frame: Frame) -> Vec<String> {
            self.run(1, frame);
            self.run(20, ON_TIME)
        }
    }

    /// A window on a display of 60 Hz that has shown 300 frames on time.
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
        // One in ten at 1.2 periods.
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
        // At 240 Hz, 9 ms is over two refresh periods: 60 frames of it, the
        // 12 ms one held back, take under a second.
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
            cpu_times: [("upload", Duration::from_micros(500)), ("encode", millis(6))],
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
        assert_line(
            &lines,
            &["frame=302 ", "bound=gpu causes=gpu.lit_pass +52.0 ms", "gpu_ms=60.0"],
        );
    }

    #[test]
    fn the_reporter_has_written_every_line_when_its_monitor_is_dropped() {
        static WRITTEN: Mutex<Vec<u64>> = Mutex::new(Vec::new());
        let mut window = steady_window();
        let write = |line: &Line| WRITTEN.lock().unwrap().push(line.record.number);
        window.monitor = FrameMonitor::start_with(SIXTY_HZ, write).unwrap();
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
        // before, so a steady 40 ms is no line.
        assert_eq!(window.run(300, after(millis(40))), NO_LINES);
        assert_line(&window.once(after(millis(90))), &["interval_ms=90.0"]);
    }

    #[test]
    fn lines_past_the_channels_room_are_dropped_and_counted() {
        let mut window = steady_window();
        // Each over a second after the last, so that none is held back.
        for _ in 0..CHANNEL_LINES + 3 {
            window.present(after(millis(50)));
            (0..72).for_each(|_| window.present(ON_TIME));
        }
        assert_eq!(window.lines.try_iter().count(), CHANNEL_LINES);
        assert_line(&window.once(after(millis(50))), &["lines_dropped=3"]);
    }

    #[test]
    fn judging_a_frame_allocates_nothing_with_a_line_sent_and_one_held_back() {
        let mut window = steady_window();
        let mut recorder = FrameRecorder::new();
        recorder.begin();
        for _ in 0..2 {
            window.present(after(millis(50)));
            (0..20).for_each(|_| window.present(ON_TIME));
        }
        recorder.end();
        assert_eq!(recorder.counters.heap_allocations, 0);
        assert_eq!(
            (window.monitor.held_back, window.lines.try_iter().count()),
            (1, 1)
        );
    }
}
