use crate::render::instance::ANCHOR_CELL_SIZE;
use crate::stats::{Counted, GpuMemory, GpuMemoryKind};

/// Probes along X, Y and Z of a Cascade.
pub(crate) const PROBE_COUNTS: [u32; 3] = if cfg!(feature = "wide-finest-cascade") {
    [56, 16, 56]
} else {
    [32, 16, 32]
};

pub(crate) const PROBE_COUNT: u32 = PROBE_COUNTS[0] * PROBE_COUNTS[1] * PROBE_COUNTS[2];

/// Between the Probes of each Cascade, finest first. Along X and Z the lookup
/// reads the last out to 14 of its spacings from the camera, and it alone out
/// to 12, past `world`'s Load radius of 256 m.
#[cfg(not(feature = "half-metre-cascade"))]
pub(crate) const CASCADE_SPACINGS_METRES: [f32; 4] = [1.0, 3.0, 8.0, 24.0];
#[cfg(feature = "half-metre-cascade")]
pub(crate) const CASCADE_SPACINGS_METRES: [f32; 5] = [0.5, 1.0, 3.0, 8.0, 24.0];

pub(crate) const CASCADE_COUNT: usize = CASCADE_SPACINGS_METRES.len();

// Whole halves, so a Cascade's centre is an Anchor and an offset f32 holds exactly.
const _: () = {
    let mut cascade = 0;
    while cascade < CASCADE_COUNT {
        let spacing_metres = CASCADE_SPACINGS_METRES[cascade];
        assert!((2.0 * spacing_metres) as u32 as f32 == 2.0 * spacing_metres);
        cascade += 1;
    }
};

/// The spacings over which a Cascade's light gives way to the next's, inward
/// from where the lookup stops reading it
/// [ref:majercik-2021-ddgi-volume-blending].
pub(crate) const CASCADE_FADE_SPACINGS: f32 = 2.0;

/// How far short of its outermost Probes, about its centre, the lookup stops
/// reading a Cascade, in spacings: half of one, as the centre strays that far
/// from the camera, and a whole one, which may still fill after a step
/// [ref:majercik-2021-ddgi-tracking-window].
const LOOKUP_MARGIN_SPACINGS: f32 = 1.5;

/// How far the camera may stray from each Cascade's lookup box, in its
/// spacings along each axis, before the box moves to it, as a scrolling
/// volume moves once its anchor is a spacing off
/// [ref:nvidia-rtxgi-f33e496-scroll-trigger]. None for the last, whose fade
/// lies past `world`'s Load radius and whose reach must stay past it.
pub(crate) const LOOKUP_LAGS_SPACINGS: [[f32; 3]; CASCADE_COUNT] = {
    let mut lags = [[2.0, 0.0, 2.0]; CASCADE_COUNT];
    lags[CASCADE_COUNT - 1] = [0.0; 3];
    lags
};

/// How many times the camera's speed a lookup box slides toward it at.
const LOOKUP_SLIDE_SPEED: f64 = 2.0;

/// How far from the camera along each axis the lookup reads a Cascade, in
/// spacings: its box's reach about its centre and its lag.
pub(crate) const LOOKUP_REACH_SPACINGS: [f32; 3] = [
    (PROBE_COUNTS[0] - 1) as f32 / 2.0 - LOOKUP_MARGIN_SPACINGS,
    (PROBE_COUNTS[1] - 1) as f32 / 2.0 - LOOKUP_MARGIN_SPACINGS,
    (PROBE_COUNTS[2] - 1) as f32 / 2.0 - LOOKUP_MARGIN_SPACINGS,
];

/// `LOOKUP_REACH_SPACINGS` of `cascade`: with the finest Cascade widened, the
/// coarser ones keep the reach of 32 Probes across.
pub(crate) const fn lookup_reach_spacings(cascade: usize) -> [f32; 3] {
    let [across, up, deep] = LOOKUP_REACH_SPACINGS;
    if cfg!(feature = "wide-finest-cascade") && cascade > 0 {
        [14.0, up, 14.0]
    } else {
        [across, up, deep]
    }
}

