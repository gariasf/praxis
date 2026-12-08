use std::collections::HashMap;
use std::collections::hash_map::Entry;
use std::time::Instant;

use anyhow::Context;

use crate::assets::loader::AssetReader;
use crate::assets::pools::{ENTRIES_FREED_PER_FRAME, Generations, PoolCapacities, Unused};
use crate::cooked::{AssetId, CookedTexture, resident_tail_level, whole_block_level};
use crate::gpu::{FLOOR_BINDING_ARRAY_ELEMENTS_PER_STAGE, FLOOR_TEXTURE_ARRAY_LAYERS};
use crate::render::bind_groups::MATERIALS;
use crate::render::{BounceColour, LoadStaging, PackedBounceColour};
use crate::stats::gpu_memory::level_bytes;
use crate::stats::{Counted, GpuMemory, GpuMemoryKind};

/// Texture classes each Channel's binding array can hold: the Channels split
/// the Capability floor's binding-array elements per stage (ADR 0021),
/// 13,107 each.
pub(crate) const CLASSES_PER_CHANNEL: u32 =
    FLOOR_BINDING_ARRAY_ELEMENTS_PER_STAGE / MaterialChannel::ALL.len() as u32;

/// The most slices a Texture class holds, the floor's array layers, and the
/// Layers each class spans: a Layer is its class times this plus its slice.
pub(crate) const SLICES_PER_CLASS: u32 = FLOOR_TEXTURE_ARRAY_LAYERS;

/// The most bytes a Texture class's array holds for its view to span it
/// whole: the first submit that draws with a view bound has wgpu zero-fill
/// the slices it spans that nothing wrote
/// [ref:wgpu-core-30-bound-view-needs-initialised]
/// [ref:wgpu-core-31-submit-initialises-textures].
const WHOLE_VIEW_ARRAY_BYTES: u64 = 32 << 20;

/// The colour Channels' anisotropy (albedo, emissive) and the data
/// Channels' (normal, metallic-roughness, occlusion), the owner's pick from
/// the candidates measured in `docs/performance.md`: 4x on the data
/// Channels shortens minification's lit pass and drops the sparkle
/// of highlights whose normals came from finer mips than Toksvig widened
/// their roughness for.
const COLOUR_ANISOTROPY: u16 = 16;
const DATA_ANISOTROPY: u16 = 4;

/// A Material's index in the Material SSBO, which the GPU sees, and the
/// generation of that index it was loaded in, which no later Material there
/// shares.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct MaterialHandle {
    pub index: u32,
    pub generation: u32,
}

impl MaterialHandle {
    /// Index into the material SSBO.
    pub fn index(self) -> u32 {
        self.index
    }
}

/// One texture channel of a material. Each channel has its own binding array;
/// a material stores one Layer per channel. The discriminant is the
/// Channel's position in `MaterialPool::channels` and part of every
/// Texture's Asset ID: never renumber.
#[derive(Copy, Clone, Debug, Eq, Hash, PartialEq)]
pub enum MaterialChannel {
    Albedo = 0,
    Normal = 1,
    MetallicRoughness = 2,
    Occlusion = 3,
    Emissive = 4,
}

impl MaterialChannel {
    pub const ALL: [Self; 5] = [
        Self::Albedo,
        Self::Normal,
        Self::MetallicRoughness,
        Self::Occlusion,
        Self::Emissive,
    ];
}

/// One entry in the material SSBO. All-`vec4` layout: WGSL pads `vec3<f32>` to
/// 16 bytes silently, so every field is 16-byte sized to match the WGSL struct.
#[repr(C)]
#[derive(Copy, Clone, bytemuck::Pod, bytemuck::Zeroable)]
pub struct MaterialData {
    pub base_color: [f32; 4],
    pub metallic_roughness: [f32; 4], // x=metallic, y=roughness, z=normal scale, w=pad
    pub emissive: [f32; 4],           // xyz=color, w=pad (unread)
    pub layers: [u32; 4],             // x=albedo, y=normal, z=MR, w=AO
    pub extra: [u32; 4],              // x=emissive Layer, yzw=pad
}

/// The Bounce colour of a Material whose albedo, metallic and emissive
/// Textures' means are `albedo`, `metallic` and `emissive`, each 1 where it
/// has no such Texture: its base colour less the share glTF's metal BRDF
/// reflects only specularly [ref:gltf-2.0-metal-and-dielectric-brdf], and its
/// emissive.
fn bounce_colour_of(
    data: &MaterialData,
    albedo: glam::Vec3,
    metallic: f32,
    emissive: glam::Vec3,
) -> BounceColour {
    let [red, green, blue, _] = data.base_color;
    let [emissive_red, emissive_green, emissive_blue, _] = data.emissive;
    let metallic_share = data.metallic_roughness[0] * metallic;
    BounceColour {
        diffuse_colour: glam::vec3(red, green, blue) * albedo * (1.0 - metallic_share),
        emissive: glam::vec3(emissive_red, emissive_green, emissive_blue) * emissive,
    }
}

/// What every Texture of one Texture class shares.
#[derive(Copy, Clone, Debug, Eq, Hash, PartialEq)]
pub(crate) struct TextureShape {
    pub width: u32,
    pub height: u32,
    pub mip_level_count: u32,
    pub format: wgpu::TextureFormat,
}

impl TextureShape {
    pub(crate) fn of(texture: &CookedTexture) -> Self {
        Self {
            width: texture.width,
            height: texture.height,
            mip_level_count: texture.first_level + texture.levels.len() as u32,
            format: texture.format,
        }
    }

    /// The first mip of its Resident tail (`cooked::resident_tail_level`).
    pub(crate) fn resident_tail_level(self) -> u32 {
        resident_tail_level(self.format, self.width, self.height, self.mip_level_count)
    }

    /// The mip a Texture class holding its mip `level` starts at
    /// (`cooked::whole_block_level`).
    pub(crate) fn whole_block_level(self, level: u32) -> u32 {
        whole_block_level(self.format, self.width, self.height, level)
    }

    /// The mip an eviction of its finest Resident mip, `resident_level`,
    /// moves it to: the next coarser whole-block one, or its Resident tail's
    /// first.
    fn evicted_level(self, resident_level: u32) -> u32 {
        let tail_level = self.resident_tail_level();
        (resident_level + 1..tail_level)
            .find(|&level| self.whole_block_level(level) == level)
            .unwrap_or(tail_level)
    }

    /// The shape of its mips from `level` on.
    fn mips_from(self, level: u32) -> Self {
        Self {
            width: self.width >> level,
            height: self.height >> level,
            mip_level_count: self.mip_level_count - level,
            format: self.format,
        }
    }
}

/// A Texture's place in its Channel: its Texture class, which indexes the
/// Channel's binding array, and its slice of that class's texture array.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub(crate) struct ClassAndSlice {
    pub class: u32,
    pub slice: u32,
}

impl ClassAndSlice {
    /// The Layer that names it, which WGSL's `layer_class_and_slice` decodes.
    pub(crate) fn layer(self) -> u32 {
        self.class * SLICES_PER_CLASS + self.slice
    }
}

/// One Channel's Texture classes, in the order they opened, up to its
/// capacity.
pub(crate) struct ClassTable {
    classes: Vec<ClassSlices>,
    capacity: u32,
}

/// A Texture class's shape, its slice count, fixed when it opens, the
/// slices taken from the front, and those released since, which `place`
/// gives out again first.
struct ClassSlices {
    shape: TextureShape,
    slices: u32,
    taken: u32,
    released: Vec<u32>,
}

impl ClassTable {
    pub(crate) fn new(capacity: u32) -> Self {
        Self {
            classes: Vec::new(),
            capacity,
        }
    }

    /// A released slice of a class of `shape`, else the next slice of the
    /// newest class of `shape`, or slice 0 of a new class when that one is
    /// full or there is none: the first of a shape has one slice, each later
    /// one twice the one before's, up to `SLICES_PER_CLASS`. `None` when the
    /// Channel holds its capacity of classes and none of `shape` has room.
    pub(crate) fn place(&mut self, shape: TextureShape) -> Option<ClassAndSlice> {
        let released = self
            .classes
            .iter_mut()
            .enumerate()
            .find_map(|(class, slices)| {
                let slice = (slices.shape == shape).then(|| slices.released.pop())??;
                Some(ClassAndSlice {
                    class: class as u32,
                    slice,
                })
            });
        if released.is_some() {
            return released;
        }
        let newest = self.classes.iter().rposition(|class| class.shape == shape);
        if let Some(class) = newest
            && let newest_class = &mut self.classes[class]
            && newest_class.taken < newest_class.slices
        {
            newest_class.taken += 1;
            return Some(ClassAndSlice {
                class: class as u32,
                slice: newest_class.taken - 1,
            });
        }
        if self.classes.len() as u32 >= self.capacity {
            return None;
        }
        let slices = opened_slices(newest.map(|class| self.classes[class].slices));
        self.classes.push(ClassSlices {
            shape,
            slices,
            taken: 1,
            released: Vec::new(),
        });
        Some(ClassAndSlice {
            class: self.classes.len() as u32 - 1,
            slice: 0,
        })
    }

    /// The slices `class` was opened with.
    fn slices(&self, class: u32) -> u32 {
        self.classes[class as usize].slices
    }

    /// Gives `placement`'s slice back to its class, for `place` to give out
    /// again.
    pub(crate) fn release(&mut self, placement: ClassAndSlice) {
        self.classes[placement.class as usize]
            .released
            .push(placement.slice);
    }

    /// The slices `place` gives out of `shape`'s classes before it opens
    /// another, and the slice count of the newest of them.
    fn free_slices(&self, shape: TextureShape) -> (u32, Option<u32>) {
        let mut classes = self.classes.iter().filter(|class| class.shape == shape);
        let released: usize = classes.clone().map(|class| class.released.len()).sum();
        let newest = classes.next_back();
        let untaken = newest.map_or(0, |newest| newest.slices - newest.taken);
        (
            released as u32 + untaken,
            newest.map(|newest| newest.slices),
        )
    }

    /// Whether `place` would find room for each of `shapes`, placed in turn.
    fn has_room(&self, shapes: &[TextureShape]) -> bool {
        let new_classes = shapes
            .iter()
            .filter(|&&shape| {
                let mut classes = self.classes.iter().filter(|class| class.shape == shape);
                classes.all(|class| class.released.is_empty())
                    && self
                        .classes
                        .iter()
                        .rfind(|class| class.shape == shape)
                        .is_none_or(|newest| newest.taken == newest.slices)
            })
            .count();
        self.classes.len() + new_classes <= self.capacity as usize
    }
}

/// The slices of a class `ClassTable::place` opens after a newest one of
/// its shape of `newest_slices`.
fn opened_slices(newest_slices: Option<u32>) -> u32 {
    newest_slices.map_or(1, |slices| (slices * 2).min(SLICES_PER_CLASS))
}

/// The room one mip plan's moves take in turn in their Channels' Texture
/// classes, as `MaterialPool::stream_mips` takes it: a free slice of the
/// move's class, else one of a class its Channel can still open, else the
/// slice an eviction gives back, less the slice the evicted Texture's
/// coarser chain takes (ADR 0017).
#[derive(Default)]
pub(crate) struct MipRoom {
    /// The slices each class shape has left, and the slice count of its
    /// newest class, by Channel.
    free_slices: HashMap<(MaterialChannel, TextureShape), (u32, Option<u32>)>,
    classes_to_open: [u32; MaterialChannel::ALL.len()],
    /// The Textures eviction can take, found at the first move that needs
    /// one.
    evictable_textures: Vec<EvictableTexture>,
    evictable_textures_found: bool,
}

