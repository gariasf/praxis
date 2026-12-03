//! The Cooked cache as the runtime reads it (ADR 0018): Asset IDs, Blobs
//! named by the SHA-256 of their bytes, and a cook index from Asset ID to
//! Blob and Cook key, one file per Asset so concurrent cooks never lose an
//! entry.

use std::collections::BTreeSet;
use std::fmt;
use std::fs;
use std::ops::Range;
use std::path::PathBuf;
use std::sync::{Mutex, PoisonError};

use anyhow::Context;
use sha2::{Digest, Sha256};

use crate::stats::gpu_memory::RESIDENT_TAIL_LEVEL_BYTES;

pub use super::MaterialChannel;

/// Starts every Material Blob, followed by `MATERIAL_FORMAT_VERSION`.
pub(crate) const MATERIAL_MAGIC: [u8; 4] = *b"PXMA";
/// Bumped whenever the Material Blob layout, or how the cooker fills it,
/// changes: it stands in for the cooker version in the Cook key, and old
/// Blobs are refused.
pub(crate) const MATERIAL_FORMAT_VERSION: u32 = 2;
/// The KTX2 key of a Texture Blob's one key-value entry, whose value is
/// `TEXTURE_FORMAT_VERSION` as a little-endian u32. With its NUL it is 12
/// bytes, a multiple of the value's 4, as KTX 2.0 requires of a key whose
/// value starts with a multi-byte number [ref:ktx2-key-value-alignment].
pub(crate) const TEXTURE_VERSION_KEY: &str = "PXTXVERSION";
/// Bumped whenever the Texture Blob layout, or how the cooker fills it,
/// changes, like `MATERIAL_FORMAT_VERSION`.
pub(crate) const TEXTURE_FORMAT_VERSION: u32 = 2;
/// The largest side the cooker accepts; larger sources are refused rather
/// than resized (ADR 0018).
pub(crate) const MAX_TEXTURE_SIDE: u32 = 8192;
/// Starts every Mesh Blob, followed by `MESH_FORMAT_VERSION`.
pub(crate) const MESH_MAGIC: [u8; 4] = *b"PXME";
/// As `MATERIAL_FORMAT_VERSION`, for Mesh Blobs.
pub(crate) const MESH_FORMAT_VERSION: u32 = 8;
/// The most LODs a Mesh's LOD chain holds, LOD 0 among them.
pub(crate) const MESH_MAX_LODS: usize = 8;
/// The most vertices a Meshlet holds: a packed index carries the vertex
/// within its Meshlet in six bits (ADR 0019).
pub(crate) const MESHLET_MAX_VERTICES: usize = 64;
/// The most triangles a Meshlet holds: as many as a closed mesh of
/// `MESHLET_MAX_VERTICES` vertices has (2V − 4), so that on manifold
/// geometry the vertex limit binds first.
pub(crate) const MESHLET_MAX_TRIANGLES: usize = 124;
/// The smallest QTangent w, one Snorm16 step, so the w that carries the
/// bitangent sign never rounds to zero.
pub(crate) const QTANGENT_SMALLEST_W: f32 = 1.0 / i16::MAX as f32;
/// Starts every Chunk Blob, followed by `CHUNK_FORMAT_VERSION`.
pub(crate) const CHUNK_MAGIC: [u8; 4] = *b"PXCH";
/// As `MATERIAL_FORMAT_VERSION`, for Chunk Blobs.
pub(crate) const CHUNK_FORMAT_VERSION: u32 = 1;
/// A Chunk's edge (ADR 0018): 4 × 4 of ADR 0014's 64 m cells.
pub(crate) const CHUNK_EDGE_METRES: f64 = 256.0;

/// The World position of the origin of the Chunk at `coordinates`, x then z,
/// which its Placements' and lights' translations are taken from.
pub(crate) fn chunk_origin([x, z]: [i32; 2]) -> glam::DVec3 {
    glam::DVec3::new(f64::from(x), 0.0, f64::from(z)) * CHUNK_EDGE_METRES
}

/// The coordinates, x then z, of the Chunk that holds `pivot`.
#[cfg(feature = "cook")]
pub(crate) fn chunk_holding(pivot: glam::DVec3) -> [i32; 2] {
    [pivot.x, pivot.z].map(|metres| (metres / CHUNK_EDGE_METRES).floor() as i32)
}

/// What an Asset is. Its number, and a Texture's Channel, are part of every
/// Asset ID: never renumber.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum AssetKind {
    Mesh,
    Material,
    Texture(MaterialChannel),
    Chunk,
}

/// Where an Asset comes from.
#[derive(Copy, Clone, Debug)]
pub enum AssetSource<'a> {
    /// A manifest source file, by its GUID.
    File(u128),
    /// A procedural Reference scene, by its name.
    Scene(&'a str),
}

/// An Asset's name inside its source.
#[derive(Copy, Clone, Debug)]
pub enum AssetName<'a> {
    Name(&'a str),
    /// The glTF index, when the name is missing or not unique.
    Index(usize),
}

/// The stable name of an Asset.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Hash)]
pub struct AssetId(pub u128);

impl AssetId {
    /// The first 128 bits of SHA-256 over the source, the kind, the name
    /// and a Texture's Channel, in ADR 0018's order. Each part is tagged and each string length-prefixed, so no two
    /// inputs share an encoding.
    pub fn new(source: AssetSource, kind: AssetKind, name: AssetName) -> Self {
        let mut hasher = Sha256::new();
        match source {
            AssetSource::File(guid) => {
                hasher.update(b"G");
                hasher.update(guid.to_be_bytes());
            }
            AssetSource::Scene(scene) => {
                hasher.update(b"S");
                hash_str(&mut hasher, scene);
            }
        }
        match kind {
            AssetKind::Mesh => hasher.update([0]),
            AssetKind::Material => hasher.update([1]),
            AssetKind::Texture(_) => hasher.update([2]),
            AssetKind::Chunk => hasher.update([3]),
        }
        match name {
            AssetName::Name(name) => {
                hasher.update(b"N");
                hash_str(&mut hasher, name);
            }
            AssetName::Index(index) => {
                hasher.update(b"I");
                hasher.update((index as u64).to_le_bytes());
            }
        }
        if let AssetKind::Texture(channel) = kind {
            hasher.update([channel as u8]);
        }
        let digest = hasher.finalize();
        Self(u128::from_be_bytes(
            digest[..16].try_into().expect("SHA-256 is 32 bytes"),
        ))
    }
}

impl fmt::Display for AssetId {
    fn fmt(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        write!(formatter, "{:032x}", self.0)
    }
}

fn hash_str(hasher: &mut Sha256, text: &str) {
    hasher.update((text.len() as u64).to_le_bytes());
    hasher.update(text.as_bytes());
}

/// A Material Asset: PBR factors plus one Texture Asset ID per Channel,
/// indexed by `MaterialChannel`; a missing Channel resolves to Layer 0 at
/// load.
#[derive(Clone, Debug, PartialEq)]
pub struct CookedMaterial {
    pub base_color: [f32; 4],
    pub metallic: f32,
    pub roughness: f32,
    pub emissive: [f32; 3],
    /// Multiplies the normal Texture's x and y (glTF's `normalTexture.scale`);
    /// 1 for a Material without one.
    pub normal_scale: f32,
    pub textures: [Option<AssetId>; 5],
}

impl CookedMaterial {
    /// Ten little-endian f32 factors, then 16 bytes per Channel, all zero
    /// for none.
    const PAYLOAD_BYTES: usize = 10 * 4 + 5 * 16;

    #[cfg(feature = "cook")]
    pub(crate) fn to_blob(&self) -> Vec<u8> {
        let mut blob = Vec::with_capacity(8 + Self::PAYLOAD_BYTES);
        blob.extend(MATERIAL_MAGIC);
        blob.extend(MATERIAL_FORMAT_VERSION.to_le_bytes());
        let [red, green, blue, alpha] = self.base_color;
        let [emissive_red, emissive_green, emissive_blue] = self.emissive;
        for factor in [
            red,
            green,
            blue,
            alpha,
            self.metallic,
            self.roughness,
            emissive_red,
            emissive_green,
            emissive_blue,
            self.normal_scale,
        ] {
            blob.extend(factor.to_le_bytes());
        }
        for texture in self.textures {
            blob.extend(texture.map_or(0, |id| id.0).to_be_bytes());
        }
        blob
    }

