//! The wall residual: how far the indirect light on a named region of a flat
//! wall strays from a smooth trend along each row. Not the gallery's Cycles
//! regions, which compare a region's mean against Cycles.

use crate::scenes::ReferenceScene;

/// A rectangle of an image, in pixels from its top left.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PixelRectangle {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

/// A flat wall in shade, plain enough that its indirect light should follow a
/// smooth trend along each row: a rectangle of one frame of a Reference
/// scene, captured at `WALL_REGION_CAPTURE_SIZE`.
#[derive(Clone, Copy, Debug)]
pub struct WallRegion {
    pub name: &'static str,
    pub scene: ReferenceScene,
    pub frame: u32,
    pub rectangle: PixelRectangle,
}

pub const WALL_REGION_CAPTURE_SIZE: (u32, u32) = (2560, 1440);

pub const WALL_REGIONS: [WallRegion; 4] = [
    WallRegion {
        name: "house-table-wall",
        scene: ReferenceScene::House,
        frame: 180,
        rectangle: PixelRectangle {
            x: 1600,
            y: 500,
            width: 320,
            height: 100,
        },
    },
    WallRegion {
        name: "town-tree-wall",
        scene: ReferenceScene::Town,
        frame: 59,
        rectangle: PixelRectangle {
            x: 2220,
            y: 120,
            width: 300,
            height: 150,
        },
    },
    WallRegion {
        name: "town-shaded-wall",
        scene: ReferenceScene::Town,
        frame: 300,
        rectangle: PixelRectangle {
            x: 2150,
            y: 390,
            width: 200,
            height: 250,
        },
    },
    WallRegion {
        name: "world-brick-wall",
        scene: ReferenceScene::World,
        frame: 300,
        rectangle: PixelRectangle {
            x: 880,
            y: 1254,
            width: 140,
            height: 32,
        },
    },
];

/// The largest residual found in a region, in 8-bit steps, and the pixel
/// where it lies.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WallResidual {
    pub steps: f64,
    pub x: u32,
    pub y: u32,
}

/// The largest distance, over every row of `region` and each of its red,
/// green and blue channels, between a pixel's value and the least-squares
/// quadratic fitted to that channel along the row. `pixels` are RGBA8, rows
/// top first, `image_width` wide; `region` lies inside them and is at least
/// four pixels wide, so a row has more pixels than the fit has terms.
pub fn wall_residual(pixels: &[u8], image_width: u32, region: PixelRectangle) -> WallResidual {
    assert!(region.width >= 4, "a row of {region:?} has no residual");
    let count = f64::from(region.width);
    let middle = (count - 1.0) / 2.0;
    // Orthogonal over the row's equally spaced pixels, so each term's
    // coefficient is the row's projection on it.
    let constant = |_: f64| 1.0;
    let linear = |position: f64| position - middle;
    let quadratic = |position: f64| (position - middle).powi(2) - (count * count - 1.0) / 12.0;
    let terms: [&dyn Fn(f64) -> f64; 3] = [&constant, &linear, &quadratic];
    let mut largest = WallResidual {
        steps: 0.0,
        x: region.x,
        y: region.y,
    };
    for y in region.y..region.y + region.height {
        let row_start = (y * image_width + region.x) as usize * 4;
        let row = &pixels[row_start..row_start + region.width as usize * 4];
        for channel in 0..3 {
            let value = |column: usize| f64::from(row[column * 4 + channel]);
            let mut fit = [0.0; 3];
            for (coefficient, term) in fit.iter_mut().zip(terms) {
                let (projection, norm) =
                    (0..region.width as usize).fold((0.0, 0.0), |(projection, norm), column| {
                        let weight = term(column as f64);
                        (projection + value(column) * weight, norm + weight * weight)
                    });
                *coefficient = projection / norm;
            }
            for column in 0..region.width as usize {
                let position = column as f64;
                let trend: f64 = fit
                    .iter()
                    .zip(terms)
                    .map(|(coefficient, term)| coefficient * term(position))
                    .sum();
                let steps = (value(column) - trend).abs();
                if steps > largest.steps {
                    largest = WallResidual {
                        steps,
                        x: region.x + column as u32,
                        y,
                    };
                }
            }
        }
    }
    largest
}

#[cfg(test)]
mod tests {
    use super::*;

    fn grey_row(values: &[u8]) -> Vec<u8> {
        values
            .iter()
            .flat_map(|&value| [value, value, value, 255])
            .collect()
    }

    #[test]
    fn each_wall_region_lies_inside_its_capture_and_has_its_own_name() {
        let (width, height) = WALL_REGION_CAPTURE_SIZE;
        for region in WALL_REGIONS {
            let rectangle = region.rectangle;
            assert!(rectangle.width >= 4 && rectangle.height >= 1, "{region:?}");
            assert!(
                rectangle.x + rectangle.width <= width && rectangle.y + rectangle.height <= height,
                "{region:?}"
            );
            let named = WALL_REGIONS
                .iter()
                .filter(|other| other.name == region.name);
            assert_eq!(named.count(), 1, "{region:?}");
        }
    }

    #[test]
    fn a_row_on_a_quadratic_has_no_residual() {
        let values: Vec<u8> = (0..12u32).map(|x| (x * x + 3 * x + 7) as u8).collect();
        let residual = wall_residual(
            &grey_row(&values),
            12,
            PixelRectangle {
                x: 0,
                y: 0,
                width: 12,
                height: 1,
            },
        );
        assert!(residual.steps < 1e-9, "{residual:?}");
    }

    // Four equally spaced values leave, past a quadratic, only their
    // projection on the cubic contrast (-1, 3, -3, 1): (0, 0, 0, 10) leaves
    // 10 / 20 of it, (-0.5, 1.5, -1.5, 0.5).
    #[test]
    fn four_values_leave_their_cubic_contrast() {
        let residual = wall_residual(
            &grey_row(&[0, 0, 0, 10]),
            4,
            PixelRectangle {
                x: 0,
                y: 0,
                width: 4,
                height: 1,
            },
        );
        assert!((residual.steps - 1.5).abs() < 1e-9, "{residual:?}");
        assert_eq!((residual.x, residual.y), (1, 0));
    }

    #[test]
    fn only_the_region_and_its_colour_channels_count() {
        // Two rows of six: the region is the second row's middle four, a
        // straight line in red with a bump of 10 in green at its third pixel.
        let mut pixels = grey_row(&[200, 0, 90, 0, 0, 200]);
        let mut second_row = Vec::new();
        for (column, red) in [250u8, 10, 20, 30, 40, 250].into_iter().enumerate() {
            let green = if column == 3 { 110 } else { 100 };
            second_row.extend([red, green, 0, 0]);
        }
        pixels.extend(second_row);
        let residual = wall_residual(
            &pixels,
            6,
            PixelRectangle {
                x: 1,
                y: 1,
                width: 4,
                height: 1,
            },
        );
        // Green reads (100, 100, 110, 100), which leaves -30 / 20 of the
        // contrast, (1.5, -4.5, 4.5, -1.5): the first of its two largest is
        // the region's second pixel.
        assert!((residual.steps - 4.5).abs() < 1e-9, "{residual:?}");
        assert_eq!((residual.x, residual.y), (2, 1));
    }
}