/// A Texture eviction can take, as `MipRoom` counts it: its Asset ID, the
/// Channel and class shape of its chain, its rank, and the class shape of
/// the coarser chain `MaterialPool::evict_finest_mip` moves it to, when it
/// has one, and whether it needs that chain to keep its need.
#[derive(Clone, Copy)]
struct EvictableTexture {
    texture: AssetId,
    class: (MaterialChannel, TextureShape),
    rank: EvictionRank,
    coarser_chain: Option<TextureShape>,
    needs_coarser_chain: bool,
}

impl MipRoom {
    /// Gives back the room taken, for moves in `pool` as it stands.
    pub(crate) fn clear(&mut self, pool: &MaterialPool) {
        self.free_slices.clear();
        self.classes_to_open = (pool.channels.each_ref())
            .map(|channel| channel.table.capacity - channel.table.classes.len() as u32);
        self.evictable_textures.clear();
        self.evictable_textures_found = false;
    }

    /// Whether a move of the Texture `id` to `first_level` in `pool` finds
    /// room besides that taken since `clear`, which it then takes: an
    /// eviction takes the Texture of the coarsest need coarser than
    /// `first_level` that `eviction_rank` lets it, as `evict_for` picks it,
    /// and a slice of the class of its coarser chain, if one is left; a
    /// Texture that needs that chain is not taken without one.
    pub(crate) fn take(
        &mut self,
        pool: &MaterialPool,
        id: AssetId,
        first_level: u32,
        eviction_rank: &dyn Fn(AssetId, u32) -> Option<EvictionRank>,
    ) -> bool {
        let Some(loaded) = pool.loaded_textures.get(&id) else {
            return false;
        };
        let class = (loaded.channel, loaded.shape.mips_from(first_level));
        if self.take_slice(pool, class) {
            return true;
        }
        if !std::mem::replace(&mut self.evictable_textures_found, true) {
            for (&texture, loaded) in &pool.loaded_textures {
                if let Some((shape, rank)) = pool.evictable(texture, loaded, eviction_rank) {
                    let evicted_level = loaded.shape.evicted_level(loaded.resident_level);
                    let tail_level = loaded.shape.resident_tail_level();
                    self.evictable_textures.push(EvictableTexture {
                        texture,
                        class: (loaded.channel, shape),
                        rank,
                        coarser_chain: (evicted_level < tail_level)
                            .then(|| loaded.shape.mips_from(evicted_level)),
                        needs_coarser_chain: rank.finest_mip_needed < tail_level,
                    });
                }
            }
        }
        let coarsest = (self.evictable_textures.iter().enumerate())
            .filter(|(_, evictable)| {
                evictable.class == class
                    && evictable.rank.finest_mip_needed > first_level
                    && (!evictable.needs_coarser_chain
                        || (evictable.coarser_chain)
                            .is_some_and(|shape| self.has_slice(pool, (class.0, shape))))
            })
            .min_by_key(|(_, evictable)| {
                let rank = evictable.rank;
                let coarsest_need = std::cmp::Reverse(rank.finest_mip_needed);
                (coarsest_need, rank.last_used_plan, evictable.texture.0)
            })
            .map(|(index, _)| index);
        let Some(index) = coarsest else {
            return false;
        };
        if let Some(shape) = self.evictable_textures.swap_remove(index).coarser_chain {
            self.take_slice(pool, (class.0, shape));
        }
        true
    }

    /// Whether `class` has a free slice, or its Channel a class it can still
    /// open, besides those taken since `clear`.
    fn has_slice(&self, pool: &MaterialPool, class: (MaterialChannel, TextureShape)) -> bool {
        let (free, _) = self.slices_left(pool, class);
        free > 0 || self.classes_to_open[class.0 as usize] > 0
    }

    /// The slices `class` has left besides those taken since `clear`, and
    /// the slice count of its newest class.
    fn slices_left(
        &self,
        pool: &MaterialPool,
        class: (MaterialChannel, TextureShape),
    ) -> (u32, Option<u32>) {
        let table = &pool.channels[class.0 as usize].table;
        (self.free_slices.get(&class).copied()).unwrap_or_else(|| table.free_slices(class.1))
    }

    /// Takes a free slice of `class`, else one of a class its Channel can
    /// still open, as `ClassTable::place` gives it, if either is left.
    fn take_slice(&mut self, pool: &MaterialPool, class: (MaterialChannel, TextureShape)) -> bool {
        let (mut free, mut newest_slices) = self.slices_left(pool, class);
        let classes_to_open = &mut self.classes_to_open[class.0 as usize];
        if free == 0 && *classes_to_open > 0 {
            *classes_to_open -= 1;
            let slices = opened_slices(newest_slices);
            (free, newest_slices) = (slices, Some(slices));
        }
        if free == 0 {
            return false;
        }
        self.free_slices.insert(class, (free - 1, newest_slices));
        true
    }
}

/// Where a loaded Texture lies in its Channel: its Resident tail's slice,
/// and its chain's, its mips from its finest Resident one, when it has finer
/// mips there, whose Layer it is sampled at.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
struct TexturePlacement {
    tail: ClassAndSlice,
    chain: Option<ClassAndSlice>,
}

impl TexturePlacement {
    fn layer(self) -> u32 {
        self.chain.unwrap_or(self.tail).layer()
    }
}

/// A Texture loaded by Asset ID: its Channel, its shape, where it lies, its
/// finest Resident mip, and how many Materials and spawns loaded it, less
/// the freed Materials among them.
struct LoadedTexture {
    channel: MaterialChannel,
    shape: TextureShape,
    placement: TexturePlacement,
    resident_level: u32,
    /// A colour Channel's in linear light, a two-channel one's red and green
    /// (a metallic-roughness Texture's roughness and metallic), white for an
    /// occlusion one's.
    mean_texel: glam::Vec3,
    users: u32,
}

/// How mip eviction ranks a Texture whose chain could give way: the finest
/// mip it needs, `u32::MAX` when nothing drawn samples it, and the last
/// plan that needed its finest Resident mip. The coarsest need goes first,
/// then the least recently used (ADR 0017).
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub(crate) struct EvictionRank {
    pub finest_mip_needed: u32,
    pub last_used_plan: u64,
}

/// What `MaterialPool::stream_mips` did with a Texture's mips.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub(crate) enum StreamedMips {
    /// The Texture moved to the class of its new finest mip.
    Moved,
    /// Its Channel had no room for that class.
    Refused,
    /// The Texture is gone, or its finest Resident mip is no longer the one
    /// they end before.
    Stale,
}

/// Which of the Material table's two counts a Material takes an entry of:
/// the Far proxies', or the one every other Material shares (ADR 0017).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MaterialUse {
    Ordinary = 0,
    FarProxy = 1,
}

/// What a Material pool load has its `make_room` free for.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RoomFor {
    /// An entry of a full count of the Material table.
    Entry,
    /// A slice of a Texture class.
    Texture,
}

/// A Material loaded by Asset ID: its Handle, how many loads returned it,
/// less those `remove_user` took back, when its last user left, and the
/// Textures it counts as a user of.
struct LoadedMaterial {
    handle: MaterialHandle,
    users: u32,
    unused_since: Option<u64>,
    textures: Vec<AssetId>,
}

/// One Channel's Textures, a texture array per Texture class, bound as one
/// partially bound binding array (ADR 0017).
struct ChannelTextures {
    /// Its binding's name in `MATERIALS`, which labels its arrays too.
    label: &'static str,
    memory: GpuMemory,
    table: ClassTable,
    /// Each Texture class's array and its view, at the class's index.
    textures: Vec<Counted<wgpu::Texture>>,
    views: Vec<wgpu::TextureView>,
    view_slices: Vec<u32>,
    views_changed: bool,
}

impl ChannelTextures {
    fn new(label: &'static str, memory: &GpuMemory, classes: u32) -> Self {
        Self {
            label,
            memory: memory.clone(),
            table: ClassTable::new(classes),
            textures: Vec::new(),
            views: Vec::new(),
            view_slices: Vec::new(),
            views_changed: false,
        }
    }

    /// Writes `texture` through `staging`: its Resident tail into a free
    /// slice of the tail's own Texture class, then, unless
    /// `holds_back_finer_mips`, the finer mips it holds into a free slice of
    /// the class of its mips from its finest, beside the tail copied over
    /// from the tail's slice. Returns where it lies, without a chain when it
    /// holds no finer mip or the Channel has no room for one, and its finest
    /// Resident mip; or `None` when the Channel has no room for its tail.
    fn push(
        &mut self,
        device: &wgpu::Device,
        staging: &mut LoadStaging,
        texture: &CookedTexture,
        holds_back_finer_mips: bool,
    ) -> Option<(TexturePlacement, u32)> {
        let shape = TextureShape::of(texture);
        let tail_level = shape.resident_tail_level();
        let finer_count = tail_level
            .checked_sub(texture.first_level)
            .expect("a Texture holds its whole Resident tail");
        let (finer_levels, tail_levels) = texture.levels.split_at(finer_count as usize);
        let tail = self.place(device, shape.mips_from(tail_level), "Layer 0")?;
        for (level, bytes) in tail_levels.iter().enumerate() {
            let array = &self.textures[tail.class as usize];
            staging.write_texture(array, level as u32, tail.slice, bytes);
        }
        let tail_only = (TexturePlacement { tail, chain: None }, tail_level);
        if finer_levels.is_empty() || holds_back_finer_mips {
            return Some(tail_only);
        }
        let chain_shape = shape.mips_from(texture.first_level);
        let Some(chain) = self.place(device, chain_shape, "its Resident tail") else {
            return Some(tail_only);
        };
        let chain_array = &self.textures[chain.class as usize];
        for (level, bytes) in finer_levels.iter().enumerate() {
            staging.write_texture(chain_array, level as u32, chain.slice, bytes);
        }
        let tail_array = &self.textures[tail.class as usize];
        staging.copy_texture(
            tail_array,
            tail.slice,
            0,
            chain_array,
            chain.slice,
            finer_count,
        );
        let placement = TexturePlacement {
            tail,
            chain: Some(chain),
        };
        Some((placement, texture.first_level))
    }

    /// Whether `push` would find room for `texture`'s Resident tail and,
    /// unless `holds_back_finer_mips`, the finer mips it holds.
    fn has_room(&self, texture: &CookedTexture, holds_back_finer_mips: bool) -> bool {
        let shape = TextureShape::of(texture);
        let tail_level = shape.resident_tail_level();
        let tail = shape.mips_from(tail_level);
        if texture.first_level >= tail_level || holds_back_finer_mips {
            self.table.has_room(&[tail])
        } else {
            self.table
                .has_room(&[tail, shape.mips_from(texture.first_level)])
        }
    }

    /// Gives back the slices `placement` holds.
    fn release(&mut self, placement: TexturePlacement) {
        self.table.release(placement.tail);
        if let Some(chain) = placement.chain {
            self.table.release(chain);
        }
    }