/// Texels along a side of a Probe's octahedral map of irradiance, and of its
/// depth moments [ref:majercik-2019-ddgi-probe-encoding].
pub(crate) const IRRADIANCE_SIDE_TEXELS: u32 = 8;
pub(crate) const DEPTH_MOMENTS_SIDE_TEXELS: u32 = 16;

/// What a Probe's irradiance, in lux, is stored at (ADR 0023).
pub(crate) const PROBE_LIGHT_SCALE: f32 = 0.0625;

/// Blendable; the Capability floor gives neither read-write storage
/// [ref:wgpu-types-30-guaranteed-format-features].
const IRRADIANCE_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;
const DEPTH_MOMENTS_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rg16Float;

/// Levels of a Cascade whose maps lie side by side across its texture; the
/// rest lie in rows below them.
pub(crate) const MAP_LEVELS_ACROSS: u32 = 8;
const _: () = assert!(PROBE_COUNTS[1].is_multiple_of(MAP_LEVELS_ACROSS));

/// Maps across and down a Cascade's texture.
pub(crate) const MAP_GRID: [u32; 2] = [
    PROBE_COUNTS[0] * MAP_LEVELS_ACROSS,
    PROBE_COUNTS[2] * PROBE_COUNTS[1] / MAP_LEVELS_ACROSS,
];

/// Texels along a side of a Probe's map with the duplicated gutter about it
/// [ref:majercik-2019-ddgi-probe-encoding], a texel wide, holding what the
/// octahedron's fold mirrors past each edge.
pub(crate) const fn padded_side_texels(side_texels: u32) -> u32 {
    side_texels + 2
}

/// Bytes of a Cascade's irradiance, rows unpadded.
pub(crate) const IRRADIANCE_BYTES: usize = (PROBE_COUNTS[0]
    * PROBE_COUNTS[1]
    * PROBE_COUNTS[2]
    * padded_side_texels(IRRADIANCE_SIDE_TEXELS)
    * padded_side_texels(IRRADIANCE_SIDE_TEXELS))
    as usize
    * 8;

/// Where a Cascade stands: its centre, in its spacings from the Game world's
/// origin. The Game world has a grid of cells a spacing wide, and a Probe's
/// grid point is the middle of one, so a step moves none the Cascade keeps
/// [ref:nvidia-rtxgi-f33e496-scrolling].
#[derive(Clone, Copy, Debug)]
pub(crate) struct CascadePlace {
    centre_spacings: [i64; 3],
    spacing_metres: f64,
}

impl CascadePlace {
    /// The place, of a Cascade whose Probes are `spacing_metres` apart, nearest
    /// a camera at `offset` from its `anchor`'s corner.
    pub(crate) fn about(anchor: [i32; 3], offset: [f32; 3], spacing_metres: f32) -> CascadePlace {
        let spacing_metres = f64::from(spacing_metres);
        let camera = anchored_position(anchor, offset);
        CascadePlace {
            centre_spacings: (camera / spacing_metres)
                .to_array()
                .map(|spacings| spacings.round() as i64),
            spacing_metres,
        }
    }

    /// The World position of its centre.
    pub(crate) fn centre(self) -> glam::DVec3 {
        glam::DVec3::from_array(self.centre_spacings.map(|spacings| spacings as f64))
            * self.spacing_metres
    }

    /// The World position of its lowest Probe's grid point, off which the
    /// Probe may stand.
    pub(crate) fn first_probe(self) -> glam::DVec3 {
        let half_extent = glam::UVec3::from(PROBE_COUNTS).as_dvec3() - 1.0;
        self.centre() - half_extent / 2.0 * self.spacing_metres
    }

