use std::io::Write;

use glam::{DVec3, dvec3};
use praxis::gpu::GpuContext;
use praxis::house::{DOOR_OPENS_AT_TICK, LAMP_SWITCHES_ON_AT_TICK, SUN_STEPS_AT_TICK};
use praxis::{ReferenceScene, RenderSwitches};

const WIDTH: u32 = 640;
const HEIGHT: u32 = 360;
const FIELD_OF_VIEW_RADIANS: f64 = std::f64::consts::FRAC_PI_4;

struct View {
    camera: DVec3,
    yaw_degrees: f64,
    pitch_degrees: f64,
}

const ROOM_A: View = View {
    camera: DVec3::new(-1.6, 1.65, -1.3),
    yaw_degrees: -255.0,
    pitch_degrees: -17.0,
};
const ROOM_B: View = View {
    camera: DVec3::new(0.7, 1.65, -1.6),
    yaw_degrees: -296.0,
    pitch_degrees: -19.0,
};
const ROOM_A_LIT_FRAME: u32 = 300;
const ROOM_B_FRAME: u32 = 1320;

fn pixel_seeing(view: &View, point: DVec3) -> (u32, u32) {
    let (yaw, pitch) = (
        view.yaw_degrees.to_radians(),
        view.pitch_degrees.to_radians(),
    );
    let forward = dvec3(
        yaw.cos() * pitch.cos(),
        pitch.sin(),
        yaw.sin() * pitch.cos(),
    );
    let right = forward.cross(DVec3::Y).normalize();
    let up = right.cross(forward);
    let to_point = point - view.camera;
    let depth = to_point.dot(forward);
    let half_height = (FIELD_OF_VIEW_RADIANS / 2.0).tan();
    let half_width = half_height * f64::from(WIDTH) / f64::from(HEIGHT);
    let across = to_point.dot(right) / (depth * half_width);
    let along_up = to_point.dot(up) / (depth * half_height);
    (
        ((across + 1.0) / 2.0 * f64::from(WIDTH)) as u32,
        ((1.0 - along_up) / 2.0 * f64::from(HEIGHT)) as u32,
    )
}

fn mean_channel_around(image: &image::RgbaImage, view: &View, point: DVec3) -> f64 {
    let (centre_x, centre_y) = pixel_seeing(view, point);
    let window = (centre_x - 2..=centre_x + 2)
        .flat_map(|x| (centre_y - 2..=centre_y + 2).map(move |y| image.get_pixel(x, y)));
    let sum: u32 = window
        .flat_map(|pixel| &pixel.0[..3])
        .map(|&channel| u32::from(channel))
        .sum();
    f64::from(sum) / 75.0
}

/// `house`'s `frames`, in ascending order, captured with the Probes off, so
/// lit by direct light and the constant ambient alone; `None` without a GPU.
fn house_frames(frames: &[u32]) -> Option<Vec<image::RgbaImage>> {
    let context = match pollster::block_on(GpuContext::headless()) {
        Ok(context) => context,
        Err(error) if error.is::<wgpu::RequestAdapterError>() => {
            // Not `eprintln!`, which libtest captures from passing tests.
            writeln!(std::io::stderr(), "skipped: no GPU adapter: {error}").ok();
            return None;
        }
        Err(error) => panic!("headless GPU context failed: {error:#}"),
    };
    let captures = praxis::capture_frames(
        &context,
        ReferenceScene::House,
        DVec3::ZERO,
        WIDTH,
        HEIGHT,
        frames,
        RenderSwitches::default(),
    )
    .expect("capture failed");
    let image = |pixels| image::RgbaImage::from_raw(WIDTH, HEIGHT, pixels).expect("WIDTH × HEIGHT");
    Some(captures.into_iter().map(image).collect())
}