    /// A free slice of `shape`'s Texture class, its array created when the
    /// class opens and, past `WHOLE_VIEW_ARRAY_BYTES`, its view widened to
    /// the slice, or `None`, logged with what the Texture `keeps`, when the
    /// Channel has no room for it.
    fn place(
        &mut self,
        device: &wgpu::Device,
        shape: TextureShape,
        keeps: &'static str,
    ) -> Option<ClassAndSlice> {
        let Some(placement) = self.table.place(shape) else {
            tracing::error!(
                channel = self.label,
                capacity = self.table.capacity,
                keeps,
                "channel has no room for another Texture class"
            );
            return None;
        };
        // A released slice 0 lies in a class that has its array; only a
        // class the table just opened, always its newest, lacks one.
        if placement.class as usize == self.textures.len() {
            let array = self.memory.create_material_texture(
                device,
                &wgpu::TextureDescriptor {
                    label: Some(self.label),
                    size: wgpu::Extent3d {
                        width: shape.width,
                        height: shape.height,
                        depth_or_array_layers: self.table.slices(placement.class),
                    },
                    mip_level_count: shape.mip_level_count,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: shape.format,
                    usage: wgpu::TextureUsages::TEXTURE_BINDING
                        | wgpu::TextureUsages::COPY_DST
                        | wgpu::TextureUsages::COPY_SRC,
                    view_formats: &[],
                    texture_binding_view_dimension: None,
                },
            );
            self.textures.push(array);
        }
        let (class, slices_placed) = (placement.class as usize, placement.slice + 1);
        if class == self.views.len() || self.view_slices[class] < slices_placed {
            let array = &self.textures[class];
            let spanned_slices = if level_bytes(array).sum::<u64>() <= WHOLE_VIEW_ARRAY_BYTES {
                array.depth_or_array_layers()
            } else {
                slices_placed
            };
            // An array of one slice would otherwise get a 2D view.
            let view = array.create_view(&wgpu::TextureViewDescriptor {
                dimension: Some(wgpu::TextureViewDimension::D2Array),
                array_layer_count: Some(spanned_slices),
                ..Default::default()
            });
            if class == self.views.len() {
                self.views.push(view);
                self.view_slices.push(spanned_slices);
            } else {
                self.views[class] = view;
                self.view_slices[class] = spanned_slices;
            }
            self.views_changed = true;
        }
        Some(placement)
    }
}

/// Material-as-ID: one SSBO of `MaterialData` indexed by `MaterialHandle`, plus
/// one binding array of Texture classes per Channel. A single bind group
/// serves every material; the fragment shader looks up the Material ID its
/// Meshlet record carries, the Instance's override or else the Meshlet's own,
/// and samples each Channel at the class and slice of the Layer stored in
/// `layers`.
pub struct MaterialPool {
    generations: Generations,
    /// Each Material's data, at its Handle's index; a freed one's stays
    /// until a later Material takes its index.
    materials: Vec<MaterialData>,
    /// The Asset ID `load` loaded each Material from, at its Handle's index.
    material_ids: Vec<Option<AssetId>>,
    /// Each Material's Bounce colour, and as the GPU holds it, at its
    /// Handle's index.
    bounce_colours: Vec<(BounceColour, PackedBounceColour)>,
    /// The count each Material takes an entry of, at its Handle's index.
    material_uses: Vec<MaterialUse>,
    /// The entries each count holds, indexed by `MaterialUse`.
    count_capacities: [u32; 2],
    /// The entries of each count that hold a Material, indexed alike.
    entries_taken: [u32; 2],
    materials_buffer: Counted<wgpu::Buffer>,
    channels: [ChannelTextures; 5],
    /// Each loaded Texture, which its Asset ID names.
    loaded_textures: HashMap<AssetId, LoadedTexture>,
    /// Each loaded Material, which its Asset ID names.
    loaded_materials: HashMap<AssetId, LoadedMaterial>,
    /// The Materials no load uses any more, which stay loaded until a
    /// refused load frees them.
    unused: Unused<AssetId>,
    /// Materials and Textures freed to make room since `take_frame_frees`.
    frame_frees: usize,
    /// Of `frame_frees`, those `free_least_recently_used` made, which stop
    /// once they reach `ENTRIES_FREED_PER_FRAME`.
    capped_frees: usize,
    /// Materials refused since `take_refusals`.
    refusals: u32,
    /// Resident tails and mip moves refused a Texture class since
    /// `take_texture_refusals`.
    texture_refusals: u32,
    colour_sampler: wgpu::Sampler,
    data_sampler: wgpu::Sampler,
    pub bind_group_layout: wgpu::BindGroupLayout,
    pub bind_group: wgpu::BindGroup,
    /// The residency switch: every Texture loads its Resident tail alone.
    holds_back_finer_mips: bool,
}

impl MaterialPool {
    /// Layer 0 of every Channel holds a 1×1 neutral texture: white for
    /// albedo / metallic-roughness / occlusion / emissive, the flat normal,
    /// x and y at 0.5, for normal. A material without a channel points here,
    /// samples a no-op, and its factors pass through unchanged.
    pub const DEFAULT_LAYER: u32 = 0;

    /// The normal Channel's Layer 0 texel, `Rgba16Float`: 0.5, 0.5, 1 and 1
    /// as binary16. 0.5 has no `Unorm8` code (128 decodes to 0.502, a tilt
    /// of 0.32°), so the shader's `encoded * 2.0 - 1.0` gives exactly 0 only
    /// from a float format.
    const FLAT_NORMAL_TEXEL: [u16; 4] = [0x3800, 0x3800, 0x3C00, 0x3C00];

    /// The neutral default `channel` holds in Layer 0 (see DEFAULT_LAYER):
    /// colour Channels are sRGB, data Channels linear.
    pub(crate) fn neutral_texture(channel: MaterialChannel) -> CookedTexture {
        let (format, texel) = match channel {
            MaterialChannel::Albedo | MaterialChannel::Emissive => {
                (wgpu::TextureFormat::Rgba8UnormSrgb, vec![255; 4])
            }
            MaterialChannel::Normal => (
                wgpu::TextureFormat::Rgba16Float,
                Self::FLAT_NORMAL_TEXEL
                    .iter()
                    .flat_map(|half| half.to_le_bytes())
                    .collect(),
            ),
            MaterialChannel::MetallicRoughness | MaterialChannel::Occlusion => {
                (wgpu::TextureFormat::Rgba8Unorm, vec![255; 4])
            }
        };
        CookedTexture {
            format,
            width: 1,
            height: 1,
            first_level: 0,
            levels: vec![texel],
        }
    }

    /// A pool holding each Channel's Layer 0, whose Textures load their
    /// Resident tails alone when `holds_back_finer_mips`.
    pub fn new(
        device: &wgpu::Device,
        memory: &GpuMemory,
        staging: &mut LoadStaging,
        capacities: &PoolCapacities,
        holds_back_finer_mips: bool,
    ) -> Self {
        let materials_buffer = memory.create_buffer(
            device,
            GpuMemoryKind::SceneAndPassBuffers,
            &wgpu::BufferDescriptor {
                label: Some("materials_buffer"),
                size: (u64::from(capacities.materials) + u64::from(capacities.far_proxy_materials))
                    * std::mem::size_of::<MaterialData>() as u64,
                usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            },
        );

        // Ordered as `MaterialChannel`.
        let mut channels = [
            "albedo_textures",
            "normal_textures",
            "metallic_roughness_textures",
            "occlusion_textures",
            "emissive_textures",
        ]
        .map(|label| ChannelTextures::new(label, memory, capacities.texture_classes_per_channel));

        for channel in MaterialChannel::ALL {
            let neutral = Self::neutral_texture(channel);
            channels[channel as usize].push(device, staging, &neutral, holds_back_finer_mips);
            channels[channel as usize].views_changed = false;
        }

        let colour_sampler = trilinear_sampler(device, "Colour Channel Sampler", COLOUR_ANISOTROPY);
        let data_sampler = trilinear_sampler(device, "Data Channel Sampler", DATA_ANISOTROPY);

        let bind_group_layout = MATERIALS.layout(device);
        let bind_group = create_bind_group(
            device,
            &bind_group_layout,
            &materials_buffer,
            &channels,
            &colour_sampler,
            &data_sampler,
        );

        Self {
            generations: Generations::default(),
            materials: Vec::new(),
            material_ids: Vec::new(),
            bounce_colours: Vec::new(),
            material_uses: Vec::new(),
            count_capacities: [capacities.materials, capacities.far_proxy_materials],
            entries_taken: [0; 2],
            materials_buffer,
            channels,
            loaded_textures: HashMap::new(),
            loaded_materials: HashMap::new(),
            unused: Unused::default(),
            frame_frees: 0,
            capped_frees: 0,
            refusals: 0,
            texture_refusals: 0,
            colour_sampler,
            data_sampler,
            bind_group_layout,
            bind_group,
            holds_back_finer_mips,
        }
    }

    /// Registers a material in the SSBO through `staging`, returning its
    /// handle, or `None`, logged, when the count other than the Far proxies'
    /// is full.
    #[cfg(test)]
    pub fn insert(
        &mut self,
        staging: &mut LoadStaging,
        data: MaterialData,
    ) -> Option<MaterialHandle> {
        let bounce_colour = bounce_colour_of(&data, glam::Vec3::ONE, 1.0, glam::Vec3::ONE);
        self.insert_as(staging, data, bounce_colour, MaterialUse::Ordinary)
    }

    /// `insert`, into an entry of `material_use`'s count.
    fn insert_as(
        &mut self,
        staging: &mut LoadStaging,
        data: MaterialData,
        bounce_colour: BounceColour,
        material_use: MaterialUse,
    ) -> Option<MaterialHandle> {
        if self.refused_as_full(material_use) {
            return None;
        }
        let bounce_colour = (bounce_colour, bounce_colour.packed());
        let (index, generation) = self.generations.take();
        self.entries_taken[material_use as usize] += 1;
        let offset = u64::from(index) * std::mem::size_of::<MaterialData>() as u64;
        staging.write(&self.materials_buffer, offset, bytemuck::bytes_of(&data));
        if index as usize == self.materials.len() {
            self.materials.push(data);
            self.material_ids.push(None);
            self.bounce_colours.push(bounce_colour);
            self.material_uses.push(material_use);
        } else {
            self.materials[index as usize] = data;
            self.material_ids[index as usize] = None;
            self.bounce_colours[index as usize] = bounce_colour;
            self.material_uses[index as usize] = material_use;
        }
        tracing::debug!(handle = index, "material registered");
        Some(MaterialHandle { index, generation })
    }

    /// Whether every entry of `material_use`'s count is taken.
    fn full(&self, material_use: MaterialUse) -> bool {
        self.entries_taken[material_use as usize] >= self.count_capacities[material_use as usize]
    }

    /// Whether `material_use`'s count is full, logged and counted when it is.
    fn refused_as_full(&mut self, material_use: MaterialUse) -> bool {
        let full = self.full(material_use);
        if full {
            self.refusals += 1;
            tracing::warn!(
                ?material_use,
                capacity = self.count_capacities[material_use as usize],
                "Material refused: its count of the Material table is full"
            );
        }
        full
    }

    /// Frees `handle`'s index and its entry of its count; false, changing
    /// nothing, when it finds no Material.
    fn free_entry(&mut self, handle: MaterialHandle) -> bool {
        let freed = self.generations.free(handle.index, handle.generation);
        if freed {
            self.entries_taken[self.material_uses[handle.index as usize] as usize] -= 1;
        }
        freed
    }

    /// The data of `handle`'s Material, or None when it was freed.
    #[cfg_attr(not(all(test, feature = "cook")), allow(dead_code))]
    pub fn get(&self, handle: MaterialHandle) -> Option<&MaterialData> {
        self.generations
            .live(handle.index, handle.generation)
            .then(|| &self.materials[handle.index as usize])
    }

