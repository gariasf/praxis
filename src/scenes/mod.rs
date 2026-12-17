#[cfg(feature = "cook")]
use std::f32::consts::{PI, TAU};
use std::time::Duration;

// Shadows the prelude's `ContextExt`, whose `context` and `with_context` make anyhow's ambiguous.
use anyhow::Context as ContextExt;
use bevy_ecs::prelude::*;

use crate::assets::{AssetLoader, MaterialChannel};
use crate::camera::{Camera, CameraPath, ev100_for_exposure};
#[cfg(feature = "cook")]
use crate::components::PointLight;
use crate::components::{Bend, DirectionalLight, MaterialRef, MeshRef, Transform};
#[cfg(feature = "cook")]
use std::sync::Arc;

#[cfg(feature = "cook")]
use crate::cook::{ImageGenerator, LoadedImage};
use crate::cooked::{AssetId, AssetKind, AssetName, AssetSource};
#[cfg(feature = "cook")]
use crate::cooked::{CookedLight, CookedMaterial, CookedPlacement, chunk_holding};
use crate::environment::Environment;
use crate::helmet::HelmetAssets;
use crate::render::CrowdForm;
use crate::render::sky_pass::TOP_OF_ATMOSPHERE_ILLUMINANCE;
#[cfg(feature = "cook")]
use crate::streaming::{LoadedChunks, load_chunk};
use crate::time::{FixedTime, SIXTY_HERTZ, TICK, TICK_SECONDS};
use crate::transform::{PreviousWorldTransform, Teleported};

pub mod house;
pub(crate) mod simulation;
mod town;
pub(crate) mod world;

/// The last frame `capture` renders: a Golden's, and every scene's first
/// checked frame.
const GOLDEN_FRAME: u32 = crate::capture::FRAME_COUNT - 1;

/// The Reference scenes `capture` renders, each with a camera path in frames
/// and a frame delta.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum ReferenceScene {
    /// SciFiHelmet and a material sweep, fetched into `assets/`; local runs only.
    Helmet,
    /// Spheres across metallic (rows) and roughness (columns) on neutral Layers.
    PbrSweep,
    /// A ground plane with a generated grid texture, tiled twice.
    UvGrid,
    /// Khronos NormalTangentTest, committed in `assets/`, seen face on: real
    /// bumps beside normal-mapped quads that should shade the same.
    NormalTangent,
    /// Two ground planes of contrasting colour 1 cm apart, 4 km square in
    /// tiles of 125 m and centred 2 km in front of the camera, seen at a
    /// grazing angle: the upper plane covers the lower one everywhere
    /// under reversed depth, and they interleave under standard depth.
    FarCoplanar,
    /// Five textured spheres, each circling and spinning in its parent's
    /// frame, moved per Tick and drawn blended between Ticks (ADR 0022).
    Orrery,
    /// A glossy checker floor 100 m long, seen at a grazing angle under one
    /// raking point light: its fine checks and high-frequency bumps show
    /// mips, anisotropic filtering and Toksvig.
    Minification,
    /// 10,000 4×4 Textures resident in the albedo Channel, each one colour
    /// that encodes its index, and a 10 × 10 grid of quads, each with its own
    /// Material, sampling Layers across the whole range.
    TextureWall,
    /// A sphere over a ground plane, one Mesh whose two Primitives name
    /// their own Materials, under the sun and one point light: the sphere's
    /// shadow from the sun, traced per pixel, matches its analytic shadow.
    Shadows,
    /// 100 figures of 5,120 triangles, each its own Mesh, swaying in the
    /// fixed schedule as the GPU bends them each frame, a stand-in for
    /// skinned crowd members. Their Meshes have no BLAS, which would
    /// hold their rest shape: each casts its shadow through rigid shadow
    /// proxies, one per bone of its middle, Moving Instances in the dynamic
    /// TLAS.
    Crowd,
    /// A procedural town of 1 × 1 km at M3's target scale (ADR 0013): about
    /// 205,000 Instances, 10,000 of them pigeons circling in flocks, and
    /// 1,024 street lamps, seen from street level, then from over the
    /// rooftops (`town.rs`).
    Town,
    /// A generated Game world of 40 × 40 Chunks, settlements with sparse
    /// farms between them, whose library of Textures outgrows the texture
    /// pool, seen out to its 2 km View distance, its Chunks past the 256 m
    /// Load radius as Far proxies, with flat ground beyond (`world.rs`).
    World,
    /// Two rooms sharing a thin wall, room A with an open door and a lamp,
    /// room B with a window that lets the sun onto its floor, in a yard
    /// with a freestanding thin wall and props on the ground, seen from the
    /// yard, through the door and in each room, exposed for each
    /// (`house.rs`).
    House,
}

/// A Motion path: a camera path through a Reference scene at eye height
/// along a street, at `motion_path_metres_per_frame`, then holding still for
/// `MOTION_PATH_HELD_FRAMES`, which the bench's stability measure renders.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum MotionPath {
    /// `town`'s avenue, north from where its own path starts.
    TownStreet,
    /// `world`'s street that its bench path flies over, north from its
    /// settlement's south edge across the Load radius.
    WorldStreet,
}

/// Driving speed, in metres a frame at 60 Hz.
const MOTION_PATH_METRES_PER_FRAME: f64 = 15.0 / 60.0;
/// How far `town`'s avenue path moves before it stops.
const TOWN_STREET_METRES: f64 = 60.0;

/// The directions a Motion path's held camera turns through, one a frame,
/// with `PRAXIS_STABILITY_LOOK_AROUND` set: ahead, right, behind, left and up.
const LOOK_AROUND_HEADINGS: [glam::DVec3; 5] = [
    glam::DVec3::NEG_Z,
    glam::DVec3::X,
    glam::DVec3::Z,
    glam::DVec3::NEG_X,
    glam::DVec3::new(0.0, 0.8, -0.6),
];

/// The Motion paths' metres a frame: `PRAXIS_STABILITY_METRES_PER_FRAME`
/// when it is set, else driving speed.
fn motion_path_metres_per_frame() -> f64 {
    static METRES_PER_FRAME: std::sync::OnceLock<f64> = std::sync::OnceLock::new();
    *METRES_PER_FRAME.get_or_init(|| {
        std::env::var("PRAXIS_STABILITY_METRES_PER_FRAME")
            .ok()
            .and_then(|value| value.parse().ok())
            .unwrap_or(MOTION_PATH_METRES_PER_FRAME)
    })
}
/// The frames a Motion path holds still after it stops.
pub const MOTION_PATH_HELD_FRAMES: u32 = 240;

impl MotionPath {
    pub const ALL: [Self; 2] = [Self::TownStreet, Self::WorldStreet];

    /// The name the stability command selects the path by.
    pub fn name(self) -> &'static str {
        match self {
            Self::TownStreet => "town-street",
            Self::WorldStreet => "world-street",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|path| path.name() == name)
    }

    pub fn scene(self) -> ReferenceScene {
        match self {
            Self::TownStreet => ReferenceScene::Town,
            Self::WorldStreet => ReferenceScene::World,
        }
    }

    /// The frame the camera stops on: it moves on every frame up to it, and
    /// on none after.
    pub fn stop_frame(self) -> u32 {
        match self {
            Self::TownStreet => (TOWN_STREET_METRES / motion_path_metres_per_frame()).ceil() as u32,
            Self::WorldStreet => {
                (self.scene().load_radius_metres() / motion_path_metres_per_frame()).ceil() as u32
            }
        }
    }

    /// The camera at `frame`, exposed as its scene's path is.
    pub(crate) fn camera_at(self, frame: u32) -> Camera {
        let start = match self {
            Self::TownStreet => town::STREET_START,
            Self::WorldStreet => world::street_start(),
        };
        let stop = self.stop_frame();
        let looking_around = std::env::var_os("PRAXIS_STABILITY_LOOK_AROUND").is_some();
        let heading = if looking_around && frame > stop {
            LOOK_AROUND_HEADINGS[((frame - stop) as usize) % LOOK_AROUND_HEADINGS.len()]
        } else {
            -glam::DVec3::Z
        };
        let travelled = motion_path_metres_per_frame() * f64::from(frame.min(stop));
        let position = start + heading * travelled;
        Camera {
            ev100: self.scene().ev100(frame),
            ..Camera::looking_at(position, position + heading)
        }
    }
}

impl ReferenceScene {
    pub const ALL: [Self; 13] = [
        Self::Helmet,
        Self::PbrSweep,
        Self::UvGrid,
        Self::NormalTangent,
        Self::FarCoplanar,
        Self::Orrery,
        Self::Minification,
        Self::TextureWall,
        Self::Shadows,
        Self::Crowd,
        Self::Town,
        Self::World,
        Self::House,
    ];