#[test]
fn the_sun_patch_and_the_wall_by_the_lamp_are_lit_and_the_floor_and_wall_beyond_them_are_not() {
    let Some(frames) = house_frames(&[ROOM_A_LIT_FRAME, ROOM_B_FRAME]) else {
        return;
    };
    let [room_a, room_b] = &frames[..] else {
        panic!("{} captures for two frames", frames.len());
    };

    let sun_patch = mean_channel_around(room_b, &ROOM_B, dvec3(1.7, 0.05, 0.55));
    let floor_beside = mean_channel_around(room_b, &ROOM_B, dvec3(2.9, 0.05, 0.3));
    assert!(
        sun_patch > floor_beside + 60.0,
        "the sun patch reads {sun_patch}, the floor beside it {floor_beside}"
    );

    let wall_by_the_lamp = mean_channel_around(room_a, &ROOM_A, dvec3(-3.3, 1.6, 2.0));
    let wall_no_light_reaches = mean_channel_around(room_b, &ROOM_B, dvec3(4.05, 1.4, 1.2));
    assert!(
        wall_by_the_lamp > wall_no_light_reaches + 20.0,
        "room A's wall by the lamp reads {wall_by_the_lamp}, room B's east wall {wall_no_light_reaches}"
    );
}

/// The Cascade stands where the camera of the first frame stands, its 32 × 16
/// × 32 Probes 1 m apart, centred on it.
const CASCADE_CENTRE: DVec3 = DVec3::new(-1.6, 1.65, -1.3);
const PROBE_COUNTS: [usize; 3] = [32, 16, 32];

/// The index of the Probe at `point`, in the order a capture lists them: X,
/// then Z, then Y.
fn probe_at(point: DVec3) -> usize {
    let [across, levels, deep] = PROBE_COUNTS;
    let grid = point - CASCADE_CENTRE
        + (DVec3::new(across as f64, levels as f64, deep as f64) - 1.0) / 2.0;
    assert_eq!(grid, grid.round(), "no Probe stands at {point}");
    (grid.y as usize * deep + grid.z as usize) * across + grid.x as usize
}

/// A Probe 1.15 m above the open yard holds the sky's 10,000 lx, within 2%,
/// in the texels that face up, and in those that face down what the sunlit
/// yard sends back: in each channel its grass's base colour times the sun's
/// 100,000 lx times the cosine of its angle from the zenith, 0.6/√1.01,
/// within 2%. One 0.3 m above the roof, a Placement that draws the box Mesh,
/// which names no Material, with plaster, holds from below the plaster's, of
/// which the roof covers all but a hundredth. One as high as the open one in room
/// B, under the roof, holds under a tenth of the open one's from above, and
/// one in room A, under the roof with its door shut, none from below, all
/// the sky gives a floor no ray from outside reaches. The open Probe's depth
/// moments put the yard 1.15 m below it, within 10%: a cos¹⁶ lobe reads a
/// plane at about 17/16 of its distance. The Probes disabled are those under
/// the yard, in room A's end wall and in the yard's crate; either on the south
/// wall's face and just under the house, whose blocks' undersides lie in the
/// yard's plane.
#[test]
fn a_probe_holds_the_sky_from_above_in_the_open_and_less_under_the_roof() {
    let context = match pollster::block_on(GpuContext::headless()) {
        Ok(context) => context,
        Err(error) if error.is::<wgpu::RequestAdapterError>() => {
            writeln!(std::io::stderr(), "skipped: no GPU adapter: {error}").ok();
            return;
        }
        Err(error) => panic!("headless GPU context failed: {error:#}"),
    };
    let probes = praxis::capture_probes(&context, ReferenceScene::House, 64, 36, &[63])
        .expect("capture failed")
        .pop()
        .expect("one frame");
    // The texels either side of the middle of a map's bottom edge face +Y, of its top edge -Y.
    let colour_of = |texels: [usize; 2], probe: usize| {
        let [first, second] = texels.map(|texel| probes.irradiance[probe][texel]);
        [0, 1, 2].map(|channel| (first[channel] + second[channel]) / 2.0)
    };
    let mean_of = |texels, probe| colour_of(texels, probe)[1];
    let (up, down) = ([8 * 7 + 3, 8 * 7 + 4], [3, 4]);
    let sky_lux = 10_000.0;
    let sunlit_ground_lux = 100_000.0 * 0.6 / 1.01f32.sqrt();
    let (grass, plaster) = ([0.10, 0.26, 0.06], [0.65, 0.62, 0.56]);
    let open = probe_at(dvec3(-15.1, 1.15, 13.2));
    let under_roof = probe_at(dvec3(1.9, 1.15, -0.8));
    let shut_in = probe_at(dvec3(-2.1, 1.15, -0.8));
    let over_roof = probe_at(dvec3(-0.1, 3.15, 0.2));

    let open_up = mean_of(up, open);
    assert!(
        (open_up / sky_lux - 1.0).abs() < 0.02,
        "the open Probe holds {open_up} lx from above"
    );
    for (probe, base_color) in [(open, grass), (over_roof, plaster)] {
        let from_below = colour_of(down, probe);
        for (held, base_color) in from_below.iter().zip(base_color) {
            assert!(
                (held / (base_color * sunlit_ground_lux) - 1.0).abs() < 0.02,
                "Probe {probe} holds {from_below:?} lx from below, over {base_color} of {sunlit_ground_lux}"
            );
        }
    }
    let roofed_up = mean_of(up, under_roof);
    assert!(
        roofed_up < 0.1 * open_up,
        "under the roof a Probe holds {roofed_up} lx from above"
    );
    let shut_in_down = mean_of(down, shut_in);
    assert!(
        shut_in_down < 1.0,
        "in room A a Probe holds {shut_in_down} lx from below"
    );

    let [distance, _] = probes.depth_moments[open][7];
    assert!(
        (distance / 1.15 - 1.0).abs() < 0.1,
        "the yard reads {distance} m below the open Probe"
    );

    let first = CASCADE_CENTRE - (dvec3(32.0, 16.0, 32.0) - 1.0) / 2.0;
    for (probe, moments) in probes.depth_moments.iter().enumerate() {
        let place = [probe % 32, probe / 1_024, probe / 32 % 32].map(|index| index as f64);
        let point = first + DVec3::from_array(place);
        let within = |least: DVec3, most: DVec3| least.max(point) == most.min(point);
        let either = within(dvec3(-4.25, 0.0, 2.19), dvec3(4.25, 2.85, 2.21))
            || within(dvec3(-4.25, -2.0, -2.21), dvec3(4.25, 0.0, 2.21));
        let inside = point.y < 0.0
            || within(dvec3(-4.25, 0.0, -2.0), dvec3(-4.05, 2.65, 2.0))
            || within(dvec3(-3.6, 0.0, 6.1), dvec3(-2.8, 0.8, 6.9));
        let disabled = moments[0][0] < 0.0;
        assert!(
            disabled == inside || either,
            "the Probe at {point}: {disabled}"
        );
    }
}