    /// Its lowest Probe's grid point from a camera at `offset` from its
    /// `anchor`'s corner.
    pub(crate) fn first_from(self, anchor: [i32; 3], offset: [f32; 3]) -> glam::DVec3 {
        self.first_probe() - anchored_position(anchor, offset)
    }

    /// Where its textures store its lowest Probe, by the Probe's index along
    /// each axis.
    pub(crate) fn scroll(self) -> [u32; 3] {
        std::array::from_fn(|axis| {
            let count = i64::from(PROBE_COUNTS[axis]);
            (self.centre_spacings[axis] - count / 2).rem_euclid(count) as u32
        })
    }

    /// The box the lookup reads of it, in Probe indices: about `centre`, a
    /// World position, short by `lag_spacings` of reaching
    /// `reach_spacings` from it, and within the Probes from
    /// `filled_first` to short of `filled_end`.
    pub(crate) fn lookup_box(
        self,
        reach_spacings: [f32; 3],
        centre: glam::DVec3,
        lag_spacings: [f32; 3],
        filled_first: [u32; 3],
        filled_end: [u32; 3],
    ) -> ([f32; 3], [f32; 3]) {
        let centre = (centre - self.first_probe()) / self.spacing_metres;
        let reach =
            glam::Vec3::from(reach_spacings).as_dvec3() - glam::Vec3::from(lag_spacings).as_dvec3();
        let filled_first = glam::UVec3::from(filled_first).as_dvec3();
        let filled_last = glam::UVec3::from(filled_end).as_dvec3() - 1.0;
        (
            (centre - reach).max(filled_first).as_vec3().to_array(),
            (centre + reach).min(filled_last).as_vec3().to_array(),
        )
    }

    /// The Probes it shares with every one of `places`: the first along each
    /// axis, and the one past the last; with none of a place that is `None`.
    pub(crate) fn probes_also_in(self, places: &[Option<CascadePlace>]) -> ([u32; 3], [u32; 3]) {
        let (mut first, mut end) = ([0; 3], PROBE_COUNTS);
        for place in places {
            let Some(place) = place else {
                return ([0; 3], [0; 3]);
            };
            for axis in 0..3 {
                let count = i64::from(PROBE_COUNTS[axis]);
                let ahead = place.centre_spacings[axis] - self.centre_spacings[axis];
                first[axis] = first[axis].max(ahead.clamp(0, count) as u32);
                end[axis] = end[axis].min((count + ahead).clamp(0, count) as u32);
            }
        }
        (first, end)
    }
}

/// Where a Cascade's lookup box stands. Term: its lag, the Cascade's
/// `LOOKUP_LAGS_SPACINGS`, is how far the camera may stray from it along an
/// axis before it moves.
#[derive(Clone, Copy, Debug)]
pub(crate) struct LookupCentre {
    centre: glam::DVec3,
    target: glam::DVec3,
    /// The camera it last followed.
    camera: glam::DVec3,
}

impl LookupCentre {
    pub(crate) fn at(camera: glam::DVec3) -> LookupCentre {
        LookupCentre {
            centre: camera,
            target: camera,
            camera,
        }
    }

    /// Its World position the frame the camera stands at `camera`, with a lag
    /// of `lag` metres along each axis.
    pub(crate) fn follow(&mut self, camera: glam::DVec3, lag: glam::DVec3) -> glam::DVec3 {
        let strayed = (camera - self.target).abs().cmpgt(lag);
        self.target = glam::DVec3::select(strayed, camera, self.target);
        let slide = glam::DVec3::splat(camera.distance(self.camera) * LOOKUP_SLIDE_SPEED);
        self.camera = camera;
        let slid = self.centre + (self.target - self.centre).clamp(-slide, slide);
        self.centre = camera + (slid - camera).clamp(-lag, lag);
        self.centre
    }
}

/// The World position at `offset` from the corner of `anchor`.
pub(crate) fn anchored_position(anchor: [i32; 3], offset: [f32; 3]) -> glam::DVec3 {
    glam::IVec3::from(anchor).as_dvec3() * ANCHOR_CELL_SIZE + glam::Vec3::from(offset).as_dvec3()
}