    /// The name the capture command selects the scene by.
    pub fn name(self) -> &'static str {
        match self {
            Self::Helmet => "helmet",
            Self::PbrSweep => "pbr-sweep",
            Self::UvGrid => "uv-grid",
            Self::NormalTangent => "normal-tangent",
            Self::FarCoplanar => "far-coplanar",
            Self::Orrery => "orrery",
            Self::Minification => "minification",
            Self::TextureWall => "texture-wall",
            Self::Shadows => "shadows",
            Self::Crowd => "crowd",
            Self::Town => "town",
            Self::World => "world",
            Self::House => "house",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|scene| scene.name() == name)
    }

    /// The Asset ID of the scene's procedural Material `name`.
    pub(crate) fn material_id(self, name: &str) -> AssetId {
        let source = AssetSource::Scene(self.name());
        AssetId::new(source, AssetKind::Material, AssetName::Name(name))
    }

    /// The Asset ID of the scene's procedural Mesh `name`.
    pub(crate) fn mesh_id(self, name: &str) -> AssetId {
        let source = AssetSource::Scene(self.name());
        AssetId::new(source, AssetKind::Mesh, AssetName::Name(name))
    }

    /// The Asset ID of the scene's procedural Texture `name` in `channel`.
    pub(crate) fn texture_id(self, channel: MaterialChannel, name: &str) -> AssetId {
        let source = AssetSource::Scene(self.name());
        AssetId::new(source, AssetKind::Texture(channel), AssetName::Name(name))
    }

    /// The manifest sources the scene references, by GUID.
    #[cfg(feature = "cook")]
    pub(crate) fn source_files(self) -> &'static [u128] {
        match self {
            Self::Helmet => &[SCI_FI_HELMET],
            Self::NormalTangent => &[NORMAL_TANGENT_TEST],
            Self::PbrSweep
            | Self::UvGrid
            | Self::FarCoplanar
            | Self::Orrery
            | Self::Minification
            | Self::TextureWall
            | Self::Shadows
            | Self::Crowd
            | Self::World
            | Self::House => &[],
            Self::Town => &town::SOURCE_FILES,
        }
    }

    /// The scene's Textures that cook from a fetched image file, by name,
    /// with their Channel and the file's manifest GUID, which
    /// `source_files` lists.
    #[cfg(feature = "cook")]
    pub(crate) fn fetched_textures(self) -> Vec<(String, MaterialChannel, u128)> {
        match self {
            Self::Town => town::fetched_textures(),
            _ => Vec::new(),
        }
    }

    /// The scene's procedural Materials by name; glTF Materials cook from
    /// their manifest source.
    #[cfg(feature = "cook")]
    pub(crate) fn materials(self) -> Vec<(String, CookedMaterial)> {
        let factors = |base_color, metallic, roughness, albedo: Option<&str>| CookedMaterial {
            base_color,
            metallic,
            roughness,
            emissive: [0.0; 3],
            normal_scale: 1.0,
            textures: [
                albedo.map(|name| self.texture_id(MaterialChannel::Albedo, name)),
                None,
                None,
                None,
                None,
            ],
        };
        let sweep = |base_color| {
            SWEEP_METALLIC.into_iter().flat_map(move |metallic| {
                SWEEP_ROUGHNESS.into_iter().map(move |roughness| {
                    let name = sweep_material_name(metallic, roughness);
                    (name, factors(base_color, metallic, roughness, None))
                })
            })
        };
        match self {
            Self::Helmet => sweep(HELMET_SWEEP_BASE_COLOR).collect(),
            Self::PbrSweep => sweep(SWEEP_BASE_COLOR).collect(),
            Self::UvGrid => vec![(
                "grid".into(),
                factors([1.0; 4], 0.0, UV_GRID_ROUGHNESS, Some("grid")),
            )],
            Self::NormalTangent => Vec::new(),
            Self::FarCoplanar => ["upper", "lower"]
                .into_iter()
                .zip(FAR_COPLANAR_COLORS)
                .map(|(name, base_color)| {
                    let material = factors(base_color, 0.0, FAR_COPLANAR_ROUGHNESS, None);
                    (name.into(), material)
                })
                .collect(),
            Self::Orrery => vec![(
                "grid".into(),
                factors([1.0; 4], 0.0, ORRERY_ROUGHNESS, Some("grid")),
            )],
            Self::Minification => vec![(
                "ground".into(),
                CookedMaterial {
                    // Factors of 1 pass the Textures' values through.
                    base_color: [1.0; 4],
                    metallic: 1.0,
                    roughness: 1.0,
                    emissive: [0.0; 3],
                    normal_scale: 1.0,
                    textures: [
                        Some(self.texture_id(MaterialChannel::Albedo, "checker")),
                        Some(self.texture_id(MaterialChannel::Normal, "bumps")),
                        Some(self.texture_id(MaterialChannel::MetallicRoughness, "gloss")),
                        None,
                        None,
                    ],
                },
            )],
            Self::TextureWall => (0..TEXTURE_WALL_QUADS)
                .map(|quad| {
                    let texture = wall_texture_name(quad * TEXTURE_WALL_TEXTURE_STRIDE);
                    let material = factors([1.0; 4], 0.0, TEXTURE_WALL_ROUGHNESS, Some(&texture));
                    (wall_material_name(quad), material)
                })
                .collect(),
            Self::Shadows => ["ground", "sphere"]
                .into_iter()
                .zip(SHADOWS_COLORS)
                .map(|(name, base_color)| {
                    let material = factors(base_color, 0.0, SHADOWS_ROUGHNESS, None);
                    (name.into(), material)
                })
                .collect(),
            Self::Crowd => ["ground", "figure"]
                .into_iter()
                .zip(CROWD_COLORS)
                .map(|(name, base_color)| {
                    let material = factors(base_color, 0.0, CROWD_ROUGHNESS, None);
                    (name.into(), material)
                })
                .collect(),
            Self::Town => town::materials(),
            Self::World => world::materials(),
            Self::House => house::materials(),
        }
    }

    /// The scene's generated Textures by name, with their Channel. A
    /// metallic-roughness Texture cooks widened by the normal Texture of the
    /// Material that samples it (Toksvig).
    #[cfg(feature = "cook")]
    pub(crate) fn textures(self) -> Vec<(String, MaterialChannel, ImageGenerator)> {
        match self {
            Self::UvGrid | Self::Orrery => {
                let grid = || LoadedImage {
                    pixels: grid_texture(),
                    width: GRID_TEXTURE_SIZE,
                    height: GRID_TEXTURE_SIZE,
                };
                vec![("grid".into(), MaterialChannel::Albedo, Arc::new(grid))]
            }
            Self::Minification => vec![
                (
                    "checker".into(),
                    MaterialChannel::Albedo,
                    Arc::new(checker_texture),
                ),
                (
                    "bumps".into(),
                    MaterialChannel::Normal,
                    Arc::new(bump_texture),
                ),
                (
                    "gloss".into(),
                    MaterialChannel::MetallicRoughness,
                    Arc::new(gloss_texture),
                ),
            ],
            Self::TextureWall => (0..TEXTURE_WALL_TEXTURES)
                .map(|index| {
                    let texture: ImageGenerator = Arc::new(move || wall_texture(index));
                    (wall_texture_name(index), MaterialChannel::Albedo, texture)
                })
                .collect(),
            Self::Helmet
            | Self::PbrSweep
            | Self::NormalTangent
            | Self::FarCoplanar
            | Self::Shadows
            | Self::Crowd
            | Self::Town
            | Self::House => Vec::new(),
            Self::World => world::textures(),
        }
    }

    /// The scene's procedural Meshes by name, each with its Primitives; glTF
    /// Meshes cook from their manifest source.
    #[cfg(feature = "cook")]
    pub(crate) fn meshes(self) -> Vec<(&'static str, Vec<ScenePrimitive>)> {
        match self {
            Self::Helmet | Self::NormalTangent => Vec::new(),
            Self::PbrSweep => vec![("sphere", vec![(scene_sphere(SPHERE_RADIUS), None)])],
            Self::UvGrid => vec![("plane", vec![(ground_plane(4.0, 2.0), Some("grid"))])],
            Self::FarCoplanar => {
                let tile = ground_plane((FAR_COPLANAR_TILE_METRES / 2.0) as f32, 1.0);
                vec![("plane", vec![(tile, None)])]
            }
            Self::Orrery => vec![("sphere", vec![(scene_sphere(SPHERE_RADIUS), Some("grid"))])],
            Self::Minification => {
                let ground = ground_plane(MINIFICATION_HALF_SIZE, MINIFICATION_UV_REPEAT);
                vec![("ground", vec![(ground, Some("ground"))])]
            }
            Self::TextureWall => {
                let quad = ground_plane(TEXTURE_WALL_QUAD_HALF_SIZE, 1.0);
                vec![("quad", vec![(quad, None)])]
            }
            Self::Shadows => {
                let mut sphere = scene_sphere(SHADOWS_SPHERE_RADIUS);
                for position in &mut sphere.positions {
                    position[1] += SHADOWS_SPHERE_HEIGHT;
                }
                let ground = ground_plane(SHADOWS_GROUND_HALF_SIZE, 1.0);
                let primitives = vec![(ground, Some("ground")), (sphere, Some("sphere"))];
                vec![("sphere-over-plane", primitives)]
            }
            // The figures' Material is their Renderables', so each Mesh
            // loaded for a figure shares it.
            Self::Crowd => {
                let ground = ground_plane(CROWD_GROUND_HALF_SIZE, 1.0);
                let [longitudes, latitudes] = CROWD_PROXY_SEGMENTS;
                vec![
                    ("ground", vec![(ground, Some("ground"))]),
                    ("figure", vec![(crowd_figure(), None)]),
                    ("proxy", vec![(uv_sphere(1.0, longitudes, latitudes), None)]),
                ]
            }
            Self::Town => town::meshes(),
            Self::World => world::meshes(),
            Self::House => house::meshes(),
        }
    }

    /// The Asset ID of the scene's Chunk at integer `coordinates`, x then z.
    pub(crate) fn chunk_id(self, [x, z]: [i32; 2]) -> AssetId {
        let source = AssetSource::Scene(self.name());
        let name = format!("{x} {z}");
        AssetId::new(source, AssetKind::Chunk, AssetName::Name(&name))
    }

    /// The Asset ID of the Far proxy of the scene's Chunk at `coordinates`.
    pub(crate) fn far_proxy_id(self, [x, z]: [i32; 2]) -> AssetId {
        let source = AssetSource::Scene(self.name());
        let name = format!("far proxy {x} {z}");
        AssetId::new(source, AssetKind::Mesh, AssetName::Name(&name))
    }

    /// The Asset IDs of the Material baked for the Far proxy of the Chunk at
    /// `coordinates`, and of its albedo and metallic-roughness Textures.
    #[cfg(feature = "cook")]
    pub(crate) fn far_proxy_baked_ids(self, [x, z]: [i32; 2]) -> [AssetId; 3] {
        let name = format!("far proxy {x} {z}");
        [
            self.material_id(&name),
            self.texture_id(MaterialChannel::Albedo, &name),
            self.texture_id(MaterialChannel::MetallicRoughness, &name),
        ]
    }

    /// The Mesh of the ground tiles of a scene with a Far field, each of
    /// whose Chunks cooks a Far proxy.
    #[cfg(feature = "cook")]
    pub(crate) fn far_field_ground(self) -> Option<AssetId> {
        (self == Self::World).then(|| self.mesh_id("ground"))
    }

    /// The coordinates of the Chunks the scene's static content lies in, x
    /// then z, in coordinate order: the Chunks that exist, which the Chunk
    /// streamer streams within the Load radius.
    pub(crate) fn chunk_coordinates(self) -> Vec<[i32; 2]> {
        match self {
            Self::Minification | Self::Shadows | Self::Crowd | Self::House => vec![[0, 0]],
            Self::Helmet
            | Self::PbrSweep
            | Self::UvGrid
            | Self::NormalTangent
            | Self::Orrery
            | Self::TextureWall => chunk_square(-1..1),
            Self::FarCoplanar => {
                let plane_chunks = (-8..8).flat_map(|x| (-16..0).map(move |z| [x, z]));
                let coloured_light_chunks = [[-1, 0], [0, 0]];
                let mut coordinates: Vec<_> = plane_chunks.chain(coloured_light_chunks).collect();
                coordinates.sort_unstable();
                coordinates
            }
            Self::Town => chunk_square(-2..2),
            Self::World => chunk_square(-world::CHUNKS_PER_SIDE / 2..world::CHUNKS_PER_SIDE / 2),
        }
    }

    /// Loads the scene's Chunks through `loader`, in coordinate order.
    #[cfg(feature = "cook")]
    pub(crate) fn load_chunks(self, loader: &mut dyn AssetLoader) -> anyhow::Result<LoadedChunks> {
        let chunks = self
            .chunk_coordinates()
            .into_iter()
            .map(|coordinates| load_chunk(loader, self.chunk_id(coordinates), coordinates))
            .collect::<anyhow::Result<_>>()?;
        Ok(LoadedChunks(chunks))
    }

    /// What the scene's Chunks cook from: the Placements of what does not
    /// move and the point lights, each translated from the World's origin.
    #[cfg(feature = "cook")]
    pub(crate) fn static_content(self) -> (Vec<CookedPlacement>, Vec<CookedLight>) {
        let at_origin = |mesh| vec![placed(self.mesh_id(mesh), None, glam::DVec3::ZERO)];
        let coloured_lights = || cooked_lights(&COLOURED_LIGHTS);
        match self {
            Self::Helmet => (helmet_placements(), coloured_lights()),
            Self::PbrSweep => (pbr_sweep_placements(), coloured_lights()),
            Self::UvGrid => (at_origin("plane"), coloured_lights()),
            Self::NormalTangent => {
                let mesh = normal_tangent_mesh_id();
                (
                    vec![placed(mesh, None, glam::DVec3::ZERO)],
                    coloured_lights(),
                )
            }
            Self::FarCoplanar => (far_coplanar_placements(), coloured_lights()),
            Self::Orrery => (Vec::new(), coloured_lights()),
            Self::Minification => (at_origin("ground"), cooked_lights(&MINIFICATION_LIGHTS)),
            Self::TextureWall => (texture_wall_placements(), Vec::new()),
            Self::Shadows => (
                at_origin("sphere-over-plane"),
                cooked_lights(&SHADOWS_LIGHTS),
            ),
            Self::Crowd => (at_origin("ground"), Vec::new()),
            Self::Town => town::static_content(),
            Self::World => world::static_content(),
            Self::House => house::static_content(),
        }
    }

    /// What the scene's Chunk at `coordinates` cooks from, where its
    /// generator makes one Chunk alone, as `world`'s does: the Placements
    /// and point lights whose pivots it holds, in `static_content`'s order,
    /// each translated from the World's origin. Every other scene's Chunks
    /// are cut from its whole `static_content`.
    #[cfg(feature = "cook")]
    pub(crate) fn chunk_content(
        self,
        coordinates: [i32; 2],
    ) -> Option<(Vec<CookedPlacement>, Vec<CookedLight>)> {
        let (mut placements, mut lights) = match self {
            Self::World => world::static_content_reaching(coordinates),
            _ => return None,
        };
        placements.retain(|placement| chunk_holding(placement.translation) == coordinates);
        lights.retain(|light| chunk_holding(light.translation) == coordinates);
        Some((placements, lights))
    }

    /// What stands in the scene's Chunk at `coordinates`, where its
    /// generator makes one Chunk alone: `chunk_content`'s Placements and
    /// lights, but each building whole where the Chunk holds its walls'
    /// pivot, with each window of its own whichever Chunk holds that
    /// window's pivot, and nothing of it where the Chunk does not.
    #[cfg(feature = "cook")]
    pub(crate) fn chunk_standing_content(
        self,
        coordinates: [i32; 2],
    ) -> Option<(Vec<CookedPlacement>, Vec<CookedLight>)> {
        match self {
            Self::World => Some(world::static_content_standing(coordinates)),
            _ => None,
        }
    }

    /// The camera at `frame`, moved by `shift` metres. The path is a function
    /// of the frame number, not of time, so it does not depend on machine
    /// speed.
    pub(crate) fn camera_at(self, frame: u32, shift: glam::DVec3) -> Camera {
        let mut camera = match self {
            Self::Helmet => Camera::new(),
            Self::PbrSweep => orbit(frame, 6.5, 1.0),
            Self::UvGrid => orbit(frame, 9.0, 7.0),
            // A fixed camera, face on: normal mapping holds up best there, per
            // github.com/KhronosGroup/glTF-Sample-Assets/tree/edc7c9e67c639d230715049ee31f9a96a6babbbe/Models/NormalTangentTest
            Self::NormalTangent => Camera::looking_at(
                glam::dvec3(0.0, NORMAL_TANGENT_CENTRE_HEIGHT, 3.2),
                glam::dvec3(0.0, NORMAL_TANGENT_CENTRE_HEIGHT, 0.0),
            ),
            Self::FarCoplanar => Camera::looking_at(
                glam::dvec3(0.0, FAR_COPLANAR_CAMERA_HEIGHT, 0.0),
                glam::dvec3(0.0, 0.0, -FAR_COPLANAR_DISTANCE),
            ),
            Self::Orrery => {
                Camera::looking_at(glam::dvec3(0.5, 3.6, 4.2), glam::dvec3(1.1, 0.0, -0.7))
            }
            Self::Minification => {
                Camera::looking_at(MINIFICATION_CAMERA, MINIFICATION_CAMERA_TARGET)
            }
            Self::TextureWall => Camera::looking_at(TEXTURE_WALL_CAMERA, glam::DVec3::ZERO),
            Self::Shadows => Camera::looking_at(SHADOWS_CAMERA, SHADOWS_CAMERA_TARGET),
            Self::Crowd => Camera::looking_at(CROWD_CAMERA, CROWD_CAMERA_TARGET),
            Self::Town => town::camera_at(frame),
            Self::World => world::camera_at(frame),
            Self::House => house::camera_at(frame),
        };
        camera.position += shift;
        camera.ev100 = self.ev100(frame);
        camera
    }

    /// Whether the scene is lit and exposed as a sunny day is: town, world
    /// and house. The others keep a white sun whose illuminance exposes to
    /// 1, which their tests' oracles assume.
    fn is_sunny_day(self) -> bool {
        match self {
            Self::Town | Self::World | Self::House => true,
            Self::Helmet
            | Self::PbrSweep
            | Self::UvGrid
            | Self::NormalTangent
            | Self::FarCoplanar
            | Self::Orrery
            | Self::Minification
            | Self::TextureWall
            | Self::Shadows
            | Self::Crowd => false,
        }
    }

    /// The scene's exposure at `frame`, an EV100 set by hand (ADR 0023):
    /// `SUNNY_DAY_EV100` in town, world and house's yard, which house keys
    /// down to 12.35 in its rooms along its path. Each other scene
    /// exposes the sun's illuminance to 1, as it was lit before its lights
    /// took photometric units: EV100 16.35.
    fn ev100(self, frame: u32) -> f32 {
        match self {
            Self::House => SUNNY_DAY_EV100 - house::stops_under_the_yard(frame),
            _ if self.is_sunny_day() => SUNNY_DAY_EV100,
            _ => ev100_for_exposure(1.0 / SUN_ILLUMINANCE),
        }
    }

    /// The time each frame of a capture advances by. The orrery's frames, at
    /// 144 Hz, land at a different point between Ticks each time, and the
    /// last lands two thirds of the way from one Tick to the next.
    pub(crate) fn frame_delta(self) -> Duration {
        match self {
            Self::Orrery => Duration::from_nanos(6_944_444),
            Self::Helmet
            | Self::PbrSweep
            | Self::UvGrid
            | Self::NormalTangent
            | Self::FarCoplanar
            | Self::Minification
            | Self::TextureWall
            | Self::Shadows
            | Self::Crowd
            | Self::Town
            | Self::World
            | Self::House => SIXTY_HERTZ,
        }
    }

    /// The frame of its camera path that runs Tick `tick`, the first to draw
    /// what it changed, when every frame advances the World by `frame_delta`
    /// as a capture's do.
    pub fn frame_running_tick(self, tick: u64) -> u32 {
        let through_tick_nanoseconds = u128::from(tick + 1) * TICK.as_nanos();
        (through_tick_nanoseconds.div_ceil(self.frame_delta().as_nanos()) - 1) as u32
    }

    /// The frames of its camera path whose captures are its Goldens, the
    /// first the last `capture` renders. `helmet`, whose source is fetched,
    /// has none. `world`'s are over farmland with its settlement across the
    /// Load radius, at the settlement's edge, over its roofs, and over the
    /// farmland past it with the next settlement whole in the Far field.
    /// `house`'s are in room A before its lamp comes on, in room A lit by
    /// the lamp with its door still shut, in room A with the door open, in
    /// its yard, and in room B before the sun's step.
    pub fn golden_frames(self) -> &'static [u32] {
        match self {
            Self::Helmet => &[],
            Self::World => &[GOLDEN_FRAME, 300, 599, 1500],
            Self::House => &[GOLDEN_FRAME, 180, 300, 750, 1320],
            Self::PbrSweep
            | Self::UvGrid
            | Self::NormalTangent
            | Self::FarCoplanar
            | Self::Orrery
            | Self::Minification
            | Self::TextureWall
            | Self::Shadows
            | Self::Crowd
            | Self::Town => &[GOLDEN_FRAME],
        }
    }

    /// The frames of its camera path where the Goldens test compares its
    /// culling and Froxel lists and the gallery draws it, its Golden frames
    /// among them. `town`'s are two on the street, two on the rise over the
    /// rooftops and four round the circle.
    pub fn checked_frames(self) -> &'static [u32] {
        match self {
            Self::Helmet => &[GOLDEN_FRAME],
            Self::Town => &[GOLDEN_FRAME, 300, 500, 700, 900, 1200, 1500, 1800],
            Self::PbrSweep
            | Self::UvGrid
            | Self::NormalTangent
            | Self::FarCoplanar
            | Self::Orrery
            | Self::Minification
            | Self::TextureWall
            | Self::Shadows
            | Self::Crowd
            | Self::World
            | Self::House => self.golden_frames(),
        }
    }

    /// The scene's Load radius, in metres: the world's 256 m, or for
    /// `far_coplanar` and `town` one that holds every Chunk they have from
    /// each frame of their camera paths, as the others' 256 m does.
    pub(crate) fn load_radius_metres(self) -> f64 {
        match self {
            Self::FarCoplanar => 4352.0,
            Self::Town => 1024.0,
            Self::Helmet
            | Self::PbrSweep
            | Self::UvGrid
            | Self::NormalTangent
            | Self::Orrery
            | Self::Minification
            | Self::TextureWall
            | Self::Shadows
            | Self::Crowd
            | Self::World
            | Self::House => 256.0,
        }
    }

    /// The scene's View distance, in metres: the world's 2 km, or the Load
    /// radius of the others, which have no Far field.
    pub(crate) fn view_distance_metres(self) -> f64 {
        match self {
            Self::World => 2000.0,
            _ => self.load_radius_metres(),
        }
    }

    /// The scene's sun, white, of the luminous solar constant on a sunny
    /// day, which the sky pass takes through the atmosphere, and of
    /// `SUN_ILLUMINANCE` elsewhere: a directional light whose forward axis is
    /// turned to shine along the scene's direction.
    /// town's stands 33° up in the south-southwest, behind the camera's
    /// street, so the street takes the sun between long shadows. house's
    /// stands 37° up in the south-southeast at Tick 0, so it shines through
    /// room B's window onto its floor, and turns west from there.
    pub(crate) fn sun(self) -> (Transform, DirectionalLight) {
        let direction = match self {
            Self::Helmet
            | Self::PbrSweep
            | Self::UvGrid
            | Self::NormalTangent
            | Self::FarCoplanar
            | Self::Orrery
            | Self::Minification
            | Self::TextureWall
            | Self::Shadows
            | Self::Crowd
            | Self::World => glam::vec3(0.5, -1.0, -0.3),
            Self::Town => glam::vec3(0.25, -0.55, -0.8),
            Self::House => house::SUN_DIRECTION,
        };
        let transform = Transform {
            rotation: glam::Quat::from_rotation_arc(glam::Vec3::NEG_Z, direction.normalize()),
            ..Transform::IDENTITY
        };
        let intensity = if self.is_sunny_day() {
            TOP_OF_ATMOSPHERE_ILLUMINANCE
        } else {
            SUN_ILLUMINANCE
        };
        let light = DirectionalLight {
            color: glam::Vec3::ONE,
            intensity,
        };
        (transform, light)
    }

    /// The scene's surroundings: from all around, white, a tenth of the
    /// sun's illuminance, which on a sunny day the sky pass replaces with
    /// the sky's, and a blue background whose luminance in cd/m² is a tenth
    /// to three tenths of the sun's illuminance in lux, which a sunny day's
    /// sky covers.
    pub(crate) fn environment(self) -> Environment {
        Environment {
            ambient_illuminance: glam::Vec3::splat(0.1 * SUN_ILLUMINANCE),
            background_luminance: glam::vec3(0.1, 0.2, 0.3) * SUN_ILLUMINANCE,
            sky: self.is_sunny_day(),
        }
    }

    /// The scene's own spawn: loads through `loader` the Assets it needs
    /// before any Chunk and adds to `world`, which holds the scene's sun
    /// already, what neither a Chunk nor `Simulation::spawned` places, its
    /// crowd as `crowd_form` traces it.
    pub(crate) fn spawn(
        self,
        world: &mut World,
        loader: &mut dyn AssetLoader,
        crowd_form: CrowdForm,
    ) -> anyhow::Result<()> {
        match self {
            Self::Helmet => spawn_helmet_scene(world, loader),
            Self::PbrSweep
            | Self::UvGrid
            | Self::NormalTangent
            | Self::FarCoplanar
            | Self::Minification
            | Self::Shadows => Ok(()),
            Self::Orrery => spawn_orrery(world, loader),
            Self::TextureWall => spawn_texture_wall(loader),
            Self::Crowd => spawn_crowd_as(world, loader, crowd_form),
            Self::Town => town::spawn_town(world, loader),
            Self::World => world::spawn_world(world, loader),
            Self::House => house::spawn_house(world, loader),
        }
    }
}