    /// `handle`'s Material's Bounce colour, or None when it was freed.
    pub fn bounce_colour(&self, handle: MaterialHandle) -> Option<BounceColour> {
        let live = self.generations.live(handle.index, handle.generation);
        live.then(|| self.bounce_colours[handle.index as usize].0)
    }

    /// The Bounce colour of the Material at `index` of the Material table.
    pub fn packed_bounce_colour(&self, index: u32) -> PackedBounceColour {
        let colours = self.bounce_colours.get(index as usize);
        colours.map_or_else(Default::default, |&(_, packed)| packed)
    }

    /// Releases `handle`'s index, which the next Material inserted takes, so
    /// `handle` finds nothing again, and gives back the slices of its
    /// Textures that no other loaded Material samples. A Mesh whose
    /// Primitive names it must be freed first. A Handle that finds no
    /// Material is warned about.
    #[cfg_attr(not(all(test, feature = "cook")), allow(dead_code))]
    pub fn free(&mut self, handle: MaterialHandle) {
        if !self.free_entry(handle) {
            tracing::warn!(?handle, "Material not freed: its Handle finds no Material");
            return;
        }
        let freed_id = self
            .loaded_materials
            .iter()
            .find_map(|(&id, loaded)| (loaded.handle == handle).then_some(id));
        if let Some(id) = freed_id
            && let Some(loaded) = self.loaded_materials.remove(&id)
        {
            if let Some(since) = loaded.unused_since {
                self.unused.remove(since);
            }
            self.release_textures(&loaded.textures);
        }
        tracing::debug!(?handle, "Material freed");
    }

    /// Frees the least recently used unused Material as `free_unused` does;
    /// false also when its frees since `take_frame_frees` reached
    /// `ENTRIES_FREED_PER_FRAME`.
    pub fn free_least_recently_used(&mut self, reader: &dyn AssetReader) -> bool {
        if self.capped_frees >= ENTRIES_FREED_PER_FRAME {
            return false;
        }
        let frees_before = self.frame_frees;
        let freed = self.free_unused(reader, None);
        self.capped_frees += self.frame_frees - frees_before;
        freed
    }

    /// Frees the least recently used unused Material, of `material_use`'s
    /// count when one is given, as `free` does, and tells `reader` which
    /// Assets it freed; false when none is unused.
    fn free_unused(&mut self, reader: &dyn AssetReader, material_use: Option<MaterialUse>) -> bool {
        let (loaded_materials, material_uses) = (&self.loaded_materials, &self.material_uses);
        let Some(id) = self.unused.pop_least_recent_where(|id| {
            let index = loaded_materials[id].handle.index;
            material_use.is_none_or(|wanted| material_uses[index as usize] == wanted)
        }) else {
            return false;
        };
        let loaded = self
            .loaded_materials
            .remove(&id)
            .expect("an unused Material is loaded");
        let handle = loaded.handle;
        self.free_entry(handle);
        let mut freed = self.release_textures(&loaded.textures);
        freed.push(id);
        self.frame_frees += freed.len();
        reader.forget(&freed);
        tracing::debug!(?handle, "Material freed");
        true
    }

    /// Frees the least recently used unused Material, or else has
    /// `make_room` free what keeps Materials in use; false when neither
    /// freed anything.
    fn free_for_room(
        &mut self,
        reader: &dyn AssetReader,
        make_room: &mut dyn FnMut(&mut MaterialPool, RoomFor) -> bool,
    ) -> bool {
        self.free_least_recently_used(reader) || make_room(self, RoomFor::Texture)
    }

    /// Counts a user fewer of each of `textures`, giving back the slices of
    /// those left with none, whose Asset IDs it returns.
    fn release_textures(&mut self, textures: &[AssetId]) -> Vec<AssetId> {
        let mut freed = Vec::new();
        for &id in textures {
            let Entry::Occupied(mut entry) = self.loaded_textures.entry(id) else {
                continue;
            };
            entry.get_mut().users -= 1;
            if entry.get().users == 0 {
                let texture = entry.remove();
                self.channels[texture.channel as usize].release(texture.placement);
                freed.push(id);
            }
        }
        freed
    }

    /// Materials and Textures freed to make room since the last call, which
    /// renews the frame's `ENTRIES_FREED_PER_FRAME`.
    pub fn take_frame_frees(&mut self) -> usize {
        self.capped_frees = 0;
        std::mem::take(&mut self.frame_frees)
    }

    /// Materials refused since the last call.
    pub fn take_refusals(&mut self) -> u32 {
        std::mem::take(&mut self.refusals)
    }

    /// Resident tails and mip moves refused a Texture class since the last
    /// call.
    pub fn take_texture_refusals(&mut self) -> u32 {
        std::mem::take(&mut self.texture_refusals)
    }

    /// Which Material Handles find a Material, and how many Materials were
    /// freed, as prepare reads them.
    pub(crate) fn generations(&self) -> &Generations {
        &self.generations
    }

    /// Counts one user fewer of the Material `id`; one left with none stays
    /// loaded, the most recently used of the unused Materials.
    pub fn remove_user(&mut self, id: AssetId) {
        let Some(loaded) = self.loaded_materials.get_mut(&id) else {
            return;
        };
        if loaded.users == 0 {
            return;
        }
        loaded.users -= 1;
        if loaded.users == 0 {
            loaded.unused_since = Some(self.unused.push(id));
        }
    }

    /// How many loads returned the Material `id`, less those `remove_user`
    /// took back: a user per loaded Chunk whose Placements name it, per
    /// Primitive of a loaded Mesh that names it, and per spawn that loaded
    /// it.
    #[cfg_attr(not(all(test, feature = "cook")), allow(dead_code))]
    pub fn users(&self, id: AssetId) -> u32 {
        self.loaded_materials
            .get(&id)
            .map_or(0, |loaded| loaded.users)
    }

    /// `load_making_room`, with no room made but by freeing unused Materials.
    #[cfg(all(test, feature = "cook"))]
    pub fn load(
        &mut self,
        device: &wgpu::Device,
        staging: &mut LoadStaging,
        reader: &dyn AssetReader,
        id: AssetId,
    ) -> anyhow::Result<MaterialHandle> {
        self.load_making_room(
            device,
            staging,
            reader,
            id,
            MaterialUse::Ordinary,
            &mut |_, _| false,
        )
    }

    /// Loads the Material `id` from `reader`, and each Texture it samples, once
    /// per Asset ID, written through `staging`, into an entry of
    /// `material_use`'s count, and returns its Handle, or the refusal when
    /// that count is full; a load of a loaded Material counts one more user
    /// of it, in the count it took. A full count frees its least recently
    /// used unused Material, past `ENTRIES_FREED_PER_FRAME`, as each such
    /// free makes the one entry the load needs, and once none is left has
    /// `make_room` free, for an entry, what keeps Materials in use. A Channel
    /// the Material lacks samples Layer 0, as does one already full.
    pub fn load_making_room(
        &mut self,
        device: &wgpu::Device,
        staging: &mut LoadStaging,
        reader: &dyn AssetReader,
        id: AssetId,
        material_use: MaterialUse,
        make_room: &mut dyn FnMut(&mut MaterialPool, RoomFor) -> bool,
    ) -> anyhow::Result<MaterialHandle> {
        if let Some(loaded) = self.loaded_materials.get_mut(&id) {
            loaded.users += 1;
            if let Some(since) = loaded.unused_since.take() {
                self.unused.remove(since);
            }
            return Ok(loaded.handle);
        }
        while self.full(material_use)
            && (self.free_unused(reader, Some(material_use)) || make_room(self, RoomFor::Entry))
        {
        }
        if self.refused_as_full(material_use) {
            anyhow::bail!("the Material pool refused Material {id}");
        }
        let material = reader.material(id)?;
        let mut layers = [Self::DEFAULT_LAYER; 5];
        let mut textures = Vec::new();
        for (channel, texture_id) in MaterialChannel::ALL.into_iter().zip(material.textures) {
            if let Some(texture_id) = texture_id {
                let loaded =
                    self.load_texture(device, staging, reader, channel, texture_id, make_room);
                layers[channel as usize] = match loaded {
                    Ok(layer) => layer,
                    Err(error) => {
                        let freed = self.release_textures(&textures);
                        reader.forget(&freed);
                        return Err(error.context(format!("loading Material {id}")));
                    }
                };
                if self.loaded_textures.contains_key(&texture_id) {
                    textures.push(texture_id);
                }
            }
        }
        let [red, green, blue] = material.emissive;
        let data = MaterialData {
            base_color: material.base_color,
            metallic_roughness: [
                material.metallic,
                material.roughness,
                material.normal_scale,
                0.0,
            ],
            emissive: [red, green, blue, 1.0],
            layers: [layers[0], layers[1], layers[2], layers[3]],
            extra: [layers[4], 0, 0, 0],
        };
        let mean = |channel: MaterialChannel| {
            let texture = material.textures[channel as usize];
            let loaded = texture.and_then(|texture| self.loaded_textures.get(&texture));
            loaded.map_or(glam::Vec3::ONE, |texture| texture.mean_texel)
        };
        let bounce_colour = bounce_colour_of(
            &data,
            mean(MaterialChannel::Albedo),
            mean(MaterialChannel::MetallicRoughness).y,
            mean(MaterialChannel::Emissive),
        );
        let handle = self
            .insert_as(staging, data, bounce_colour, material_use)
            .with_context(|| format!("the Material pool refused Material {id}"))?;
        let loaded = LoadedMaterial {
            handle,
            users: 1,
            unused_since: None,
            textures,
        };
        self.loaded_materials.insert(id, loaded);
        self.material_ids[handle.index as usize] = Some(id);
        tracing::debug!(material = %id, ?layers, "Material loaded");
        Ok(handle)
    }

    /// The bytes `load` writes through its staging for a Material, its
    /// Textures' aside.
    pub const WRITTEN_BYTES: u64 = size_of::<MaterialData>() as u64;

    /// Whether `load` loaded the Material `id`.
    pub fn is_loaded(&self, id: AssetId) -> bool {
        self.loaded_materials.contains_key(&id)
    }

    /// Whether `load_texture` placed the Texture `id`.
    pub fn is_texture_loaded(&self, id: AssetId) -> bool {
        self.loaded_textures.contains_key(&id)
    }

    /// Loads the Texture `id` from `reader` into `channel` once per Asset ID,
    /// written through `staging`, counting one more user of it, and returns
    /// its Layer: a free slice of the class of its mips from the finest
    /// `reader` gives, or of its Resident tail's when `reader` gives its tail
    /// alone, the pool holds back finer mips or the Channel has no room for
    /// its chain, or Layer 0 when it has none for its tail either, which is
    /// counted. A Channel without room frees as `load` does until it has.
    pub fn load_texture(
        &mut self,
        device: &wgpu::Device,
        staging: &mut LoadStaging,
        reader: &dyn AssetReader,
        channel: MaterialChannel,
        id: AssetId,
        make_room: &mut dyn FnMut(&mut MaterialPool, RoomFor) -> bool,
    ) -> anyhow::Result<u32> {
        if let Some(loaded) = self.loaded_textures.get_mut(&id) {
            loaded.users += 1;
            return Ok(loaded.placement.layer());
        }
        let texture = reader.texture(id)?;
        let holds_back_finer_mips = self.holds_back_finer_mips;
        while !self.channels[channel as usize].has_room(&texture, holds_back_finer_mips)
            && self.free_for_room(reader, make_room)
        {}
        let channel_textures = &mut self.channels[channel as usize];
        let Some((placement, resident_level)) =
            channel_textures.push(device, staging, &texture, holds_back_finer_mips)
        else {
            self.texture_refusals += 1;
            return Ok(Self::DEFAULT_LAYER);
        };
        let loaded = LoadedTexture {
            channel,
            shape: TextureShape::of(&texture),
            placement,
            resident_level,
            mean_texel: texture.coarsest_texel().unwrap_or(glam::Vec3::ONE),
            users: 1,
        };
        self.loaded_textures.insert(id, loaded);
        Ok(placement.layer())
    }