    pub fn from_blob(blob: &[u8]) -> anyhow::Result<Self> {
        let payload = payload(blob, MATERIAL_MAGIC, MATERIAL_FORMAT_VERSION)?;
        anyhow::ensure!(
            payload.len() == Self::PAYLOAD_BYTES,
            "Material Blob is {} bytes, expected {}: re-cook with `praxis cook`",
            payload.len(),
            Self::PAYLOAD_BYTES
        );
        let (factor_bytes, texture_bytes) = payload.split_at(10 * 4);
        let factors: Vec<f32> = factor_bytes
            .as_chunks::<4>()
            .0
            .iter()
            .map(|bytes| f32::from_le_bytes(*bytes))
            .collect();
        let mut textures = [None; 5];
        for (texture, bytes) in textures.iter_mut().zip(texture_bytes.as_chunks::<16>().0) {
            let id = u128::from_be_bytes(*bytes);
            *texture = (id != 0).then_some(AssetId(id));
        }
        Ok(Self {
            base_color: factors[0..4].try_into().expect("4 factors"),
            metallic: factors[4],
            roughness: factors[5],
            emissive: factors[6..9].try_into().expect("3 factors"),
            normal_scale: factors[9],
            textures,
        })
    }
}

/// A Texture Asset: one BC format per Channel (ADR 0018), with its mip
/// chain from `first_level` on.
#[derive(Clone, Debug, PartialEq)]
pub struct CookedTexture {
    pub format: wgpu::TextureFormat,
    pub width: u32,
    pub height: u32,
    /// The finest mip `levels` holds: 0 for the whole chain, its Resident
    /// tail's first for one read tail first.
    pub first_level: u32,
    /// Each mip level's blocks from `first_level` to the chain's last, rows
    /// unpadded.
    pub levels: Vec<Vec<u8>>,
}

/// The first mip of the Resident tail of a `width` × `height` Texture of
/// `mip_level_count` mips in `format`: the first of
/// `RESIDENT_TAIL_LEVEL_BYTES` or less, or, when that mip is not whole
/// blocks, the `whole_block_level` that holds it.
pub(crate) fn resident_tail_level(
    format: wgpu::TextureFormat,
    width: u32,
    height: u32,
    mip_level_count: u32,
) -> u32 {
    let tail_level = (0..mip_level_count)
        .find(|&level| {
            level_bytes(format, width, height, level as usize) as u64 <= RESIDENT_TAIL_LEVEL_BYTES
        })
        .unwrap_or(0);
    whole_block_level(format, width, height, tail_level)
}

/// The coarsest mip at or finer than `level` of a `width` × `height`
/// Texture in `format` whose sides are whole blocks, the only mips a
/// Texture class can start with: mip 0 at worst, as the reader's side check
/// makes it whole blocks.
pub(crate) fn whole_block_level(
    format: wgpu::TextureFormat,
    width: u32,
    height: u32,
    level: u32,
) -> u32 {
    let (block_width, block_height) = format.block_dimensions();
    (0..=level)
        .rev()
        .find(|&level| {
            (width >> level).is_multiple_of(block_width)
                && (height >> level).is_multiple_of(block_height)
        })
        .unwrap_or(0)
}

/// The formats a Texture Blob holds, with their KTX2 names.
const TEXTURE_FORMATS: [(wgpu::TextureFormat, ktx2::Format); 3] = [
    (
        wgpu::TextureFormat::Bc7RgbaUnormSrgb,
        ktx2::Format::BC7_SRGB_BLOCK,
    ),
    (
        wgpu::TextureFormat::Bc5RgUnorm,
        ktx2::Format::BC5_UNORM_BLOCK,
    ),
    (
        wgpu::TextureFormat::Bc4RUnorm,
        ktx2::Format::BC4_UNORM_BLOCK,
    ),
];

/// The bytes of mip `level` of a `width` × `height` Texture in `format`.
pub(crate) fn level_bytes(
    format: wgpu::TextureFormat,
    width: u32,
    height: u32,
    level: usize,
) -> usize {
    let (block_width, block_height) = format.block_dimensions();
    let blocks_wide = (width >> level).max(1).div_ceil(block_width);
    let blocks_high = (height >> level).max(1).div_ceil(block_height);
    let block_bytes = format.block_copy_size(None).expect("a colour format");
    (blocks_wide * blocks_high * block_bytes) as usize
}

/// The sRGB EOTF, ≤ at the knee [ref:khronos-dfs-srgb-eotf].
pub(crate) fn srgb_to_linear(value: u8) -> f32 {
    let encoded = value as f32 / 255.0;
    if encoded <= 0.04045 {
        encoded / 12.92
    } else {
        ((encoded + 0.055) / 1.055).powf(2.4)
    }
}

impl CookedTexture {
    /// KTX2: the header, level index and data format descriptor through
    /// `ktx2`'s serialisers, then the key-value data, then each level
    /// zstd-compressed at `zstd_level`, smallest mip first, so the smallest
    /// mips are one contiguous byte range (ADR 0017). KTX2 orders level data
    /// this way [ref:ktx2-level-order], compresses each level on its own
    /// [ref:ktx2-supercompression-per-level] and needs no level alignment
    /// under supercompression [ref:ktx2-level-alignment]. The one key-value
    /// entry's key is sized so that its u32 value lands aligned
    /// [ref:ktx2-key-value-alignment].
    #[cfg(feature = "cook")]
    pub fn to_blob(&self, zstd_level: i32) -> anyhow::Result<Vec<u8>> {
        anyhow::ensure!(self.first_level == 0, "a Texture Blob holds every mip");
        let (_, format) = TEXTURE_FORMATS
            .into_iter()
            .find(|(format, _)| *format == self.format)
            .context("not a Texture Blob format")?;
        let (descriptor, type_size) =
            ktx2::dfd::Basic::from_format(format).expect("BC formats have a descriptor");
        let descriptor = ktx2::dfd::Block::Basic(descriptor).to_vec();
        // One entry: its length, the key, a NUL, the value, padded to 4.
        let mut key_value_entry = Vec::new();
        key_value_entry.extend((TEXTURE_VERSION_KEY.len() as u32 + 1 + 4).to_le_bytes());
        key_value_entry.extend(TEXTURE_VERSION_KEY.as_bytes());
        key_value_entry.push(0);
        key_value_entry.extend(TEXTURE_FORMAT_VERSION.to_le_bytes());
        key_value_entry.resize(key_value_entry.len().next_multiple_of(4), 0);

        let index_bytes = self.levels.len() * ktx2::LevelIndex::LENGTH;
        let descriptor_offset = ktx2::Header::LENGTH + index_bytes;
        let descriptor_bytes = 4 + descriptor.len();
        let key_value_offset = descriptor_offset + descriptor_bytes;
        let mut level_index = vec![[0; ktx2::LevelIndex::LENGTH]; self.levels.len()];
        let mut data = Vec::new();
        let data_offset = key_value_offset + key_value_entry.len();
        for (level, texels) in self.levels.iter().enumerate().rev() {
            let compressed = zstd::bulk::compress(texels, zstd_level)?;
            level_index[level] = ktx2::LevelIndex {
                byte_offset: (data_offset + data.len()) as u64,
                byte_length: compressed.len() as u64,
                uncompressed_byte_length: texels.len() as u64,
            }
            .as_bytes();
            data.extend(compressed);
        }
        let header = ktx2::Header {
            format: Some(format),
            type_size,
            pixel_width: self.width,
            pixel_height: self.height,
            pixel_depth: 0,
            layer_count: 0,
            face_count: 1,
            level_count: self.levels.len() as u32,
            supercompression_scheme: Some(ktx2::SupercompressionScheme::Zstandard),
            index: ktx2::Index {
                dfd_byte_offset: descriptor_offset as u32,
                dfd_byte_length: descriptor_bytes as u32,
                kvd_byte_offset: key_value_offset as u32,
                kvd_byte_length: key_value_entry.len() as u32,
                sgd_byte_offset: 0,
                sgd_byte_length: 0,
            },
        };
        let mut blob = header.as_bytes().to_vec();
        blob.extend(level_index.concat());
        blob.extend((descriptor_bytes as u32).to_le_bytes());
        blob.extend(descriptor);
        blob.extend(key_value_entry);
        blob.extend(data);
        Ok(blob)
    }

    /// Parses a Texture Blob back into its levels, refusing one from another
    /// format version, in another format or without its full mip chain.
    pub fn from_blob(blob: &[u8]) -> anyhow::Result<Self> {
        Self::decode(blob, |_, _, _, _| 0)
    }