/// The Cascades' Probes (ADR 0020). Each texture has a layer per Cascade,
/// finest first: a Probe's map, inside its gutter, lies at its stored Z down
/// the layer and its stored X across it, the stored levels along Y side by
/// side, `MAP_LEVELS_ACROSS` to a row of them. A Probe's word, at its stored
/// index by X within Z within Y, a Cascade's after the finer ones', holds its
/// state, one of `probes.wgsl`'s `PROBE_EMPTY` to `PROBE_DISABLED`, and its
/// offset from its grid point, as `probe_word` packs them. The irradiance's
/// alpha is the belonging of its place.
pub(crate) struct Cascades {
    irradiance: Counted<wgpu::Texture>,
    /// Each irradiance texel's change per spacing along its direction.
    irradiance_gradient: Counted<wgpu::Texture>,
    depth_moments: Counted<wgpu::Texture>,
    states: Counted<wgpu::Buffer>,
    sampler: wgpu::Sampler,
}

impl Cascades {
    pub(crate) fn new(device: &wgpu::Device, memory: &GpuMemory) -> Cascades {
        let [maps_across, maps_down] = MAP_GRID;
        let texture = |label, side_texels, format, usage| {
            memory.create_texture(
                device,
                GpuMemoryKind::Probes,
                &wgpu::TextureDescriptor {
                    label: Some(label),
                    size: wgpu::Extent3d {
                        width: maps_across * padded_side_texels(side_texels),
                        height: maps_down * padded_side_texels(side_texels),
                        depth_or_array_layers: CASCADE_COUNT as u32,
                    },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format,
                    usage,
                    view_formats: &[],
                    texture_binding_view_dimension: None,
                },
            )
        };
        let blended = wgpu::TextureUsages::TEXTURE_BINDING
            | wgpu::TextureUsages::RENDER_ATTACHMENT
            | wgpu::TextureUsages::COPY_SRC;
        Cascades {
            irradiance: texture(
                "Probe Irradiance",
                IRRADIANCE_SIDE_TEXELS,
                IRRADIANCE_FORMAT,
                blended,
            ),
            irradiance_gradient: texture(
                "Probe Irradiance Gradient",
                IRRADIANCE_SIDE_TEXELS,
                IRRADIANCE_FORMAT,
                blended,
            ),
            depth_moments: texture(
                "Probe Depth Moments",
                DEPTH_MOMENTS_SIDE_TEXELS,
                DEPTH_MOMENTS_FORMAT,
                blended,
            ),
            states: memory.create_buffer(
                device,
                GpuMemoryKind::Probes,
                &wgpu::BufferDescriptor {
                    label: Some("Probe States"),
                    size: CASCADE_COUNT as u64 * u64::from(PROBE_COUNT) * size_of::<u32>() as u64,
                    usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
                    mapped_at_creation: false,
                },
            ),
            sampler: device.create_sampler(&wgpu::SamplerDescriptor {
                label: Some("Probe Sampler"),
                mag_filter: wgpu::FilterMode::Linear,
                min_filter: wgpu::FilterMode::Linear,
                ..Default::default()
            }),
        }
    }

    pub(crate) fn irradiance(&self) -> &wgpu::Texture {
        &self.irradiance
    }

    pub(crate) fn irradiance_gradient(&self) -> &wgpu::Texture {
        &self.irradiance_gradient
    }

    pub(crate) fn depth_moments(&self) -> &wgpu::Texture {
        &self.depth_moments
    }

    /// The view of every layer of `texture`, one of its own.
    pub(crate) fn layers(texture: &wgpu::Texture) -> wgpu::TextureView {
        texture.create_view(&wgpu::TextureViewDescriptor {
            dimension: Some(wgpu::TextureViewDimension::D2Array),
            ..Default::default()
        })
    }

