//! The stability measure: how a Motion path's frames change from one to the
//! next where a reference render does not. `Aliasing` scores one still frame
//! against the same supersampled reference.

use super::{Configuration, box_filtered, linear_table, percentile};
use crate::capture::{FrameWait, ProbeHold, ReadBack, render_frames_into};
use crate::gpu::GpuContext;
use crate::render::RenderSwitches;
use crate::scenes::{MOTION_PATH_HELD_FRAMES, MotionPath};
use crate::time::SIXTY_HERTZ;

/// A held frame steps where a pixel's excess change passes this, in linear
/// light, a fraction of white.
const STEP_SIZE: f64 = 0.01;

/// A Motion path's stability. A pixel's excess change between two frames is
/// the root mean square of its three channels' change in linear light less
/// the same pixel's change in a reference. In motion the reference is the
/// path rendered at three times the size and box-filtered 3x3 in linear
/// light: what both renders share cancels, the Probes' steps among it.
/// Held still after the stop, it is the path at the same size with its
/// Probes held until they converge on the stop frame, so the excess change
/// is the Probes' steps. The pair arriving at
/// the stop frame, between the two references, is in neither part. Figures
/// are in millionths of white, so they compare as integers.
#[derive(Clone, Debug, PartialEq)]
pub struct Stability {
    pub path: MotionPath,
    /// The pairs of frames scored in motion.
    pub moving_pairs: u32,
    /// The root mean square of every pixel's excess change over them.
    pub moving_rmse: u64,
    /// The largest of their 99th percentile pixel excess changes.
    pub moving_worst_p99: u64,
    pub moving_largest: u64,
    /// The pairs of frames scored held still after the stop.
    pub held_pairs: u32,
    /// The largest excess change of a pixel between two held frames.
    pub held_largest: u64,
    /// The last held frame, counted from the stop, with a pixel's excess
    /// change over `STEP_SIZE`.
    pub last_step: Option<u32>,
    /// The pairs in motion with a pixel's excess change over `STEP_SIZE`.
    pub moving_steps: u32,
    /// The largest distance of a held frame's pixel from the settled
    /// reference's, the root mean square of its channels in linear light.
    pub settled_largest: u64,
    /// The last held frame, counted from the stop, with a pixel farther than
    /// `STEP_SIZE` from the settled reference's.
    pub last_unsettled: Option<u32>,
    /// With `PRAXIS_STABILITY_CONVERGED` set, the moving part scored against
    /// the path at the same size with its Probes held until they converge on
    /// every frame, so its excess change is the Probes' steps in motion.
    pub converged: Option<Box<Stability>>,
}

/// Renders `path` at `Configuration::CI`'s size, the size `Aliasing`
/// captures, and its references, as `switches` set, and scores it. Every
/// render holds its Probes until they converge on the first frame, and
/// every frame waits for the Chunk streamer to report Settled and for the
/// static TLAS, so two runs on one adapter read the same.
pub fn stability(
    context: &GpuContext,
    path: MotionPath,
    switches: RenderSwitches,
) -> anyhow::Result<Stability> {
    let (width, height) = (Configuration::CI.width, Configuration::CI.height);
    let scene = path.scene();
    let stop = path.stop_frame();
    let last_frame = stop + MOTION_PATH_HELD_FRAMES;
    let render = |scale: u32,
                  read_back: &[u32],
                  held: &[u32],
                  read: &mut dyn FnMut(Vec<u8>) -> anyhow::Result<()>| {
        render_frames_into(
            context,
            scene,
            glam::DVec3::ZERO,
            &|frame| path.camera_at(frame),
            width * scale,
            height * scale,
            0..=*read_back.last().unwrap_or(&0),
            read_back,
            ReadBack::Target,
            scene.frame_delta(),
            RenderSwitches {
                wait_for_static_tlas: true,
                ..switches
            },
            FrameWait::Block,
            ..,
            ProbeHold::Frames(held),
            read,
        )
        .map(|_| ())
    };
    let mut small = Vec::new();
    let every_frame: Vec<u32> = (0..=last_frame).collect();
    render(1, &every_frame, &[0], &mut |pixels| {
        small.push(pixels);
        Ok(())
    })?;
    let mut scorer = Scorer::new(path, &small, width as usize);
    render(
        3,
        &every_frame[..stop as usize],
        &[0],
        &mut |supersampled| {
            scorer.add_supersampled(&supersampled);
            Ok(())
        },
    )?;
    render(
        1,
        &every_frame[stop as usize..],
        &[0, stop],
        &mut |settled| {
            scorer.add_settled(&settled);
            Ok(())
        },
    )?;
    let converged = if std::env::var_os("PRAXIS_STABILITY_CONVERGED").is_some() {
        let mut converged_scorer = Scorer::new(path, &small, width as usize);
        let moving = &every_frame[..stop as usize];
        render(1, moving, moving, &mut |converged| {
            converged_scorer.add_settled(&converged);
            Ok(())
        })?;
        converged_scorer.write_series("converged")?;
        Some(Box::new(converged_scorer.finish()))
    } else {
        None
    };
    scorer.write_series("references")?;
    Ok(Stability {
        converged,
        ..scorer.finish()
    })
}

