//! Mip priority (ADR 0017): the finest mip each streamed Texture needs, the
//! finest any loaded Chunk's Placement or drawn Renderable sampling it
//! needs from its distance and its Primitive's UV texel density against the
//! 1440p pixel footprint, and the mips to request from the IO pool for it,
//! finest-needed first, from where the camera will be once a read has had
//! time to land.

use std::collections::{HashMap, HashSet};
use std::ops::Range;

use glam::DVec3;

use crate::assets::material::{EvictionRank, MipRoom};
use crate::assets::{LoadedMeshes, MaterialHandle, MaterialPool, MeshHandle};
use crate::camera::FIELD_OF_VIEW;
use crate::components::{MaterialRef, MeshRef, Transform};
use crate::cooked::{AssetId, CHUNK_EDGE_METRES};
use crate::streaming::{LEAST_LEAD_FRAMES, LoadedChunk};
use crate::transform::WorldTransform;

/// The view mip priority judges against: 1440 pixels tall at 16:9.
const PRIORITY_VIEW_HEIGHT_PIXELS: f64 = 1440.0;
const PRIORITY_VIEW_ASPECT_RATIO: f64 = 16.0 / 9.0;

/// Metres per metre of distance that the priority view's finest pixel
/// spans: a pixel at its corners, where a pixel's angle is narrowest, by
/// the square of the cosine of its angle off the view axis.
fn finest_pixel_metres_per_metre() -> f64 {
    let half_height = (f64::from(FIELD_OF_VIEW) / 2.0).tan();
    let corner_squared = half_height.powi(2) * (1.0 + PRIORITY_VIEW_ASPECT_RATIO.powi(2));
    2.0 * half_height / PRIORITY_VIEW_HEIGHT_PIXELS / (1.0 + corner_squared)
}

/// The finest mip a surface sampling a Texture at `texels_per_metre` of its
/// mip 0 needs, seen from `distance_metres` away: the mip whose texels are
/// no larger than the finest pixel's footprint there, face on. Trilinear
/// filtering samples no finer, nor does anisotropic filtering whose ratio
/// of anisotropy is not rounded up, as its level of detail then follows the
/// footprint's minor axis: Vulkan's `log2(ρmax / min(ρmax / ρmin,
/// maxAniso))` [ref:vulkan-anisotropy-lod].
fn finest_mip_needed(texels_per_metre: f64, distance_metres: f64) -> u32 {
    let texels_per_pixel = texels_per_metre * distance_metres * finest_pixel_metres_per_metre();
    texels_per_pixel.max(1.0).log2().floor() as u32
}

/// Frames before the camera, closing on a surface at its last frame's
/// rate, would reach it that its mips are requested: the Chunk streamer's
/// least lead.
const LEAD_FRAMES: f64 = LEAST_LEAD_FRAMES as f64;

/// How a loaded Chunk or Far proxy is seen this frame, for its mips.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Sight {
    /// Drawn: a mip it needs that is not Resident is late.
    Drawn,
    /// Held past its radius, where the camera may come to draw it: its mips
    /// are requested as a drawn one's are, and none is late
    /// [ref:ue-5.8-texture-streaming-hidden-prefetch].
    Ahead,
    /// A Far proxy held while its Chunk is drawn in its place: it needs no
    /// mip.
    Replaced,
}

/// One Placement's or Renderable's use of a Texture that streams: the
/// sphere around its Mesh's bounds, and the Texture's texels per metre of
/// its surface at mip 0.
struct TextureUse {
    texture: AssetId,
    centre: DVec3,
    radius: f64,
    texels_per_metre: f64,
}

/// The finest mip a Texture's uses need: from where the camera will be a
/// lead ahead, and its drawn uses' from where the camera is, `u32::MAX`
/// when none is drawn.
#[derive(Clone, Copy, Debug)]
struct Need {
    ahead: u32,
    drawn: u32,
}

/// The mips one Texture needs that are not Resident, from the
/// `TextureShape::whole_block_level` of the finest: the request that brings
/// them.
#[derive(Clone, Debug)]
pub(crate) struct MipRequest {
    pub texture: AssetId,
    pub levels: Range<u32>,
}

/// The loaded Chunks' and drawn Renderables' uses of streamed Textures,
/// and the requests in flight.
#[derive(Default)]
pub(crate) struct MipPriority {
    /// Each loaded Chunk's uses, by its Asset ID.
    uses: HashMap<AssetId, Vec<TextureUse>>,
    /// The drawn Renderables' uses at the last `plan`, kept for its memory.
    renderable_uses: Vec<TextureUse>,
    /// What each Texture needs, kept for its memory.
    needed: HashMap<AssetId, Need>,
    /// The camera's position at the last `plan`.
    camera_before: Option<DVec3>,
    /// The `plan`s so far.
    plans: u64,
    /// The last `plan` that found each Texture needing its finest Resident
    /// mip or finer.
    last_used_plan: HashMap<AssetId, u64>,
    requests: Vec<MipRequest>,
    /// The first mip and Texture of each request not yet applied, in the
    /// order the IO pool's reads are applied.
    in_flight: Vec<(u32, AssetId)>,
    /// Textures whose read failed, which are not requested again until the
    /// Material pool frees an entry.
    refused: HashSet<AssetId>,
    /// The Material pool's frees the last `plan` saw.
    material_frees: u64,
    /// The room the last `plan`'s requests took, kept for its memory.
    room: MipRoom,
}