    pub(crate) fn sampler(&self) -> &wgpu::Sampler {
        &self.sampler
    }

    pub(crate) fn states(&self) -> &wgpu::Buffer {
        &self.states
    }
}

/// The irradiance each Probe holds, in lux: linear RGB at each texel of its
/// map, row by row, the Probes ordered by X within Z within Y. `texels` is
/// the irradiance of a Cascade at `place`, rows top first without padding.
pub(crate) fn irradiance_by_probe(texels: &[u8], place: CascadePlace) -> Vec<Vec<[f32; 3]>> {
    texels_by_probe::<8, 3>(texels, IRRADIANCE_SIDE_TEXELS, place)
        .into_iter()
        .map(|probe| {
            let unscaled = |texel: [f32; 3]| texel.map(|value| value / PROBE_LIGHT_SCALE);
            probe.into_iter().map(unscaled).collect()
        })
        .collect()
}

/// The depth moments each Probe holds, in spacings and square spacings, laid
/// out as `irradiance_by_probe` lays out irradiance.
pub(crate) fn depth_moments_by_probe(texels: &[u8], place: CascadePlace) -> Vec<Vec<[f32; 2]>> {
    texels_by_probe::<4, 2>(texels, DEPTH_MOMENTS_SIDE_TEXELS, place)
}

/// The first `CHANNELS` fp16 values of each texel of `BYTES`, by Probe of a
/// Cascade at `place`, of a map `side_texels` wide.
fn texels_by_probe<const BYTES: usize, const CHANNELS: usize>(
    texels: &[u8],
    side_texels: u32,
    place: CascadePlace,
) -> Vec<Vec<[f32; CHANNELS]>> {
    let [across, levels, deep] = PROBE_COUNTS.map(|count| count as usize);
    let [scroll_across, scroll_levels, scroll_deep] = place.scroll().map(|scroll| scroll as usize);
    let side = side_texels as usize;
    let padded = padded_side_texels(side_texels) as usize;
    let (texels, _) = texels.as_chunks::<BYTES>();
    assert_eq!(texels.len(), across * levels * deep * padded * padded);
    let probe = |probe_index: usize| {
        let (level, row, column) = (
            (probe_index / (across * deep) + scroll_levels) % levels,
            (probe_index / across + scroll_deep) % deep,
            (probe_index + scroll_across) % across,
        );
        let texel = |texel_index: usize| {
            let (texel_row, texel_column) = (texel_index / side, texel_index % side);
            let levels_across = MAP_LEVELS_ACROSS as usize;
            let map_row = level / levels_across * deep + row;
            let map_column = level % levels_across * across + column;
            let texture_row = map_row * padded + 1 + texel_row;
            let texture_column = map_column * padded + 1 + texel_column;
            let channels = texels[texture_row * MAP_GRID[0] as usize * padded + texture_column];
            std::array::from_fn(|channel| {
                fp16_value(u16::from_le_bytes([
                    channels[2 * channel],
                    channels[2 * channel + 1],
                ]))
            })
        };
        (0..side * side).map(texel).collect()
    };
    (0..across * levels * deep).map(probe).collect()
}

/// The value of an IEEE 754 binary16's bits.
fn fp16_value(bits: u16) -> f32 {
    let (exponent, fraction) = (i32::from(bits >> 10 & 0x1f), bits & 0x3ff);
    let magnitude = match exponent {
        0 => f32::from(fraction) * 2f32.powi(-24),
        31 if fraction == 0 => f32::INFINITY,
        31 => f32::NAN,
        _ => (1.0 + f32::from(fraction) / 1024.0) * 2f32.powi(exponent - 15),
    };
    if bits >> 15 == 0 {
        magnitude
    } else {
        -magnitude
    }
}

#[cfg(test)]
mod tests {
    use glam::{DVec3, dvec3};

    use super::*;