    /// Parses a Texture Blob as `from_blob` does, decoding its Resident tail
    /// alone.
    pub fn resident_tail_from_blob(blob: &[u8]) -> anyhow::Result<Self> {
        Self::decode(blob, resident_tail_level)
    }

    /// Parses a Texture Blob as `from_blob` does, decoding its mips from the
    /// one `finest_level` picks from its side, its mip 0's larger dimension,
    /// or from its Resident tail's first where that is finer, each taken at
    /// its `whole_block_level`.
    pub fn down_to_from_blob(
        blob: &[u8],
        finest_level: impl FnOnce(u32) -> u32,
    ) -> anyhow::Result<Self> {
        Self::decode(blob, |format, width, height, mip_level_count| {
            let tail_level = resident_tail_level(format, width, height, mip_level_count);
            let level = finest_level(width.max(height)).min(tail_level);
            whole_block_level(format, width, height, level)
        })
    }

    /// Mips `levels` of a Texture Blob, each mip's blocks, parsed as
    /// `from_blob` does.
    pub fn mips_from_blob(blob: &[u8], levels: Range<u32>) -> anyhow::Result<Vec<Vec<u8>>> {
        let end = levels.end;
        let mut texture = Self::decode(blob, |_, _, _, _| levels.start)?;
        texture
            .levels
            .truncate((end - texture.first_level) as usize);
        Ok(texture.levels)
    }

    /// The coarsest mip, the mean of the Texture's texels where its sides are
    /// powers of two: a colour Channel's in linear light, a two-channel one's
    /// red and green with blue 0, each half of its BC5 block a BC4 block
    /// [ref:khronos-dfs-bc4]; none for an occlusion Texture's.
    pub fn coarsest_texel(&self) -> Option<glam::Vec3> {
        let level = self.levels.last()?;
        match self.format {
            wgpu::TextureFormat::Bc7RgbaUnormSrgb => {
                let [red, green, blue, _] = super::bc7::first_texel(*level.first_chunk()?);
                Some(glam::Vec3::from([red, green, blue].map(srgb_to_linear)))
            }
            wgpu::TextureFormat::Bc5RgUnorm => {
                let block: &[u8; 16] = level.first_chunk()?;
                let [red, green] = [block.first_chunk()?, block.last_chunk()?]
                    .map(|half| super::bc4::first_texel(*half));
                Some(glam::vec3(red, green, 0.0))
            }
            _ => None,
        }
    }

    /// Parses a Texture Blob, decoding its mips from the one `first_level`
    /// picks from its format, width, height and mip count.
    fn decode(
        blob: &[u8],
        first_level: impl FnOnce(wgpu::TextureFormat, u32, u32, u32) -> u32,
    ) -> anyhow::Result<Self> {
        let reader = ktx2::Reader::new(blob).map_err(|error| {
            anyhow::anyhow!("Texture Blob is not KTX2 ({error}): re-cook with `praxis cook`")
        })?;
        let version = reader
            .key_value_data()
            .find(|(key, _)| *key == TEXTURE_VERSION_KEY)
            .and_then(|(_, value)| value.try_into().ok())
            .map(u32::from_le_bytes);
        anyhow::ensure!(
            version == Some(TEXTURE_FORMAT_VERSION),
            "Texture Blob is not version {TEXTURE_FORMAT_VERSION}: re-cook with `praxis cook`"
        );
        let header = reader.header();
        anyhow::ensure!(
            header.supercompression_scheme == Some(ktx2::SupercompressionScheme::Zstandard),
            "Texture Blob levels are not zstd-compressed"
        );
        let (format, _) = TEXTURE_FORMATS
            .into_iter()
            .find(|(_, format)| Some(*format) == header.format)
            .with_context(|| {
                format!(
                    "Texture Blob format {:?} is not a Texture format",
                    header.format
                )
            })?;
        // As the cooker writes them, so that every Texture a Blob holds is
        // one wgpu creates.
        let (width, height) = (header.pixel_width, header.pixel_height);
        anyhow::ensure!(
            height > 0
                && width.is_multiple_of(4)
                && height.is_multiple_of(4)
                && width.max(height) <= MAX_TEXTURE_SIDE,
            "Texture Blob is {width}x{height}: re-cook with `praxis cook`"
        );
        let mips = width.max(height).ilog2() + 1;
        anyhow::ensure!(
            header.level_count == mips,
            "Texture Blob has {} mips, expected {mips}",
            header.level_count
        );
        let first_level = first_level(format, width, height, mips).min(mips);
        let levels = reader
            .levels()
            .enumerate()
            .skip(first_level as usize)
            .map(|(level, data)| {
                let expected = level_bytes(format, width, height, level);
                let texels = zstd::bulk::decompress(data.data, expected)
                    .with_context(|| format!("decompressing mip {level}"))?;
                anyhow::ensure!(
                    texels.len() == expected,
                    "mip {level} is {} bytes, expected {expected}",
                    texels.len()
                );
                Ok(texels)
            })
            .collect::<anyhow::Result<_>>()?;
        Ok(Self {
            format,
            width,
            height,
            first_level,
            levels,
        })
    }
}

/// A cooked vertex: 28 bytes (ADR 0018).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct CookedVertex {
    pub position: [f32; 3],
    pub uv: [f32; 2],
    /// The rotation from tangent space (tangent, bitangent, normal) to mesh
    /// space as a unit quaternion `xyzw` in Snorm16. Its w is never zero, and
    /// its sign is the bitangent sign.
    pub qtangent: [i16; 4],
}

const _: () = assert!(size_of::<CookedVertex>() == 28);

/// One Material's run of a Mesh's indices.
#[derive(Clone, Debug, PartialEq)]
pub struct CookedPrimitive {
    pub first_index: u32,
    pub index_count: u32,
    pub material: Option<AssetId>,
    /// UV units per mesh-space metre: the square root of its triangles'
    /// summed UV area over their summed mesh-space area, zero when either sum
    /// is, as without UVs; the inverse of [ref:unity-6000-uv-distribution-metric]
    /// as a length. Times a Texture's side and over the Instance's scale it
    /// is texels per metre, which mip priority reads (ADR 0017).
    pub texel_density: f32,
    /// Its radius, if it is a Thin Primitive: a vertex's position less its
    /// normal times this is on its centre line, or off it by what its ring's
    /// radius differs by on a tapered tube; a cap's normal is its ring's.
    pub thin_radius_metres: Option<f32>,
    /// Its triangles in index order, each in exactly one Meshlet.
    pub meshlets: Vec<CookedMeshlet>,
}

/// The next run of its Primitive's triangles, on at most
/// `MESHLET_MAX_VERTICES` vertices.
#[derive(Clone, Debug, PartialEq)]
pub struct CookedMeshlet {
    /// The Mesh vertices its triangles use: its vertex remap.
    pub vertices: Vec<u32>,
    /// Its triangles as indices into `vertices`.
    pub triangles: Vec<[u8; 3]>,
}

impl CookedMeshlet {
    /// The Meshlets of `triangles`, one per run of `triangle_counts`. Each
    /// numbers its vertices in order of first use, each triangle's corners
    /// taken lowest first, so that the numbering survives the index codec
    /// rotating a triangle.
    pub(crate) fn split(
        triangles: &[[u32; 3]],
        triangle_counts: impl IntoIterator<Item = usize>,
    ) -> anyhow::Result<Vec<Self>> {
        // Each vertex's index in the current Meshlet, or u8::MAX, from the
        // lowest vertex the triangles use to the highest.
        let mesh_vertices = triangles.as_flattened();
        let lowest = mesh_vertices.iter().copied().min().unwrap_or(0);
        let highest = mesh_vertices.iter().copied().max().unwrap_or(0);
        let mut index_in_meshlet = vec![u8::MAX; (highest - lowest) as usize + 1];
        let offset = |vertex: u32| (vertex - lowest) as usize;
        let mut rest = triangles;
        let mut meshlets = Vec::new();
        for triangle_count in triangle_counts {
            anyhow::ensure!(
                (1..=MESHLET_MAX_TRIANGLES).contains(&triangle_count),
                "Mesh Blob has a Meshlet of {triangle_count} triangles"
            );
            let (run, after) = rest
                .split_at_checked(triangle_count)
                .context("Mesh Blob has a Meshlet past its Primitive's triangles")?;
            rest = after;
            let mut vertices = Vec::new();
            for triangle in run {
                let mut corners = *triangle;
                corners.sort_unstable();
                for vertex in corners {
                    if index_in_meshlet[offset(vertex)] == u8::MAX {
                        anyhow::ensure!(
                            vertices.len() < MESHLET_MAX_VERTICES,
                            "Mesh Blob has a Meshlet of more than {MESHLET_MAX_VERTICES} vertices"
                        );
                        index_in_meshlet[offset(vertex)] = vertices.len() as u8;
                        vertices.push(vertex);
                    }
                }
            }
            let local_triangles = run
                .iter()
                .map(|triangle| triangle.map(|vertex| index_in_meshlet[offset(vertex)]))
                .collect();
            for &vertex in &vertices {
                index_in_meshlet[offset(vertex)] = u8::MAX;
            }
            meshlets.push(Self {
                vertices,
                triangles: local_triangles,
            });
        }
        anyhow::ensure!(
            rest.is_empty(),
            "Mesh Blob has a Primitive's triangle in no Meshlet"
        );
        Ok(meshlets)
    }
}