    /// Whether Textures stream their mips finer than their Resident tails,
    /// rather than the residency switch holding them back.
    pub(crate) fn streams_mips(&self) -> bool {
        !self.holds_back_finer_mips
    }

    /// The Textures the Material `handle` loaded with, none when it finds no
    /// Material `load` loaded.
    pub(crate) fn textures_of(&self, handle: MaterialHandle) -> &[AssetId] {
        if !self.generations.live(handle.index, handle.generation) {
            return &[];
        }
        self.material_ids[handle.index as usize]
            .and_then(|id| self.loaded_materials.get(&id))
            .map_or(&[], |loaded| &loaded.textures)
    }

    /// The loaded Texture `id`'s shape and its finest Resident mip.
    pub(crate) fn texture_residency(&self, id: AssetId) -> Option<(TextureShape, u32)> {
        let loaded = self.loaded_textures.get(&id)?;
        Some((loaded.shape, loaded.resident_level))
    }

    /// Moves the Texture `id` to the class of its mips from `first_level`
    /// through `staging`: `levels`, its mips from `first_level` to its finest
    /// Resident one, are written there, and its Resident mips copied after
    /// them from where it lies. Its Resident tail's slice stays taken, its
    /// earlier chain's is given back, and each loaded Material that samples
    /// it is written again with its new Layer. A Channel without room for
    /// that class first evicts the finest mip of a Texture whose chain lies
    /// in it, the one `eviction_rank` ranks lowest (ADR 0017); one still
    /// without room refuses the move, counted.
    pub(crate) fn stream_mips(
        &mut self,
        device: &wgpu::Device,
        staging: &mut LoadStaging,
        id: AssetId,
        first_level: u32,
        levels: &[Vec<u8>],
        eviction_rank: &dyn Fn(AssetId, u32) -> Option<EvictionRank>,
    ) -> StreamedMips {
        let Some(loaded) = self.loaded_textures.get(&id) else {
            return StreamedMips::Stale;
        };
        if first_level + levels.len() as u32 != loaded.resident_level {
            return StreamedMips::Stale;
        }
        let (texture_channel, target_shape) = (loaded.channel, loaded.shape.mips_from(first_level));
        if !self.channels[texture_channel as usize]
            .table
            .has_room(&[target_shape])
        {
            self.evict_for(
                device,
                staging,
                texture_channel,
                target_shape,
                eviction_rank,
            );
        }
        let channel = &mut self.channels[texture_channel as usize];
        let Some(target) = channel.place(device, target_shape, "its Resident mips") else {
            self.texture_refusals += 1;
            return StreamedMips::Refused;
        };
        let target_array = &channel.textures[target.class as usize];
        for (level, bytes) in levels.iter().enumerate() {
            staging.write_texture(target_array, level as u32, target.slice, bytes);
        }
        let loaded = self
            .loaded_textures
            .get_mut(&id)
            .expect("checked loaded above");
        let source = loaded.placement.chain.unwrap_or(loaded.placement.tail);
        let source_array = &channel.textures[source.class as usize];
        staging.copy_texture(
            source_array,
            source.slice,
            0,
            target_array,
            target.slice,
            levels.len() as u32,
        );
        if let Some(chain) = loaded.placement.chain.replace(target) {
            channel.table.release(chain);
        }
        loaded.resident_level = first_level;
        self.write_layer(staging, id, texture_channel, target.layer());
        StreamedMips::Moved
    }

    /// Evicts the finest mip of the Texture eviction can take that
    /// `eviction_rank` ranks lowest, least recently used breaking ties, then
    /// Asset ID, among those in `channel` whose chain lies in `shape`'s
    /// class, giving back a slice of it, if there is one.
    fn evict_for(
        &mut self,
        device: &wgpu::Device,
        staging: &mut LoadStaging,
        channel: MaterialChannel,
        shape: TextureShape,
        eviction_rank: &dyn Fn(AssetId, u32) -> Option<EvictionRank>,
    ) {
        let victim = self
            .loaded_textures
            .iter()
            .filter(|(_, loaded)| {
                loaded.channel == channel && loaded.shape.mips_from(loaded.resident_level) == shape
            })
            .filter_map(|(&id, loaded)| Some((id, self.evictable(id, loaded, eviction_rank)?)))
            .min_by_key(|&(id, (_, rank))| {
                (
                    std::cmp::Reverse(rank.finest_mip_needed),
                    rank.last_used_plan,
                    id.0,
                )
            });
        if let Some((id, _)) = victim {
            self.evict_finest_mip(device, staging, id);
        }
    }

    /// The class shape of `loaded`'s chain and its rank, when eviction can
    /// take its finest mip: `eviction_rank` ranks it, and it needs no mip
    /// finer than its Resident tail, or none finer than the one it would
    /// move to and its Channel has room for that one's class, so it keeps
    /// every mip it needs.
    fn evictable(
        &self,
        id: AssetId,
        loaded: &LoadedTexture,
        eviction_rank: &dyn Fn(AssetId, u32) -> Option<EvictionRank>,
    ) -> Option<(TextureShape, EvictionRank)> {
        loaded.placement.chain?;
        let rank = eviction_rank(id, loaded.resident_level)?;
        let evicted_level = loaded.shape.evicted_level(loaded.resident_level);
        let keeps_its_need = rank.finest_mip_needed >= loaded.shape.resident_tail_level()
            || rank.finest_mip_needed >= evicted_level
                && self.channels[loaded.channel as usize]
                    .table
                    .has_room(&[loaded.shape.mips_from(evicted_level)]);
        keeps_its_need.then_some((loaded.shape.mips_from(loaded.resident_level), rank))
    }

    /// Moves the Texture `id`, which has a chain, to a free slice of the class
    /// of its mips from its `TextureShape::evicted_level`, copied from its
    /// chain, or back to its Resident tail when that mip starts it or the
    /// Channel has no room for that class; its chain's slice is given back.
    fn evict_finest_mip(&mut self, device: &wgpu::Device, staging: &mut LoadStaging, id: AssetId) {
        let loaded = self
            .loaded_textures
            .get_mut(&id)
            .expect("an evicted Texture is loaded");
        let chain = loaded
            .placement
            .chain
            .expect("an evicted Texture has a chain");
        let evicted_level = loaded.shape.evicted_level(loaded.resident_level);
        let tail_level = loaded.shape.resident_tail_level();
        let evicted_shape = loaded.shape.mips_from(evicted_level);
        let channel = &mut self.channels[loaded.channel as usize];
        let coarser_chain =
            if evicted_level < tail_level && channel.table.has_room(&[evicted_shape]) {
                channel.place(device, evicted_shape, "its Resident tail")
            } else {
                None
            };
        if let Some(target) = coarser_chain {
            staging.copy_texture(
                &channel.textures[chain.class as usize],
                chain.slice,
                evicted_level - loaded.resident_level,
                &channel.textures[target.class as usize],
                target.slice,
                0,
            );
        }
        channel.table.release(chain);
        loaded.placement.chain = coarser_chain;
        loaded.resident_level = if coarser_chain.is_some() {
            evicted_level
        } else {
            tail_level
        };
        let (texture_channel, layer) = (loaded.channel, loaded.placement.layer());
        tracing::debug!(texture = %id, resident_level = loaded.resident_level, "finest mip evicted");
        self.write_layer(staging, id, texture_channel, layer);
    }

    /// Writes `layer` as the `channel` Layer of each loaded Material that
    /// samples the Texture `id`.
    fn write_layer(
        &mut self,
        staging: &mut LoadStaging,
        id: AssetId,
        channel: MaterialChannel,
        layer: u32,
    ) {
        for material in self.loaded_materials.values() {
            if !material.textures.contains(&id) {
                continue;
            }
            let index = material.handle.index;
            let data = &mut self.materials[index as usize];
            match channel {
                MaterialChannel::Emissive => data.extra[0] = layer,
                channel => data.layers[channel as usize] = layer,
            }
            let offset = u64::from(index) * std::mem::size_of::<MaterialData>() as u64;
            staging.write(&self.materials_buffer, offset, bytemuck::bytes_of(data));
        }
    }

    /// Rebuilds the bind group when loads since the last call opened Texture
    /// classes or widened a class's view, so a scene's loads build it once:
    /// bind groups are snapshots.
    pub fn refresh_bind_group(&mut self, device: &wgpu::Device) {
        let views_changed = (self.channels.iter_mut()).fold(false, |changed, channel| {
            changed | std::mem::take(&mut channel.views_changed)
        });
        if views_changed {
            let started = Instant::now();
            self.bind_group = create_bind_group(
                device,
                &self.bind_group_layout,
                &self.materials_buffer,
                &self.channels,
                &self.colour_sampler,
                &self.data_sampler,
            );
            // ADR 0017's gate: the build's cost at the bound arrays' count.
            tracing::info!(
                texture_classes = self
                    .channels
                    .iter()
                    .map(|channel| channel.views.len())
                    .sum::<usize>(),
                microseconds = started.elapsed().as_secs_f64() * 1e6,
                "material bind group built"
            );
        }
    }
}

/// A trilinear, repeating sampler at `anisotropy`, which the
/// Capability floor's anisotropic filtering keeps wgpu from clamping to 1
/// (ADR 0021).
fn trilinear_sampler(device: &wgpu::Device, label: &str, anisotropy: u16) -> wgpu::Sampler {
    device.create_sampler(&wgpu::SamplerDescriptor {
        label: Some(label),
        address_mode_u: wgpu::AddressMode::Repeat,
        address_mode_v: wgpu::AddressMode::Repeat,
        mag_filter: wgpu::FilterMode::Linear,
        min_filter: wgpu::FilterMode::Linear,
        mipmap_filter: wgpu::MipmapFilterMode::Linear,
        anisotropy_clamp: anisotropy,
        ..Default::default()
    })
}

/// The material bind group (`MATERIALS`): the SSBO, each Channel's
/// Texture classes, and the colour and data Channels' samplers. Bind groups
/// are snapshots, so a new Texture class needs a new one.
fn create_bind_group(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    materials_buffer: &wgpu::Buffer,
    channels: &[ChannelTextures; 5],
    colour_sampler: &wgpu::Sampler,
    data_sampler: &wgpu::Sampler,
) -> wgpu::BindGroup {
    let views: Vec<Vec<&wgpu::TextureView>> = channels
        .iter()
        .map(|channel| channel.views.iter().collect())
        .collect();
    let channel_resources = channels.iter().zip(&views).map(|(channel, channel_views)| {
        let resource = wgpu::BindingResource::TextureViewArray(channel_views);
        (channel.label, resource)
    });
    let samplers = [
        ("colour_sampler", colour_sampler),
        ("data_sampler", data_sampler),
    ]
    .map(|(name, sampler)| (name, wgpu::BindingResource::Sampler(sampler)));
    let resources = std::iter::once(("materials", materials_buffer.as_entire_binding()))
        .chain(channel_resources)
        .chain(samplers);
    MATERIALS.bind_group(device, layout, resources)
}

#[cfg(all(test, feature = "cook"))]
mod tests {
    use std::io::Write;