/// Each step shows in the first frame drawn after its Tick, and not in the
/// frame before.
#[test]
fn the_lamp_the_door_and_the_suns_step_each_change_the_direct_light_from_the_frame_after_their_tick()
 {
    let house = ReferenceScene::House;
    let [lamp_frame, door_frame, sun_frame] = [
        LAMP_SWITCHES_ON_AT_TICK,
        DOOR_OPENS_AT_TICK,
        SUN_STEPS_AT_TICK,
    ]
    .map(|tick| house.frame_running_tick(tick));
    let Some(frames) = house_frames(&[
        lamp_frame - 1,
        lamp_frame,
        door_frame - 1,
        door_frame,
        sun_frame - 1,
        sun_frame,
    ]) else {
        return;
    };
    let before_and_after = |index: usize, view: &View, point: DVec3| {
        let [before, after] = [&frames[index], &frames[index + 1]];
        let [before, after] = [before, after].map(|image| mean_channel_around(image, view, point));
        (before, after)
    };

    let (dark, lit) = before_and_after(0, &ROOM_A, dvec3(-3.3, 1.6, 2.0));
    assert!(
        lit > dark + 20.0,
        "room A's wall by the lamp reads {dark} in frame {} and {lit} in frame {lamp_frame}",
        lamp_frame - 1
    );

    let (shut, open) = before_and_after(2, &ROOM_A, dvec3(-2.4, 0.05, 1.5));
    assert!(
        open > shut + 60.0,
        "room A's floor inside the doorway reads {shut} in frame {} and {open} in frame {door_frame}",
        door_frame - 1
    );

    let (left_lit, left_after) = before_and_after(4, &ROOM_B, dvec3(2.0, 0.05, 0.3));
    let (reached_before, reached_lit) = before_and_after(4, &ROOM_B, dvec3(3.0, 0.05, 0.2));
    assert!(
        left_lit > left_after + 60.0 && reached_lit > reached_before + 60.0,
        "room B's floor where the sun patch was reads {left_lit} in frame {} and {left_after} in frame {sun_frame}; \
         where it moves to, {reached_before} and {reached_lit}",
        sun_frame - 1
    );
}