/// The sun's illuminance in every scene, in lux: direct sunlight, as Bevy's
/// `lux::DIRECT_SUNLIGHT` gives it [ref:bevy-lux-constants] (ADR 0023).
/// The scenes' other lights are given against it.
const SUN_ILLUMINANCE: f32 = 100_000.0;

/// A sunny day's exposure in town, world and house's yard.
const SUNNY_DAY_EV100: f32 = 15.0;

/// Red, green, blue and yellow, 2 m up and 2 m from the origin along X and Z,
/// each giving the sun's illuminance 3 m away and reaching 20 m.
#[cfg(feature = "cook")]
const COLOURED_LIGHTS: [(glam::DVec3, PointLight); 4] = [
    (
        glam::DVec3::new(2.0, 2.0, 2.0),
        coloured_light(glam::Vec3::X),
    ),
    (
        glam::DVec3::new(-2.0, 2.0, 2.0),
        coloured_light(glam::Vec3::Y),
    ),
    (
        glam::DVec3::new(2.0, 2.0, -2.0),
        coloured_light(glam::Vec3::Z),
    ),
    (
        glam::DVec3::new(-2.0, 2.0, -2.0),
        coloured_light(glam::vec3(1.0, 1.0, 0.0)),
    ),
];

#[cfg(feature = "cook")]
const fn coloured_light(color: glam::Vec3) -> PointLight {
    PointLight {
        color,
        intensity: 9.0 * SUN_ILLUMINANCE,
        range: 20.0,
        bounces: true,
    }
}