impl MipPriority {
    /// The finest mip each Texture `chunks`' Placements sample needs, those
    /// drawn and held ahead, `chunks` being the loaded Chunks and the
    /// Resident Far proxies, each with its Sight, and each Texture the drawn
    /// `renderables` sample, at their World transforms, against what
    /// `materials` holds Resident: from `camera`, or, as the camera closes
    /// on a Placement or Renderable at its rate since the last `plan`, from
    /// where it will be `LEAD_FRAMES` later, at most a Chunk edge nearer, as
    /// the Chunk streamer requests no further than one past its radius,
    /// unless it `teleported`. Returns the late mips, those the drawn
    /// Placements and Renderables need from `camera` that are not Resident,
    /// and the requests for those not yet requested whose move finds room
    /// in its Channel, free or by an eviction, besides the room the requests
    /// in flight and those before it take, finest-needed first, then by
    /// Asset ID.
    pub(crate) fn plan<'chunks, 'renderables>(
        &mut self,
        camera: DVec3,
        teleported: bool,
        chunks: impl Iterator<Item = (&'chunks LoadedChunk, Sight)> + Clone,
        renderables: impl Iterator<
            Item = (
                &'renderables WorldTransform,
                &'renderables MeshRef,
                Option<&'renderables MaterialRef>,
            ),
        >,
        meshes: &LoadedMeshes,
        materials: &MaterialPool,
    ) -> (u32, &[MipRequest]) {
        if self.uses.len() > chunks.clone().count() {
            let loaded: HashSet<AssetId> = chunks.clone().map(|(chunk, _)| chunk.id).collect();
            self.uses.retain(|chunk, _| loaded.contains(chunk));
        }
        let material_frees = materials.generations().frees();
        if std::mem::replace(&mut self.material_frees, material_frees) != material_frees {
            self.refused.clear();
            self.last_used_plan
                .retain(|&texture, _| materials.is_texture_loaded(texture));
        }
        let camera_before = self.camera_before.replace(camera);
        let camera_before = camera_before.filter(|_| !teleported);
        self.needed.clear();
        self.plans += 1;
        for (chunk, sight) in chunks {
            let uses = self
                .uses
                .entry(chunk.id)
                .or_insert_with(|| texture_uses(chunk, meshes, materials));
            if sight == Sight::Replaced {
                continue;
            }
            for texture_use in uses.iter() {
                add_need(&mut self.needed, texture_use, sight, camera, camera_before);
            }
        }
        self.renderable_uses.clear();
        let mut last_without_streamed_textures = None;
        for (world_transform, mesh, material) in renderables {
            let mesh_and_material = (mesh.0, material.map(|material| material.0));
            if last_without_streamed_textures == Some(mesh_and_material) {
                continue;
            }
            let (scale, rotation, translation) = world_transform.0.to_scale_rotation_translation();
            let transform = Transform {
                translation,
                rotation: rotation.as_quat(),
                scale: scale.as_vec3(),
            };
            let uses_before = self.renderable_uses.len();
            let (mesh, material) = mesh_and_material;
            let uses = &mut self.renderable_uses;
            push_texture_uses(uses, &transform, mesh, material, meshes, materials);
            last_without_streamed_textures =
                (self.renderable_uses.len() == uses_before).then_some(mesh_and_material);
        }
        for texture_use in &self.renderable_uses {
            add_need(
                &mut self.needed,
                texture_use,
                Sight::Drawn,
                camera,
                camera_before,
            );
        }
        let mut late_mips = 0;
        self.requests.clear();
        for (&texture, need) in &self.needed {
            let Some((shape, resident)) = materials.texture_residency(texture) else {
                continue;
            };
            late_mips += resident.saturating_sub(need.drawn);
            if need.ahead <= resident {
                self.last_used_plan.insert(texture, self.plans);
            }
            if need.ahead < resident
                && !(self.in_flight.iter()).any(|&(_, in_flight)| in_flight == texture)
                && !self.refused.contains(&texture)
            {
                self.requests.push(MipRequest {
                    texture,
                    levels: shape.whole_block_level(need.ahead)..resident,
                });
            }
        }
        self.requests
            .sort_unstable_by_key(|request| (request.levels.start, request.texture.0));
        let (needed_by_texture, last_used_plan) = (&self.needed, &self.last_used_plan);
        let eviction_rank = |texture, resident_level| {
            rank(
                needed_by_texture,
                last_used_plan,
                texture,
                resident_level,
                0,
            )
        };
        if !self.requests.is_empty() {
            let room = &mut self.room;
            room.clear(materials);
            for &(first_level, texture) in &self.in_flight {
                room.take(materials, texture, first_level, &eviction_rank);
            }
            self.requests.retain(|request| {
                room.take(
                    materials,
                    request.texture,
                    request.levels.start,
                    &eviction_rank,
                )
            });
        }
        let requested =
            (self.requests.iter()).map(|request| (request.levels.start, request.texture));
        self.in_flight.extend(requested);
        self.in_flight.sort_unstable();
        (late_mips, &self.requests)
    }

    /// How eviction ranks `texture`, whose finest Resident mip is
    /// `resident_level`, to make room for a move to `first_level`, by the
    /// last `plan`: `None` when it needs `first_level` or finer, or its
    /// finest Resident mip within one level, as it loaded at that need, or
    /// at the whole-block mip holding it, and so stays until its need
    /// coarsens by two (ADR 0017).
    pub(crate) fn eviction_rank(
        &self,
        texture: AssetId,
        resident_level: u32,
        first_level: u32,
    ) -> Option<EvictionRank> {
        rank(
            &self.needed,
            &self.last_used_plan,
            texture,
            resident_level,
            first_level,
        )
    }

    /// Whether any request is in flight.
    pub(crate) fn waiting(&self) -> bool {
        !self.in_flight.is_empty()
    }

    /// Ends `texture`'s request, `read_failed` when its mips were not read.
    pub(crate) fn finished(&mut self, texture: AssetId, read_failed: bool) {
        self.in_flight
            .retain(|&(_, in_flight)| in_flight != texture);
        if read_failed {
            self.refused.insert(texture);
        }
    }
}

/// `MipPriority::eviction_rank` from its `needed` and `last_used_plan`.
fn rank(
    needed: &HashMap<AssetId, Need>,
    last_used_plan: &HashMap<AssetId, u64>,
    texture: AssetId,
    resident_level: u32,
    first_level: u32,
) -> Option<EvictionRank> {
    let finest_mip_needed = needed.get(&texture).map_or(u32::MAX, |need| need.ahead);
    let evictable =
        finest_mip_needed > first_level && finest_mip_needed >= resident_level.saturating_add(2);
    evictable.then(|| EvictionRank {
        finest_mip_needed,
        last_used_plan: last_used_plan.get(&texture).copied().unwrap_or(0),
    })
}

/// Adds to `needed` what `texture_use`, seen by `sight`, needs from
/// `camera`, and from a lead ahead of it as it closes on the use since
/// `camera_before`.
fn add_need(
    needed: &mut HashMap<AssetId, Need>,
    texture_use: &TextureUse,
    sight: Sight,
    camera: DVec3,
    camera_before: Option<DVec3>,
) {
    let distance_from =
        |position: DVec3| distance_to_sphere(position, texture_use.centre, texture_use.radius);
    let distance = distance_from(camera);
    let closing = camera_before.map_or(0.0, |before| distance_from(before) - distance);
    let lead_metres = (closing.max(0.0) * LEAD_FRAMES).min(CHUNK_EDGE_METRES);
    let distance_ahead = (distance - lead_metres).max(0.0);
    let texels_per_metre = texture_use.texels_per_metre;
    let ahead = finest_mip_needed(texels_per_metre, distance_ahead);
    let drawn = match sight {
        Sight::Drawn => finest_mip_needed(texels_per_metre, distance),
        Sight::Ahead | Sight::Replaced => u32::MAX,
    };
    let need = needed.entry(texture_use.texture).or_insert(Need {
        ahead: u32::MAX,
        drawn: u32::MAX,
    });
    need.ahead = need.ahead.min(ahead);
    need.drawn = need.drawn.min(drawn);
}

/// The uses of streamed Textures by `chunk`'s Placements.
fn texture_uses(
    chunk: &LoadedChunk,
    meshes: &LoadedMeshes,
    materials: &MaterialPool,
) -> Vec<TextureUse> {
    let mut uses = Vec::new();
    for placement in &chunk.placements {
        let (transform, mesh, material) =
            (&placement.transform, placement.mesh, placement.material);
        push_texture_uses(&mut uses, transform, mesh, material, meshes, materials);
    }
    uses
}

/// Pushes onto `uses` the uses of streamed Textures by `mesh` placed by
/// `transform`: each Primitive's Material, or `material` in its place, and
/// each Texture it samples that has mips finer than its Resident tail,
/// however many of them are Resident.
fn push_texture_uses(
    uses: &mut Vec<TextureUse>,
    transform: &Transform,
    mesh: MeshHandle,
    material: Option<MaterialHandle>,
    meshes: &LoadedMeshes,
    materials: &MaterialPool,
) {
    let Some(mesh) = meshes.get(mesh) else {
        return;
    };
    let mut sphere = None;
    for (&texel_density, &primitive_material) in mesh.texel_densities.iter().zip(&mesh.materials) {
        let Some(material) = material.or(primitive_material) else {
            continue;
        };
        for &texture in materials.textures_of(material) {
            let Some((shape, _)) = materials.texture_residency(texture) else {
                continue;
            };
            if shape.resident_tail_level() == 0 {
                continue;
            }
            let (centre, radius, smallest_scale) =
                *sphere.get_or_insert_with(|| placement_sphere(transform, mesh.bounds));
            let side = shape.width.max(shape.height);
            uses.push(TextureUse {
                texture,
                centre,
                radius,
                texels_per_metre: texels_per_metre(texel_density, side, smallest_scale),
            });
        }
    }
}

/// The finest mip of a Texture `side` texels across at mip 0 that a Mesh
/// with `bounds`, placed by `transform` and sampling it at `texel_density`,
/// needs from `camera`, as `plan` judges a drawn use.
pub(crate) fn placement_finest_mip_needed(
    camera: DVec3,
    transform: &Transform,
    bounds: [[f32; 3]; 2],
    texel_density: f32,
    side: u32,
) -> u32 {
    let (centre, radius, smallest_scale) = placement_sphere(transform, bounds);
    let distance = distance_to_sphere(camera, centre, radius);
    finest_mip_needed(
        texels_per_metre(texel_density, side, smallest_scale),
        distance,
    )
}

/// The distance from `position` to the sphere of `radius` around `centre`,
/// 0 within it.
fn distance_to_sphere(position: DVec3, centre: DVec3, radius: f64) -> f64 {
    (position.distance(centre) - radius).max(0.0)
}

/// The texels per metre of a surface, at mip 0, of a Texture `side` texels
/// across that a Primitive samples at `texel_density`, placed at
/// `smallest_scale`.
fn texels_per_metre(texel_density: f32, side: u32, smallest_scale: f64) -> f64 {
    f64::from(texel_density) * f64::from(side) / smallest_scale
}

/// The centre and radius of the sphere around `bounds`, a Mesh's, placed
/// by `transform`, and the transform's smallest scale.
fn placement_sphere(transform: &Transform, bounds: [[f32; 3]; 2]) -> (DVec3, f64, f64) {
    let [lowest, highest] = bounds.map(|corner| glam::Vec3::from(corner).as_dvec3());
    let scale = transform.scale.as_dvec3();
    let centre =
        transform.translation + transform.rotation.as_dquat() * (scale * (lowest + highest) / 2.0);
    let radius = scale.abs().max_element() * (highest - lowest).length() / 2.0;
    (centre, radius, scale.abs().min_element())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// At 45° and 1440 pixels tall, a pixel at a 16:9 view's corner spans
    /// 0.0005753 m per metre on the axis, over 1.7138 off it: 1 texel per
    /// pixel is 2,979 texels per metre at 1 m, and each doubling of the
    /// distance coarsens the mip needed by one.
    #[test]
    fn a_surface_needs_the_mip_whose_texels_fit_the_finest_pixel_footprint() {
        let one_texel_per_pixel_at_one_metre = 1.7138 / 0.000_575_3;
        let texels_per_metre = 1024.0 * one_texel_per_pixel_at_one_metre;

        assert_eq!(finest_mip_needed(texels_per_metre, 0.0), 0);
        assert_eq!(finest_mip_needed(texels_per_metre, 1.0 / 1024.0 * 1.99), 0);
        assert_eq!(finest_mip_needed(texels_per_metre, 1.0 / 1024.0 * 2.01), 1);
        assert_eq!(finest_mip_needed(texels_per_metre, 0.99), 9);
        assert_eq!(finest_mip_needed(texels_per_metre, 1.01), 10);
        assert_eq!(finest_mip_needed(texels_per_metre, 2.01), 11);
    }

    /// A finest mip loaded at a need gives way once that need coarsens by
    /// two levels, not one, and only to a move finer than its need; a
    /// Texture nothing drawn samples ranks with the coarsest need.
    #[test]
    fn a_finest_mip_gives_way_once_its_need_coarsens_by_two() {
        let mut priority = MipPriority::default();
        let (seen, unseen) = (AssetId(1), AssetId(2));
        priority.needed.insert(
            seen,
            Need {
                ahead: 3,
                drawn: u32::MAX,
            },
        );
        priority.last_used_plan.insert(seen, 7);

        assert_eq!(priority.eviction_rank(seen, 2, 0), None);
        assert_eq!(
            priority.eviction_rank(seen, 1, 0),
            Some(EvictionRank {
                finest_mip_needed: 3,
                last_used_plan: 7
            })
        );
        assert_eq!(priority.eviction_rank(seen, 1, 3), None);
        assert_eq!(
            priority.eviction_rank(unseen, 0, 0),
            Some(EvictionRank {
                finest_mip_needed: u32::MAX,
                last_used_plan: 0
            })
        );
    }

    /// Gives every Texture as a `side`² BC7 Texture with its mips from
    /// `first_level`, and the Material `id` as one sampling the Texture `id`.
    struct TextureReader {
        first_level: u32,
        side: u32,
    }

    impl crate::assets::AssetReader for TextureReader {
        fn material(&self, id: AssetId) -> anyhow::Result<crate::cooked::CookedMaterial> {
            Ok(crate::cooked::CookedMaterial {
                base_color: [1.0; 4],
                metallic: 0.0,
                roughness: 1.0,
                emissive: [0.0; 3],
                normal_scale: 1.0,
                textures: [Some(id), None, None, None, None],
            })
        }
        fn texture(&self, _id: AssetId) -> anyhow::Result<crate::cooked::CookedTexture> {
            let format = wgpu::TextureFormat::Bc7RgbaUnormSrgb;
            let side = self.side;
            let zeroed_level = |level: u32| {
                vec![0; crate::cooked::level_bytes(format, side, side, level as usize)]
            };
            Ok(crate::cooked::CookedTexture {
                format,
                width: side,
                height: side,
                first_level: self.first_level,
                levels: (self.first_level..side.ilog2() + 1)
                    .map(zeroed_level)
                    .collect(),
            })
        }
        fn mesh(&self, id: AssetId) -> anyhow::Result<crate::cooked::CookedMesh> {
            anyhow::bail!("no Mesh {id}")
        }
        fn chunk(&self, id: AssetId) -> anyhow::Result<crate::cooked::CookedChunk> {
            anyhow::bail!("no Chunk {id}")
        }
    }

    fn empty_pool(
        context: &crate::gpu::GpuContext,
    ) -> (MaterialPool, crate::render::staging::LoadStaging) {
        let classes = crate::assets::PoolCapacities::checked_in().texture_classes_per_channel;
        pool_of_classes(context, classes)
    }

    /// An empty Material pool whose Channels hold `classes` Texture classes.
    fn pool_of_classes(
        context: &crate::gpu::GpuContext,
        classes: u32,
    ) -> (MaterialPool, crate::render::staging::LoadStaging) {
        let mut staging = crate::render::staging::LoadStaging::new(context.device.clone());
        let pool = MaterialPool::new(
            &context.device,
            &crate::stats::gpu_memory::tests::gpu_memory(context),
            &mut staging,
            &crate::assets::PoolCapacities {
                texture_classes_per_channel: classes,
                ..crate::assets::PoolCapacities::checked_in()
            },
            false,
        );
        (pool, staging)
    }

    /// A Material pool holding `textures`, `side`² BC7 Textures with only
    /// their Resident tails, from mip 3, Resident.
    fn pool_of_tails(
        context: &crate::gpu::GpuContext,
        textures: &[AssetId],
        side: u32,
    ) -> (MaterialPool, crate::render::staging::LoadStaging) {
        let reader = TextureReader {
            first_level: 3,
            side,
        };
        let (mut pool, mut staging) = empty_pool(context);
        for &texture in textures {
            let channel = crate::assets::MaterialChannel::Albedo;
            pool.load_texture(
                &context.device,
                &mut staging,
                &reader,
                channel,
                texture,
                &mut |_, _| false,
            )
            .expect("a tail loads");
        }
        (pool, staging)
    }

    fn chunk(id: u128, held: bool) -> LoadedChunk {
        LoadedChunk {
            id: AssetId(id),
            coordinates: [0, 0],
            placements: Vec::new(),
            lights: Vec::new(),
            meshes: Vec::new(),
            materials: Vec::new(),
            held,
        }
    }

    /// One texel a pixel at 1 m: a use `distance` metres away needs mip
    /// ⌊log₂ distance⌋.
    fn texture_use(texture: AssetId, distance: f64) -> TextureUse {
        TextureUse {
            texture,
            centre: DVec3::new(0.0, 0.0, distance),
            radius: 0.0,
            texels_per_metre: 1.0 / finest_pixel_metres_per_metre(),
        }
    }

    /// Three Textures at their tails, mip 3, each needing mip 1: the drawn
    /// Chunk's is late by two mips and requested; the one of a Chunk held
    /// ahead is requested and not late; the one of a Far proxy whose Chunk
    /// is drawn in its place is neither.
    #[test]
    fn a_chunk_held_ahead_has_its_mips_requested_without_counting_them_late() {
        let Some(context) = crate::assets::pools::tests::gpu_context() else {
            return;
        };
        let [drawn, ahead, replaced] = [10, 11, 12].map(AssetId);
        let (pool, mut staging) = pool_of_tails(&context, &[drawn, ahead, replaced], 2048);
        let chunks = [chunk(1, false), chunk(2, true), chunk(3, true)];
        let mut priority = MipPriority::default();
        for (chunk, texture) in chunks.iter().zip([drawn, ahead, replaced]) {
            priority
                .uses
                .insert(chunk.id, vec![texture_use(texture, 2.5)]);
        }
        let sights = [Sight::Drawn, Sight::Ahead, Sight::Replaced];

        let (late_mips, requests) = priority.plan(
            DVec3::ZERO,
            false,
            chunks.iter().zip(sights),
            std::iter::empty(),
            &LoadedMeshes::default(),
            &pool,
        );

        let requested: Vec<_> = (requests.iter())
            .map(|request| (request.texture, request.levels.clone()))
            .collect();
        assert_eq!(late_mips, 2);
        assert_eq!(requested, [(drawn, 1..3), (ahead, 1..3)]);
        staging.submit(&context.queue);
    }

    /// Two drawn 2,048² Textures at their tails, mip 3, each needing mip 1,
    /// in a Channel of four Texture classes with room for one move to mip 1:
    /// a class still to open, of one slice, or, with the Channel full, the
    /// mip-1 chain of a Texture nothing samples, which eviction takes. Only
    /// the first Texture's mips are requested, and while they are in flight
    /// the next plan requests none.
    #[test]
    fn a_plan_makes_only_the_requests_whose_moves_find_room() {
        let Some(context) = crate::assets::pools::tests::gpu_context() else {
            return;
        };
        let [first, second, unsampled] = [10, 11, 12].map(AssetId);
        for evicts in [false, true] {
            let (mut pool, mut staging) = pool_of_classes(&context, 4);
            let mut load = |texture, first_level| {
                let reader = TextureReader {
                    first_level,
                    side: 2048,
                };
                let channel = crate::assets::MaterialChannel::Albedo;
                let device = &context.device;
                pool.load_texture(
                    device,
                    &mut staging,
                    &reader,
                    channel,
                    texture,
                    &mut |_, _| false,
                )
                .expect("the Texture loads");
            };
            if evicts {
                load(unsampled, 1);
            }
            load(first, 3);
            load(second, 3);
            let drawn = chunk(1, false);
            let mut priority = MipPriority::default();
            let uses = vec![texture_use(first, 2.5), texture_use(second, 2.5)];
            priority.uses.insert(drawn.id, uses);

            let mut plan = || {
                let (_, requests) = priority.plan(
                    DVec3::ZERO,
                    false,
                    std::iter::once((&drawn, Sight::Drawn)),
                    std::iter::empty(),
                    &LoadedMeshes::default(),
                    &pool,
                );
                let requested: Vec<_> = (requests.iter())
                    .map(|request| (request.texture, request.levels.clone()))
                    .collect();
                requested
            };

            assert_eq!(plan(), [(first, 1..3)], "evicts: {evicts}");
            assert_eq!(plan(), [], "evicts: {evicts}");
            staging.submit(&context.queue);
        }
    }

    /// 2,048² Textures, their tails from mip 3, in a full Channel, where a
    /// move evicts a Texture whose eviction moves it to a coarser chain,
    /// taking a slice of that chain's class. With seven classes, the default
    /// Texture's, three of tails, one of mip-1 chains holding a Texture
    /// needing mip 3, and two of mip-2 chains, the newer with one slice
    /// free: a move to mip 1 evicts that Texture into the free mip-2 slice,
    /// so a move to mip 2 finds no room. With eight, the default Texture's,
    /// three of tails, two of mip-0 chains holding three Textures needing
    /// mip 2, and two of mip-1 chains, the newer with one slice free: of two
    /// moves to mip 0 the first evicts a Texture into the free mip-1 slice,
    /// and the second finds no Texture that keeps its need when evicted.
    /// Only the moves that find room are requested, and each, applied in
    /// turn, moves.
    #[test]
    fn a_plan_counts_the_room_an_evicted_textures_coarser_chain_takes() {
        let Some(context) = crate::assets::pools::tests::gpu_context() else {
            return;
        };
        let device = &context.device;
        let channel = crate::assets::MaterialChannel::Albedo;
        let format = wgpu::TextureFormat::Bc7RgbaUnormSrgb;
        let [first, second, third, fourth, fifth, sixth, seventh] =
            [10, 11, 12, 13, 14, 15, 16].map(AssetId);
        let evicted_needing_its_tail = (
            7,
            vec![
                (first, 1, 8.5),
                (second, 2, 4.5),
                (third, 2, 4.5),
                (fourth, 3, 2.5),
                (fifth, 3, 4.5),
            ],
            vec![(fourth, 1..3)],
        );
        let evicted_needing_its_coarser_chain = (
            8,
            vec![
                (first, 0, 4.5),
                (second, 0, 4.5),
                (third, 0, 4.5),
                (fourth, 1, 2.5),
                (fifth, 1, 2.5),
                (sixth, 3, 0.5),
                (seventh, 3, 0.5),
            ],
            vec![(sixth, 0..3)],
        );
        for (classes, textures, expected) in
            [evicted_needing_its_tail, evicted_needing_its_coarser_chain]
        {
            let (mut pool, mut staging) = pool_of_classes(&context, classes);
            let mut uses = Vec::new();
            for (texture, first_level, distance) in textures {
                let reader = TextureReader {
                    first_level,
                    side: 2048,
                };
                pool.load_texture(
                    device,
                    &mut staging,
                    &reader,
                    channel,
                    texture,
                    &mut |_, _| false,
                )
                .expect("the Texture loads");
                uses.push(texture_use(texture, distance));
            }
            let drawn = chunk(1, false);
            let mut priority = MipPriority::default();
            priority.uses.insert(drawn.id, uses);

            let (_, requests) = priority.plan(
                DVec3::ZERO,
                false,
                std::iter::once((&drawn, Sight::Drawn)),
                std::iter::empty(),
                &LoadedMeshes::default(),
                &pool,
            );
            let requested: Vec<_> = (requests.iter())
                .map(|request| (request.texture, request.levels.clone()))
                .collect();
            let applied: Vec<_> = (requested.iter())
                .map(|(texture, levels)| {
                    let level_bytes: Vec<_> = (levels.clone())
                        .map(|level| {
                            vec![0; crate::cooked::level_bytes(format, 2048, 2048, level as usize)]
                        })
                        .collect();
                    let eviction_rank = |evicted, resident_level| {
                        priority.eviction_rank(evicted, resident_level, levels.start)
                    };
                    pool.stream_mips(
                        device,
                        &mut staging,
                        *texture,
                        levels.start,
                        &level_bytes,
                        &eviction_rank,
                    )
                })
                .collect();

            assert_eq!(requested, expected, "classes: {classes}");
            let moved = crate::assets::material::StreamedMips::Moved;
            assert_eq!(applied, vec![moved; expected.len()], "classes: {classes}");
            staging.submit(&context.queue);
        }
    }

    /// A drawn 2,052² Texture at its tail, mip 3, needing mip 1: its mips 1
    /// and 2 are not whole blocks, so its request starts at mip 0.
    #[test]
    fn a_need_of_a_mip_not_whole_blocks_is_requested_from_a_whole_block_mip() {
        let Some(context) = crate::assets::pools::tests::gpu_context() else {
            return;
        };
        let texture = AssetId(10);
        let (pool, mut staging) = pool_of_tails(&context, &[texture], 2052);
        let drawn = chunk(1, false);
        let mut priority = MipPriority::default();
        priority
            .uses
            .insert(drawn.id, vec![texture_use(texture, 2.5)]);

        let (late_mips, requests) = priority.plan(
            DVec3::ZERO,
            false,
            std::iter::once((&drawn, Sight::Drawn)),
            std::iter::empty(),
            &LoadedMeshes::default(),
            &pool,
        );

        let requested: Vec<_> = (requests.iter())
            .map(|request| (request.texture, request.levels.clone()))
            .collect();
        assert_eq!((late_mips, requested), (2, vec![(texture, 0..3)]));
        staging.submit(&context.queue);
    }

    /// A drawn Texture at its tail, mip 3, 8.5 m away, then 8.2 m: closing
    /// 0.3 m a frame, it is 3.4 m away `LEAD_FRAMES` later, so mip 1 is
    /// requested while mip 3 still serves it and none is late; after a
    /// teleport to the same place nothing is requested. Closing 18.6 m in a
    /// frame to 300 m away, it would be 2.4 m away `LEAD_FRAMES` later, but
    /// the lead reaches no further than a Chunk edge, 256 m, to 44 m, where
    /// mip 5 serves it, so nothing is requested.
    #[test]
    fn a_surface_the_camera_closes_on_has_its_mips_requested_a_lead_ahead() {
        let Some(context) = crate::assets::pools::tests::gpu_context() else {
            return;
        };
        let texture = AssetId(10);
        let (pool, mut staging) = pool_of_tails(&context, &[texture], 2048);
        let chunks = [chunk(1, false)];
        let plan_from = |first_z: f64, second_z: f64, teleported: bool| {
            let mut priority = MipPriority::default();
            priority
                .uses
                .insert(AssetId(1), vec![texture_use(texture, 0.0)]);
            let mut plan = |camera_z: f64, teleported: bool| {
                let (late_mips, requests) = priority.plan(
                    DVec3::new(0.0, 0.0, camera_z),
                    teleported,
                    chunks.iter().zip([Sight::Drawn]),
                    std::iter::empty(),
                    &LoadedMeshes::default(),
                    &pool,
                );
                let requested: Vec<_> = (requests.iter())
                    .map(|request| (request.texture, request.levels.clone()))
                    .collect();
                (late_mips, requested)
            };
            assert_eq!(plan(first_z, false), (0, vec![]));
            plan(second_z, teleported)
        };

        assert_eq!((LEAD_FRAMES, CHUNK_EDGE_METRES), (16.0, 256.0));
        assert_eq!(plan_from(-8.5, -8.2, false), (0, vec![(texture, 1..3)]));
        assert_eq!(plan_from(-8.5, -8.2, true), (0, vec![]));
        assert_eq!(plan_from(-318.6, -300.0, false), (0, vec![]));
        staging.submit(&context.queue);
    }

    /// A Material pool holding the Material `texture`, sampling the Texture
    /// `texture` with its mips from `first_level` Resident, and the
    /// Material's Handle.
    fn pool_of_material(
        context: &crate::gpu::GpuContext,
        texture: AssetId,
        first_level: u32,
    ) -> (
        MaterialPool,
        crate::render::staging::LoadStaging,
        MaterialHandle,
    ) {
        let (mut pool, mut staging) = empty_pool(context);
        let material = pool
            .load_making_room(
                &context.device,
                &mut staging,
                &TextureReader {
                    first_level,
                    side: 2048,
                },
                texture,
                crate::assets::MaterialUse::Ordinary,
                &mut |_, _| false,
            )
            .expect("the Material loads");
        (pool, staging, material)
    }

    /// A Mesh with one Primitive of `material`, at a point, sampling a
    /// 2,048² Texture at one texel a pixel at 1 m.
    fn mesh_of_material(meshes: &mut LoadedMeshes, material: MaterialHandle) -> MeshHandle {
        meshes.insert(crate::assets::Mesh {
            needs_material_handle: false,
            vertices: 0..0,
            bounds: [[0.0; 3]; 2],
            texel_densities: vec![(1.0 / finest_pixel_metres_per_metre() / 2048.0) as f32],
            materials: vec![Some(material)],
            primitive_areas: Vec::new(),
            bounce_colour: Default::default(),
        })
    }

    /// A drawn Placement 2.5 m away needs mip 1 of its Material's Texture.
    /// First planned while the Texture is Resident to mip 0, as a Far
    /// proxy's atlas loads, it keeps that need, so eviction cannot take mip
    /// 0 from it; once the Texture is evicted to its tail, mip 3, the next
    /// plan requests mips 1 and 2 and counts them late.
    #[test]
    fn a_texture_resident_to_mip_0_when_first_planned_keeps_its_use() {
        let Some(context) = crate::assets::pools::tests::gpu_context() else {
            return;
        };
        let texture = AssetId(10);
        let (at_mip_0, mut staging_at_mip_0, material) = pool_of_material(&context, texture, 0);
        let (evicted, mut staging_evicted, material_evicted) =
            pool_of_material(&context, texture, 3);
        assert_eq!(material, material_evicted);
        let mut meshes = LoadedMeshes::default();
        let mesh = mesh_of_material(&mut meshes, material);
        let mut drawn = chunk(1, false);
        drawn
            .placements
            .push(crate::streaming::chunks::ChunkPlacement {
                transform: Transform::IDENTITY,
                mesh,
                material: None,
            });
        let mut priority = MipPriority::default();
        let plan = |priority: &mut MipPriority, pool: &MaterialPool| {
            let (late_mips, requests) = priority.plan(
                DVec3::new(0.0, 0.0, -2.5),
                false,
                std::iter::once((&drawn, Sight::Drawn)),
                std::iter::empty(),
                &meshes,
                pool,
            );
            let requested: Vec<_> = (requests.iter())
                .map(|request| (request.texture, request.levels.clone()))
                .collect();
            (late_mips, requested)
        };

        assert_eq!(plan(&mut priority, &at_mip_0), (0, vec![]));
        assert_eq!(priority.eviction_rank(texture, 0, 0), None);
        assert_eq!(plan(&mut priority, &evicted), (2, vec![(texture, 1..3)]));
        staging_at_mip_0.submit(&context.queue);
        staging_evicted.submit(&context.queue);
    }

    /// A drawn Renderable outside any Chunk, 2.5 m away, needs mip 1 of its
    /// Primitive's Material's Texture. Resident to mip 0, the Texture keeps
    /// that need, so eviction cannot take mip 0 from it; evicted to its
    /// tail, mip 3, mips 1 and 2 are requested and counted late. Moved to
    /// 10 m away, it needs mip 3, which its tail serves.
    #[test]
    fn a_renderable_outside_any_chunk_has_its_mips_planned_where_it_is() {
        let Some(context) = crate::assets::pools::tests::gpu_context() else {
            return;
        };
        let texture = AssetId(10);
        let (at_mip_0, mut staging_at_mip_0, material) = pool_of_material(&context, texture, 0);
        let (evicted, mut staging_evicted, _) = pool_of_material(&context, texture, 3);
        let mut meshes = LoadedMeshes::default();
        let mesh = MeshRef(mesh_of_material(&mut meshes, material));
        let mut priority = MipPriority::default();
        let mut plan = |pool: &MaterialPool, renderable_z: f64| {
            let world_transform =
                WorldTransform(glam::DAffine3::from_translation(DVec3::Z * renderable_z));
            let (late_mips, requests) = priority.plan(
                DVec3::new(0.0, 0.0, -2.5),
                false,
                std::iter::empty(),
                std::iter::once((&world_transform, &mesh, None)),
                &meshes,
                pool,
            );
            let requested: Vec<_> = (requests.iter())
                .map(|request| (request.texture, request.levels.clone()))
                .collect();
            let need = priority.needed.get(&texture).map(|need| need.ahead);
            (late_mips, requested, need)
        };

        assert_eq!(plan(&at_mip_0, 0.0), (0, vec![], Some(1)));
        assert_eq!(plan(&evicted, 0.0), (2, vec![(texture, 1..3)], Some(1)));
        assert_eq!(plan(&evicted, 7.5), (0, vec![], Some(3)));
        staging_at_mip_0.submit(&context.queue);
        staging_evicted.submit(&context.queue);
    }

    /// Reads Assets from the Cooked cache, each Texture its Resident tail
    /// alone.
    #[cfg(feature = "cook")]
    struct ResidentTailReader<'a>(&'a crate::cooked::CookedCache);