    use super::*;
    use crate::assets::pools::tests::{gpu_context, logged};
    use crate::cooked::{CookedCache, CookedMaterial};
    use crate::gpu::GpuContext;
    use crate::stats::GpuMemoryBudgets;
    use crate::stats::gpu_memory::tests::gpu_memory;

    /// A shape's first class has one slice and each later one twice the one
    /// before's, up to `SLICES_PER_CLASS`; another shape opens classes of its
    /// own between them; and a Channel holding `CLASSES_PER_CHANNEL` classes
    /// refuses a Texture only when its shape's newest class is full.
    #[test]
    fn a_shapes_classes_double_to_the_floors_slices_and_a_full_channel_refuses() {
        let shape = |width| TextureShape {
            width,
            height: 4,
            mip_level_count: 3,
            format: wgpu::TextureFormat::Bc7RgbaUnormSrgb,
        };
        let (wall, other) = (shape(4), shape(8));
        let mut table = ClassTable::new(CLASSES_PER_CHANNEL);
        let shapes = std::iter::repeat_n(wall, 7).chain([other, wall]);
        let placed: Vec<(u32, u32)> = shapes
            .map(|shape| table.place(shape).unwrap())
            .map(|placement| (placement.class, placement.slice))
            .collect();
        assert_eq!(
            placed,
            [
                (0, 0),
                (1, 0),
                (1, 1),
                (2, 0),
                (2, 1),
                (2, 2),
                (2, 3),
                (3, 0),
                (4, 0)
            ]
        );
        assert_eq!(table.slices(4), 8);
        for _ in 0..2000 {
            table.place(wall).unwrap();
        }
        let wall_slices: Vec<u32> = table
            .classes
            .iter()
            .filter(|class| class.shape == wall)
            .map(|class| class.slices)
            .collect();
        assert_eq!(wall_slices[..10], [1, 2, 4, 8, 16, 32, 64, 128, 256, 256]);
        assert!(wall_slices.iter().all(|&slices| slices <= SLICES_PER_CLASS));

        let mut width = 16;
        while table.classes.len() < CLASSES_PER_CHANNEL as usize {
            table.place(shape(width)).unwrap();
            width += 4;
        }
        assert_eq!(table.place(shape(width)), None);
        assert_eq!(table.place(other), None);
        assert!(table.place(wall).is_some());
        assert!(table.place(shape(16)).is_none());
    }

    /// A released slice 0 placed again reuses its class's array, so a class
    /// opened after it gets an array of its own shape, one array per class.
    #[test]
    fn a_released_slice_zero_placed_again_opens_no_array() {
        let Some(context) = gpu_context() else {
            return;
        };
        let shape = |width| TextureShape {
            width,
            height: 4,
            mip_level_count: 1,
            format: wgpu::TextureFormat::Bc7RgbaUnormSrgb,
        };
        let (first, second) = (shape(8), shape(4));
        let mut channel = ChannelTextures::new("test", &gpu_memory(&context), CLASSES_PER_CHANNEL);
        let placed = channel.place(&context.device, first, "Layer 0").unwrap();
        channel.table.release(placed);
        assert_eq!(
            channel.place(&context.device, first, "Layer 0"),
            Some(placed)
        );
        let opened = channel.place(&context.device, second, "Layer 0").unwrap();

        assert_eq!(opened.class, 1);
        assert_eq!((channel.textures.len(), channel.views.len()), (2, 2));
        let shapes: Vec<TextureShape> = channel
            .textures
            .iter()
            .map(|array| TextureShape {
                width: array.width(),
                height: array.height(),
                mip_level_count: array.mip_level_count(),
                format: array.format(),
            })
            .collect();
        assert_eq!(shapes, [first, second]);
    }

    /// A class whose array holds `WHOLE_VIEW_ARRAY_BYTES` or fewer is viewed
    /// whole from its opening; a larger one's view spans the slices placed in
    /// it, and only a placement that widens one or opens a class leaves the
    /// bind group to rebuild.
    #[test]
    fn a_large_classes_view_spans_only_the_slices_placed() {
        let Some(context) = gpu_context() else {
            return;
        };
        // 16 MiB a slice: the class of two slices is the last viewed whole.
        let shape = TextureShape {
            width: 4096,
            height: 4096,
            mip_level_count: 1,
            format: wgpu::TextureFormat::Bc7RgbaUnormSrgb,
        };
        let mut channel = ChannelTextures::new("test", &gpu_memory(&context), CLASSES_PER_CHANNEL);
        let place = |channel: &mut ChannelTextures| {
            let placement = channel.place(&context.device, shape, "Layer 0").unwrap();
            (placement, std::mem::take(&mut channel.views_changed))
        };
        let placed: Vec<(ClassAndSlice, bool)> = (0..4).map(|_| place(&mut channel)).collect();

        let array_slices: Vec<u32> = (channel.textures.iter())
            .map(|array| array.depth_or_array_layers())
            .collect();
        assert_eq!(array_slices, [1, 2, 4]);
        assert_eq!(channel.view_slices, [1, 2, 1]);
        let views_changed: Vec<bool> = placed.iter().map(|&(_, changed)| changed).collect();
        assert_eq!(views_changed, [true, true, false, true]);

        channel.table.release(placed[1].0);
        assert_eq!(place(&mut channel), (placed[1].0, false));
        assert_eq!(channel.view_slices, [1, 2, 1]);

        assert!(place(&mut channel).1);
        assert_eq!(channel.view_slices, [1, 2, 2]);
    }

    /// Two Materials sampling one Texture load it once, and a Material
    /// without that Channel samples Layer 0; each carries its normal scale.
    #[test]
    fn a_texture_two_materials_share_loads_once() {
        let context = match pollster::block_on(GpuContext::headless()) {
            Ok(context) => context,
            Err(error) if error.is::<wgpu::RequestAdapterError>() => {
                // Not `eprintln!`, which libtest captures from passing tests.
                writeln!(std::io::stderr(), "skipped: no GPU adapter: {error}").ok();
                return;
            }
            Err(error) => panic!("headless GPU context failed: {error:#}"),
        };
        let directory =
            std::env::temp_dir().join(format!("praxis-material-pool-{}", std::process::id()));
        let cache = CookedCache::new(&directory);
        // 4 × 4 BC4: one 8-byte block at each of its three mips.
        let occlusion = CookedTexture {
            format: wgpu::TextureFormat::Bc4RUnorm,
            width: 4,
            height: 4,
            first_level: 0,
            levels: vec![vec![255; 8]; 3],
        };
        cache
            .write(AssetId(10), "key", &occlusion.to_blob(1).unwrap())
            .unwrap();
        let shared = [None, None, None, Some(AssetId(10)), None];
        for (id, textures) in [(1, shared), (2, shared), (3, [None; 5])] {
            let material = CookedMaterial {
                base_color: [1.0; 4],
                metallic: 0.0,
                roughness: 1.0,
                emissive: [0.0; 3],
                normal_scale: 0.5,
                textures,
            };
            cache
                .write(AssetId(id), "key", &material.to_blob())
                .unwrap();
        }

        let mut staging = LoadStaging::new(context.device.clone());
        let memory = gpu_memory(&context);
        let texture_bytes = || {
            let bytes = memory.bytes_by_kind();
            bytes[GpuMemoryKind::TexturePool as usize]
                + bytes[GpuMemoryKind::ResidentTails as usize]
        };
        let mut pool = MaterialPool::new(
            &context.device,
            &memory,
            &mut staging,
            &PoolCapacities::checked_in(),
            false,
        );
        let neutral_bytes = texture_bytes();
        let occlusion_layers: Vec<u32> = (1..=3)
            .map(|id| {
                let handle = pool
                    .load(&context.device, &mut staging, &cache, AssetId(id))
                    .unwrap();
                pool.materials[handle.index() as usize].layers[3]
            })
            .collect();
        assert_eq!(texture_bytes() - neutral_bytes, 3 * 8);
        assert_eq!(
            occlusion_layers,
            [
                SLICES_PER_CLASS,
                SLICES_PER_CLASS,
                MaterialPool::DEFAULT_LAYER
            ]
        );
        assert!(
            pool.materials
                .iter()
                .all(|material| material.metallic_roughness[2] == 0.5)
        );
        std::fs::remove_dir_all(&directory).ok();
    }

    /// A freed Material's index takes the next Material inserted, in a new
    /// generation, which the freed Handle does not find; its Asset ID loads
    /// it again.
    #[test]
    fn a_freed_materials_index_takes_the_next_material_and_refuses_the_old_handle() {
        let Some(context) = gpu_context() else {
            return;
        };
        let directory =
            std::env::temp_dir().join(format!("praxis-material-free-{}", std::process::id()));
        let cache = CookedCache::new(&directory);
        let material = CookedMaterial {
            base_color: [1.0; 4],
            metallic: 0.0,
            roughness: 1.0,
            emissive: [0.0; 3],
            normal_scale: 1.0,
            textures: [None; 5],
        };
        cache.write(AssetId(1), "key", &material.to_blob()).unwrap();
        let mut staging = LoadStaging::new(context.device.clone());
        let mut pool = MaterialPool::new(
            &context.device,
            &gpu_memory(&context),
            &mut staging,
            &PoolCapacities::checked_in(),
            false,
        );
        let kept = pool
            .insert(&mut staging, bytemuck::Zeroable::zeroed())
            .unwrap();
        let freed = pool
            .load(&context.device, &mut staging, &cache, AssetId(1))
            .unwrap();

        pool.free(freed);
        assert!(pool.get(freed).is_none());
        assert!(pool.get(kept).is_some());
        assert_eq!(pool.generations().frees(), 1);
        let (_, log) = logged(|| pool.free(freed));
        assert!(log.contains("Material not freed"), "not logged: {log:?}");

        let mut replacement: MaterialData = bytemuck::Zeroable::zeroed();
        replacement.base_color = [0.5; 4];
        let inserted = pool.insert(&mut staging, replacement).unwrap();
        assert_eq!(inserted.index, freed.index);
        assert!(pool.get(freed).is_none());
        assert_eq!(
            pool.get(inserted).map(|data| data.base_color),
            Some([0.5; 4])
        );
        let reloaded = pool
            .load(&context.device, &mut staging, &cache, AssetId(1))
            .unwrap();
        assert!(reloaded != freed && reloaded != inserted);
        std::fs::remove_dir_all(&directory).ok();
    }

