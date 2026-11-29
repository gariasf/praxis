use std::time::{Duration, Instant};

use crate::scenes::ReferenceScene;

/// How much time the frames that one title sums up take, at least.
const PERIOD: Duration = Duration::from_millis(500);

/// What the window's title says while it has no frames to sum up.
pub fn scene_title(scene: ReferenceScene) -> String {
    format!("Praxis: {}", scene.name())
}

/// The window's title: its scene and, at most twice a second, how the frames
/// presented since the title before it went.
pub struct WindowTitle {
    scene_title: String,
    newest_frame: Option<PresentedFrame>,
    figures: FrameFigures,
}

/// The newest frame presented, whose interval ends as the next one begins.
struct PresentedFrame {
    began: Instant,
    cpu: Duration,
}

/// The frames presented since the last title, but the newest.
#[derive(Default)]
struct FrameFigures {
    frames: u32,
    /// The intervals' sum, each from a frame's beginning to the next one's,
    /// with any time between them in which no frame was drawn.
    elapsed: Duration,
    longest_interval: Duration,
    /// The CPU frames' sum.
    cpu: Duration,
    /// The sum of the GPU frames read back meanwhile, some of earlier frames.
    gpu: Duration,
    gpu_frames: u32,
}

impl WindowTitle {
    pub fn new(scene: ReferenceScene) -> Self {
        Self {
            scene_title: scene_title(scene),
            newest_frame: None,
            figures: FrameFigures::default(),
        }
    }

    /// Counts a frame presented, which `began` then and took `cpu` on the
    /// CPU, with the GPU frames of earlier ones read back during it. Returns
    /// the window's new title when one is due.
    pub fn frame_presented(
        &mut self,
        began: Instant,
        cpu: Duration,
        gpu_frames: impl Iterator<Item = Duration>,
    ) -> Option<String> {
        let figures = &mut self.figures;
        for gpu in gpu_frames {
            figures.gpu += gpu;
            figures.gpu_frames += 1;
        }
        let ended = self.newest_frame.replace(PresentedFrame { began, cpu })?;
        let interval = began - ended.began;
        figures.frames += 1;
        figures.elapsed += interval;
        figures.longest_interval = figures.longest_interval.max(interval);
        figures.cpu += ended.cpu;
        if figures.elapsed < PERIOD {
            return None;
        }

        let figures = std::mem::take(figures);
        let in_milliseconds = |time: Duration| time.as_secs_f64() * 1e3;
        let frames_per_second = f64::from(figures.frames) / figures.elapsed.as_secs_f64();
        let gpu = match figures.gpu_frames {
            0 => "n/a".to_owned(),
            gpu_frames => format!("{:.1} ms", in_milliseconds(figures.gpu / gpu_frames)),
        };
        Some(format!(
            "{} | {frames_per_second:.0} fps | worst {:.1} ms | CPU {:.1} ms | GPU {gpu}",
            self.scene_title,
            in_milliseconds(figures.longest_interval),
            in_milliseconds(figures.cpu / figures.frames),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stats::FrameRecorder;

    const fn milliseconds(count: u64) -> Duration {
        Duration::from_millis(count)
    }

    /// Frames presented one after the other.
    struct Presented {
        title: WindowTitle,
        next_begins: Instant,
    }

    impl Presented {
        fn none(scene: ReferenceScene) -> Self {
            Self {
                title: WindowTitle::new(scene),
                next_begins: Instant::now(),
            }
        }

        /// Presents a frame of `cpu` milliseconds, with the next to begin
        /// `interval` milliseconds after it. Returns the title it gave.
        fn frame(&mut self, interval: u64, cpu: u64, gpu: Option<u64>) -> Option<String> {
            let began = self.next_begins;
            self.next_begins += milliseconds(interval);
            let gpu_frames = gpu.map(milliseconds).into_iter();
            self.title
                .frame_presented(began, milliseconds(cpu), gpu_frames)
        }
    }

    #[test]
    fn a_title_sums_up_its_own_half_second_of_frames() {
        let mut presented = Presented::none(ReferenceScene::Town);
        // 47 frames 10 ms apart and one of 30 ms end at 500 ms. The GPU
        // frames of two of them are read back meanwhile.
        for frame in 0..48 {
            let interval = if frame == 46 { 30 } else { 10 };
            let cpu = if frame % 2 == 0 { 2 } else { 4 };
            let gpu = match frame {
                3 => Some(5),
                4 => Some(7),
                _ => None,
            };
            assert_eq!(presented.frame(interval, cpu, gpu), None);
        }
        // The frame that begins at 500 ms gives the title, and its own CPU
        // frame, 90 ms, belongs to the next.
        assert_eq!(
            presented.frame(10, 90, None).as_deref(),
            Some("Praxis: town | 96 fps | worst 30.0 ms | CPU 3.0 ms | GPU 6.0 ms")
        );

        for _ in 0..49 {
            assert_eq!(presented.frame(10, 40, None), None);
        }
        assert_eq!(
            presented.frame(10, 40, None).as_deref(),
            Some("Praxis: town | 100 fps | worst 10.0 ms | CPU 41.0 ms | GPU n/a")
        );
    }

    #[test]
    fn a_long_frames_interval_and_cpu_frame_are_in_one_title() {
        let mut presented = Presented::none(ReferenceScene::World);
        for _ in 0..9 {
            assert_eq!(presented.frame(10, 1, None), None);
        }
        assert_eq!(presented.frame(910, 901, None), None);
        assert_eq!(
            presented.frame(10, 1, None).as_deref(),
            Some("Praxis: world | 10 fps | worst 910.0 ms | CPU 91.0 ms | GPU n/a")
        );
    }

    #[test]
    fn a_frame_that_gives_no_title_allocates_nothing() {
        let mut presented = Presented::none(ReferenceScene::Town);
        let mut recorder = FrameRecorder::new();
        recorder.begin();
        for _ in 0..50 {
            assert!(presented.frame(10, 2, Some(3)).is_none());
        }
        recorder.end();
        assert_eq!(recorder.counters.heap_allocations, 0);
    }
}