/// `lights` as Chunks cook them.
#[cfg(feature = "cook")]
fn cooked_lights(lights: &[(glam::DVec3, PointLight)]) -> Vec<CookedLight> {
    lights
        .iter()
        .inspect(|(_, light)| assert!(light.bounces, "a Chunk Blob holds no flag for it"))
        .map(|&(translation, light)| CookedLight {
            translation,
            color: light.color,
            intensity: light.intensity,
            range: light.range,
        })
        .collect()
}

/// A Placement of `mesh` at `translation`, unturned and unscaled, drawn
/// with `material` or, without one, with the Materials its Primitives name.
#[cfg(feature = "cook")]
fn placed(mesh: AssetId, material: Option<AssetId>, translation: glam::DVec3) -> CookedPlacement {
    CookedPlacement {
        mesh,
        material,
        translation,
        rotation: glam::Quat::IDENTITY,
        scale: glam::Vec3::ONE,
    }
}

/// The Chunk coordinates `edges` × `edges`, x then z.
fn chunk_square(edges: std::ops::Range<i32>) -> Vec<[i32; 2]> {
    let (low, high) = (edges.start, edges.end);
    (low..high)
        .flat_map(|x| (low..high).map(move |z| [x, z]))
        .collect()
}

/// The source file of the helmet scene's Mesh and Material, relative to the
/// working directory (the crate root under `cargo run` and `cargo test`),
/// which a dev launch cooks. It is fetched, not committed: `praxis fetch`
/// downloads it, as a dev launch of the helmet does when it is absent.
pub const DEFAULT_MODEL: &str = "assets/SciFiHelmet/SciFiHelmet.gltf";

/// SciFiHelmet's glTF file, by its manifest GUID.
const SCI_FI_HELMET: u128 = 0x3b67bb0196a34daa9d4389cb09aa9a27;
/// NormalTangentTest's glTF file, by its manifest GUID.
#[cfg(feature = "cook")]
const NORMAL_TANGENT_TEST: u128 = 0xc750a32dc879478eaca4748dbc82645a;

/// SciFiHelmet's Mesh, which the helmet scene places and its spawn system
/// spawns.
fn sci_fi_helmet_mesh_id() -> AssetId {
    let source = AssetSource::File(SCI_FI_HELMET);
    AssetId::new(source, AssetKind::Mesh, AssetName::Name("SciFiHelmet"))
}

/// Records `DEFAULT_MODEL`'s helmet Mesh for the spawn systems; the
/// scene's Chunks hold its helmets.
fn spawn_helmet_scene(world: &mut World, loader: &mut dyn AssetLoader) -> anyhow::Result<()> {
    let mesh = loader
        .mesh(sci_fi_helmet_mesh_id())
        .with_context(|| format!("loading {DEFAULT_MODEL}; run `praxis fetch` if it is missing"))?;
    world.insert_resource(HelmetAssets { mesh });
    Ok(())
}

/// The helmet scene's Placements: a factor sweep of helmets over the
/// neutral default Layers, white, dielectric on the top row and metal on
/// the bottom, roughness growing left to right; and between the rows the
/// helmet with the Material its Primitive names. All stand 8 m along -Z from the
/// origin, the sweep's scaled to 3/4 to clear the 2.9 m helmet.
#[cfg(feature = "cook")]
fn helmet_placements() -> Vec<CookedPlacement> {
    let mesh = sci_fi_helmet_mesh_id();
    let mut placements = Vec::new();
    for (row_index, metallic) in SWEEP_METALLIC.into_iter().enumerate() {
        for (column_index, roughness) in SWEEP_ROUGHNESS.into_iter().enumerate() {
            let material =
                ReferenceScene::Helmet.material_id(&sweep_material_name(metallic, roughness));
            let column_offset = (column_index as f32 - 2.0) * 2.0;
            let row_offset = 2.6 - row_index as f32 * 5.2;
            let translation = glam::dvec3(column_offset.into(), row_offset.into(), -8.0);
            placements.push(CookedPlacement {
                scale: glam::Vec3::splat(0.75),
                ..placed(mesh, Some(material), translation)
            });
        }
    }
    placements.push(placed(mesh, None, glam::dvec3(0.0, 0.0, -8.0)));
    placements
}

/// A camera on a circle of `radius` at `height` around the origin, looking at
/// it, starting a little left of +Z and moving a quarter degree per frame.
fn orbit(frame: u32, radius: f32, height: f32) -> Camera {
    let angle = (-7.5 + 0.25 * frame as f32).to_radians();
    let position = glam::vec3(radius * angle.sin(), height, radius * angle.cos());
    Camera::looking_at(position.as_dvec3(), glam::DVec3::ZERO)
}

/// Linear sRGB reflectance of gold at normal incidence, F0 (Hoffman 2013,
/// Table 1 [ref:hoffman-2013-f0]): metals tint their highlight with it and
/// dielectrics their diffuse, so the two rows differ.
#[cfg(feature = "cook")]
const SWEEP_BASE_COLOR: [f32; 4] = [1.0, 0.71, 0.29, 1.0];
/// The helmet scene's sweep is white, so the factors alone show.
#[cfg(feature = "cook")]
const HELMET_SWEEP_BASE_COLOR: [f32; 4] = [1.0; 4];
#[cfg(feature = "cook")]
pub(crate) const SWEEP_METALLIC: [f32; 2] = [0.0, 1.0];
#[cfg(feature = "cook")]
pub(crate) const SWEEP_ROUGHNESS: [f32; 5] = [0.1, 0.3, 0.5, 0.7, 0.9];
#[cfg(feature = "cook")]
const SPHERE_RADIUS: f32 = 0.5;
#[cfg(feature = "cook")]
const SPHERE_SPACING: f32 = 1.3;

/// The name of a sweep's Material of `metallic` and `roughness`.
#[cfg(feature = "cook")]
pub(crate) fn sweep_material_name(metallic: f32, roughness: f32) -> String {
    format!("metallic-{metallic}-roughness-{roughness}")
}

/// Two rows of spheres, one per sweep Material, centred on the origin.
#[cfg(feature = "cook")]
fn pbr_sweep_placements() -> Vec<CookedPlacement> {
    let scene = ReferenceScene::PbrSweep;
    let sphere = scene.mesh_id("sphere");
    let mut placements = Vec::new();
    for (row, metallic) in SWEEP_METALLIC.into_iter().enumerate() {
        for (column, roughness) in SWEEP_ROUGHNESS.into_iter().enumerate() {
            let material = scene.material_id(&sweep_material_name(metallic, roughness));
            let position = glam::vec3(
                (column as f32 - (SWEEP_ROUGHNESS.len() - 1) as f32 / 2.0) * SPHERE_SPACING,
                (0.5 - row as f32) * SPHERE_SPACING,
                0.0,
            );
            placements.push(placed(sphere, Some(material), position.as_dvec3()));
        }
    }
    placements
}

/// Rough so the highlight does not wash out the texture.
#[cfg(feature = "cook")]
const UV_GRID_ROUGHNESS: f32 = 0.8;

/// The middle of the model's bounds, which run from -1.2 to 0.95 in Y.
const NORMAL_TANGENT_CENTRE_HEIGHT: f64 = -0.125;

/// NormalTangentTest's Mesh, which draws with the Material its Primitive
/// names.
#[cfg(feature = "cook")]
fn normal_tangent_mesh_id() -> AssetId {
    let source = AssetSource::File(NORMAL_TANGENT_TEST);
    AssetId::new(
        source,
        AssetKind::Mesh,
        AssetName::Name("NormalTangentTest_low"),
    )
}

/// From the camera to the planes' centre, and from the centre to each edge.
const FAR_COPLANAR_DISTANCE: f64 = 2000.0;
/// Looks down about 8.5° at the planes' centre, so a ray crosses the 1 cm gap
/// over about 7 cm.
const FAR_COPLANAR_CAMERA_HEIGHT: f64 = 300.0;
/// Between the two planes, in metres.
#[cfg(feature = "cook")]
const FAR_COPLANAR_GAP: f64 = 0.01;
/// Each plane is `FAR_COPLANAR_TILES_PER_SIDE` square tiles a side, each
/// `FAR_COPLANAR_TILE_METRES` on a side, so no vertex lies past 128 m from
/// its tile's centre (ADR 0014).
#[cfg(feature = "cook")]
const FAR_COPLANAR_TILES_PER_SIDE: u32 = 32;
#[cfg(feature = "cook")]
const FAR_COPLANAR_TILE_METRES: f64 =
    2.0 * FAR_COPLANAR_DISTANCE / FAR_COPLANAR_TILES_PER_SIDE as f64;
