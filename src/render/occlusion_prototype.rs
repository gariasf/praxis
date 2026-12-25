//! The occlusion forms #1473 prices, chosen for a run by the environment
//! variable `PRAXIS_OCCLUSION`: comma-separated `key=value` options, none of
//! which leaves the contact term as `main` has it.
//!
//! - `reach=<metres>`: the contact term reaches that far everywhere.
//! - `spacings=<number>`: it reaches that many spacings of the Cascade that
//!   lights the pixel, `cap=<metres>` at most.
//! - `thickness=<metres>`: a visibility bitmask of occluders that thick, in
//!   place of horizons; `steps=<number>` samples a side of a slice;
//!   `power=<number>` the exponent of the final visibility.
//! - `rays=<number>`: that many rays from one pixel of each `tile=<pixels>`
//!   square, `ray_reach=<metres>` or `ray_spacings=<number>` long at most,
//!   `miss=normal` or `miss=direction` reading the Probes at a miss,
//!   averaged over `blur=<number>` tiles each way;
//!   `window=4` or `window=8` repeats the rays' directions every so many
//!   tiles and averages over a window as wide, in place of `blur`;
//!   `hit=held` lights a hit, the sun aside, as the Probes light the tile;
//!   `hit=dark` returns no light from a hit, `lamps=off` none of a point
//!   light's, and `join=off` leaves the rays' result unread, each to price a
//!   part.

use std::sync::OnceLock;

use crate::render::contact_pass::{CONTACT_RADIUS_MULTIPLIER, CONTACT_REACH_METRES};

#[derive(Clone, Copy, Debug)]
pub(crate) struct OcclusionOptions {
    pub(crate) reach_metres: f32,
    pub(crate) reach_spacings: f32,
    pub(crate) reach_cap_metres: f32,
    pub(crate) thickness_metres: f32,
    pub(crate) steps: u32,
    pub(crate) power: f32,
    pub(crate) rays: u32,
    pub(crate) tile: u32,
    pub(crate) ray_reach_metres: f32,
    pub(crate) ray_reach_spacings: f32,
    pub(crate) miss_along_ray: bool,
    pub(crate) filter_radius: u32,
    pub(crate) hits_lit: bool,
    pub(crate) filter_window: u32,
    pub(crate) hit_lamps: bool,
    pub(crate) joined: bool,
    pub(crate) hits_lit_as_tile: bool,
}

impl OcclusionOptions {
    pub(crate) fn from_environment() -> &'static OcclusionOptions {
        static OPTIONS: OnceLock<OcclusionOptions> = OnceLock::new();
        OPTIONS.get_or_init(|| {
            let text = std::env::var("PRAXIS_OCCLUSION").unwrap_or_default();
            let options = OcclusionOptions::parsed(&text);
            if !text.is_empty() {
                tracing::info!(?options, "occlusion prototype");
            }
            options
        })
    }

    fn parsed(text: &str) -> OcclusionOptions {
        let mut options = OcclusionOptions {
            reach_metres: CONTACT_REACH_METRES * CONTACT_RADIUS_MULTIPLIER,
            reach_spacings: 0.0,
            reach_cap_metres: 1e6,
            thickness_metres: 0.0,
            steps: 3,
            power: 2.2,
            rays: 0,
            tile: 8,
            ray_reach_metres: 0.0,
            ray_reach_spacings: 2.0,
            miss_along_ray: false,
            filter_radius: 1,
            hits_lit: true,
            filter_window: 0,
            hit_lamps: true,
            joined: true,
            hits_lit_as_tile: false,
        };
        for option in text.split(',').filter(|option| !option.is_empty()) {
            let (key, value) = option.split_once('=').unwrap_or((option, ""));
            let number = || -> f32 {
                value
                    .parse()
                    .unwrap_or_else(|_| panic!("PRAXIS_OCCLUSION: `{option}` has no number"))
            };
            match key {
                "reach" => options.reach_metres = number(),
                "spacings" => options.reach_spacings = number(),
                "cap" => options.reach_cap_metres = number(),
                "thickness" => options.thickness_metres = number(),
                "steps" => options.steps = number() as u32,
                "power" => options.power = number(),
                "rays" => options.rays = number() as u32,
                "tile" => options.tile = number() as u32,
                "ray_reach" => options.ray_reach_metres = number(),
                "ray_spacings" => options.ray_reach_spacings = number(),
                "blur" => options.filter_radius = number() as u32,
                "hit" => {
                    options.hits_lit = value != "dark";
                    options.hits_lit_as_tile = value == "held";
                }
                "lamps" => options.hit_lamps = value != "off",
                "join" => options.joined = value != "off",
                "window" => options.filter_window = value.parse().expect("window"),
                "miss" => options.miss_along_ray = value == "direction",
                _ => panic!("PRAXIS_OCCLUSION has no option `{key}`"),
            }
        }
        options
    }

    /// Whether rays are traced from each tile.
    pub(crate) fn traces(&self) -> bool {
        self.rays > 0
    }

    /// The WGSL constants the shader modules read.
    pub(crate) fn constants(&self) -> String {
        format!(
            "const OCCLUSION_REACH_METRES: f32 = {:?};\n\
             const OCCLUSION_REACH_SPACINGS: f32 = {:?};\n\
             const OCCLUSION_REACH_CAP_METRES: f32 = {:?};\n\
             const OCCLUSION_THICKNESS_METRES: f32 = {:?};\n\
             const OCCLUSION_STEPS: u32 = {}u;\n\
             const OCCLUSION_POWER: f32 = {:?};\n\
             const NEAR_RAYS_TRACED: bool = {};\n\
             const NEAR_RAYS: u32 = {}u;\n\
             const NEAR_RAY_TILE: u32 = {}u;\n\
             const NEAR_RAY_REACH_METRES: f32 = {:?};\n\
             const NEAR_RAY_REACH_SPACINGS: f32 = {:?};\n\
             const NEAR_RAY_MISS_ALONG_RAY: bool = {};\n\
             const NEAR_RAY_FILTER_RADIUS: i32 = {};\n\
             const NEAR_RAY_HITS_LIT: bool = {};\n\
             const NEAR_RAY_FILTER_WINDOW: i32 = {};\n\
             const NEAR_RAY_HIT_LAMPS: bool = {};\n\
             const NEAR_RAYS_JOINED: bool = {};\n\
             const NEAR_RAY_HITS_LIT_AS_TILE: bool = {};\n\
             const WIDE_FINEST_CASCADE: bool = {};\n",
            self.reach_metres,
            self.reach_spacings,
            self.reach_cap_metres,
            self.thickness_metres,
            self.steps,
            self.power,
            self.traces(),
            self.rays.max(1),
            self.tile,
            self.ray_reach_metres,
            self.ray_reach_spacings,
            self.miss_along_ray,
            self.filter_radius,
            self.hits_lit,
            self.filter_window,
            self.hit_lamps,
            self.joined,
            self.hits_lit_as_tile,
            cfg!(feature = "wide-finest-cascade"),
        )
    }
}