    /// A Material freed to make room gives back both slices of its Texture,
    /// whose Resident tail starts below its first mip, and the next Texture of
    /// that shape takes them; a Texture another loaded Material samples
    /// keeps its slices.
    #[test]
    fn a_freed_materials_texture_gives_its_slices_to_the_next_of_its_shape() {
        let Some(context) = gpu_context() else {
            return;
        };
        let directory =
            std::env::temp_dir().join(format!("praxis-material-slices-{}", std::process::id()));
        let cache = CookedCache::new(&directory);
        let format = wgpu::TextureFormat::Bc7RgbaUnormSrgb;
        let texture = CookedTexture {
            format,
            width: 512,
            height: 512,
            first_level: 0,
            levels: (0..10)
                .map(|level| vec![0; crate::cooked::level_bytes(format, 512, 512, level)])
                .collect(),
        };
        for id in [10, 11, 12] {
            cache
                .write(AssetId(id), "key", &texture.to_blob(1).unwrap())
                .unwrap();
        }
        for (id, texture_id) in [(1, 10), (2, 11), (3, 11), (4, 12)] {
            let material = CookedMaterial {
                base_color: [1.0; 4],
                metallic: 0.0,
                roughness: 1.0,
                emissive: [0.0; 3],
                normal_scale: 1.0,
                textures: [Some(AssetId(texture_id)), None, None, None, None],
            };
            cache
                .write(AssetId(id), "key", &material.to_blob())
                .unwrap();
        }
        let mut staging = LoadStaging::new(context.device.clone());
        let mut pool = MaterialPool::new(
            &context.device,
            &gpu_memory(&context),
            &mut staging,
            &PoolCapacities::checked_in(),
            false,
        );
        let mut load = |pool: &mut MaterialPool, id| {
            pool.load(&context.device, &mut staging, &cache, AssetId(id))
                .unwrap()
        };
        let placement = |pool: &MaterialPool, id| pool.loaded_textures[&AssetId(id)].placement;

        let first = load(&mut pool, 1);
        let first_placement = placement(&pool, 10);
        assert!(first_placement.chain.is_some());
        pool.remove_user(AssetId(1));
        assert!(pool.free_least_recently_used(&cache));
        assert!(pool.get(first).is_none());
        assert!(!pool.loaded_textures.contains_key(&AssetId(10)));
        assert_eq!(pool.take_frame_frees(), 2);

        let second = load(&mut pool, 2);
        assert_eq!(placement(&pool, 11), first_placement);
        assert_eq!(
            pool.get(second).map(|data| data.layers[0]),
            Some(first_placement.layer())
        );
        load(&mut pool, 3);
        pool.remove_user(AssetId(2));
        assert!(pool.free_least_recently_used(&cache));
        assert_eq!(pool.take_frame_frees(), 1);
        assert_eq!(placement(&pool, 11), first_placement);
        load(&mut pool, 4);
        assert_ne!(placement(&pool, 12), first_placement);
        assert!(
            !pool.free_least_recently_used(&cache),
            "no Material is unused"
        );
        std::fs::remove_dir_all(&directory).ok();
    }

    /// Reads every Texture as `texture`, its Resident tail alone, as the IO
    /// pool decodes a Chunk's.
    struct TailReader {
        texture: CookedTexture,
    }

    impl AssetReader for TailReader {
        fn material(&self, id: AssetId) -> anyhow::Result<CookedMaterial> {
            anyhow::bail!("no Material {id}")
        }
        fn texture(&self, _id: AssetId) -> anyhow::Result<CookedTexture> {
            Ok(self.texture.clone())
        }
        fn mesh(&self, id: AssetId) -> anyhow::Result<crate::cooked::CookedMesh> {
            anyhow::bail!("no Mesh {id}")
        }
        fn chunk(&self, id: AssetId) -> anyhow::Result<crate::cooked::CookedChunk> {
            anyhow::bail!("no Chunk {id}")
        }
    }

    /// In a Channel of seven Texture classes, the neutral Layer, three of
    /// 1,024² BC7 Resident tails, one of mip-1 chains and two of mip-0 chains
    /// fill it. A move to mip 0 then evicts the mip-0 chain of the coarsest
    /// need, the least recently needed of two, which moves to mip 1; the next,
    /// with no room for mip 1 left, falls back to its Resident tail; and a
    /// Texture holding its tail alone gives no room.
    #[test]
    fn a_full_channel_evicts_the_lowest_priority_finest_mip_and_keeps_tails() {
        let Some(context) = gpu_context() else {
            return;
        };
        let format = wgpu::TextureFormat::Bc7RgbaUnormSrgb;
        let level =
            |level: u32| vec![0; crate::cooked::level_bytes(format, 1024, 1024, level as usize)];
        let reader = TailReader {
            texture: CookedTexture {
                format,
                width: 1024,
                height: 1024,
                first_level: 2,
                levels: (2..11).map(level).collect(),
            },
        };
        assert_eq!(TextureShape::of(&reader.texture).resident_tail_level(), 2);
        let mut staging = LoadStaging::new(context.device.clone());
        let capacities = PoolCapacities {
            texture_classes_per_channel: 7,
            ..PoolCapacities::checked_in()
        };
        let device = &context.device;
        let memory = gpu_memory(&context);
        let mut pool = MaterialPool::new(device, &memory, &mut staging, &capacities, false);
        let [first, lowest, low, requester, next, last] = [10, 11, 12, 13, 14, 15].map(AssetId);
        for id in [first, lowest, low, requester, next, last] {
            let channel = MaterialChannel::Albedo;
            let loaded =
                pool.load_texture(device, &mut staging, &reader, channel, id, &mut |_, _| {
                    false
                });
            assert_ne!(loaded.unwrap(), MaterialPool::DEFAULT_LAYER);
        }
        let rank = |finest_mip_needed, last_used_plan| EvictionRank {
            finest_mip_needed,
            last_used_plan,
        };
        let mut ranks = HashMap::new();
        let mut stream = |pool: &mut MaterialPool,
                          id,
                          first_level: u32,
                          resident_level: u32,
                          ranks: &HashMap<AssetId, EvictionRank>| {
            let levels: Vec<Vec<u8>> = (first_level..resident_level).map(level).collect();
            let ranked = |id, _| ranks.get(&id).copied();
            pool.stream_mips(device, &mut staging, id, first_level, &levels, &ranked)
        };
        let placement = |pool: &MaterialPool, id| pool.loaded_textures[&id].placement;
        let resident = |pool: &MaterialPool, id| pool.loaded_textures[&id].resident_level;

        assert_eq!(stream(&mut pool, first, 1, 2, &ranks), StreamedMips::Moved);
        let free_mip_one = placement(&pool, first).chain;
        for (id, resident_level) in [(first, 1), (lowest, 2), (low, 2)] {
            assert_eq!(
                stream(&mut pool, id, 0, resident_level, &ranks),
                StreamedMips::Moved
            );
        }
        assert_eq!(pool.channels[0].views.len(), 7);
        let lowest_chain = placement(&pool, lowest).chain;

        ranks.extend([(first, rank(5, 7)), (lowest, rank(5, 3)), (low, rank(4, 1))]);
        assert_eq!(
            stream(&mut pool, requester, 0, 2, &ranks),
            StreamedMips::Moved
        );
        assert_eq!(placement(&pool, requester).chain, lowest_chain);
        assert_eq!(placement(&pool, lowest).chain, free_mip_one);
        assert_eq!(resident(&pool, lowest), 1);
        assert_eq!((resident(&pool, first), resident(&pool, low)), (0, 0));

        let low_placement = placement(&pool, low);
        ranks = HashMap::from([(low, rank(4, 1))]);
        assert_eq!(stream(&mut pool, next, 0, 2, &ranks), StreamedMips::Moved);
        assert_eq!(placement(&pool, next).chain, low_placement.chain);
        assert_eq!(
            placement(&pool, low),
            TexturePlacement {
                tail: low_placement.tail,
                chain: None
            }
        );
        assert_eq!(resident(&pool, low), 2);

        assert_eq!(stream(&mut pool, last, 0, 2, &ranks), StreamedMips::Refused);
        assert_eq!(placement(&pool, low).tail, low_placement.tail);
        assert_eq!(resident(&pool, last), 2);
        staging.submit(&context.queue);
    }

    /// A 2,048² BC7 Texture at mip 0, its tail from mip 3, in a Channel
    /// holding its capacity of three classes: with no room for mip 1, a need
    /// of mip 2 keeps its finest mip, as a fall back to its tail would lose
    /// mip 2, while a need of mip 3 gives it way; so a plan's move into its
    /// full class finds room only for a need of mip 3, and once.
    #[test]
    fn a_texture_gives_way_only_without_losing_a_mip_it_needs() {
        let Some(context) = gpu_context() else {
            return;
        };
        let format = wgpu::TextureFormat::Bc7RgbaUnormSrgb;
        let level =
            |level: u32| vec![0; crate::cooked::level_bytes(format, 2048, 2048, level as usize)];
        let reader = TailReader {
            texture: CookedTexture {
                format,
                width: 2048,
                height: 2048,
                first_level: 3,
                levels: (3..12).map(level).collect(),
            },
        };
        let shape = TextureShape::of(&reader.texture);
        assert_eq!(shape.resident_tail_level(), 3);
        let mut staging = LoadStaging::new(context.device.clone());
        let capacities = PoolCapacities {
            texture_classes_per_channel: 3,
            ..PoolCapacities::checked_in()
        };
        let device = &context.device;
        let memory = gpu_memory(&context);
        let mut pool = MaterialPool::new(device, &memory, &mut staging, &capacities, false);
        let (id, channel) = (AssetId(10), MaterialChannel::Albedo);
        pool.load_texture(device, &mut staging, &reader, channel, id, &mut |_, _| {
            false
        })
        .unwrap();
        let levels: Vec<Vec<u8>> = (0..3).map(level).collect();
        let none = |_, _| None;
        let moved = pool.stream_mips(device, &mut staging, id, 0, &levels, &none);
        assert_eq!(moved, StreamedMips::Moved);
        staging.submit(&context.queue);

        let needing = |finest_mip_needed| {
            move |_, _| {
                Some(EvictionRank {
                    finest_mip_needed,
                    last_used_plan: 0,
                })
            }
        };
        let loaded = &pool.loaded_textures[&id];
        assert_eq!(pool.evictable(id, loaded, &needing(2)), None);
        let mut room = MipRoom::default();
        room.clear(&pool);
        assert!(!room.take(&pool, id, 0, &needing(2)));
        room.clear(&pool);
        assert!(room.take(&pool, id, 0, &needing(3)));
        assert!(!room.take(&pool, id, 0, &needing(3)));
    }

    /// In a Channel of two Texture classes, the neutral Layer's and one more,
    /// a 2,048² BC7 Texture loading its mips from mip 1 keeps its tail, from
    /// mip 3, without its chain, and counts no refusal; a second Texture
    /// refused its tail, and the first refused a move to mip 1, each count
    /// one.
    #[test]
    fn a_texture_refused_its_tail_or_a_mip_move_is_counted() {
        let Some(context) = gpu_context() else {
            return;
        };
        let format = wgpu::TextureFormat::Bc7RgbaUnormSrgb;
        let level =
            |level: u32| vec![0; crate::cooked::level_bytes(format, 2048, 2048, level as usize)];
        let reader_from = |first_level: u32| TailReader {
            texture: CookedTexture {
                format,
                width: 2048,
                height: 2048,
                first_level,
                levels: (first_level..12).map(level).collect(),
            },
        };
        let mut staging = LoadStaging::new(context.device.clone());
        let capacities = PoolCapacities {
            texture_classes_per_channel: 2,
            ..PoolCapacities::checked_in()
        };
        let device = &context.device;
        let memory = gpu_memory(&context);
        let mut pool = MaterialPool::new(device, &memory, &mut staging, &capacities, false);
        let (chained, refused, channel) = (AssetId(10), AssetId(11), MaterialChannel::Albedo);

        let reader = reader_from(1);
        let loaded = pool.load_texture(
            device,
            &mut staging,
            &reader,
            channel,
            chained,
            &mut |_, _| false,
        );
        assert_ne!(loaded.unwrap(), MaterialPool::DEFAULT_LAYER);
        assert_eq!(pool.loaded_textures[&chained].resident_level, 3);
        assert_eq!(pool.take_texture_refusals(), 0);
        let reader = reader_from(3);
        let loaded = pool.load_texture(
            device,
            &mut staging,
            &reader,
            channel,
            refused,
            &mut |_, _| false,
        );
        assert_eq!(loaded.unwrap(), MaterialPool::DEFAULT_LAYER);
        assert_eq!(pool.take_texture_refusals(), 1);
        let levels: Vec<Vec<u8>> = (1..3).map(level).collect();
        let none = |_, _| None;
        let moved = pool.stream_mips(device, &mut staging, chained, 1, &levels, &none);
        assert_eq!(moved, StreamedMips::Refused);
        assert_eq!(pool.take_texture_refusals(), 1);
        staging.submit(&context.queue);
    }