/// The upper plane's base colour, then the lower one's.
#[cfg(feature = "cook")]
const FAR_COPLANAR_COLORS: [[f32; 4]; 2] = [[0.8, 0.1, 0.1, 1.0], [0.1, 0.8, 0.1, 1.0]];
#[cfg(feature = "cook")]
const FAR_COPLANAR_ROUGHNESS: f32 = 0.8;

/// The upper plane's tiles, then the lower one's.
#[cfg(feature = "cook")]
fn far_coplanar_placements() -> Vec<CookedPlacement> {
    let scene = ReferenceScene::FarCoplanar;
    let tile = scene.mesh_id("plane");
    let centre = glam::dvec3(0.0, 0.0, -FAR_COPLANAR_DISTANCE);
    [(0.0, "upper"), (-FAR_COPLANAR_GAP, "lower")]
        .into_iter()
        .flat_map(|(height, name)| {
            let material = scene.material_id(name);
            let tiles = ground_tile_centres(FAR_COPLANAR_TILE_METRES, FAR_COPLANAR_TILES_PER_SIDE);
            tiles.map(move |tile_centre| {
                let translation = centre + tile_centre + glam::DVec3::Y * height;
                placed(tile, Some(material), translation)
            })
        })
        .collect()
}

/// Each orrery body's spin about its own +Y, the root's first, in radians per
/// second: its child circles it at that rate.
const ORRERY_SPIN_RATES: [f64; 5] = [0.5, 1.5, 2.5, 3.5, 4.5];
/// Each orrery body's size relative to its parent's.
const ORRERY_SCALE: f32 = 0.7;
/// Each orrery body's distance from its parent, in its parent's diameters.
const ORRERY_ORBIT_RADIUS: f64 = 1.6;
#[cfg(feature = "cook")]
const ORRERY_ROUGHNESS: f32 = 0.5;

/// A chain of five spheres from a root at the origin, each a child of the
/// one before, on its parent's +X axis, and all spinning about their own +Y
/// in the fixed schedule, so each circles its parent. The spheres draw with
/// the grid Material their Primitive names, which shows each one's spin.
pub(crate) fn spawn_orrery(world: &mut World, loader: &mut dyn AssetLoader) -> anyhow::Result<()> {
    let sphere = loader.mesh(ReferenceScene::Orrery.mesh_id("sphere"))?;
    let body = |radians_per_second| {
        (
            MeshRef(sphere),
            Spin { radians_per_second },
            PreviousWorldTransform::default(),
        )
    };
    let mut parent = world
        .spawn((Transform::IDENTITY, body(ORRERY_SPIN_RATES[0])))
        .id();
    for &radians_per_second in &ORRERY_SPIN_RATES[1..] {
        let transform = Transform {
            scale: glam::Vec3::splat(ORRERY_SCALE),
            ..Transform::from_translation(glam::DVec3::X * ORRERY_ORBIT_RADIUS)
        };
        parent = world
            .spawn((transform, ChildOf(parent), body(radians_per_second)))
            .id();
    }
    Ok(())
}

/// Turns an entity about its own +Y axis at a constant rate from angle 0 at
/// Tick 0.
#[derive(Component)]
pub(crate) struct Spin {
    pub(crate) radians_per_second: f64,
}

/// Sets each spinning entity's rotation for the end of the running Tick, from
/// the Tick count, so no rounding accumulates over Ticks.
fn spin(fixed_time: Res<FixedTime>, mut spinning: Query<(&Spin, &mut Transform)>) {
    let seconds = (fixed_time.tick + 1) as f64 * TICK_SECONDS;
    for (spin, mut transform) in &mut spinning {
        let angle = (spin.radians_per_second * seconds).rem_euclid(std::f64::consts::TAU);
        transform.rotation = glam::Quat::from_rotation_y(angle as f32);
    }
}

/// Keeps an entity within half `span_metres` of the camera on X and Z by
/// moving it whole spans: what falls behind the camera jumps ahead of it.
#[derive(Component)]
struct WrapsAroundCamera {
    span_metres: f64,
}

/// Moves each wrapping entity the whole spans that bring it within half a
/// span, on X and Z, of where the camera is as the Tick ends, as a jump.
fn wrap_around_camera(
    mut commands: Commands,
    fixed_time: Res<FixedTime>,
    camera_path: Res<CameraPath>,
    mut wrapping: Query<(Entity, &WrapsAroundCamera, &mut Transform)>,
) {
    let camera_position = camera_path.at(fixed_time.frame_fraction);
    for (entity, wraps, mut transform) in &mut wrapping {
        let spans = ((camera_position - transform.translation) / wraps.span_metres).round();
        let jump = glam::dvec3(spans.x, 0.0, spans.z) * wraps.span_metres;
        if jump != glam::DVec3::ZERO {
            transform.translation += jump;
            commands.entity(entity).insert(Teleported);
        }
    }
}

/// minification's floor: half its side, in metres, and its UV range, so
/// each Texture repeats every metre.
#[cfg(feature = "cook")]
const MINIFICATION_HALF_SIZE: f32 = 50.0;
#[cfg(feature = "cook")]
const MINIFICATION_UV_REPEAT: f32 = 100.0;
/// 1.2 m above the floor, 4 m in from its near edge, looking down about
/// 8.5° along it.
const MINIFICATION_CAMERA: glam::DVec3 = glam::DVec3::new(0.0, 1.2, 46.0);
const MINIFICATION_CAMERA_TARGET: glam::DVec3 = glam::DVec3::new(0.0, 0.0, 38.0);
/// 1 m over the floor 30 m ahead: the floor mirrors it about 16 m out, in
/// the minified distance, so Toksvig shapes its reflection.
#[cfg(feature = "cook")]
const MINIFICATION_LIGHT: glam::DVec3 = glam::DVec3::new(0.0, 1.0, 16.0);
/// The sun's illuminance about 17 m away.
#[cfg(feature = "cook")]
const MINIFICATION_LIGHT_INTENSITY: f32 = 300.0 * SUN_ILLUMINANCE;
/// Past the floor's far corners, 83 m from the light.
#[cfg(feature = "cook")]
const MINIFICATION_LIGHT_RANGE: f32 = 200.0;
/// minification's one raking light, white.
#[cfg(feature = "cook")]
const MINIFICATION_LIGHTS: [(glam::DVec3, PointLight); 1] = [(
    MINIFICATION_LIGHT,
    PointLight {
        color: glam::Vec3::ONE,
        intensity: MINIFICATION_LIGHT_INTENSITY,
        range: MINIFICATION_LIGHT_RANGE,
        bounces: true,
    },
)];
/// Side of minification's Textures, in texels.
#[cfg(feature = "cook")]
const MINIFICATION_TEXTURE_SIZE: u32 = 256;
/// Checks of 16 texels, so each 4×4 block is one colour.
#[cfg(feature = "cook")]
const MINIFICATION_CHECK_SIZE: u32 = 16;
/// A bump every 8 texels, with slopes up to 0.5 (27°).
#[cfg(feature = "cook")]
const MINIFICATION_BUMP_PERIOD: u32 = 8;
#[cfg(feature = "cook")]
const MINIFICATION_BUMP_SLOPE: f32 = 0.5;
/// The gloss before Toksvig widens it.
#[cfg(feature = "cook")]
const MINIFICATION_GLOSS_ROUGHNESS: f32 = 0.2;

/// A `MINIFICATION_TEXTURE_SIZE`-square image of `texel(x, y)`, top row
/// first.
#[cfg(feature = "cook")]
fn minification_image(texel: impl Fn(u32, u32) -> [u8; 4]) -> LoadedImage {
    let side = MINIFICATION_TEXTURE_SIZE;
    LoadedImage {
        pixels: (0..side * side)
            .flat_map(|index| texel(index % side, index / side))
            .collect(),
        width: side,
        height: side,
    }
}

/// Light and dark grey checks of `MINIFICATION_CHECK_SIZE` texels, sRGB.
#[cfg(feature = "cook")]
fn checker_texture() -> LoadedImage {
    minification_image(|x, y| {
        let check = x / MINIFICATION_CHECK_SIZE + y / MINIFICATION_CHECK_SIZE;
        let value = if check.is_multiple_of(2) { 200 } else { 40 };
        [value, value, value, 255]
    })
}

/// A tangent-space normal Texture of the height sin(x) sin(y), one bump every
/// `MINIFICATION_BUMP_PERIOD` texels each way with slopes up to
/// `MINIFICATION_BUMP_SLOPE`: a box of a period or more holds normals tilted
/// every way, whose variance Toksvig widens the gloss by.
#[cfg(feature = "cook")]
fn bump_texture() -> LoadedImage {
    let frequency = TAU / MINIFICATION_BUMP_PERIOD as f32;
    // The height's slope along one axis, at a texel's centre.
    let slope = |along: f32, across: f32| {
        MINIFICATION_BUMP_SLOPE * (frequency * along).cos() * (frequency * across).sin()
    };
    minification_image(|x, y| {
        let (x, y) = (x as f32 + 0.5, y as f32 + 0.5);
        // The image's y runs down and tangent space's +Y up (glTF), so the
        // y slope's sign flips.
        let normal = glam::vec3(-slope(x, y), slope(y, x), 1.0).normalize();
        let [red, green, blue] = normal
            .to_array()
            .map(|component| ((component * 0.5 + 0.5) * 255.0).round() as u8);
        [red, green, blue, 255]
    })
}

/// Roughness `MINIFICATION_GLOSS_ROUGHNESS` and metallic 0 at every texel
/// (glTF's green and blue), the size of the normal Texture, so Toksvig
/// widens every mip.
#[cfg(feature = "cook")]
fn gloss_texture() -> LoadedImage {
    let roughness = (MINIFICATION_GLOSS_ROUGHNESS * 255.0).round() as u8;
    minification_image(|_, _| [0, roughness, 0, 255])
}

/// texture-wall's Textures, all in the albedo Channel.
pub(crate) const TEXTURE_WALL_TEXTURES: u32 = 10_000;
/// The quads: 10 rows of 10, 1 m apart.
#[cfg(feature = "cook")]
const TEXTURE_WALL_QUADS: u32 = 100;
#[cfg(feature = "cook")]
const TEXTURE_WALL_COLUMNS: u32 = 10;
#[cfg(feature = "cook")]
const TEXTURE_WALL_SPACING: f64 = 1.0;
#[cfg(feature = "cook")]
const TEXTURE_WALL_QUAD_HALF_SIZE: f32 = 0.4;
/// Quad k samples Texture 101 k, 0 to 9,999: both ends of the range, and
/// a colour whose red grows with the quad's column, green with its row and
/// blue with k.
#[cfg(feature = "cook")]
const TEXTURE_WALL_TEXTURE_STRIDE: u32 = 101;
/// Matte, so no highlight hides a colour.
#[cfg(feature = "cook")]
const TEXTURE_WALL_ROUGHNESS: f32 = 1.0;
/// 12 m up and 7 m back from the grid's centre, looking down about 60° at
/// it.
const TEXTURE_WALL_CAMERA: glam::DVec3 = glam::DVec3::new(0.0, 12.0, 7.0);

fn wall_texture_name(index: u32) -> String {
    format!("texture-{index}")
}

#[cfg(feature = "cook")]
fn wall_material_name(quad: u32) -> String {
    format!("quad-{quad}")
}