/// A Mesh Asset in mesh-local space: welded vertices, LOD 0's u32 indices
/// into them, the Primitives that split those indices by Material, and the
/// rest of its LOD chain.
#[derive(Clone, Debug, PartialEq)]
pub struct CookedMesh {
    pub vertices: Vec<CookedVertex>,
    pub indices: Vec<u32>,
    pub primitives: Vec<CookedPrimitive>,
    /// LOD 1 and up, each coarser than the one before.
    pub coarser_lods: Vec<CookedLod>,
    /// The box that holds every vertex: its lowest corner, then its highest.
    pub bounds: [[f32; 3]; 2],
}

/// One LOD of a Mesh past LOD 0: its own indices into the Mesh's vertices.
#[derive(Clone, Debug, PartialEq)]
pub struct CookedLod {
    /// Its LOD error: the simplifier's error from LOD 0 down to it, of
    /// position, normal and UV together.
    pub error_metres: f32,
    pub indices: Vec<u32>,
    /// The Mesh's Primitives in order, each with its run of `indices`, which
    /// is empty where the LOD keeps no triangle of it, and LOD 0's Material,
    /// texel density and Thin Primitive radius.
    pub primitives: Vec<CookedPrimitive>,
}

/// The vertices in each block of meshopt's vertex codec, for a vertex of
/// 28 bytes: 8192 bytes over its size, rounded down to a multiple of 16 and
/// capped at 256 [ref:meshoptimizer-1.3-vertex-block].
const VERTEX_CODEC_BLOCK_VERTICES: usize = 256;

impl CookedMesh {
    /// The zstd level the cooker compresses at; part of the Cook key.
    #[cfg(feature = "cook")]
    pub(crate) const ZSTD_LEVEL: i32 = 19;

    /// Each LOD's error, indices and Primitives, LOD 0 first.
    pub fn lods(&self) -> impl Iterator<Item = (f32, &[u32], &[CookedPrimitive])> {
        let coarser = self
            .coarser_lods
            .iter()
            .map(|lod| (lod.error_metres, &lod.indices[..], &lod.primitives[..]));
        std::iter::once((0.0, &self.indices[..], &self.primitives[..])).chain(coarser)
    }

    /// After the magic and version, one zstd frame holding the vertex,
    /// Primitive and LOD counts as little-endian u32s, the bounds as six
    /// little-endian f32s, each Primitive's Material Asset ID (zero for
    /// none), texel density and Thin Primitive radius (zero for none) as
    /// little-endian f32s, then per LOD, LOD 0
    /// first, its error as a little-endian f32, its index count and each
    /// Primitive's first index, index count and Meshlet count, then a byte
    /// per Meshlet, its triangle count, the byte length of the encoded
    /// vertices, then meshopt's encoded vertices and every LOD's indices as
    /// one encoded stream. Each Meshlet's vertices and triangles are its run
    /// of the indices, rebuilt on reading.
    #[cfg(feature = "cook")]
    pub(crate) fn to_blob(&self) -> anyhow::Result<Vec<u8>> {
        let vertices = meshopt::encode_vertex_buffer(&self.vertices)?;
        let every_index: Vec<u32> = self
            .lods()
            .flat_map(|(_, indices, _)| indices)
            .copied()
            .collect();
        let indices = meshopt::encode_index_buffer(&every_index, self.vertices.len())?;
        let mut payload = Vec::new();
        for count in [
            self.vertices.len(),
            self.primitives.len(),
            self.lods().count(),
        ] {
            payload.extend((count as u32).to_le_bytes());
        }
        for coordinate in self.bounds.as_flattened() {
            payload.extend(coordinate.to_le_bytes());
        }
        for primitive in &self.primitives {
            payload.extend(primitive.material.map_or(0, |id| id.0).to_be_bytes());
            payload.extend(primitive.texel_density.to_le_bytes());
            payload.extend(primitive.thin_radius_metres.unwrap_or(0.0).to_le_bytes());
        }
        for (error_metres, indices, primitives) in self.lods() {
            anyhow::ensure!(
                primitives.len() == self.primitives.len(),
                "a LOD of {} Primitives in a Mesh of {}",
                primitives.len(),
                self.primitives.len()
            );
            payload.extend(error_metres.to_le_bytes());
            payload.extend((indices.len() as u32).to_le_bytes());
            for primitive in primitives {
                payload.extend(primitive.first_index.to_le_bytes());
                payload.extend(primitive.index_count.to_le_bytes());
                payload.extend((primitive.meshlets.len() as u32).to_le_bytes());
            }
        }
        for meshlet in self
            .lods()
            .flat_map(|(_, _, primitives)| primitives)
            .flat_map(|primitive| &primitive.meshlets)
        {
            payload.push(u8::try_from(meshlet.triangles.len())?);
        }
        payload.extend((vertices.len() as u32).to_le_bytes());
        payload.extend(vertices);
        payload.extend(indices);
        let mut blob = Vec::from(MESH_MAGIC);
        blob.extend(MESH_FORMAT_VERSION.to_le_bytes());
        blob.extend(zstd::bulk::compress(&payload, Self::ZSTD_LEVEL)?);
        Ok(blob)
    }