    #[test]
    fn fp16_bits_read_as_their_values() {
        assert_eq!(fp16_value(0x0000), 0.0);
        assert_eq!(fp16_value(0x0001), 5.960_464_5e-8);
        assert_eq!(fp16_value(0x3c00), 1.0);
        assert_eq!(fp16_value(0xc000), -2.0);
        assert_eq!(fp16_value(0x7bff), 65504.0);
        assert_eq!(fp16_value(0xfc00), f32::NEG_INFINITY);
        assert!(fp16_value(0x7e00).is_nan());
    }

    fn place(centre_spacings: [i64; 3]) -> CascadePlace {
        CascadePlace {
            centre_spacings,
            spacing_metres: 1.0,
        }
    }

    #[test]
    fn a_cascade_stands_at_the_whole_spacings_nearest_its_camera() {
        for (anchor, offset, spacing, centre) in [
            ([0, 0, 0], [30.4, 1.65, 30.7], 1.0, [30.0, 2.0, 31.0]),
            ([-1, 0, 1563], [63.7, 0.4, 0.0], 1.0, [0.0, 0.0, 100_032.0]),
            ([0, 0, 0], [30.4, 1.65, 30.7], 24.0, [24.0, 0.0, 24.0]),
            (
                [-1, 0, 1564],
                [51.9, 0.4, 0.0],
                24.0,
                [-24.0, 0.0, 100_104.0],
            ),
        ] {
            let place = CascadePlace::about(anchor, offset, spacing);
            let centre = DVec3::from_array(centre);
            assert_eq!(place.centre(), centre);
            let to_first = dvec3(15.5, 7.5, 15.5) * f64::from(spacing);
            assert_eq!(place.first_probe(), centre - to_first);
        }
    }

    /// The lookup reads 12, 6 and 12 spacings about its centre, wherever in
    /// its cell the centre is, of the Probes filled, and none while none are.
    #[test]
    fn the_lookups_box_stands_about_its_centre_within_the_filled_probes() {
        let spacing = 8.0;
        for camera in [[3.5, 0.0, -3.5], [0.0; 3]] {
            let place = CascadePlace::about([0; 3], camera, spacing);
            let centre = anchored_position([0; 3], camera);
            let boxed = |first, end| {
                place.lookup_box(LOOKUP_REACH_SPACINGS, centre, [2.0, 0.0, 2.0], first, end)
            };
            let grid = camera.map(|metres| metres / spacing + 15.5);
            let [across, _, deep] = grid;
            assert_eq!(
                boxed([0; 3], PROBE_COUNTS),
                (
                    [across - 12.0, 1.5, deep - 12.0],
                    [across + 12.0, 13.5, deep + 12.0]
                )
            );
            let (first, last) = boxed([4, 0, 0], [32, 16, 28]);
            assert_eq!((first[0], last[2]), (4.0, 27.0));
            let (first, last) = boxed([0; 3], [0; 3]);
            assert!((0..3).all(|axis| first[axis] > last[axis]));
        }
    }

    #[test]
    fn a_lookup_box_stays_while_the_camera_strays_within_its_lag_but_up() {
        let lag = dvec3(6.0, 0.0, 6.0);
        let start = dvec3(10.0, 2.0, -4.0);
        let mut centre = LookupCentre::at(start);
        for _ in 0..100 {
            assert_eq!(centre.follow(start + dvec3(5.9, 0.0, -5.9), lag), start);
        }
        let raised = start + dvec3(5.9, 1.0, -5.9);
        assert_eq!(centre.follow(raised, lag), start + dvec3(0.0, 1.0, 0.0));
    }