/// Loads every Texture in index order, into the albedo Channel's Texture
/// classes after its neutral default, so the quads its Chunks load sample
/// Layers across the whole range.
fn spawn_texture_wall(loader: &mut dyn AssetLoader) -> anyhow::Result<()> {
    let (scene, channel) = (ReferenceScene::TextureWall, MaterialChannel::Albedo);
    for index in 0..TEXTURE_WALL_TEXTURES {
        loader.texture(
            channel,
            scene.texture_id(channel, &wall_texture_name(index)),
        )?;
    }
    Ok(())
}

/// The quads, row 0 farthest from the camera and column 0 on its left,
/// each with its own Material.
#[cfg(feature = "cook")]
fn texture_wall_placements() -> Vec<CookedPlacement> {
    let scene = ReferenceScene::TextureWall;
    let mesh = scene.mesh_id("quad");
    let centre = f64::from(TEXTURE_WALL_COLUMNS - 1) / 2.0;
    (0..TEXTURE_WALL_QUADS)
        .map(|quad_index| {
            let material = scene.material_id(&wall_material_name(quad_index));
            let (row, column) = (
                quad_index / TEXTURE_WALL_COLUMNS,
                quad_index % TEXTURE_WALL_COLUMNS,
            );
            let position = glam::dvec3(f64::from(column) - centre, 0.0, f64::from(row) - centre)
                * TEXTURE_WALL_SPACING;
            placed(mesh, Some(material), position)
        })
        .collect()
}

/// texture-wall's Texture `index`, 4×4 texels of one colour that encodes
/// it: red is its units digit and green its tens, 28 steps each, and blue
/// its hundreds, 0 to 99 scaled to 255. Neighbouring indices differ by at
/// least 28 steps in red.
#[cfg(feature = "cook")]
fn wall_texture(index: u32) -> LoadedImage {
    let digit_steps = |place: u32| (index / place % 10 * 28) as u8;
    let blue = (index / 100 * 255 / 99) as u8;
    LoadedImage {
        pixels: [digit_steps(1), digit_steps(10), blue, 255].repeat(16),
        width: 4,
        height: 4,
    }
}

/// shadows' sphere: its radius and its centre's height over the ground
/// plane, which reaches `SHADOWS_GROUND_HALF_SIZE` from the origin each way.
#[cfg(feature = "cook")]
const SHADOWS_SPHERE_RADIUS: f32 = 0.5;
#[cfg(feature = "cook")]
const SHADOWS_SPHERE_HEIGHT: f32 = 1.0;
#[cfg(feature = "cook")]
const SHADOWS_GROUND_HALF_SIZE: f32 = 8.0;
/// The ground's base colour, light grey, then the sphere's, orange, so the
/// Golden shows each Primitive's own Material.
#[cfg(feature = "cook")]
const SHADOWS_COLORS: [[f32; 4]; 2] = [[0.8, 0.8, 0.8, 1.0], [0.8, 0.25, 0.1, 1.0]];
#[cfg(feature = "cook")]
const SHADOWS_ROUGHNESS: f32 = 0.6;
/// In front of the sphere and above it, looking down at the ground its
/// shadows fall on: the sun's behind it to the right, the point light's to
/// the left.
const SHADOWS_CAMERA: glam::DVec3 = glam::DVec3::new(0.0, 2.4, 3.0);
const SHADOWS_CAMERA_TARGET: glam::DVec3 = glam::DVec3::new(0.0, 0.45, -0.4);
/// White, up and to the right of the sphere, in front of it, giving the
/// sun's illuminance 3 m away and reaching 20 m, as each coloured light does.
#[cfg(feature = "cook")]
const SHADOWS_LIGHTS: [(glam::DVec3, PointLight); 1] = [(
    glam::DVec3::new(1.5, 2.5, 1.0),
    coloured_light(glam::Vec3::ONE),
)];

/// crowd's figures: rows of `CROWD_COLUMNS`, `CROWD_SPACING` metres apart,
/// on a ground plane reaching `CROWD_GROUND_HALF_SIZE` from the origin each
/// way.
const CROWD_FIGURES: u32 = 100;
const CROWD_COLUMNS: u32 = 10;
const CROWD_SPACING: f64 = 1.6;
#[cfg(feature = "cook")]
const CROWD_GROUND_HALF_SIZE: f32 = 12.0;
/// A figure is a spheroid `CROWD_FIGURE_HEIGHT` tall and twice
/// `CROWD_FIGURE_RADIUS` across, standing on its lowest point with its
/// middle up +Y: 40 segments around and 65 from pole to pole make 5,120
/// triangles.
const CROWD_FIGURE_HEIGHT: f32 = 1.8;
const CROWD_FIGURE_RADIUS: f32 = 0.25;
#[cfg(feature = "cook")]
const CROWD_FIGURE_SEGMENTS: [u32; 2] = [40, 65];
/// The bones each figure's middle is cut into, each with a shadow proxy:
/// about as many as the limb and torso bones of a humanoid skeleton.
const CROWD_BONES: u32 = 16;
/// A shadow proxy is a sphere of 12 segments around and 8 from pole to
/// pole, 168 triangles, stretched over its bone: across, to
/// `CROWD_PROXY_WIDTH` of the figure there, so it stays inside the figure's
/// surface; along, to `CROWD_PROXY_LENGTH` bones, so neighbours overlap,
/// but short of the figure's poles, so a figure's shadow rays leave it
/// clear of its own proxies at LOD 0; a coarser LOD lies inside them in
/// places, where the shadow mask pass's tolerance passes them.
#[cfg(feature = "cook")]
const CROWD_PROXY_SEGMENTS: [u32; 2] = [12, 8];
const CROWD_PROXY_WIDTH: f64 = 0.85;
const CROWD_PROXY_LENGTH: f64 = 1.5;
/// Each figure's middle bends towards its azimuth and back, to
/// `CROWD_SWAY_CURVATURE` radians per metre at most, which turns its top by
/// 0.63 rad (36°), once every `CROWD_SWAY_PERIOD` seconds.
const CROWD_SWAY_CURVATURE: f64 = 0.35;
const CROWD_SWAY_PERIOD: f64 = 2.5;
/// From one figure to the next, the sway's phase and azimuth both step by
/// the golden angle, π (3 − √5), so no two neighbours sway alike.
const GOLDEN_ANGLE: f64 = 2.399_963_229_728_653;
/// The ground's base colour, light grey, then the figures', blue.
#[cfg(feature = "cook")]
const CROWD_COLORS: [[f32; 4]; 2] = [[0.6, 0.6, 0.6, 1.0], [0.2, 0.35, 0.7, 1.0]];
#[cfg(feature = "cook")]
const CROWD_ROUGHNESS: f32 = 0.6;
/// Above the crowd and back from it, looking down about 27° at its middle,
/// so every figure stays in view and none hides another whole.
const CROWD_CAMERA: glam::DVec3 = glam::DVec3::new(0.0, 11.0, 20.0);
const CROWD_CAMERA_TARGET: glam::DVec3 = glam::DVec3::new(0.0, 0.6, -0.5);

/// crowd's figure, standing on its lowest point at the origin with its
/// middle up +Y: a sphere stretched to `CROWD_FIGURE_RADIUS` in radius and
/// `CROWD_FIGURE_HEIGHT` tall, its normals by the inverse stretch, and
/// culled by the box that holds every shape it sways to.
#[cfg(feature = "cook")]
fn crowd_figure() -> Geometry {
    let [longitudes, latitudes] = CROWD_FIGURE_SEGMENTS;
    let mut figure = uv_sphere(1.0, longitudes, latitudes);
    let half_height = 0.5 * CROWD_FIGURE_HEIGHT;
    let stretch = glam::vec3(CROWD_FIGURE_RADIUS, half_height, CROWD_FIGURE_RADIUS);
    for (position, normal) in figure.positions.iter_mut().zip(&mut figure.normals) {
        let stretched = glam::Vec3::from(*position) * stretch + glam::Vec3::Y * half_height;
        *position = stretched.into();
        *normal = (glam::Vec3::from(*normal) / stretch).normalize().into();
    }
    Geometry {
        bounds: Some(crowd_figure_bounds()),
        ..figure
    }
}

/// The box that holds a crowd figure however it bends: its middle's top
/// reaches (1 − cos κh) / κ sideways at the most curvature κ, h its height,
/// and the figure lies within its radius of its middle; no point rises
/// above the figure's height.
#[cfg(feature = "cook")]
fn crowd_figure_bounds() -> [[f32; 3]; 2] {
    let height = f64::from(CROWD_FIGURE_HEIGHT);
    let sideways = (1.0 - (CROWD_SWAY_CURVATURE * height).cos()) / CROWD_SWAY_CURVATURE;
    let reach = (f64::from(CROWD_FIGURE_RADIUS) + sideways) as f32;
    [[-reach, 0.0, -reach], [reach, CROWD_FIGURE_HEIGHT, reach]]
}

/// Spawns the figures in rows of `CROWD_COLUMNS` centred on the origin,
/// each drawing its own Mesh, bent from one rest Mesh, as `form` traces
/// it: with its bones' shadow proxies as children (`CrowdForm::Proxies`),
/// or through its own Mesh's BLAS, updated each frame, with no shadow
/// proxies (`CrowdForm::Refit`, `CrowdForm::Rebuild`).
fn spawn_crowd_as(
    world: &mut World,
    loader: &mut dyn AssetLoader,
    form: CrowdForm,
) -> anyhow::Result<()> {
    let scene = ReferenceScene::Crowd;
    let material = loader.material(scene.material_id("figure"))?;
    let figure = scene.mesh_id("figure");
    let rest = loader.bent_mesh(figure)?;
    let proxy = match form {
        CrowdForm::Proxies => Some(loader.shadow_proxy(scene.mesh_id("proxy"))?),
        CrowdForm::Refit | CrowdForm::Rebuild => None,
    };
    let centre = f64::from(CROWD_COLUMNS - 1) / 2.0;
    for index in 0..CROWD_FIGURES {
        let (row, column) = (index / CROWD_COLUMNS, index % CROWD_COLUMNS);
        let position =
            glam::dvec3(f64::from(column) - centre, 0.0, f64::from(row) - centre) * CROWD_SPACING;
        let sway = Sway {
            phase: (f64::from(index) * GOLDEN_ANGLE).rem_euclid(std::f64::consts::TAU),
        };
        let curvature = sway.curvature(0.0);
        let bend = Bend {
            rest,
            azimuth: sway.phase as f32,
            curvature,
            previous_curvature: curvature,
        };
        let mut figure_entity = world.spawn((
            Transform::from_translation(position),
            MaterialRef(material),
            bend,
            sway,
        ));
        let Some(proxy) = proxy else {
            // A Moving Instance, so it joins the dynamic TLAS, rebuilt each
            // frame over its BLAS's bent bounds; the static TLAS would keep
            // the bounds of its load.
            figure_entity.insert((
                MeshRef(loader.refitted_mesh(figure)?),
                PreviousWorldTransform::default(),
            ));
            continue;
        };
        figure_entity.insert(MeshRef(loader.bent_mesh(figure)?));
        let figure_entity = figure_entity.id();
        for bone in 0..CROWD_BONES {
            world.spawn((
                bone_transform(bone, &bend),
                ChildOf(figure_entity),
                MeshRef(proxy),
                MaterialRef(material),
                Bone(bone),
                PreviousWorldTransform::default(),
            ));
        }
    }
    Ok(())
}