    pub fn from_blob(blob: &[u8]) -> anyhow::Result<Self> {
        let payload = zstd::decode_all(payload(blob, MESH_MAGIC, MESH_FORMAT_VERSION)?)?;
        let mut rest = payload.as_slice();
        let rest = &mut rest;
        let vertex_count = take_u32(rest)? as usize;
        let primitive_count = take_u32(rest)?;
        let lod_count = take_u32(rest)? as usize;
        anyhow::ensure!(
            (1..=MESH_MAX_LODS).contains(&lod_count),
            "Mesh Blob has {lod_count} LODs"
        );
        let mut bounds = [[0.0; 3]; 2];
        for coordinate in bounds.as_flattened_mut() {
            *coordinate = f32::from_bits(take_u32(rest)?);
        }
        let mut materials = Vec::new();
        for _ in 0..primitive_count {
            let material = u128::from_be_bytes(take(rest, 16)?.try_into().expect("16 bytes"));
            let texel_density = f32::from_bits(take_u32(rest)?);
            let thin_radius_metres = f32::from_bits(take_u32(rest)?);
            anyhow::ensure!(
                thin_radius_metres.is_finite() && thin_radius_metres >= 0.0,
                "Mesh Blob has a Thin Primitive of radius {thin_radius_metres} m"
            );
            materials.push((
                (material != 0).then_some(AssetId(material)),
                texel_density,
                (thin_radius_metres != 0.0).then_some(thin_radius_metres),
            ));
        }
        let mut lods = Vec::new();
        let mut meshlet_counts = Vec::new();
        let mut finer_error_metres = 0.0;
        for _ in 0..lod_count {
            let error_metres = f32::from_bits(take_u32(rest)?);
            anyhow::ensure!(
                error_metres.is_finite() && error_metres >= finer_error_metres,
                "Mesh Blob has a LOD error of {error_metres} m after {finer_error_metres} m"
            );
            finer_error_metres = error_metres;
            let index_count = take_u32(rest)? as usize;
            // meshopt's index decoder writes whole triangles and checks neither.
            anyhow::ensure!(
                index_count.is_multiple_of(3),
                "Mesh Blob's index count is not whole triangles"
            );
            let mut primitives = Vec::new();
            for &(material, texel_density, thin_radius_metres) in &materials {
                let first_index = take_u32(rest)?;
                let primitive_index_count = take_u32(rest)?;
                anyhow::ensure!(
                    first_index as usize + primitive_index_count as usize <= index_count,
                    "Mesh Blob has a Primitive past its indices"
                );
                meshlet_counts.push(take_u32(rest)? as usize);
                primitives.push(CookedPrimitive {
                    first_index,
                    index_count: primitive_index_count,
                    material,
                    texel_density,
                    thin_radius_metres,
                    meshlets: Vec::new(),
                });
            }
            lods.push((
                index_count,
                CookedLod {
                    error_metres,
                    indices: Vec::new(),
                    primitives,
                },
            ));
        }
        // Each Primitive's Meshlets' triangle counts, LOD by LOD.
        let meshlet_triangle_counts: Vec<&[u8]> = meshlet_counts
            .into_iter()
            .map(|meshlet_count| take(rest, meshlet_count))
            .collect::<anyhow::Result<_>>()?;
        let vertex_bytes = take_u32(rest)? as usize;
        let encoded_vertices = take(rest, vertex_bytes)?;
        // meshopt's decoder allocates every vertex before it reads a byte,
        // and its codec spends at least a control byte per 4 bytes of vertex
        // on each block of vertices [ref:meshoptimizer-1.3-vertex-block],
        // so a count past that is corrupt and must not size an allocation:
        // at most 1,024 decoded bytes per encoded byte, not 112 GiB.
        anyhow::ensure!(
            vertex_count.div_ceil(VERTEX_CODEC_BLOCK_VERTICES) * (size_of::<CookedVertex>() / 4)
                <= encoded_vertices.len(),
            "Mesh Blob has more vertices than its encoded bytes hold"
        );
        let vertices = meshopt::decode_vertex_buffer(encoded_vertices, vertex_count)?;
        let index_count: usize = lods.iter().map(|(index_count, _)| index_count).sum();
        // The index codec spends at least a byte per triangle, so a count
        // past that is corrupt and must not size an allocation.
        anyhow::ensure!(
            index_count / 3 <= rest.len(),
            "Mesh Blob has more indices than its encoded bytes hold"
        );
        let mut every_index: Vec<u32> = meshopt::decode_index_buffer(rest, index_count)?;
        // meshopt's decoder may turn corrupt input into any index.
        anyhow::ensure!(
            every_index
                .iter()
                .all(|&index| (index as usize) < vertex_count),
            "Mesh Blob has an index past its vertices"
        );
        // Coarsest first, which leaves LOD 0's indices in the decoded Vec.
        for (index_count, lod) in lods.iter_mut().skip(1).rev() {
            lod.indices = every_index.split_off(every_index.len() - *index_count);
        }
        lods[0].1.indices = every_index;
        let mut meshlet_triangle_counts = meshlet_triangle_counts.into_iter();
        let mut chain = Vec::new();
        for (_, mut lod) in lods {
            for (primitive, triangle_counts) in
                lod.primitives.iter_mut().zip(&mut meshlet_triangle_counts)
            {
                let first_index = primitive.first_index as usize;
                let (triangles, partial) =
                    lod.indices[first_index..][..primitive.index_count as usize].as_chunks::<3>();
                anyhow::ensure!(
                    partial.is_empty(),
                    "Mesh Blob has a Primitive of partial triangles"
                );
                primitive.meshlets = CookedMeshlet::split(
                    triangles,
                    triangle_counts.iter().map(|&count| count as usize),
                )?;
            }
            chain.push(lod);
        }
        let CookedLod {
            indices,
            primitives,
            ..
        } = chain.remove(0);
        Ok(Self {
            vertices,
            indices,
            primitives,
            coarser_lods: chain,
            bounds,
        })
    }
}

/// One Mesh Asset placed in a Chunk: an f64 translation from the Chunk's
/// origin, and f32 rotation and scale (ADR 0018).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CookedPlacement {
    pub mesh: AssetId,
    /// The Material that overrides every Primitive's, if any.
    pub material: Option<AssetId>,
    pub translation: glam::DVec3,
    pub rotation: glam::Quat,
    pub scale: glam::Vec3,
}

/// A point light in a Chunk: an f64 translation from the Chunk's origin,
/// and its colour, intensity in candela and range in metres (ADR 0023).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CookedLight {
    pub translation: glam::DVec3,
    pub color: glam::Vec3,
    pub intensity: f32,
    pub range: f32,
}

/// A Chunk Asset: the Placements and point lights whose pivots it holds,
/// and the box that holds its Placements' Meshes.
#[derive(Clone, Debug, PartialEq)]
pub struct CookedChunk {
    pub placements: Vec<CookedPlacement>,
    pub lights: Vec<CookedLight>,
    /// From the Chunk's origin, its lowest corner, then its highest; lowest
    /// above highest when it holds no Placement.
    pub bounds: [glam::DVec3; 2],
}

impl CookedChunk {
    const HEADER_BYTES: usize = 2 * 4 + 6 * 8;
    const PLACEMENT_BYTES: usize = 2 * 16 + 3 * 8 + 7 * 4;
    const LIGHT_BYTES: usize = 3 * 8 + 5 * 4;

    /// The zstd level the cooker compresses at; part of the Cook key.
    #[cfg(feature = "cook")]
    pub(crate) const ZSTD_LEVEL: i32 = 9;

    /// The Placement and light counts as u32s and the bounds as six f64s,
    /// then the Placements a field at a time: Mesh Asset IDs, Material Asset
    /// IDs (zero for none), translations' x, y and z as f64s, rotations' x,
    /// y, z and w and scales' x, y and z as f32s; then the lights a field at
    /// a time: translations' x, y and z as f64s, colours' red, green and
    /// blue, intensities and ranges as f32s. Numbers are little-endian and
    /// Asset IDs big-endian, as in a Material Blob.
    #[cfg(feature = "cook")]
    pub(crate) fn payload(&self) -> Vec<u8> {
        let mut payload = Vec::with_capacity(
            Self::HEADER_BYTES
                + self.placements.len() * Self::PLACEMENT_BYTES
                + self.lights.len() * Self::LIGHT_BYTES,
        );
        for count in [self.placements.len(), self.lights.len()] {
            payload.extend((count as u32).to_le_bytes());
        }
        for coordinate in self.bounds.iter().flat_map(|corner| corner.to_array()) {
            payload.extend(coordinate.to_le_bytes());
        }
        let placements = &self.placements;
        for placement in placements {
            payload.extend(placement.mesh.0.to_be_bytes());
        }
        for placement in placements {
            payload.extend(placement.material.map_or(0, |id| id.0).to_be_bytes());
        }
        for axis in 0..3 {
            for placement in placements {
                payload.extend(placement.translation[axis].to_le_bytes());
            }
        }
        for component in 0..4 {
            for placement in placements {
                payload.extend(placement.rotation.to_array()[component].to_le_bytes());
            }
        }
        for axis in 0..3 {
            for placement in placements {
                payload.extend(placement.scale[axis].to_le_bytes());
            }
        }
        for axis in 0..3 {
            for light in &self.lights {
                payload.extend(light.translation[axis].to_le_bytes());
            }
        }
        let light_values: Vec<[f32; 5]> = self
            .lights
            .iter()
            .map(|light| {
                let [red, green, blue] = light.color.to_array();
                [red, green, blue, light.intensity, light.range]
            })
            .collect();
        for field in 0..5 {
            for values in &light_values {
                payload.extend(values[field].to_le_bytes());
            }
        }
        payload
    }

    /// The magic, the format version, then `payload` as one zstd frame.
    #[cfg(feature = "cook")]
    pub(crate) fn to_blob(&self) -> anyhow::Result<Vec<u8>> {
        let mut blob = Vec::from(CHUNK_MAGIC);
        blob.extend(CHUNK_FORMAT_VERSION.to_le_bytes());
        blob.extend(zstd::bulk::compress(&self.payload(), Self::ZSTD_LEVEL)?);
        Ok(blob)
    }