    /// Past a lag of 2 m, a walking camera's box slides toward it at twice
    /// the camera's speed, trailing it by no more than the lag, and stops when
    /// the camera does; a jump takes it to the camera at once.
    #[test]
    fn a_lookup_box_slides_at_twice_the_cameras_speed_and_stops_with_it() {
        let lag = dvec3(2.0, 0.0, 2.0);
        let mut centre = LookupCentre::at(DVec3::ZERO);
        let mut walked = DVec3::ZERO;
        for _ in 0..8 {
            walked.z += 0.25;
            assert_eq!(centre.follow(walked, lag), DVec3::ZERO);
        }
        let mut followed = DVec3::ZERO;
        for _ in 0..40 {
            walked.z += 0.25;
            let next = centre.follow(walked, lag);
            assert!(next.z - followed.z <= 0.5, "{next} after {followed}");
            assert!(walked.z - next.z <= 2.0, "{next} behind {walked}");
            followed = next;
        }
        for _ in 0..10 {
            assert_eq!(centre.follow(walked, lag), followed);
        }
        let jumped = walked + dvec3(100.0, 0.0, 0.0);
        assert_eq!(centre.follow(jumped, lag).x, jumped.x);
    }

    /// A box behind a camera that strayed past its lag along Z goes on
    /// closing on it while the camera turns and walks along X.
    #[test]
    fn a_lookup_box_closes_on_a_camera_that_turns() {
        let lag = dvec3(2.0, 0.0, 2.0);
        let mut centre = LookupCentre::at(DVec3::ZERO);
        let mut walked = DVec3::ZERO;
        for _ in 0..9 {
            walked.z += 0.25;
            centre.follow(walked, lag);
        }
        let mut followed = DVec3::ZERO;
        for _ in 0..10 {
            walked.x += 0.25;
            followed = centre.follow(walked, lag);
        }
        assert_eq!(followed.z, walked.z);
    }

    #[test]
    fn a_cascade_shares_with_earlier_places_the_probes_that_stood_in_each() {
        let place_here = place([0, 0, -3]);
        let all = ([0; 3], [32, 16, 32]);
        assert_eq!(place_here.probes_also_in(&[Some(place_here); 8]), all);
        assert_eq!(
            place_here.probes_also_in(&[Some(place_here), None]).1,
            [0; 3]
        );
        assert_eq!(
            place_here
                .probes_also_in(&[place_here, place([-1, 0, 2]), place([-4, 3, -3])].map(Some)),
            ([0, 3, 5], [28, 16, 32])
        );
        let (first, end) =
            place_here.probes_also_in(&[place_here, place([0, 0, 1 << 40])].map(Some));
        assert!(first[2] >= end[2], "{first:?} to {end:?}");
        let (first, end) = place_here.probes_also_in(&[place_here, place([-33, 0, -3])].map(Some));
        assert!(first[0] >= end[0], "{first:?} to {end:?}");
    }

    /// One texel lit: in the second stored level's Probe stored 3 along X and
    /// 1 along Z, at the third row and sixth column of its map, past the
    /// gutter, of a Cascade whose lowest Probe's cell is -31, -1 and -1
    /// spacings from the Game world's origin, so stored at 1, 15 and 31.
    #[test]
    fn a_texel_of_the_irradiance_reads_back_in_its_probe() {
        let place = place([-15, 7, 15]);
        let (width, height) = (32 * 8 * 10, 64 * 10);
        let mut texels = vec![0; width * height * 8];
        let lit_texel = (10 + 1 + 2) * width + (32 + 3) * 10 + 1 + 5;
        texels[lit_texel * 8..][..6].copy_from_slice(&[0x00, 0x3c, 0x00, 0x40, 0x00, 0x42]);

        let irradiance = irradiance_by_probe(&texels, place);

        assert_eq!(place.scroll(), [1, 15, 31]);
        assert_eq!(irradiance.len(), 32 * 16 * 32);
        assert!(irradiance.iter().all(|probe| probe.len() == 8 * 8));
        assert_eq!(
            irradiance[(2 * 32 + 2) * 32 + 2][2 * 8 + 5],
            [16.0, 32.0, 48.0]
        );
        let lit_texels = irradiance
            .iter()
            .flatten()
            .filter(|&&texel| texel != [0.0; 3]);
        assert_eq!(lit_texels.count(), 1);
    }
}