/// Sways a crowd figure: its middle bends towards its azimuth and back,
/// from its phase at Tick 0.
#[derive(Component)]
pub(crate) struct Sway {
    phase: f64,
}

impl Sway {
    /// Its curvature `seconds` after Tick 0.
    fn curvature(&self, seconds: f64) -> f32 {
        let tau = std::f64::consts::TAU;
        let angle = (tau * seconds / CROWD_SWAY_PERIOD + self.phase).rem_euclid(tau);
        (CROWD_SWAY_CURVATURE * angle.sin()) as f32
    }
}

/// One of a crowd figure's bones, numbered up its middle from its foot,
/// whose shadow proxy the figure's sway places.
#[derive(Component)]
pub(crate) struct Bone(u32);

/// Sets each swaying figure's curvature for the end of the running Tick,
/// from the Tick count, so no rounding accumulates over Ticks, and places
/// its bones' shadow proxies on its bent middle.
fn sway(
    fixed_time: Res<FixedTime>,
    mut figures: Query<(&Sway, &mut Bend, Option<&Children>)>,
    mut bones: Query<(&Bone, &mut Transform)>,
) {
    let seconds = (fixed_time.tick + 1) as f64 * TICK_SECONDS;
    for (sway, mut bend, children) in &mut figures {
        bend.curvature = sway.curvature(seconds);
        for &child in children.into_iter().flatten() {
            if let Ok((bone, mut transform)) = bones.get_mut(child) {
                *transform = bone_transform(bone.0, &bend);
            }
        }
    }
}

/// Where bone `bone`'s shadow proxy sits in a figure bent by `bend`:
/// centred on the bent middle halfway up the bone and turned as the middle
/// turns there, stretched over the bone, short of the poles, and to
/// `CROWD_PROXY_WIDTH` of the figure's width there, a spheroid's.
fn bone_transform(bone: u32, bend: &Bend) -> Transform {
    let figure_height = f64::from(CROWD_FIGURE_HEIGHT);
    let length = figure_height / f64::from(CROWD_BONES);
    let height = (f64::from(bone) + 0.5) * length;
    let (centre, turn) = bent_middle(height, bend);
    let from_equator = 2.0 * height / figure_height - 1.0;
    let radius = f64::from(CROWD_FIGURE_RADIUS) * (1.0 - from_equator * from_equator).sqrt();
    let across = CROWD_PROXY_WIDTH * radius;
    let to_pole = height.min(figure_height - height);
    let along = (0.5 * CROWD_PROXY_LENGTH * length).min(CROWD_PROXY_WIDTH * to_pole);
    Transform {
        translation: centre,
        rotation: turn.as_quat(),
        scale: glam::dvec3(across, along, across).as_vec3(),
    }
}

/// Where `bend` takes the point of the middle `height` up it, and how it
/// turns the middle there, as the bend pass bends a vertex there
/// (src/render/shaders/bend.wgsl): the arc's chord from the foot runs at
/// half the angle the middle turns through, its length the height times
/// sin(half) / half.
fn bent_middle(height: f64, bend: &Bend) -> (glam::DVec3, glam::DQuat) {
    let half_angle = 0.5 * f64::from(bend.curvature) * height;
    let azimuth = f64::from(bend.azimuth);
    let toward = glam::dvec3(azimuth.cos(), 0.0, azimuth.sin());
    let axis = glam::dvec3(toward.z, 0.0, -toward.x);
    let turn = glam::DQuat::from_axis_angle(axis, 2.0 * half_angle);
    let chord = if half_angle == 0.0 {
        height
    } else {
        height * half_angle.sin() / half_angle
    };
    (
        chord * (glam::DVec3::Y * half_angle.cos() + toward * half_angle.sin()),
        turn,
    )
}

