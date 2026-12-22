//! The lookup shift: how far a still view's light changes when the place the
//! Probes' lookup boxes follow moves off the still camera, which draws from
//! where it is. Not the Goldens' difference, which compares a capture with its
//! recorded image.

/// The frames of `town` the measure captures: its street, which the camera
/// walks along World Z until frame 419.
pub const LOOKUP_SHIFT_FRAMES: [u32; 7] = [0, 70, 140, 210, 280, 350, 419];

/// Millimetres the measure shifts that place along World Z, the street's
/// direction, each against the unshifted capture.
pub const LOOKUP_SHIFTS_MILLIMETRES: [i32; 4] = [250, 500, 1000, 2000];

pub const LOOKUP_SHIFT_CAPTURE_SIZE: (u32, u32) = (1280, 720);

/// The share of the pixels of `shifted` whose largest colour channel differs
/// from `reference`'s by more than `steps` 8-bit steps. Both are RGBA8 of one
/// size; alpha does not count.
pub fn share_off_by_more_than(reference: &[u8], shifted: &[u8], steps: u8) -> f64 {
    let pixels = reference.len() / 4;
    let off = (reference.as_chunks::<4>().0.iter())
        .zip(shifted.as_chunks::<4>().0)
        .filter(|(before, after)| {
            (before[..3].iter().zip(&after[..3])).any(|(old, new)| old.abs_diff(*new) > steps)
        })
        .count();
    off as f64 / pixels as f64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pixel_counts_past_the_steps_in_a_colour_channel_alone() {
        let reference = [
            10, 20, 30, 255, 10, 20, 30, 255, 10, 20, 30, 255, 10, 20, 30, 255,
        ];
        let shifted = [
            10, 20, 30, 255, 13, 20, 30, 255, 10, 22, 30, 255, 10, 20, 30, 155,
        ];
        assert_eq!(share_off_by_more_than(&reference, &shifted, 2), 0.25);
        assert_eq!(share_off_by_more_than(&reference, &shifted, 1), 0.5);
        assert_eq!(share_off_by_more_than(&reference, &shifted, 3), 0.0);
    }

    #[test]
    fn a_darker_pixel_counts_as_a_brighter_one_does() {
        let reference = [200, 200, 200, 255, 200, 200, 200, 255];
        let shifted = [200, 200, 191, 255, 200, 200, 200, 255];
        assert_eq!(share_off_by_more_than(&reference, &shifted, 8), 0.5);
    }
}
