//! A frame dump: the monitor's ring as a Late frame found it, written as
//! Trace Event Format JSON for Perfetto. The frame thread copies the ring into
//! a dump made before the first frame, and the reporter writes it out.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::{PHASES, RECORDS, Record, Span, micros, slot};
use crate::stats::GpuFrameStats;

const DUMP_GAP: Duration = Duration::from_secs(10);
const MAX_DUMPS: u32 = 20;

pub(super) struct Dump {
    trigger: u64,
    /// Counted from 1; 0 before the first.
    number: u32,
    records: Vec<Option<Record>>,
    spans: Vec<Span>,
    gpu_stats: Option<GpuFrameStats>,
}

/// The frame thread's side of the dumps.
pub(super) struct FrameDumps {
    dump: Arc<Mutex<Dump>>,
    /// By frame number, as the records.
    gpu_stats: Vec<Option<GpuFrameStats>>,
    made: u32,
    last_made: Option<Instant>,
}

impl FrameDumps {
    pub(super) fn new() -> Self {
        let dump = Dump {
            trigger: 0,
            number: 0,
            records: vec![None; RECORDS],
            spans: Vec::with_capacity(super::MAX_SPANS),
            gpu_stats: None,
        };
        let dump = Arc::new(Mutex::new(dump));
        // Some platforms allocate a mutex at its first lock: not on a frame.
        drop(dump.lock());
        Self {
            dump,
            gpu_stats: vec![None; RECORDS],
            made: 0,
            last_made: None,
        }
    }

    pub(super) fn writer(&self, directory: PathBuf) -> DumpWriter {
        DumpWriter {
            directory,
            dump: Arc::clone(&self.dump),
        }
    }

    pub(super) fn read_back(&mut self, stats: &GpuFrameStats) {
        self.gpu_stats[slot(stats.frame)] = Some(*stats);
    }

    /// Whether a dump is due for the Late frame `trigger`, which then holds
    /// `records` and `spans`; it counts once `made` says it was sent.
    pub(super) fn fill(
        &mut self,
        trigger: &Record,
        records: &[Option<Record>],
        spans: &[Span],
    ) -> bool {
        let is_early = self
            .last_made
            .is_some_and(|last| trigger.presented - last < DUMP_GAP);
        if self.made == MAX_DUMPS || is_early {
            return false;
        }
        // Held only while the reporter writes, at least `DUMP_GAP` before
        // the next is due.
        let Ok(mut dump) = self.dump.try_lock() else {
            return false;
        };
        dump.trigger = trigger.number;
        dump.number = self.made + 1;
        dump.records.copy_from_slice(records);
        dump.spans.clear();
        dump.spans.extend_from_slice(spans);
        let stats = self.gpu_stats[slot(trigger.number)];
        dump.gpu_stats = stats.filter(|stats| stats.frame == trigger.number);
        true
    }

    pub(super) fn made(&mut self, presented: Instant) {
        self.made += 1;
        self.last_made = Some(presented);
    }
}

/// The reporter's side of the dumps.
pub(super) struct DumpWriter {
    directory: PathBuf,
    dump: Arc<Mutex<Dump>>,
}

impl DumpWriter {
    pub(super) fn write(&self, frame: u64) {
        let Ok(dump) = self.dump.lock() else {
            return;
        };
        if dump.number == 0 || dump.trigger != frame {
            return;
        }
        let path = self.directory.join(format!("late-frame-{frame}.json"));
        let written = serde_json::to_vec(&trace(&dump))
            .map_err(std::io::Error::from)
            .and_then(|json| std::fs::write(&path, json));
        let path = path.display();
        match written {
            Ok(()) => tracing::info!(path = %path, "Frame dump written"),
            Err(error) => tracing::error!(path = %path, %error, "Frame dump not written"),
        }
        if dump.number == MAX_DUMPS {
            tracing::warn!(
                dumps = MAX_DUMPS,
                directory = %self.directory.display(),
                "Frame dumps stopped: no more this run"
            );
        }
    }
}

/// A slice per frame holding one per phase, which Perfetto nests by time
/// [ref:perfetto-chrome-json-nesting]; a counter track per stage and pass,
/// as their times have no start, a value a frame. Times are microseconds
/// [ref:trace-event-format-complete-and-counter].
fn trace(dump: &Dump) -> Value {
    let mut records: Vec<&Record> = dump.records.iter().flatten().collect();
    records.sort_by_key(|record| record.number);
    let phase_times =
        |record: &Record| [record.acquire, record.update, record.render, record.present];
    let began = |record: &Record| record.presented - phase_times(record).iter().sum::<Duration>();
    let origin = records.first().map(|&first| began(first));
    let at = |instant: Instant| origin.map_or(0.0, |origin| microseconds(instant - origin));

    let mut events = vec![json!({
        "name": "thread_name", "ph": "M", "pid": 1, "tid": 1, "args": {"name": "Frames"},
    })];
    let slice = |name: String, start: Instant, time: Duration, args: Value| {
        json!({
            "name": name, "ph": "X", "pid": 1, "tid": 1,
            "ts": at(start), "dur": microseconds(time), "args": args,
        })
    };
    let counter = |name: String, start: Instant, key: &str, value: u64| json!({"name": name, "ph": "C", "pid": 1, "ts": at(start), "args": {key: value}});
    for record in records {
        let start = began(record);
        let mut args = json!({"frame": record.number});
        if record.number == dump.trigger {
            args["trigger"] = json!("Late frame");
            args["gpu"] = dump.gpu_stats.as_ref().map_or(Value::Null, gpu_args);
        }
        let name = format!("frame {}", record.number);
        events.push(slice(name, start, record.presented - start, args));
        let mut phase_start = start;
        for (phase, time) in PHASES.into_iter().zip(phase_times(record)) {
            events.push(slice(phase.name().to_owned(), phase_start, time, json!({})));
            phase_start += time;
        }
        for (span, &time) in dump.spans.iter().zip(&record.times) {
            if span.is_pass && record.gpu_frame.is_none() {
                continue;
            }
            let side = if span.is_pass { "gpu" } else { "cpu" };
            let name = format!("{side}.{}", span.name);
            events.push(counter(name, start, "us", u64::from(time)));
        }
        let uploaded = record.uploaded_bytes;
        events.push(counter(
            "uploaded_bytes".to_owned(),
            start,
            "bytes",
            uploaded,
        ));
        let loaded = u64::from(record.chunks_loaded);
        events.push(counter("chunks_loaded".to_owned(), start, "chunks", loaded));
    }
    json!({"traceEvents": events, "displayTimeUnit": "ms"})
}

/// In the order the passes ran.
fn gpu_args(stats: &GpuFrameStats) -> Value {
    let passes = stats.pass_times.iter().filter(|(name, _)| !name.is_empty());
    let passes: Vec<Value> = passes
        .map(|&(name, time)| json!({"pass": name, "us": micros(time)}))
        .collect();
    json!({
        "frame_time_us": micros(stats.frame_time),
        "gate_time_us": micros(stats.gate_time),
        "lit_pass_wait_us": micros(stats.lit_pass_wait),
        "instances_drawn": stats.instances_drawn,
        "triangles_drawn": stats.triangles_drawn,
        "phase_two_triangles_drawn": stats.phase_two_triangles_drawn,
        "instances_overflowed": stats.instances_overflowed,
        "froxel_lights_overflowed": stats.froxel_lights_overflowed,
        "shadow_mask_lights_overflowed": stats.shadow_mask_lights_overflowed,
        "pass_times": passes,
    })
}

fn microseconds(time: Duration) -> f64 {
    time.as_secs_f64() * 1e6
}