/// A procedural Primitive: its triangles, and the name of its Material, if
/// its Renderables do not each override it.
#[cfg(feature = "cook")]
pub(crate) type ScenePrimitive = (Geometry, Option<&'static str>);

/// An indexed triangle list, counter-clockwise when seen from outside.
#[cfg(feature = "cook")]
#[derive(Clone, Default)]
pub(crate) struct Geometry {
    pub(crate) positions: Vec<[f32; 3]>,
    pub(crate) normals: Vec<[f32; 3]>,
    pub(crate) uvs: Vec<[f32; 2]>,
    pub(crate) indices: Vec<u32>,
    /// A box its Mesh's cooked bounds must hold besides its vertices: for a
    /// Mesh the GPU bends, every shape it bends to; for a Far proxy, its
    /// Chunk's static content.
    pub(crate) bounds: Option<[[f32; 3]; 2]>,
    pub(crate) thin_radius_metres: Option<f32>,
}

#[cfg(feature = "cook")]
impl Geometry {
    pub(crate) fn thin(self, radius_metres: f32) -> Self {
        Self {
            thin_radius_metres: Some(radius_metres),
            ..self
        }
    }
}

/// A sphere of `radius` around the origin, 48 segments around and 24 from
/// pole to pole, as the scenes' spheres are.
#[cfg(feature = "cook")]
fn scene_sphere(radius: f32) -> Geometry {
    uv_sphere(radius, 48, 24)
}

/// A sphere of `radius` around the origin, in `longitude_segments` around
/// and `latitude_segments` from pole to pole. `u` runs once around from +Z
/// towards +X, `v` from the north pole to the south pole, as a glTF texture
/// maps top row first.
#[cfg(feature = "cook")]
pub(crate) fn uv_sphere(radius: f32, longitude_segments: u32, latitude_segments: u32) -> Geometry {
    let mut geometry = Geometry::default();
    for latitude in 0..=latitude_segments {
        let v = latitude as f32 / latitude_segments as f32;
        let polar_angle = PI * v;
        for longitude in 0..=longitude_segments {
            let u = longitude as f32 / longitude_segments as f32;
            // The last column lies on the first and the south pole is one
            // point, where f32 `TAU` and `PI`, a rounding error past the turn
            // and the half turn, would set them apart: the LOD simplifier
            // joins only equal positions [ref:meshoptimizer-1.3-position-remap],
            // and would take the two sides of the UV seam for two borders and
            // collapse each apart [ref:meshoptimizer-1.3-vertex-kinds], opening
            // a crack between them.
            let azimuth = if longitude == longitude_segments {
                0.0
            } else {
                TAU * u
            };
            // In f64: a platform's f32 sine and cosine round by machine, and a Blob's bytes must not.
            let (polar_sine, polar_cosine) = if latitude == latitude_segments {
                (0.0, -1.0)
            } else {
                f64::from(polar_angle).sin_cos()
            };
            let (azimuth_sine, azimuth_cosine) = f64::from(azimuth).sin_cos();
            let normal = [
                polar_sine as f32 * azimuth_sine as f32,
                polar_cosine as f32,
                polar_sine as f32 * azimuth_cosine as f32,
            ];
            geometry.positions.push(normal.map(|axis| axis * radius));
            geometry.normals.push(normal);
            geometry.uvs.push([u, v]);
        }
    }

    let row_length = longitude_segments + 1;
    for latitude in 0..latitude_segments {
        for longitude in 0..longitude_segments {
            let top_left = latitude * row_length + longitude;
            let top_right = top_left + 1;
            let bottom_left = top_left + row_length;
            let bottom_right = bottom_left + 1;
            // At a pole one edge of the quad collapses to a point; skip the
            // triangle that would have no area.
            if latitude != latitude_segments - 1 {
                geometry
                    .indices
                    .extend([top_left, bottom_left, bottom_right]);
            }
            if latitude != 0 {
                geometry.indices.extend([top_left, bottom_right, top_right]);
            }
        }
    }
    geometry
}

/// The centres of `tiles_per_side` × `tiles_per_side` square tiles, each
/// `tile_size_metres` on a side, that together make a square centred on the origin,
/// row by row along +Z.
#[cfg(feature = "cook")]
pub(crate) fn ground_tile_centres(
    tile_size_metres: f64,
    tiles_per_side: u32,
) -> impl Iterator<Item = glam::DVec3> {
    let centre = move |index: u32| {
        tile_size_metres * (f64::from(index) - f64::from(tiles_per_side - 1) / 2.0)
    };
    (0..tiles_per_side).flat_map(move |row| {
        (0..tiles_per_side).map(move |column| glam::dvec3(centre(column), 0.0, centre(row)))
    })
}

/// A square in the XZ plane, facing +Y, `half_size` metres from the origin
/// to each edge. `u` grows along +X and `v` along +Z, both to `uv_repeat`.
#[cfg(feature = "cook")]
pub(crate) fn ground_plane(half_size: f32, uv_repeat: f32) -> Geometry {
    Geometry {
        positions: vec![
            [-half_size, 0.0, -half_size],
            [-half_size, 0.0, half_size],
            [half_size, 0.0, half_size],
            [half_size, 0.0, -half_size],
        ],
        normals: vec![[0.0, 1.0, 0.0]; 4],
        uvs: vec![
            [0.0, 0.0],
            [0.0, uv_repeat],
            [uv_repeat, uv_repeat],
            [uv_repeat, 0.0],
        ],
        indices: vec![0, 1, 2, 0, 2, 3],
        bounds: None,
        thin_radius_metres: None,
    }
}

/// Side of the grid texture, in texels.
#[cfg(feature = "cook")]
const GRID_TEXTURE_SIZE: u32 = 2048;

/// `GRID_TEXTURE_SIZE`-square RGBA8 sRGB texture of 8 × 8 cells framed by dark
/// lines. Red grows with the cell's column and green with its row, and blue
/// alternates as a checker, so every cell shows where it sits in UV space.
#[cfg(feature = "cook")]
fn grid_texture() -> Vec<u8> {
    const CELLS: u32 = 8;
    const CELL_SIZE: u32 = GRID_TEXTURE_SIZE / CELLS;
    const LINE_WIDTH: u32 = 8;

    let ramp = |cell: u32| (cell * 255 / (CELLS - 1)) as u8;
    let mut pixels = Vec::with_capacity((GRID_TEXTURE_SIZE * GRID_TEXTURE_SIZE * 4) as usize);
    for y in 0..GRID_TEXTURE_SIZE {
        for x in 0..GRID_TEXTURE_SIZE {
            let (column, row) = (x / CELL_SIZE, y / CELL_SIZE);
            let texel = if x % CELL_SIZE < LINE_WIDTH || y % CELL_SIZE < LINE_WIDTH {
                [16, 16, 16, 255]
            } else {
                let blue = if (column + row) % 2 == 0 { 224 } else { 64 };
                [ramp(column), ramp(row), blue, 255]
            };
            pixels.extend(texel);
        }
    }
    pixels
}

#[cfg(all(test, feature = "cook"))]
mod tests {
    use super::*;
    use crate::assets::MeshHandle;
    use crate::render::bend_pass::tests::bent;

    /// A figure bent by `curvature` towards azimuth 2.2.
    fn bend(curvature: f32) -> Bend {
        Bend {
            rest: MeshHandle {
                index: 0,
                generation: 0,
            },
            azimuth: 2.2,
            curvature,
            previous_curvature: curvature,
        }
    }

    #[test]
    fn each_scenes_checked_frames_rise_from_captures_last_and_hold_its_golden_frames() {
        let captures_last = crate::capture::FRAME_COUNT - 1;
        let rising = |frames: &[u32]| frames.is_sorted_by(|earlier, later| earlier < later);
        for scene in ReferenceScene::ALL {
            let (golden, checked) = (scene.golden_frames(), scene.checked_frames());
            assert_eq!(checked.first(), Some(&captures_last), "{scene:?}");
            assert!(rising(checked) && rising(golden), "{scene:?}");
            assert!(
                golden.first().is_none_or(|&first| first == captures_last),
                "{scene:?}"
            );
            assert!(
                golden.iter().all(|frame| checked.contains(frame)),
                "{scene:?}"
            );
        }
    }

    /// town, world and house stand under a white sun of the luminous solar
    /// constant, which the sky pass takes through the atmosphere and adds
    /// the sky's light to, at a sunny day's EV100; the other scenes stand
    /// under a white sun of 100,000 lx and a white sky light of 10,000, with
    /// the sun's illuminance exposed to 1 at EV100 16.35.
    #[test]
    fn town_world_and_house_take_the_skys_light_and_the_rest_a_white_sun_exposed_to_one() {
        for scene in ReferenceScene::ALL {
            let sunny = matches!(
                scene,
                ReferenceScene::Town | ReferenceScene::World | ReferenceScene::House
            );
            let (sun_illuminance, ev100) = if sunny {
                (133_800.0, 15.0)
            } else {
                (100_000.0, 16.3466)
            };
            let (_, sun) = scene.sun();
            assert_eq!(sun.color, glam::Vec3::ONE, "{scene:?}");
            assert_eq!(sun.intensity, sun_illuminance, "{scene:?}");
            assert_eq!(
                scene.environment().ambient_illuminance,
                glam::Vec3::splat(10_000.0),
                "{scene:?}"
            );
            assert_eq!(scene.environment().sky, sunny, "{scene:?}");
            // Frame 750 stands in house's yard; its rooms have an EV100 of their own.
            let camera = scene.camera_at(750, glam::DVec3::ZERO);
            assert!(
                (camera.ev100 - ev100).abs() < 1e-3,
                "{scene:?}: {}",
                camera.ev100
            );
        }
    }

    /// Each bone's shadow proxy sits on the middle as the bend pass bends
    /// it, centred halfway up the bone, every 0.1125 m (1.8 m over 16
    /// bones) from 0.05625 m, and turned as the middle turns there, unbent
    /// and bent either way to the sway's most curvature, within the
    /// oracle's sum of 1,024 steps, about 3e-8 m.
    #[test]
    fn each_bones_shadow_proxy_sits_on_the_bent_middle() {
        let most = CROWD_SWAY_CURVATURE as f32;
        for bend in [bend(-most), bend(0.0), bend(most)] {
            for bone in 0..CROWD_BONES {
                let transform = bone_transform(bone, &bend);
                let middle = glam::dvec3(0.0, 0.05625 + 0.1125 * f64::from(bone), 0.0);
                let (centre, turn) = bent(middle, bend.azimuth.into(), bend.curvature.into());
                let off_centre = (transform.translation - centre).length();
                let rotation = transform.rotation.as_dquat();
                let off_turn = [glam::DVec3::X, glam::DVec3::Y]
                    .map(|axis| (rotation * axis - turn * axis).length())
                    .into_iter()
                    .fold(0.0, f64::max);
                assert!(
                    off_centre <= 1e-7 && off_turn <= 1e-6,
                    "bone {bone} at curvature {}: {off_centre} m off, axes {off_turn} off",
                    bend.curvature
                );
            }
        }
    }

    /// Unbent, every point of every bone's shadow proxy lies inside its
    /// figure, the spheroid 0.25 m in radius and 1.8 m tall standing on its
    /// lowest point, so the figure's own shadow rays leave it clear of them
    /// at LOD 0.
    #[test]
    fn each_bones_shadow_proxy_lies_inside_its_figure() {
        for bone in 0..CROWD_BONES {
            let transform = bone_transform(bone, &bend(0.0));
            for latitude in 0..=16 {
                for longitude in 0..32 {
                    let polar = std::f32::consts::PI * latitude as f32 / 16.0;
                    let around = std::f32::consts::TAU * longitude as f32 / 32.0;
                    let on_unit_sphere = glam::vec3(
                        polar.sin() * around.cos(),
                        polar.cos(),
                        polar.sin() * around.sin(),
                    );
                    let point = transform
                        .to_affine()
                        .transform_point3(on_unit_sphere.as_dvec3());
                    let from_middle = (point.x * point.x + point.z * point.z) / (0.25 * 0.25)
                        + (point.y - 0.9) * (point.y - 0.9) / (0.9 * 0.9);
                    assert!(from_middle < 1.0, "bone {bone}'s proxy reaches {point}");
                }
            }
        }
    }

    #[cfg(feature = "cook")]
    #[test]
    fn each_bones_shadow_proxy_leaves_each_lod_of_its_figure_within_a_shadow_rays_tolerance() {
        const LOD_ERROR_MARGIN: f64 = 3.0;
        assert!(
            include_str!("../render/shaders/shadow_mask.wgsl")
                .contains("const LOD_ERROR_MARGIN: f32 = 3.0;")
        );
        let figure = crate::cook::mesh::cook(&[(crowd_figure(), Some(AssetId(1)))]).unwrap();
        let [longitudes, latitudes] = CROWD_PROXY_SEGMENTS;
        let proxy = uv_sphere(1.0, longitudes, latitudes);
        assert!(figure.coarser_lods.len() >= 3);
        let most = CROWD_SWAY_CURVATURE as f32;
        for bend in [bend(-most), bend(0.0), bend(most)] {
            let bent_point =
                |point: glam::DVec3| bent(point, bend.azimuth.into(), bend.curvature.into()).0;
            let centre = bent_point(glam::dvec3(0.0, 0.9, 0.0));
            let from_centre: Vec<glam::DVec3> = (figure.vertices.iter())
                .map(|vertex| bent_point(glam::Vec3::from(vertex.position).as_dvec3()) - centre)
                .collect();
            for (lod, (error_metres, indices, _)) in figure.lods().enumerate() {
                let corner = |vertex: u32| from_centre[vertex as usize];
                let surface_distance = |direction: glam::DVec3| {
                    (indices.as_chunks::<3>().0.iter())
                        .filter_map(|&[first, second, third]| {
                            let (edge_one, edge_two) = (
                                corner(second) - corner(first),
                                corner(third) - corner(first),
                            );
                            let across = direction.cross(edge_two);
                            let determinant = edge_one.dot(across);
                            let from_first = -corner(first);
                            let along_one = from_first.dot(across) / determinant;
                            let around = from_first.cross(edge_one);
                            let along_two = direction.dot(around) / determinant;
                            let distance = edge_two.dot(around) / determinant;
                            let inside = along_one >= -1e-9
                                && along_two >= -1e-9
                                && along_one + along_two <= 1.0 + 1e-9;
                            (inside && distance > 0.0).then_some(distance)
                        })
                        .fold(f64::INFINITY, f64::min)
                };
                for bone in 0..CROWD_BONES {
                    let transform = bone_transform(bone, &bend).to_affine();
                    for position in &proxy.positions {
                        let point = glam::Vec3::from(*position).as_dvec3();
                        let from_centre = transform.transform_point3(point) - centre;
                        let reach = from_centre.length();
                        let surface = surface_distance(from_centre / reach);
                        assert!(
                            surface.is_finite()
                                && reach - surface <= LOD_ERROR_MARGIN * f64::from(error_metres),
                            "bone {bone}'s proxy reaches {reach} m, LOD {lod} {surface} m, at curvature {}",
                            bend.curvature
                        );
                    }
                }
            }
        }
    }

    /// A flock centre stays put while the camera is within half a span of
    /// it on X and Z, and jumps whole spans once the camera passes that,
    /// to within half a span again: its bird is drawn at its new place
    /// alone, never swept from the old.
    #[test]
    fn a_wrapping_entity_jumps_whole_spans_to_within_half_a_span_of_the_camera() {
        use crate::transform::{
            WorldTransform, propagate_world_transforms, record_previous_world_transforms,
            reset_teleported,
        };
        let span_metres = 500.0;
        let mut world = World::new();
        world.insert_resource(FixedTime::default());
        let centre = world
            .spawn((
                Transform::from_translation(glam::dvec3(100.0, 40.0, 0.0)),
                WrapsAroundCamera { span_metres },
                PreviousWorldTransform::default(),
            ))
            .id();
        let bird = world
            .spawn((
                Transform::from_translation(glam::dvec3(10.0, 0.0, 0.0)),
                ChildOf(centre),
                PreviousWorldTransform::default(),
            ))
            .id();
        let mut schedule = crate::time::fixed_schedule();
        schedule.add_systems(
            (
                record_previous_world_transforms,
                wrap_around_camera,
                reset_teleported,
                propagate_world_transforms,
            )
                .chain(),
        );
        let mut tick_with_camera_at = |x: f64, z: f64| {
            let camera_position = glam::dvec3(x, 60.0, z);
            world.insert_resource(CameraPath {
                start: camera_position,
                end: camera_position,
            });
            schedule.run(&mut world);
            let drawn_at = |entity| world.get::<WorldTransform>(entity).unwrap().translation();
            let previous = world.get::<PreviousWorldTransform>(bird).unwrap().0;
            (drawn_at(centre), drawn_at(bird), previous.is_some())
        };

        tick_with_camera_at(0.0, 0.0);
        assert_eq!(
            tick_with_camera_at(340.0, -249.0),
            (
                glam::dvec3(100.0, 40.0, 0.0),
                glam::dvec3(110.0, 40.0, 0.0),
                true
            )
        );
        assert_eq!(
            tick_with_camera_at(360.0, -1240.0),
            (
                glam::dvec3(600.0, 40.0, -1000.0),
                glam::dvec3(610.0, 40.0, -1000.0),
                false
            )
        );
        assert_eq!(
            tick_with_camera_at(360.0, -1240.0),
            (
                glam::dvec3(600.0, 40.0, -1000.0),
                glam::dvec3(610.0, 40.0, -1000.0),
                true
            )
        );
    }

    /// Every vertex of a crowd figure, bent by curvatures from barely any to
    /// the sway's most, lies in the box its Mesh is culled by: sideways the
    /// most curvature reaches furthest, but the ring below the top rises
    /// highest at about 0.011 rad/m. A negative curvature bends the other
    /// way, so the azimuths, one along a column of vertices and one between
    /// two, cover it; the figure is round about its middle.
    #[test]
    fn a_crowd_figure_bends_within_its_bounds() {
        let [lowest, highest] = crowd_figure_bounds().map(glam::Vec3::from);
        let figure = crowd_figure();
        let curvatures = [
            0.002,
            0.006,
            0.011,
            0.02,
            0.05,
            0.1,
            0.2,
            CROWD_SWAY_CURVATURE,
        ];
        for curvature in curvatures {
            for azimuth in [0.0, std::f64::consts::PI / 40.0] {
                for &position in &figure.positions {
                    let rest = glam::Vec3::from(position).as_dvec3();
                    let (bent, _) = bent(rest, azimuth, curvature);
                    let bent = bent.as_vec3();
                    assert!(
                        bent.cmpge(lowest).all() && bent.cmple(highest).all(),
                        "{rest} bends to {bent} at curvature {curvature}, azimuth {azimuth}"
                    );
                }
            }
        }
    }
}