/// Scores the references' frames, in order, against `small`'s.
struct Scorer<'small> {
    path: MotionPath,
    /// The frame the path stops on.
    stop: usize,
    small: &'small [Vec<u8>],
    width: usize,
    linear: [f64; 256],
    /// The last reference frame, each pixel's channels in linear light.
    previous: Option<Vec<[f64; 3]>>,
    frame: usize,
    moving_squared_sum: f64,
    moving_pixels: u64,
    moving_worst_p99: f64,
    moving_largest: f64,
    held_largest: f64,
    last_step: Option<u32>,
    moving_steps: u32,
    settled_largest: f64,
    last_unsettled: Option<u32>,
    /// Each held frame's largest and 99th percentile distance from the
    /// settled reference.
    settling: Vec<(usize, f64, f64)>,
    /// Each scored pair's later frame, largest and 99th percentile excess
    /// change.
    series: Vec<(usize, f64, f64)>,
}

impl<'small> Scorer<'small> {
    /// `small` holds every frame of `path`, RGBA8 sRGB-encoded rows of
    /// `width` pixels.
    fn new(path: MotionPath, small: &'small [Vec<u8>], width: usize) -> Self {
        Self {
            path,
            stop: path.stop_frame() as usize,
            small,
            width,
            linear: linear_table(),
            previous: None,
            frame: 0,
            moving_squared_sum: 0.0,
            moving_pixels: 0,
            moving_worst_p99: 0.0,
            moving_largest: 0.0,
            held_largest: 0.0,
            last_step: None,
            moving_steps: 0,
            settled_largest: 0.0,
            last_unsettled: None,
            settling: Vec::new(),
            series: Vec::new(),
        }
    }

    /// Writes the series, as CSV, to `<name>.csv` in the directory
    /// `PRAXIS_STABILITY_SERIES` names, if it is set.
    fn write_series(&self, name: &str) -> anyhow::Result<()> {
        let Some(directory) = std::env::var_os("PRAXIS_STABILITY_SERIES") else {
            return Ok(());
        };
        for (series, file_name) in [(&self.series, name), (&self.settling, "settling")] {
            let mut csv = String::from("frame,largest,p99\n");
            for (frame, largest, ninety_ninth_percentile) in series {
                csv += &format!("{frame},{largest:.6},{ninety_ninth_percentile:.6}\n");
            }
            let file = std::path::Path::new(&directory)
                .join(format!("{}-{file_name}.csv", self.path.name()));
            std::fs::write(file, csv)?;
        }
        Ok(())
    }

    /// Scores the next frame of the moving reference, three times the small
    /// frames' width and height.
    fn add_supersampled(&mut self, supersampled: &[u8]) {
        self.add(box_filtered(supersampled, self.width, &self.linear));
    }

    /// Scores the next frame of the held reference, the small frames' size.
    fn add_settled(&mut self, settled: &[u8]) {
        let linear = &self.linear;
        let pixels = settled.as_chunks::<4>().0.iter();
        let in_linear_light =
            |color: &[u8; 4]| [0, 1, 2].map(|channel| linear[color[channel] as usize]);
        self.add(pixels.map(in_linear_light).collect());
    }