    pub fn from_blob(blob: &[u8]) -> anyhow::Result<Self> {
        let payload = zstd::decode_all(payload(blob, CHUNK_MAGIC, CHUNK_FORMAT_VERSION)?)?;
        let (header, mut rest) = payload
            .split_at_checked(Self::HEADER_BYTES)
            .context("Chunk Blob is truncated")?;
        let (counts, bounds) = header.split_at(2 * 4);
        let [placement_count, light_count] = little_endian_u32s(counts).map(|count| count as usize);
        anyhow::ensure!(
            rest.len() == placement_count * Self::PLACEMENT_BYTES + light_count * Self::LIGHT_BYTES,
            "Chunk Blob's {} bytes after its header do not hold its {placement_count} Placements and {light_count} lights",
            rest.len()
        );
        let bounds = little_endian_f64s(bounds);
        let mut column = |value_bytes: usize, count: usize| {
            let (column, after) = rest.split_at(value_bytes * count);
            rest = after;
            column
        };
        let asset_ids = |column: &[u8]| -> Vec<u128> {
            let (ids, _) = column.as_chunks::<16>();
            ids.iter().map(|id| u128::from_be_bytes(*id)).collect()
        };
        let meshes = asset_ids(column(16, placement_count));
        let materials = asset_ids(column(16, placement_count));
        let translations: [_; 3] =
            std::array::from_fn(|_| little_endian_f64s(column(8, placement_count)));
        let rotations: [_; 4] =
            std::array::from_fn(|_| little_endian_f32s(column(4, placement_count)));
        let scales: [_; 3] =
            std::array::from_fn(|_| little_endian_f32s(column(4, placement_count)));
        let placements = (0..placement_count)
            .map(|index| CookedPlacement {
                mesh: AssetId(meshes[index]),
                material: (materials[index] != 0).then_some(AssetId(materials[index])),
                translation: glam::DVec3::from_array(
                    translations.each_ref().map(|axis| axis[index]),
                ),
                rotation: glam::Quat::from_array(
                    rotations.each_ref().map(|component| component[index]),
                ),
                scale: glam::Vec3::from_array(scales.each_ref().map(|axis| axis[index])),
            })
            .collect();
        let light_translations: [_; 3] =
            std::array::from_fn(|_| little_endian_f64s(column(8, light_count)));
        let [red, green, blue, intensities, ranges]: [_; 5] =
            std::array::from_fn(|_| little_endian_f32s(column(4, light_count)));
        let lights = (0..light_count)
            .map(|index| CookedLight {
                translation: glam::DVec3::from_array(
                    light_translations.each_ref().map(|axis| axis[index]),
                ),
                color: glam::Vec3::new(red[index], green[index], blue[index]),
                intensity: intensities[index],
                range: ranges[index],
            })
            .collect();
        Ok(Self {
            placements,
            lights,
            bounds: [
                glam::DVec3::from_slice(&bounds[..3]),
                glam::DVec3::from_slice(&bounds[3..]),
            ],
        })
    }
}

fn little_endian_u32s<const COUNT: usize>(bytes: &[u8]) -> [u32; COUNT] {
    let (words, _) = bytes.as_chunks::<4>();
    std::array::from_fn(|index| u32::from_le_bytes(words[index]))
}

fn little_endian_f32s(bytes: &[u8]) -> Vec<f32> {
    let (words, _) = bytes.as_chunks::<4>();
    words.iter().map(|word| f32::from_le_bytes(*word)).collect()
}

fn little_endian_f64s(bytes: &[u8]) -> Vec<f64> {
    let (words, _) = bytes.as_chunks::<8>();
    words.iter().map(|word| f64::from_le_bytes(*word)).collect()
}

/// The first `length` bytes of `rest`, which then starts after them.
fn take<'a>(rest: &mut &'a [u8], length: usize) -> anyhow::Result<&'a [u8]> {
    let (taken, after) = rest
        .split_at_checked(length)
        .context("Mesh Blob is truncated")?;
    *rest = after;
    Ok(taken)
}

fn take_u32(rest: &mut &[u8]) -> anyhow::Result<u32> {
    Ok(u32::from_le_bytes(
        take(rest, 4)?.try_into().expect("4 bytes"),
    ))
}

/// `blob` after its magic and format version, or a refusal asking for a
/// re-cook when either does not match: there is no migration code.
fn payload(blob: &[u8], magic: [u8; 4], version: u32) -> anyhow::Result<&[u8]> {
    let found_magic = blob.get(..4);
    let found_version = blob
        .get(4..8)
        .map(|bytes| u32::from_le_bytes(bytes.try_into().expect("4 bytes")));
    anyhow::ensure!(
        found_magic == Some(&magic[..]) && found_version == Some(version),
        "Blob is not a {} version {version} Blob: re-cook with `praxis cook`",
        String::from_utf8_lossy(&magic)
    );
    Ok(&blob[8..])
}

/// The Cooked cache a launch loads from, relative to the working directory.
pub const COOKED_CACHE_DIRECTORY: &str = "cooked";

/// The Cooked cache in a directory: `blobs/<SHA-256 of the Blob>` and
/// `index/<Asset ID>`, which holds the Blob's hash and the Cook key.
pub struct CookedCache {
    root: PathBuf,
    /// The hash of each Blob `read` returned, for `content_hash`.
    blobs_read: Mutex<BTreeSet<String>>,
}

/// One cook index entry, as lowercase hex.
pub(crate) struct IndexEntry {
    pub blob: String,
    // Read by the cooker only.
    #[cfg_attr(not(feature = "cook"), allow(dead_code))]
    pub cook_key: String,
}

impl CookedCache {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self {
            root: root.into(),
            blobs_read: Mutex::default(),
        }
    }

    /// SHA-256 over the hashes of the Blobs read so far, sorted and one per
    /// line: what a scene loaded, whatever order it loaded it in.
    pub fn content_hash(&self) -> String {
        let blobs_read = self
            .blobs_read
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let mut hasher = Sha256::new();
        for blob in blobs_read.iter() {
            hasher.update(blob.as_bytes());
            hasher.update(b"\n");
        }
        hex(&hasher.finalize())
    }

    fn blob_path(&self, blob: &str) -> PathBuf {
        self.root.join("blobs").join(blob)
    }

    fn index_path(&self, id: AssetId) -> PathBuf {
        self.root.join("index").join(id.to_string())
    }

    /// The index entry for `id` whose Blob is present, if any.
    pub(crate) fn entry(&self, id: AssetId) -> Option<IndexEntry> {
        let text = fs::read_to_string(self.index_path(id)).ok()?;
        let (blob, cook_key) = text.trim_end().split_once(' ')?;
        self.blob_path(blob).exists().then(|| IndexEntry {
            blob: blob.to_string(),
            cook_key: cook_key.to_string(),
        })
    }

    /// The Blob the index names for `id`.
    pub fn read(&self, id: AssetId) -> anyhow::Result<Vec<u8>> {
        let entry = self.entry(id).with_context(|| {
            format!(
                "Asset {id} is not in the Cooked cache at {}: run `praxis cook`",
                self.root.display()
            )
        })?;
        let path = self.blob_path(&entry.blob);
        let blob = fs::read(&path).with_context(|| format!("reading Blob {}", path.display()))?;
        self.blobs_read
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(entry.blob);
        Ok(blob)
    }

    pub fn material(&self, id: AssetId) -> anyhow::Result<CookedMaterial> {
        CookedMaterial::from_blob(&self.read(id)?).with_context(|| format!("reading Material {id}"))
    }

    pub fn texture(&self, id: AssetId) -> anyhow::Result<CookedTexture> {
        CookedTexture::from_blob(&self.read(id)?).with_context(|| format!("reading Texture {id}"))
    }

    pub fn mesh(&self, id: AssetId) -> anyhow::Result<CookedMesh> {
        CookedMesh::from_blob(&self.read(id)?).with_context(|| format!("reading Mesh {id}"))
    }

    pub fn chunk(&self, id: AssetId) -> anyhow::Result<CookedChunk> {
        CookedChunk::from_blob(&self.read(id)?).with_context(|| format!("reading Chunk {id}"))
    }

    /// Stores `blob` under its hash and points `id` at it with `cook_key`.
    /// Each file is written whole and renamed into place, so a reader or a
    /// concurrent cook sees the old file or the new one, never a torn one.
    #[cfg(feature = "cook")]
    pub(crate) fn write(&self, id: AssetId, cook_key: &str, blob: &[u8]) -> anyhow::Result<()> {
        let hash = hex(&Sha256::digest(blob));
        let blob_path = self.blob_path(&hash);
        if !blob_path.exists() {
            write_atomically(&blob_path, blob)?;
        }
        write_atomically(
            &self.index_path(id),
            format!("{hash} {cook_key}\n").as_bytes(),
        )
    }
}

pub(crate) fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