    #[cfg(feature = "cook")]
    impl crate::assets::AssetReader for ResidentTailReader<'_> {
        fn material(&self, id: AssetId) -> anyhow::Result<crate::cooked::CookedMaterial> {
            self.0.material(id)
        }
        fn texture(&self, id: AssetId) -> anyhow::Result<crate::cooked::CookedTexture> {
            crate::cooked::CookedTexture::resident_tail_from_blob(&self.0.read(id)?)
        }
        fn mesh(&self, id: AssetId) -> anyhow::Result<crate::cooked::CookedMesh> {
            self.0.mesh(id)
        }
        fn chunk(&self, id: AssetId) -> anyhow::Result<crate::cooked::CookedChunk> {
            self.0.chunk(id)
        }
    }

    /// orrery's spheres are Renderables outside any Chunk, as its Chunks
    /// place nothing. With their `grid` Texture Resident to its tail alone,
    /// mip 3, seen from the scene's camera at frame 0, they need finer
    /// mips, which are requested and counted late.
    #[cfg(feature = "cook")]
    #[test]
    fn orrerys_spheres_have_their_grid_textures_mips_planned() {
        use bevy_ecs::prelude::*;

        let Some(context) = crate::assets::pools::tests::gpu_context() else {
            return;
        };
        let scene = crate::scenes::ReferenceScene::Orrery;
        let cache = crate::cooked::CookedCache::new(crate::cooked::COOKED_CACHE_DIRECTORY);
        let reader = ResidentTailReader(&cache);
        let (mut material_pool, mut staging) = empty_pool(&context);
        let memory = crate::stats::gpu_memory::tests::gpu_memory(&context);
        let capacities = crate::assets::PoolCapacities::checked_in();
        let mut mesh_pool = crate::assets::MeshPool::new(&context.device, &memory, &capacities);
        let mut world = World::new();
        let mut pool_loader = crate::assets::PoolLoader {
            device: &context.device,
            staging: &mut staging,
            reader: &reader,
            mesh_pool: &mut mesh_pool,
            material_pool: &mut material_pool,
            defers_blases: false,
        };
        let mut loader = crate::cook::CookingLoader::new(
            scene,
            std::path::Path::new(crate::cook::ASSETS_DIRECTORY),
            &cache,
            crate::cook::CookSettings::default(),
            &mut pool_loader,
        )
        .expect("orrery's sources read");
        crate::scenes::spawn_orrery(&mut world, &mut loader).expect("orrery spawns");
        drop(loader);
        let mut propagation = Schedule::default();
        propagation.add_systems(crate::transform::propagate_world_transforms);
        propagation.run(&mut world);
        let sphere = scene.mesh_id("sphere");
        let meshes = mesh_pool.meshes();
        let mut spheres = world.query::<&MeshRef>();
        let sphere_mesh = spheres.iter(&world).next().expect("a sphere").0;
        let primitive_material = meshes
            .get(sphere_mesh)
            .expect("the sphere loaded")
            .materials[0];
        let grid_material = primitive_material.expect("the sphere's Primitive names grid");
        let grid = material_pool.textures_of(grid_material)[0];
        assert_eq!(
            material_pool
                .texture_residency(grid)
                .map(|(_, level)| level),
            Some(3),
            "Mesh {sphere}'s grid Texture"
        );
        let mut renderables = world.query::<(&WorldTransform, &MeshRef, Option<&MaterialRef>)>();
        let camera = scene.camera_at(0, DVec3::ZERO).position;
        let mut priority = MipPriority::default();

        let (late_mips, requests) = priority.plan(
            camera,
            false,
            std::iter::empty(),
            renderables.iter(&world),
            meshes,
            &material_pool,
        );

        let requested: Vec<_> = (requests.iter())
            .map(|request| (request.texture, request.levels.end))
            .collect();
        assert!(late_mips > 0, "{late_mips} late mips");
        assert_eq!(requested, [(grid, 3)]);
        staging.submit(&context.queue);
    }
}