    fn add(&mut self, reference: Vec<[f64; 3]>) {
        let frame = self.frame;
        self.frame += 1;
        if frame >= self.stop {
            let small = &self.small[frame];
            let squared: Vec<f64> = (0..reference.len())
                .map(|pixel| {
                    let squared: f64 = (0..3)
                        .map(|channel| {
                            let small_channel = self.linear[small[pixel * 4 + channel] as usize];
                            (small_channel - reference[pixel][channel]).powi(2)
                        })
                        .sum();
                    squared / 3.0
                })
                .collect();
            let largest = squared.iter().copied().fold(0.0, f64::max).sqrt();
            let ninety_ninth_percentile = percentile(squared, 0.99).sqrt();
            self.settling
                .push((frame, largest, ninety_ninth_percentile));
            self.settled_largest = self.settled_largest.max(largest);
            if largest > STEP_SIZE {
                self.last_unsettled = Some((frame - self.stop) as u32);
            }
        }
        let Some(previous) = self.previous.replace(reference) else {
            return;
        };
        let stop = self.stop;
        if frame == stop {
            return;
        }
        let reference = self.previous.as_ref().expect("just replaced");
        let linear = &self.linear;
        let (before, after) = (&self.small[frame - 1], &self.small[frame]);
        let squared: Vec<f64> = (0..reference.len())
            .map(|pixel| {
                let squared: f64 = (0..3)
                    .map(|channel| {
                        let byte = pixel * 4 + channel;
                        let change = linear[after[byte] as usize] - linear[before[byte] as usize];
                        let reference_change = reference[pixel][channel] - previous[pixel][channel];
                        (change - reference_change).powi(2)
                    })
                    .sum();
                squared / 3.0
            })
            .collect();
        let largest = squared.iter().copied().fold(0.0, f64::max).sqrt();
        if frame < stop {
            self.moving_squared_sum += squared.iter().sum::<f64>();
            self.moving_pixels += squared.len() as u64;
            self.moving_largest = self.moving_largest.max(largest);
            self.moving_steps += u32::from(largest > STEP_SIZE);
            let ninety_ninth_percentile = percentile(squared, 0.99).sqrt();
            self.moving_worst_p99 = self.moving_worst_p99.max(ninety_ninth_percentile);
            self.series.push((frame, largest, ninety_ninth_percentile));
        } else {
            self.series.push((frame, largest, 0.0));
            self.held_largest = self.held_largest.max(largest);
            if largest > STEP_SIZE {
                self.last_step = Some((frame - stop) as u32);
            }
        }
    }

    fn finish(self) -> Stability {
        let millionths = |value: f64| (value * 1e6).round() as u64;
        let stop = self.stop as u32;
        let moving_rmse = if self.moving_pixels == 0 {
            0.0
        } else {
            (self.moving_squared_sum / self.moving_pixels as f64).sqrt()
        };
        Stability {
            path: self.path,
            moving_pairs: stop.saturating_sub(1),
            moving_rmse: millionths(moving_rmse),
            moving_worst_p99: millionths(self.moving_worst_p99),
            moving_largest: millionths(self.moving_largest),
            held_pairs: (self.frame as u32).saturating_sub(stop + 1),
            held_largest: millionths(self.held_largest),
            last_step: self.last_step,
            moving_steps: self.moving_steps,
            settled_largest: millionths(self.settled_largest),
            last_unsettled: self.last_unsettled,
            converged: None,
        }
    }
}