#[cfg(feature = "cook")]
fn write_atomically(path: &std::path::Path, bytes: &[u8]) -> anyhow::Result<()> {
    use std::sync::atomic::{AtomicU64, Ordering};
    // Unique per process and per write, so concurrent writers never share
    // a temporary file.
    static NEXT_TEMPORARY: AtomicU64 = AtomicU64::new(0);
    let directory = path.parent().expect("cache paths have a parent");
    fs::create_dir_all(directory).with_context(|| format!("creating {}", directory.display()))?;
    let temporary = directory.join(format!(
        ".{}-{}.tmp",
        std::process::id(),
        NEXT_TEMPORARY.fetch_add(1, Ordering::Relaxed)
    ));
    // Synced before the rename, so a crash cannot leave an empty file under
    // a name the next cook trusts.
    let mut file = fs::File::create(&temporary)
        .with_context(|| format!("creating {}", temporary.display()))?;
    std::io::Write::write_all(&mut file, bytes)
        .and_then(|()| file.sync_all())
        .with_context(|| format!("writing {}", temporary.display()))?;
    fs::rename(&temporary, path).with_context(|| format!("renaming into {}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An oracle independent of the code above: SHA-256 of the encoding
    /// `G`, 16 GUID bytes, kind 1, `N`, length 8 as u64 LE, `material`,
    /// computed with `shasum -a 256` and truncated to 128 bits.
    #[test]
    fn asset_id_is_truncated_sha256_of_its_encoding() {
        let id = AssetId::new(
            AssetSource::File(0x000102030405060708090a0b0c0d0e0f),
            AssetKind::Material,
            AssetName::Name("material"),
        );
        assert_eq!(id.to_string(), "397412b2d75d55daad25a42ab0cbbb05");
    }

    #[cfg(feature = "cook")]
    #[test]
    fn material_blob_round_trips_and_refuses_another_version() {
        let material = CookedMaterial {
            base_color: [0.1, 0.2, 0.3, 1.0],
            metallic: 0.5,
            roughness: 0.25,
            emissive: [1.0, 0.0, 2.0],
            normal_scale: 1.5,
            textures: [Some(AssetId(7)), None, None, Some(AssetId(u128::MAX)), None],
        };
        let blob = material.to_blob();
        assert_eq!(CookedMaterial::from_blob(&blob).unwrap(), material);

        for byte in [0, 4] {
            let mut mismatched = blob.clone();
            mismatched[byte] += 1;
            let error = CookedMaterial::from_blob(&mismatched)
                .unwrap_err()
                .to_string();
            assert!(error.contains("re-cook with `praxis cook`"), "{error}");
        }
    }

    #[cfg(feature = "cook")]
    #[test]
    fn texture_blob_round_trips_smallest_mip_first_and_refuses_another_version() {
        // 8 × 4 BC4: two blocks at mip 0, one at mips 1 to 3.
        let texture = CookedTexture {
            format: wgpu::TextureFormat::Bc4RUnorm,
            width: 8,
            height: 4,
            first_level: 0,
            levels: (0..4u8)
                .map(|mip| vec![mip; if mip == 0 { 16 } else { 8 }])
                .collect(),
        };
        let blob = texture.to_blob(3).unwrap();
        assert_eq!(CookedTexture::from_blob(&blob).unwrap(), texture);
        assert_eq!(
            CookedTexture::mips_from_blob(&blob, 1..3).unwrap(),
            texture.levels[1..3]
        );
        // 512 × 512 BC4: mip 0 is 128 KiB, so its Resident tail is mip 1 on.
        let tailed = CookedTexture {
            width: 512,
            height: 512,
            levels: (0..10)
                .map(|mip| vec![mip as u8; level_bytes(texture.format, 512, 512, mip)])
                .collect(),
            ..texture.clone()
        };
        let tail = CookedTexture::resident_tail_from_blob(&tailed.to_blob(3).unwrap()).unwrap();
        assert_eq!(tail.first_level, 1);
        assert_eq!(tail.levels, tailed.levels[1..]);

        let reader = ktx2::Reader::new(&blob[..]).unwrap();
        let offsets: Vec<u64> = (0..4)
            .map(|level| {
                let entry = &blob[ktx2::Header::LENGTH + level * ktx2::LevelIndex::LENGTH..];
                u64::from_le_bytes(entry[..8].try_into().unwrap())
            })
            .collect();
        assert!(
            offsets.is_sorted_by(|larger, smaller| larger > smaller),
            "{offsets:?}"
        );
        assert_eq!(reader.levels().len(), 4);

        // KTX 2.0 aligns a value that starts with a multi-byte number by
        // requiring the key and its NUL to be a multiple of the number's
        // size [ref:ktx2-key-value-alignment].
        let key = [TEXTURE_VERSION_KEY.as_bytes(), &[0]].concat();
        assert!(key.len().is_multiple_of(4), "{TEXTURE_VERSION_KEY:?}");
        let version_at = blob
            .windows(key.len())
            .position(|window| window == key)
            .unwrap()
            + key.len();
        assert!(version_at.is_multiple_of(4), "{version_at}");

        // Version 1 under the current key is refused.
        let mut other_version = blob.clone();
        other_version[version_at..version_at + 4].copy_from_slice(&1u32.to_le_bytes());
        let error = CookedTexture::from_blob(&other_version)
            .unwrap_err()
            .to_string();
        assert!(error.contains("re-cook with `praxis cook`"), "{error}");

        // So is M3's first Texture Blob format, whose entry was the key
        // `PXTX`, its NUL and version 1: 13 bytes padded to 16, four fewer
        // than the current entry, so the header's key-value length and each
        // level's byte offset shrink with it.
        let mut old_entry = vec![9, 0, 0, 0];
        old_entry.extend(b"PXTX\0");
        old_entry.extend(1u32.to_le_bytes());
        old_entry.resize(16, 0);
        let entry_at = version_at - key.len() - 4;
        let mut old_format = blob[..entry_at].to_vec();
        old_format.extend(&old_entry);
        old_format.extend(&blob[entry_at + 20..]);
        old_format[60..64].copy_from_slice(&16u32.to_le_bytes());
        for level in 0..4 {
            let offset_at = ktx2::Header::LENGTH + level * ktx2::LevelIndex::LENGTH;
            let offset =
                u64::from_le_bytes(old_format[offset_at..offset_at + 8].try_into().unwrap());
            old_format[offset_at..offset_at + 8].copy_from_slice(&(offset - 4).to_le_bytes());
        }
        assert_eq!(
            ktx2::Reader::new(&old_format[..]).unwrap().levels().len(),
            4
        );
        let error = CookedTexture::from_blob(&old_format)
            .unwrap_err()
            .to_string();
        assert!(error.contains("re-cook with `praxis cook`"), "{error}");

        // wgpu creates no BC Texture 6 texels wide.
        let unaligned = CookedTexture {
            width: 6,
            ..texture
        }
        .to_blob(3)
        .unwrap();
        let error = CookedTexture::from_blob(&unaligned)
            .unwrap_err()
            .to_string();
        assert!(error.contains("6x4: re-cook"), "{error}");
    }

    /// A Texture class starts only at a mip whose sides are whole blocks: a
    /// 1,000² BC7 Texture's first mip of 64 KiB or less, mip 2, is 250², so
    /// its Resident tail starts at mip 1, 500²; and a 2,052² one read down to
    /// mip 2, 513², is read from mip 0.
    #[cfg(feature = "cook")]
    #[test]
    fn a_texture_class_starts_only_at_a_mip_of_whole_blocks() {
        let format = wgpu::TextureFormat::Bc7RgbaUnormSrgb;
        let tail_level = resident_tail_level(format, 1000, 1000, 10);
        let resident_bytes: usize = (tail_level..10)
            .map(|level| level_bytes(format, 1000, 1000, level as usize))
            .sum();
        assert_eq!((tail_level, resident_bytes), (1, 335_360));
        let quote = format!(
            ", {} bytes",
            crate::bench::grouped(resident_bytes as f64, 0)
        );
        assert!(
            crate::assets::pools::tests::ADR_0017.contains(&quote),
            "ADR 0017 lacks `{quote}`"
        );

        let texture = CookedTexture {
            format,
            width: 2052,
            height: 2052,
            first_level: 0,
            levels: (0..12)
                .map(|level| vec![0; level_bytes(format, 2052, 2052, level)])
                .collect(),
        };
        assert_eq!(resident_tail_level(format, 2052, 2052, 12), 3);
        let blob = texture.to_blob(1).unwrap();
        let read = CookedTexture::down_to_from_blob(&blob, |_| 2).unwrap();
        assert_eq!(read.first_level, 0);
    }

    /// A Mesh round-trips with its LOD chain, a Primitive that a LOD leaves
    /// no triangle of and a Thin Primitive's radius included; a Blob of
    /// format version 4, which holds no radius, is refused, and so is a
    /// radius below zero.
    #[cfg(feature = "cook")]
    #[test]
    fn mesh_blob_round_trips_its_lod_chain_and_thin_radius_and_refuses_format_version_4() {
        let primitive = |first_index: u32, indices: &[u32], material: u128, texel_density: f32| {
            let triangles = indices.as_chunks::<3>().0;
            CookedPrimitive {
                first_index,
                index_count: indices.len() as u32,
                material: (material != 0).then_some(AssetId(material)),
                texel_density,
                thin_radius_metres: (material == 0).then_some(0.015),
                meshlets: CookedMeshlet::split(
                    triangles,
                    (!triangles.is_empty()).then_some(triangles.len()),
                )
                .unwrap(),
            }
        };
        let vertices = (0..6)
            .map(|vertex| CookedVertex {
                position: [vertex as f32, 0.5, -1.0],
                uv: [0.25, vertex as f32],
                qtangent: [0, 0, 0, i16::MAX],
            })
            .collect();
        let mesh = CookedMesh {
            vertices,
            indices: vec![0, 1, 2, 0, 2, 3, 3, 4, 5],
            primitives: vec![
                primitive(0, &[0, 1, 2, 0, 2, 3], 7, 2.0),
                primitive(6, &[3, 4, 5], 0, 0.5),
            ],
            coarser_lods: vec![
                CookedLod {
                    error_metres: 0.125,
                    indices: vec![0, 1, 3, 3, 4, 5],
                    primitives: vec![
                        primitive(0, &[0, 1, 3], 7, 2.0),
                        primitive(3, &[3, 4, 5], 0, 0.5),
                    ],
                },
                CookedLod {
                    error_metres: 0.75,
                    indices: vec![0, 1, 3],
                    primitives: vec![primitive(0, &[0, 1, 3], 7, 2.0), primitive(3, &[], 0, 0.5)],
                },
            ],
            bounds: [[0.0, 0.5, -1.0], [5.0, 0.5, -1.0]],
        };
        let mut blob = mesh.to_blob().unwrap();
        // The index codec may rotate a triangle.
        let with_lowest_rotations = crate::cook::mesh::tests::with_lowest_rotations;
        let read = CookedMesh::from_blob(&blob).unwrap();
        for (_, _, primitives) in read.lods() {
            let radii = primitives
                .iter()
                .map(|primitive| primitive.thin_radius_metres);
            assert_eq!(radii.collect::<Vec<_>>(), [None, Some(0.015)]);
        }
        assert_eq!(
            with_lowest_rotations(read),
            with_lowest_rotations(mesh.clone())
        );

        let mut negative = mesh;
        negative.primitives[1].thin_radius_metres = Some(-0.015);
        let error = CookedMesh::from_blob(&negative.to_blob().unwrap())
            .unwrap_err()
            .to_string();
        assert!(error.contains("radius -0.015 m"), "{error}");

        blob[4..8].copy_from_slice(&4u32.to_le_bytes());
        let error = CookedMesh::from_blob(&blob).unwrap_err().to_string();
        assert!(error.contains("re-cook with `praxis cook`"), "{error}");
    }

    /// A Chunk round-trips field by field, a Placement without a Material
    /// and with one; another version, and a count its bytes do not hold,
    /// are refused.
    #[cfg(feature = "cook")]
    #[test]
    fn chunk_blob_round_trips_and_refuses_another_version_or_a_wrong_count() {
        let placement = CookedPlacement {
            mesh: AssetId(1 << 100 | 2),
            material: None,
            translation: glam::dvec3(0.5, 1024.25, 255.875),
            rotation: glam::Quat::from_rotation_y(0.3),
            scale: glam::vec3(1.0, 2.0, 3.0),
        };
        let chunk = CookedChunk {
            placements: vec![
                placement,
                CookedPlacement {
                    material: Some(AssetId(u128::MAX)),
                    translation: glam::dvec3(7.0, -1.5, 0.0),
                    ..placement
                },
            ],
            lights: vec![CookedLight {
                translation: glam::dvec3(3.0, 4.7, 9.5),
                color: glam::vec3(1.0, 0.85, 0.65),
                intensity: 2.5e5,
                range: 18.0,
            }],
            bounds: [glam::dvec3(-1.0, -2.0, -3.0), glam::dvec3(4.0, 5.0, 6.0)],
        };
        let blob = chunk.to_blob().unwrap();
        assert_eq!(CookedChunk::from_blob(&blob).unwrap(), chunk);

        let mut another_version = blob.clone();
        another_version[4..8].copy_from_slice(&(CHUNK_FORMAT_VERSION + 1).to_le_bytes());
        let error = CookedChunk::from_blob(&another_version)
            .unwrap_err()
            .to_string();
        assert!(error.contains("re-cook with `praxis cook`"), "{error}");

        let mut payload = chunk.payload();
        payload[..4].copy_from_slice(&3u32.to_le_bytes());
        let mut wrong_count = blob[..8].to_vec();
        wrong_count.extend(zstd::bulk::compress(&payload, 1).unwrap());
        let error = CookedChunk::from_blob(&wrong_count)
            .unwrap_err()
            .to_string();
        assert!(error.contains("3 Placements and 1 lights"), "{error}");
    }

    #[cfg(feature = "cook")]
    #[test]
    fn mesh_blob_with_a_partial_triangle_is_refused() {
        let mesh = CookedMesh {
            vertices: vec![CookedVertex::default(); 3],
            indices: vec![0, 1, 2],
            primitives: Vec::new(),
            coarser_lods: Vec::new(),
            bounds: [[0.0; 3]; 2],
        };
        let blob = mesh.to_blob().unwrap();
        let mut payload = zstd::decode_all(&blob[8..]).unwrap();
        // LOD 0's index count, after the three counts, the bounds and its error.
        payload[40..44].copy_from_slice(&4u32.to_le_bytes());
        let mut corrupt = blob[..8].to_vec();
        corrupt.extend(zstd::bulk::compress(&payload, 1).unwrap());
        let error = CookedMesh::from_blob(&corrupt).unwrap_err().to_string();
        assert!(error.contains("not whole triangles"), "{error}");
    }

    /// A vertex count of 2^32 - 1 would size a decoded allocation of
    /// 112 GiB; it is refused before anything allocates for it.
    #[cfg(feature = "cook")]
    #[test]
    fn mesh_blob_with_more_vertices_than_its_bytes_hold_is_refused() {
        let mesh = CookedMesh {
            vertices: vec![CookedVertex::default(); 3],
            indices: vec![0, 1, 2],
            primitives: Vec::new(),
            coarser_lods: Vec::new(),
            bounds: [[0.0; 3]; 2],
        };
        let blob = mesh.to_blob().unwrap();
        let mut payload = zstd::decode_all(&blob[8..]).unwrap();
        payload[0..4].copy_from_slice(&u32::MAX.to_le_bytes());
        let mut corrupt = blob[..8].to_vec();
        corrupt.extend(zstd::bulk::compress(&payload, 1).unwrap());
        let error = CookedMesh::from_blob(&corrupt).unwrap_err().to_string();
        assert!(error.contains("more vertices than"), "{error}");
    }

    #[cfg(feature = "cook")]
    #[test]
    fn the_content_hash_names_the_blobs_read_in_any_order_and_moves_with_their_bytes() {
        let directory =
            std::env::temp_dir().join(format!("praxis-content-hash-{}", std::process::id()));
        let content_hash = |blobs: [&[u8]; 2], order: [usize; 2]| {
            fs::remove_dir_all(&directory).ok();
            let cache = CookedCache::new(&directory);
            for (index, blob) in blobs.iter().enumerate() {
                cache.write(AssetId(index as u128), "key", blob).unwrap();
            }
            let empty = cache.content_hash();
            for index in order {
                cache.read(AssetId(index as u128)).unwrap();
            }
            cache.read(AssetId(order[0] as u128)).unwrap();
            assert_ne!(cache.content_hash(), empty);
            cache.content_hash()
        };
        let forward = content_hash([b"first", b"second"], [0, 1]);
        assert_eq!(content_hash([b"first", b"second"], [1, 0]), forward);
        assert_ne!(content_hash([b"first", b"other"], [0, 1]), forward);
        fs::remove_dir_all(&directory).ok();
    }
}