    /// BC7 Textures held as their tails whose mips 1 and 2 are not whole
    /// blocks: a 2,052² one, its tail from mip 3, moves to mip 0 for a need
    /// of either and evicts back to its tail; a 4,100² one, its tail from mip
    /// 4, evicts from mip 0 to mip 3, then to its tail. No class opens that
    /// wgpu refuses.
    #[test]
    fn a_texture_moves_only_to_mips_of_whole_blocks() {
        let Some(context) = gpu_context() else {
            return;
        };
        let format = wgpu::TextureFormat::Bc7RgbaUnormSrgb;
        let zeroed_mip = |side: u32, level: u32| {
            vec![0; crate::cooked::level_bytes(format, side, side, level as usize)]
        };
        let mut staging = LoadStaging::new(context.device.clone());
        let device = &context.device;
        let memory = gpu_memory(&context);
        let capacities = PoolCapacities::checked_in();
        let mut pool = MaterialPool::new(device, &memory, &mut staging, &capacities, false);
        let (small, large) = (AssetId(10), AssetId(11));
        for (id, side, tail_level) in [(small, 2052_u32, 3), (large, 4100, 4)] {
            let mips = tail_level..side.ilog2() + 1;
            let reader = TailReader {
                texture: CookedTexture {
                    format,
                    width: side,
                    height: side,
                    first_level: tail_level,
                    levels: mips.map(|level| zeroed_mip(side, level)).collect(),
                },
            };
            let shape = TextureShape::of(&reader.texture);
            assert_eq!(shape.resident_tail_level(), tail_level);
            let channel = MaterialChannel::Albedo;
            pool.load_texture(device, &mut staging, &reader, channel, id, &mut |_, _| {
                false
            })
            .unwrap();
        }
        let none = |_, _| None;
        let resident = |pool: &MaterialPool, id| {
            let loaded = &pool.loaded_textures[&id];
            (loaded.resident_level, loaded.placement.chain.is_some())
        };

        let shape = pool.loaded_textures[&small].shape;
        for needed in [1, 2] {
            let first_level = shape.whole_block_level(needed);
            assert_eq!(first_level, 0);
            let levels: Vec<Vec<u8>> = (0..3).map(|level| zeroed_mip(2052, level)).collect();
            let moved = pool.stream_mips(device, &mut staging, small, 0, &levels, &none);
            assert_eq!(moved, StreamedMips::Moved);
            pool.evict_finest_mip(device, &mut staging, small);
            assert_eq!(resident(&pool, small), (3, false));
        }

        let levels: Vec<Vec<u8>> = (0..4).map(|level| zeroed_mip(4100, level)).collect();
        let moved = pool.stream_mips(device, &mut staging, large, 0, &levels, &none);
        assert_eq!(moved, StreamedMips::Moved);
        pool.evict_finest_mip(device, &mut staging, large);
        assert_eq!(resident(&pool, large), (3, true));
        pool.evict_finest_mip(device, &mut staging, large);
        assert_eq!(resident(&pool, large), (4, false));
        staging.submit(&context.queue);
    }

    /// Reads every Material as one of factors alone.
    struct FactorsReader;

    impl AssetReader for FactorsReader {
        fn material(&self, _id: AssetId) -> anyhow::Result<CookedMaterial> {
            Ok(CookedMaterial {
                base_color: [1.0; 4],
                metallic: 0.0,
                roughness: 1.0,
                emissive: [0.0; 3],
                normal_scale: 1.0,
                textures: [None; 5],
            })
        }
        fn texture(&self, id: AssetId) -> anyhow::Result<CookedTexture> {
            anyhow::bail!("no Texture {id}")
        }
        fn mesh(&self, id: AssetId) -> anyhow::Result<crate::cooked::CookedMesh> {
            anyhow::bail!("no Mesh {id}")
        }
        fn chunk(&self, id: AssetId) -> anyhow::Result<crate::cooked::CookedChunk> {
            anyhow::bail!("no Chunk {id}")
        }
    }

    /// With a Material table of 65 full of unused Materials, one frame loads
    /// 65 more, each freeing one, past the 64 entries a frame frees for
    /// other room, which those frees leave untouched.
    #[test]
    fn a_full_material_table_frees_an_unused_material_for_each_load_past_the_frames_frees() {
        let Some(context) = gpu_context() else {
            return;
        };
        let mut staging = LoadStaging::new(context.device.clone());
        let capacities = PoolCapacities {
            materials: 65,
            ..PoolCapacities::checked_in()
        };
        let memory = gpu_memory(&context);
        let mut pool =
            MaterialPool::new(&context.device, &memory, &mut staging, &capacities, false);
        let mut load = |pool: &mut MaterialPool, id: u128| {
            pool.load(&context.device, &mut staging, &FactorsReader, AssetId(id))
        };
        for id in 0..65 {
            load(&mut pool, id).unwrap();
            pool.remove_user(AssetId(id));
        }

        let (loaded, log) = logged(|| {
            (65..130)
                .map(|id| load(&mut pool, id).is_ok())
                .collect::<Vec<_>>()
        });
        assert!(loaded.iter().all(|&loaded| loaded), "{log}");
        pool.remove_user(AssetId(65));
        assert!(pool.free_least_recently_used(&FactorsReader));
        assert_eq!(pool.take_frame_frees(), 66);
        assert_eq!(ENTRIES_FREED_PER_FRAME, 64);
    }

    /// Budgets for four Materials make an SSBO of four; the next gets no
    /// Handle, so nothing draws with another Material in its place, and the
    /// refusal is logged.
    #[test]
    fn a_material_past_capacity_is_refused_and_logged() {
        let Some(context) = gpu_context() else {
            return;
        };
        let mut staging = LoadStaging::new(context.device.clone());
        let capacities = PoolCapacities::from_budgets(&GpuMemoryBudgets {
            texture_pool: 4 * crate::assets::pools::TEXTURE_POOL_BYTES_PER_MATERIAL,
            ..GpuMemoryBudgets::each(0)
        });
        let memory = gpu_memory(&context);
        let mut pool =
            MaterialPool::new(&context.device, &memory, &mut staging, &capacities, false);
        assert_eq!(
            memory.bytes_by_kind()[GpuMemoryKind::SceneAndPassBuffers as usize],
            (4 + 285) * std::mem::size_of::<MaterialData>() as u64
        );
        let material = MaterialData {
            base_color: [1.0; 4],
            metallic_roughness: [0.0, 1.0, 1.0, 0.0],
            emissive: [0.0, 0.0, 0.0, 1.0],
            layers: [MaterialPool::DEFAULT_LAYER; 4],
            extra: [MaterialPool::DEFAULT_LAYER, 0, 0, 0],
        };
        for index in 0..4 {
            let handle = pool.insert(&mut staging, material);
            assert!(handle.is_some_and(|handle| handle.index() == index));
        }
        let (handle, log) = logged(|| pool.insert(&mut staging, material));
        assert!(handle.is_none(), "a Material past capacity got a Handle");
        assert!(log.contains("WARN"), "not a warning: {log:?}");
        assert!(log.contains("Material refused"), "not logged: {log:?}");
        assert_eq!(pool.materials.len(), 4);
    }

    /// The checked-in table holds 285 Far proxies' Materials and 222 others
    /// at once, loaded in turn; one more of either is refused, logged and
    /// counted, also while the other count has an unused Material to free.
    #[test]
    fn far_proxies_materials_and_the_others_fill_their_own_counts() {
        let Some(context) = gpu_context() else {
            return;
        };
        let mut staging = LoadStaging::new(context.device.clone());
        let capacities = PoolCapacities::checked_in();
        let memory = gpu_memory(&context);
        let mut pool =
            MaterialPool::new(&context.device, &memory, &mut staging, &capacities, false);
        assert_eq!(
            memory.bytes_by_kind()[GpuMemoryKind::SceneAndPassBuffers as usize],
            (222 + 285) * std::mem::size_of::<MaterialData>() as u64
        );
        let device = &context.device;
        let mut load = |pool: &mut MaterialPool, id: u128, material_use: MaterialUse| {
            let id = AssetId(id);
            pool.load_making_room(
                device,
                &mut staging,
                &FactorsReader,
                id,
                material_use,
                &mut |_, _| false,
            )
        };
        for id in 0..285 {
            load(&mut pool, id, MaterialUse::FarProxy).unwrap();
            if id < 222 {
                load(&mut pool, 1000 + id, MaterialUse::Ordinary).unwrap();
            }
        }
        assert_eq!(pool.take_refusals(), 0);

        let (far_proxy, log) = logged(|| load(&mut pool, 285, MaterialUse::FarProxy));
        assert!(far_proxy.is_err(), "a 286th Far proxy's Material loaded");
        assert!(log.contains("capacity=285"), "not logged: {log:?}");
        assert_eq!(pool.take_refusals(), 1);
        let (other, log) = logged(|| load(&mut pool, 1222, MaterialUse::Ordinary));
        assert!(other.is_err(), "a 223rd other Material loaded");
        assert!(log.contains("capacity=222"), "not logged: {log:?}");
        assert_eq!(pool.take_refusals(), 1);

        pool.remove_user(AssetId(1000));
        let (far_proxy, _) = logged(|| load(&mut pool, 285, MaterialUse::FarProxy));
        assert!(far_proxy.is_err(), "it took another Material's entry");
        assert!(pool.is_loaded(AssetId(1000)));
        load(&mut pool, 1000, MaterialUse::Ordinary).unwrap();
        pool.remove_user(AssetId(0));
        let (other, _) = logged(|| load(&mut pool, 1222, MaterialUse::Ordinary));
        assert!(other.is_err(), "it took a Far proxy's Material's entry");
        assert!(pool.is_loaded(AssetId(0)));
        assert_eq!(pool.take_refusals(), 2);
    }

    /// A full count frees the least recently used unused Material of its
    /// own, and leaves an unused Material of the other count loaded.
    #[test]
    fn a_full_count_frees_an_unused_material_of_its_own() {
        let Some(context) = gpu_context() else {
            return;
        };
        let mut staging = LoadStaging::new(context.device.clone());
        let capacities = PoolCapacities {
            materials: 2,
            far_proxy_materials: 2,
            ..PoolCapacities::checked_in()
        };
        let memory = gpu_memory(&context);
        let mut pool =
            MaterialPool::new(&context.device, &memory, &mut staging, &capacities, false);
        let device = &context.device;
        let mut load = |pool: &mut MaterialPool, id: u128, material_use: MaterialUse| {
            let id = AssetId(id);
            pool.load_making_room(
                device,
                &mut staging,
                &FactorsReader,
                id,
                material_use,
                &mut |_, _| false,
            )
        };
        load(&mut pool, 1, MaterialUse::Ordinary).unwrap();
        pool.remove_user(AssetId(1));
        load(&mut pool, 2, MaterialUse::FarProxy).unwrap();
        load(&mut pool, 3, MaterialUse::FarProxy).unwrap();
        pool.remove_user(AssetId(3));

        load(&mut pool, 4, MaterialUse::FarProxy).unwrap();
        assert!(pool.is_loaded(AssetId(1)));
        assert!(pool.is_loaded(AssetId(2)));
        assert!(!pool.is_loaded(AssetId(3)));
        assert_eq!(pool.take_frame_frees(), 1);
    }
}