impl std::fmt::Display for Stability {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let white = |millionths: u64| format!("{:.6}", millionths as f64 / 1e6);
        let at_frame = |frame: Option<u32>| match frame {
            Some(frame) => format!(
                "frame {frame} ({:.2} s)",
                f64::from(frame) * SIXTY_HERTZ.as_secs_f64()
            ),
            None => "none".to_owned(),
        };
        let last_step = at_frame(self.last_step);
        let name = self.path.name();
        writeln!(
            formatter,
            "| path | part | pairs | rmse | worst frame's p99 | largest | last step over {STEP_SIZE} |"
        )?;
        writeln!(formatter, "|---|---|---:|---:|---:|---:|---|")?;
        writeln!(
            formatter,
            "| {name} | moving | {} | {} | {} | {} | |",
            self.moving_pairs,
            white(self.moving_rmse),
            white(self.moving_worst_p99),
            white(self.moving_largest),
        )?;
        write!(
            formatter,
            "| {name} | held | {} | | | {} | {last_step} |",
            self.held_pairs,
            white(self.held_largest),
        )?;
        write!(
            formatter,
            "\n| {name} | held, off settled | {} | | | {} | {} |",
            self.held_pairs + 1,
            white(self.settled_largest),
            at_frame(self.last_unsettled),
        )?;
        write!(
            formatter,
            "\nmoving pairs with a step over {STEP_SIZE}: {}",
            self.moving_steps
        )?;
        if let Some(converged) = &self.converged {
            write!(
                formatter,
                "\n| {name} | moving, converged reference | {} | {} | {} | {} | {} pairs |",
                converged.moving_pairs,
                white(converged.moving_rmse),
                white(converged.moving_worst_p99),
                white(converged.moving_largest),
                converged.moving_steps,
            )?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One frame of RGBA8 pixels, each grey `values[i]`.
    fn frame(values: &[u8]) -> Vec<u8> {
        values
            .iter()
            .flat_map(|&value| [value, value, value, 255])
            .collect()
    }

    /// `small`, rows of `width` pixels, at three times its size, each pixel
    /// a 3x3 block of itself.
    fn supersampled(small: &[u8], width: usize) -> Vec<u8> {
        let pixels: Vec<&[u8; 4]> = small.as_chunks::<4>().0.iter().collect();
        let height = pixels.len() / width;
        (0..height * 3)
            .flat_map(|row| (0..width * 3).map(move |column| (row / 3) * width + column / 3))
            .flat_map(|pixel| *pixels[pixel])
            .collect()
    }

    /// The town path's stability with `small` frames, a row of two pixels,
    /// against `reference`'s: supersampled before the stop, as they are from
    /// it.
    fn scored(small: &[Vec<u8>], reference: &[Vec<u8>]) -> Stability {
        let path = MotionPath::TownStreet;
        let mut scorer = Scorer::new(path, small, 2);
        let (moving, held) = reference.split_at(path.stop_frame() as usize);
        for frame in moving {
            scorer.add_supersampled(&supersampled(frame, 2));
        }
        for frame in held {
            scorer.add_settled(frame);
        }
        scorer.finish()
    }

    /// The town path's frames, a row of two pixels, each the grey `grey_at`
    /// gives by frame and pixel.
    fn town_frames(grey_at: impl Fn(u32, usize) -> u8) -> Vec<Vec<u8>> {
        let path = MotionPath::TownStreet;
        (0..=path.stop_frame() + MOTION_PATH_HELD_FRAMES)
            .map(|index| frame(&[grey_at(index, 0), grey_at(index, 1)]))
            .collect()
    }

    #[test]
    fn frames_that_change_as_their_references_do_read_zero() {
        let changing = town_frames(|frame, pixel| (frame * 7 + pixel as u32 * 50) as u8);
        assert_eq!(
            scored(&changing, &changing),
            Stability {
                path: MotionPath::TownStreet,
                moving_pairs: 239,
                moving_rmse: 0,
                moving_worst_p99: 0,
                moving_largest: 0,
                held_pairs: 240,
                held_largest: 0,
                last_step: None,
                moving_steps: 0,
                settled_largest: 0,
                last_unsettled: None,
                converged: None,
            }
        );
    }

    /// After the stop pixel 0 reads grey 128 for 40 held frames, then black
    /// as the settled reference does all along.
    #[test]
    fn a_held_frame_off_the_settled_reference_reads_until_it_settles() {
        let stop = MotionPath::TownStreet.stop_frame();
        let small = town_frames(|frame, pixel| {
            if pixel == 0 && (stop..stop + 40).contains(&frame) {
                128
            } else {
                0
            }
        });
        let stability = scored(&small, &town_frames(|_, _| 0));
        let grey_128 = linear_table()[128];
        assert_eq!(stability.settled_largest, (grey_128 * 1e6).round() as u64);
        assert_eq!(stability.last_unsettled, Some(39));
    }

    /// Pixel 0 turns white on frame 10 and black again on 11; the
    /// reference stays black.
    #[test]
    fn a_change_in_motion_the_reference_lacks_reads_whole() {
        let flash = town_frames(|frame, pixel| if frame == 10 && pixel == 0 { 255 } else { 0 });
        let stability = scored(&flash, &town_frames(|_, _| 0));
        assert_eq!(stability.moving_largest, 1_000_000);
        // Each channel's change is 1 on two pairs, of 239 pairs of two pixels.
        let expected_rmse = (2.0_f64 / (239.0 * 2.0)).sqrt();
        assert_eq!(stability.moving_rmse, (expected_rmse * 1e6).round() as u64);
        assert_eq!(stability.held_largest, 0);
    }

    /// The small render jumps on the stop frame, where the reference
    /// changes from one render to the other: it reads in neither part.
    #[test]
    fn the_pair_arriving_at_the_stop_reads_in_neither_part() {
        let stop = MotionPath::TownStreet.stop_frame();
        let small = town_frames(|frame, _| if frame >= stop { 200 } else { 0 });
        let stability = scored(&small, &town_frames(|_, _| 0));
        assert_eq!(stability.moving_largest, 0);
        assert_eq!(stability.held_largest, 0);
        assert_eq!(stability.last_step, None);
    }

    /// After the stop pixel 0 steps from black to grey 128 on the 30th
    /// held frame, which the settled reference does not; pixel 1 flickers
    /// on every frame in both, as a moving Instance would.
    #[test]
    fn a_step_after_the_stop_reads_and_a_change_both_renders_have_does_not() {
        let stop = MotionPath::TownStreet.stop_frame();
        let flicker = |frame: u32| (frame % 2 * 255) as u8;
        let small = town_frames(|frame, pixel| match pixel {
            0 if frame >= stop + 30 => 128,
            0 => 0,
            _ => flicker(frame),
        });
        let reference = town_frames(|frame, pixel| if pixel == 0 { 0 } else { flicker(frame) });
        let stability = scored(&small, &reference);
        let grey_128 = linear_table()[128];
        assert_eq!(stability.held_largest, (grey_128 * 1e6).round() as u64);
        assert_eq!(stability.last_step, Some(30));
        assert_eq!(stability.moving_largest, 0);
    }
}
