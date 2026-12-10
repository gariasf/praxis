use std::collections::{BTreeMap, HashMap};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};

use crate::{
    assets::material::CLASSES_PER_CHANNEL,
    assets::{
        MaterialChannel, MaterialHandle, MaterialPool, Mesh, MeshData, MeshHandle, MeshletData,
    },
    bench::Budgets,
    cooked::{AssetId, CookedMesh, CookedPrimitive, CookedVertex, MESH_MAX_LODS},
    render::{BounceColour, LoadStaging, NO_MATERIAL, PackedBounceColour, blas_bytes},
    stats::gpu_memory::RESIDENT_TAIL_LEVEL_BYTES,
    stats::{Charge, Counted, GpuMemory, GpuMemoryBudgets, GpuMemoryKind},
};

/// Thousandths of the geometry Arenas' Budget each Arena takes, in the
/// order of `PoolCapacities`' Arenas: the shares of the bytes `helmet`'s,
/// `town`'s and `world`'s Meshes put in each, every LOD's Meshlets and LOD
/// 0's indices, `world`'s with its densest far field's Far proxies.
const ARENA_PER_MILLE: [u64; 5] = [658, 130, 11, 133, 68];

/// The bytes of each Arena's element, in the order of `PoolCapacities`'
/// Arenas.
pub(crate) const ARENA_ELEMENT_BYTES: [u64; 5] = [
    size_of::<CookedVertex>() as u64,
    size_of::<u32>() as u64,
    size_of::<MeshletData>() as u64,
    size_of::<u32>() as u64,
    size_of::<u32>() as u64,
];

/// A Mesh's bytes in the geometry Arenas: the mean of `town`'s Meshes when
/// it had 19.
const GEOMETRY_BYTES_PER_MESH: u64 = 5124;

/// A Material's bytes in the texture pool: the largest of the Reference
/// scenes', `helmet`'s three 2048² BC7 and BC5 Textures and its BC4 one, each
/// past its Resident tail.
pub(crate) const TEXTURE_POOL_BYTES_PER_MATERIAL: u64 = 19_267_584;

/// The Material table's entries for Far proxies' Materials, one a Far
/// proxy: the Chunks within the View distance and a Chunk's edge past it,
/// as the far field's decision counted them (ADR 0017).
const FAR_PROXY_MATERIALS: u32 = 285;

/// Unused entries each pool frees in one frame to make room for refused
/// loads, so a load that fits nowhere cannot empty a pool in one frame; the
/// Textures freed with a Material count, and may take the Material pool past
/// it. The frees of a full count of the Material table do not count toward
/// it: one unused Material for each Material it loads, which makes exactly
/// the room the load needs, and, for the Far proxies' count, each unused
/// Far proxy's Mesh freed until one leaves such a Material unused, so a load
/// that count still refuses frees every unused Far proxy's Mesh.
pub(crate) const ENTRIES_FREED_PER_FRAME: usize = 64;

/// What each pool holds, derived from the GPU memory Budgets at device
/// creation at real bytes per entry: the geometry Arenas' Budget in each
/// Arena's share and the Mesh table beside it, the texture pool's the
/// Material table's entries but those of Far proxies' Materials, which are
/// a count of their own, and each Channel's Texture classes, a class for each
/// `RESIDENT_TAIL_LEVEL_BYTES` of the Channel's share, less than any class
/// past the Resident tail holds, up to what the Capability floor binds (ADRs
/// 0013, 0017). The scene and pass buffers' Budget holds the two tables.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PoolCapacities {
    pub vertex_arena_bytes: u64,
    pub index_arena_bytes: u64,
    pub meshlet_arena_bytes: u64,
    pub meshlet_vertex_arena_bytes: u64,
    pub meshlet_triangle_arena_bytes: u64,
    pub meshes: u32,
    pub materials: u32,
    pub far_proxy_materials: u32,
    pub texture_classes_per_channel: u32,
}

impl PoolCapacities {
    pub fn from_budgets(budgets: &GpuMemoryBudgets) -> Self {
        let [
            vertex_bytes,
            index_bytes,
            meshlet_bytes,
            meshlet_vertex_bytes,
            meshlet_triangle_bytes,
        ] = ARENA_PER_MILLE.map(|per_mille| {
            budgets.geometry_arenas * per_mille / 1000 / wgpu::COPY_BUFFER_ALIGNMENT
                * wgpu::COPY_BUFFER_ALIGNMENT
        });
        let entries = |bytes: u64| u32::try_from(bytes).unwrap_or(u32::MAX);
        let channels = MaterialChannel::ALL.len() as u64;
        Self {
            vertex_arena_bytes: vertex_bytes,
            index_arena_bytes: index_bytes,
            meshlet_arena_bytes: meshlet_bytes,
            meshlet_vertex_arena_bytes: meshlet_vertex_bytes,
            meshlet_triangle_arena_bytes: meshlet_triangle_bytes,
            meshes: entries(budgets.geometry_arenas / GEOMETRY_BYTES_PER_MESH),
            materials: entries(budgets.texture_pool / TEXTURE_POOL_BYTES_PER_MATERIAL),
            far_proxy_materials: FAR_PROXY_MATERIALS,
            texture_classes_per_channel: entries(
                budgets.texture_pool / (channels * RESIDENT_TAIL_LEVEL_BYTES),
            )
            .min(CLASSES_PER_CHANNEL),
        }
    }

    /// The capacities of `Budgets::checked_in`.
    pub fn checked_in() -> Self {
        Self::from_budgets(&Budgets::checked_in().gpu_memory_bytes_by_kind)
    }
}

/// What a Mesh is loaded for: the main pass draws it from its Meshlets, rays
/// trace it through its BLAS, or both.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum MeshUse {
    DrawnAndTraced,
    /// Drawn alone: a Mesh the GPU bends, whose BLAS, built from its rest
    /// shape, would cast another shape's shadow, or one that casts none.
    Drawn,
    /// Traced alone: a shadow proxy, which no pass draws, so it keeps no
    /// Meshlets and needs no Material.
    Traced,
    /// Drawn and traced, a Mesh the GPU bends whose BLAS is updated each
    /// frame from its bent shape: built to allow updates, never compacted.
    Refitted,
    /// Drawn and traced: a Far proxy's load, whose baked Material takes an
    /// entry of the Material table's count for Far proxies.
    FarProxy,
}

impl MeshUse {
    /// Whether the main pass draws it, so it needs Meshlets.
    pub(crate) fn drawn(self) -> bool {
        self != MeshUse::Traced
    }

    /// Whether rays trace it, so it needs a BLAS and the index stream the
    /// BLAS is built from.
    fn traced(self) -> bool {
        self != MeshUse::Drawn
    }

    /// Whether Renderables share one entry per Asset ID: a bent Mesh is its
    /// Renderable's own, as the GPU writes its vertices.
    fn shared(self) -> bool {
        matches!(
            self,
            MeshUse::DrawnAndTraced | MeshUse::Traced | MeshUse::FarProxy
        )
    }
}

/// The flags a refitted Mesh's BLAS is built with, which its refits repeat.
pub const REFITTED_BLAS_FLAGS: wgpu::AccelerationStructureFlags =
    wgpu::AccelerationStructureFlags::PREFER_FAST_TRACE
        .union(wgpu::AccelerationStructureFlags::ALLOW_UPDATE);

/// A Mesh's BLAS and the build it was made by: its triangles' sizes, and
/// where they lie in the vertex and index Arenas, which a refit repeats.
pub struct MeshBlas {
    pub blas: wgpu::Blas,
    pub geometry: wgpu::BlasTriangleGeometrySizeDescriptor,
    pub first_vertex: u32,
    pub first_index: u32,
}

/// The Meshes, and the GPU tables they are drawn from: Arenas of vertices
/// and indices, the Meshlet Arenas and the Mesh table (ADRs 0017, 0019);
/// and a BLAS per Mesh that rays trace (ADR 0020).
pub struct MeshPool {
    meshes: LoadedMeshes,
    /// What freeing each loaded Mesh gives back, at its Handle's index.
    allocations: Vec<Option<MeshAllocation>>,
    shared: SharedMeshes,
    mesh_blases: MeshBlases,
    vertex_arena: Arena,
    index_arena: Arena,
    meshlet_arena: Arena,
    meshlet_vertex_arena: Arena,
    meshlet_triangle_arena: Arena,
    mesh_table: Counted<wgpu::Buffer>,
    mesh_capacity: u32,
}

impl MeshPool {
    /// A Mesh pool of `capacities`, counted in `memory`.
    pub fn new(device: &wgpu::Device, memory: &GpuMemory, capacities: &PoolCapacities) -> Self {
        let arena = |label, usage, element_bytes, capacity_bytes| {
            Arena::new(device, memory, label, usage, element_bytes, capacity_bytes)
        };
        let [
            vertex_bytes,
            index_bytes,
            meshlet_bytes,
            meshlet_vertex_bytes,
            meshlet_triangle_bytes,
        ] = ARENA_ELEMENT_BYTES;
        // The vertex shader pulls from it (ADR 0019), BLAS builds read it.
        let vertex_arena = arena(
            "Vertex Arena",
            wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::BLAS_INPUT,
            vertex_bytes,
            capacities.vertex_arena_bytes,
        );
        // The cooked index stream, which no pass draws from: BLAS builds
        // read it, and the Probe update fetches a hit's triangle from it.
        let index_arena = arena(
            "Index Arena",
            wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::BLAS_INPUT,
            index_bytes,
            capacities.index_arena_bytes,
        );
        Self {
            meshes: LoadedMeshes::default(),
            allocations: Vec::new(),
            shared: SharedMeshes::default(),
            mesh_blases: MeshBlases::new(device, memory, &vertex_arena, &index_arena),
            vertex_arena,
            index_arena,
            meshlet_arena: arena(
                "Meshlet Arena",
                wgpu::BufferUsages::STORAGE,
                meshlet_bytes,
                capacities.meshlet_arena_bytes,
            ),
            meshlet_vertex_arena: arena(
                "Meshlet Vertex Arena",
                wgpu::BufferUsages::STORAGE,
                meshlet_vertex_bytes,
                capacities.meshlet_vertex_arena_bytes,
            ),
            meshlet_triangle_arena: arena(
                "Meshlet Triangle Arena",
                wgpu::BufferUsages::STORAGE,
                meshlet_triangle_bytes,
                capacities.meshlet_triangle_arena_bytes,
            ),
            mesh_table: memory.create_buffer(
                device,
                GpuMemoryKind::SceneAndPassBuffers,
                &wgpu::BufferDescriptor {
                    label: Some("Mesh Table"),
                    size: u64::from(capacities.meshes) * size_of::<MeshData>() as u64,
                    usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                },
            ),
            mesh_capacity: capacities.meshes,
        }
    }

    /// The Handle of the Mesh `id` that `load_asset` loaded for `mesh_use`,
    /// counting one more user of it, unless a bent Mesh's use, which no two
    /// Renderables share.
    pub fn add_user(&mut self, id: AssetId, mesh_use: MeshUse) -> Option<MeshHandle> {
        self.shared.add_user(id, mesh_use)
    }

    /// Whether `load_asset` loaded the Mesh `id` for `mesh_use`.
    pub fn is_loaded(&self, id: AssetId, mesh_use: MeshUse) -> bool {
        self.shared.handle(id, mesh_use).is_some()
    }

    /// The bytes `load_for` writes through its staging for `mesh` loaded
    /// for `mesh_use`.
    pub fn written_bytes(mesh: &CookedMesh, mesh_use: MeshUse) -> u64 {
        let mut word_count = 0;
        if mesh_use.traced() {
            word_count += mesh.indices.len();
        }
        let mut meshlet_count = 0;
        for meshlet in drawn_lods(mesh, mesh_use)
            .flat_map(|(_, _, primitives)| primitives)
            .flat_map(|primitive| &primitive.meshlets)
        {
            meshlet_count += 1;
            word_count += meshlet.vertices.len() + meshlet.triangles.len();
        }
        (mesh.vertices.len() * size_of::<CookedVertex>()
            + word_count * size_of::<u32>()
            + meshlet_count * size_of::<MeshletData>()
            + size_of::<MeshData>()) as u64
    }

    /// Counts one user fewer of the Mesh `id` for `mesh_use`; one left with
    /// none stays loaded, the most recently used of the unused Meshes.
    pub fn remove_user(&mut self, id: AssetId, mesh_use: MeshUse) {
        self.shared.remove_user(id, mesh_use);
    }

    /// How many loads returned the Mesh `id` for `mesh_use`, less those
    /// `remove_user` took back: a user per loaded Chunk that names it and
    /// per spawn that loaded it.
    #[cfg(test)]
    pub fn users(&self, id: AssetId, mesh_use: MeshUse) -> u32 {
        self.shared.users(id, mesh_use)
    }

    /// The Handle of `mesh`, the Mesh `id`, for `mesh_use`: the one `add_user`
    /// returns, or else a load as `load_for` does, kept for `add_user` with
    /// one user unless the Mesh is bent. A refused load frees unused Meshes,
    /// least recently used first, and is retried, each freed Mesh's Material
    /// Asset IDs, one per Primitive, pushed onto `released_materials` for the
    /// Material pool to count a user fewer of, and `mesh`'s own when it is
    /// refused still.
    #[expect(clippy::too_many_arguments)]
    pub fn load_asset(
        &mut self,
        staging: &mut LoadStaging,
        id: AssetId,
        mesh: &CookedMesh,
        materials: &[Option<MaterialHandle>],
        mesh_use: MeshUse,
        defer_blas: bool,
        released_materials: &mut Vec<AssetId>,
    ) -> Option<MeshHandle> {
        if let Some(handle) = self.add_user(id, mesh_use) {
            return Some(handle);
        }
        let material_ids = mesh
            .primitives
            .iter()
            .zip(materials)
            .filter_map(|(primitive, handle)| handle.and(primitive.material));
        let handle = loop {
            match self.load_for(staging, mesh, materials, mesh_use, defer_blas) {
                Ok(handle) => break handle,
                Err(refusal) => {
                    if !self.free_least_recently_used(None, released_materials) {
                        refusal.log();
                        self.shared.count_refusal();
                        released_materials.extend(material_ids);
                        return None;
                    }
                }
            }
        };
        self.shared.insert(id, mesh_use, handle, material_ids);
        Some(handle)
    }

    /// Frees the least recently used unused Mesh, loaded for `mesh_use` when
    /// one is given, pushing its Material Asset IDs onto `released_materials`;
    /// false when none is unused or its frees since `take_frame_frees`
    /// reached `ENTRIES_FREED_PER_FRAME`.
    pub fn free_least_recently_used(
        &mut self,
        mesh_use: Option<MeshUse>,
        released_materials: &mut Vec<AssetId>,
    ) -> bool {
        let Some(handle) = (self.shared).free_least_recently_used(mesh_use, released_materials)
        else {
            return false;
        };
        self.release(handle);
        true
    }

    /// The Asset IDs of the Meshes loaded by Asset ID and freed since the
    /// last call.
    pub fn take_freed(&mut self) -> Vec<AssetId> {
        self.shared.take_freed()
    }

    /// `free_least_recently_used`, also once the frame freed
    /// `ENTRIES_FREED_PER_FRAME`.
    pub fn free_past_the_frames_cap(
        &mut self,
        mesh_use: Option<MeshUse>,
        released_materials: &mut Vec<AssetId>,
    ) -> bool {
        let Some(handle) = (self.shared).free_past_the_frames_cap(mesh_use, released_materials)
        else {
            return false;
        };
        self.release(handle);
        true
    }

    /// Meshes freed to make room since the last call, which renews the
    /// frame's `ENTRIES_FREED_PER_FRAME`.
    pub fn take_frame_frees(&mut self) -> usize {
        self.shared.take_frame_frees()
    }

    /// Meshes `load_asset` refused since the last call.
    pub fn take_refusals(&mut self) -> u32 {
        self.shared.take_refusals()
    }

    /// Writes `mesh` through `staging` into one range of each Arena, every
    /// LOD's Meshlets in LOD order, and its entry into the Mesh table, each
    /// Primitive drawn with its Material of `materials`, in Primitive order,
    /// where no Renderable overrides it; and, where `mesh_use` has rays trace
    /// it, LOD 0's index stream and its BLAS's build from its vertex and
    /// index ranges, which `compact_blases` compacts once `staging` is
    /// submitted, unless it is refitted. With `defer_blas`, `compact_blases`
    /// does not wait for that BLAS, and nothing may take it into a TLAS until
    /// `blas_ready` says so. A Mesh no pass draws keeps no
    /// Meshlets. Returns its Handle, or why it was
    /// refused, unlogged, when the Mesh table is full or an Arena's longest
    /// free range is too short; a refused Mesh leaves the pool as it was.
    pub fn load_for(
        &mut self,
        staging: &mut LoadStaging,
        mesh: &CookedMesh,
        materials: &[Option<MaterialHandle>],
        mesh_use: MeshUse,
        defer_blas: bool,
    ) -> Result<MeshHandle, MeshRefusal> {
        assert!(
            mesh.lods()
                .all(|(_, _, primitives)| primitives.len() == materials.len()),
            "a Material, or none, per Primitive of each LOD"
        );
        assert!(
            mesh.coarser_lods.len() < MESH_MAX_LODS,
            "a LOD chain of at most {MESH_MAX_LODS} LODs"
        );
        let counts = arena_elements(mesh, mesh_use);
        let [_, _, meshlet_count, meshlet_vertex_count, triangle_count] = counts;
        let index_stream = &mesh.indices[..counts[1]];
        if self.meshes.full(self.mesh_capacity) {
            return Err(MeshRefusal::TableFull {
                capacity: self.mesh_capacity,
            });
        }
        let Some(
            [
                vertices,
                indices,
                meshlet_range,
                meshlet_vertices,
                meshlet_triangles,
            ],
        ) = allocate_all(self.arenas_mut(), counts)
        else {
            return Err(MeshRefusal::ArenaShort {
                counts,
                longest_free_ranges: self.arenas().map(Arena::longest_free_range),
            });
        };
        let handle = self.meshes.insert(Mesh {
            needs_material_handle: mesh_use.drawn()
                && (mesh.primitives.iter().zip(materials))
                    .any(|(primitive, material)| material.is_none() && primitive.index_count > 0),
            vertices: vertices.offset..vertices.offset + mesh.vertices.len() as u32,
            bounds: mesh.bounds,
            texel_densities: mesh
                .primitives
                .iter()
                .map(|primitive| primitive.texel_density)
                .collect(),
            materials: materials.to_vec(),
            primitive_areas: primitive_areas(mesh),
            bounce_colour: Default::default(),
        });

        // A Meshlet's vertices index the vertex Arena, and its triangles
        // follow the Mesh's earlier Meshlets' in the triangle Arena.
        let mut meshlet_table = Vec::with_capacity(meshlet_count);
        let mut vertex_indices = Vec::with_capacity(meshlet_vertex_count);
        let mut triangles = Vec::with_capacity(triangle_count);
        let mut mesh_data = MeshData {
            bounds_min: mesh.bounds[0],
            bounds_max: mesh.bounds[1],
            first_vertex: vertices.offset,
            first_index: indices.offset,
            ..bytemuck::Zeroable::zeroed()
        };
        for (lod, (error_metres, _, primitives)) in drawn_lods(mesh, mesh_use).enumerate() {
            let (meshlets_before, triangles_before) = (meshlet_table.len(), triangles.len());
            let mut thin_triangles = 0;
            // The culling pass draws a LOD's Thin Primitives apart: their
            // Meshlets follow its others'.
            let thin_radius_metres =
                |primitive: &CookedPrimitive| primitive.thin_radius_metres.unwrap_or(0.0);
            let (thin, ordinary): (Vec<_>, Vec<_>) = (primitives.iter().zip(materials))
                .partition(|(primitive, _)| thin_radius_metres(primitive) > 0.0);
            for (primitive, material) in ordinary.into_iter().chain(thin) {
                for meshlet in &primitive.meshlets {
                    if thin_radius_metres(primitive) > 0.0 {
                        thin_triangles += meshlet.triangles.len() as u32;
                    }
                    meshlet_table.push(MeshletData {
                        first_vertex: meshlet_vertices.offset + vertex_indices.len() as u32,
                        first_triangle: meshlet_triangles.offset + triangles.len() as u32,
                        triangle_count: meshlet.triangles.len() as u32,
                        material_id: material.map_or(NO_MATERIAL, MaterialHandle::index),
                        thin_radius_metres: thin_radius_metres(primitive),
                    });
                    vertex_indices.extend(
                        meshlet
                            .vertices
                            .iter()
                            .map(|vertex| vertices.offset + vertex),
                    );
                    triangles.extend(meshlet.triangles.iter().map(|&[first, second, third]| {
                        u32::from_le_bytes([first, second, third, 0])
                    }));
                }
            }
            mesh_data.lod_count += 1;
            mesh_data.first_meshlets[lod] = meshlet_range.offset + meshlets_before as u32;
            mesh_data.meshlet_counts[lod] = (meshlet_table.len() - meshlets_before) as u32;
            mesh_data.first_triangles[lod] = meshlet_triangles.offset + triangles_before as u32;
            mesh_data.triangle_counts[lod] = (triangles.len() - triangles_before) as u32;
            mesh_data.thin_triangle_counts[lod] = thin_triangles;
            mesh_data.lod_errors_metres[lod] = error_metres;
        }
        self.vertex_arena.write(
            staging,
            vertices.offset,
            bytemuck::cast_slice(&mesh.vertices),
        );
        self.index_arena
            .write(staging, indices.offset, bytemuck::cast_slice(index_stream));
        self.meshlet_arena.write(
            staging,
            meshlet_range.offset,
            bytemuck::cast_slice(&meshlet_table),
        );
        self.meshlet_vertex_arena.write(
            staging,
            meshlet_vertices.offset,
            bytemuck::cast_slice(&vertex_indices),
        );
        self.meshlet_triangle_arena.write(
            staging,
            meshlet_triangles.offset,
            bytemuck::cast_slice(&triangles),
        );
        staging.write(
            &self.mesh_table,
            u64::from(handle.index) * size_of::<MeshData>() as u64,
            bytemuck::bytes_of(&mesh_data),
        );
        tracing::debug!(
            vertices = mesh.vertices.len(),
            indices = index_stream.len(),
            meshlets = meshlet_count,
            "Mesh loaded"
        );
        let allocation = MeshAllocation {
            ranges: [
                vertices,
                indices,
                meshlet_range,
                meshlet_vertices,
                meshlet_triangles,
            ],
            thin_radius_metres: mesh
                .primitives
                .iter()
                .map(|primitive| primitive.thin_radius_metres.filter(|&radius| radius > 0.0))
                .reduce(|widest, radius| Some(widest?.max(radius?)))
                .flatten(),
            far_proxy: mesh_use == MeshUse::FarProxy,
        };
        let index = handle.index as usize;
        if index == self.allocations.len() {
            self.allocations.push(Some(allocation));
        } else {
            self.allocations[index] = Some(allocation);
        }
        (self.mesh_blases).build(staging, handle, mesh, &mesh_data, mesh_use, defer_blas);
        Ok(handle)
    }

    /// Records into `encoder` a full rebuild through wgpu of each BLAS
    /// loaded as `MeshUse::Refitted`, from what its Arena ranges hold then:
    /// what a refit must match.
    pub fn rebuild_refitted_blases(&self, encoder: &mut wgpu::CommandEncoder) {
        let entries: Vec<_> = self
            .refitted_blases()
            .iter()
            .map(|blas| self.mesh_blases.blas_build_entry(blas))
            .collect();
        encoder.build_acceleration_structures(&entries, std::iter::empty());
    }

    /// The BLASes of the Meshes loaded as `MeshUse::Refitted`.
    pub fn refitted_blases(&self) -> &[MeshBlas] {
        self.mesh_blases.refitted()
    }

    /// What a frame's streaming begins with: with `settle`, has the next
    /// `compact_blases` wait for every deferred BLAS too; otherwise polls the
    /// device while a BLAS awaits the GPU, so `blas_ready` sees what it has
    /// finished since.
    pub fn poll_or_await_blases(&mut self, settle: bool) {
        self.mesh_blases.poll_or_await(settle);
    }

    /// Whether the GPU has finished building and compacting the BLAS of
    /// `handle`'s Mesh, or it has none.
    pub fn blas_ready(&self, handle: MeshHandle) -> bool {
        self.mesh_blases.ready(handle)
    }

    /// `blas_ready` of the Mesh `id` loaded for `mesh_use`; true when none is.
    pub fn asset_blas_ready(&self, id: AssetId, mesh_use: MeshUse) -> bool {
        (self.shared.handle(id, mesh_use)).is_none_or(|handle| self.blas_ready(handle))
    }

    /// Compacts the BLASes of the Meshes loaded, once the staging their
    /// builds were recorded into is submitted. Unless every one awaiting is
    /// deferred, it waits for the GPU to build them, then to compact them;
    /// otherwise it takes each a step further as the device's polls since
    /// found the GPU done, without waiting. Nothing else orders
    /// a TLAS build after the copies: wgpu-core 31.0.1 records no barrier
    /// after `compact_blas`'s copy on any backend, and Metal has no
    /// acceleration-structure barrier at all (gfx-rs/wgpu#9215). A Mesh keeps
    /// its compacted BLAS, or the one built where compaction failed, as
    /// logged. Returns whether it waited.
    pub fn compact_blases(&mut self, queue: &wgpu::Queue) -> bool {
        self.mesh_blases.compact(queue)
    }

    /// The BLAS of `handle`'s Mesh, or None when the pool has no such Mesh
    /// or no ray traces it.
    pub fn blas(&self, handle: MeshHandle) -> Option<&wgpu::Blas> {
        self.get(handle)?;
        self.mesh_blases.get(handle)
    }

    /// The radius of `handle`'s widest Primitive, where every Primitive of
    /// the LOD 0 its BLAS holds is a Thin Primitive.
    pub fn thin_radius_metres(&self, handle: MeshHandle) -> Option<f32> {
        self.get(handle)?;
        self.allocations[handle.index as usize]
            .as_ref()?
            .thin_radius_metres
    }

    /// Whether `handle`'s Mesh was loaded as a Far proxy's.
    pub fn is_far_proxy(&self, handle: MeshHandle) -> bool {
        (self
            .get(handle)
            .and(self.allocations[handle.index as usize].as_ref()))
        .is_some_and(|allocation| allocation.far_proxy)
    }

    /// The Handle of the Mesh loaded at `index` of the Mesh table, which an
    /// Instance names, or None when none is.
    pub fn handle_at(&self, index: u32) -> Option<MeshHandle> {
        self.meshes.handle_at(index)
    }

    /// The Bounce colour of the Mesh at `index` of the Mesh table: the mean of
    /// its Primitives' Materials', each weighed by its Primitive's LOD 0
    /// surface area.
    pub fn bounce_colour(&self, index: u32, materials: &MaterialPool) -> PackedBounceColour {
        let Some(mesh) = self.handle_at(index).and_then(|handle| self.get(handle)) else {
            return PackedBounceColour::default();
        };
        *mesh.bounce_colour.get_or_init(|| {
            let materials_and_areas = mesh.materials.iter().zip(&mesh.primitive_areas);
            BounceColour::weighted_mean(
                materials_and_areas.filter_map(|(&material, &area)| {
                    Some((materials.bounce_colour(material?)?, area))
                }),
            )
            .packed()
        })
    }

    /// Frees `handle`'s Mesh: its ranges go back to their Arenas and its
    /// BLAS is dropped, and its index takes the next Mesh loaded, so `handle`
    /// finds nothing again; the next `prepare` rewrites the Instances that
    /// named it, so a free lands before it. Changes nothing when it finds no
    /// Mesh. Never given a refitted Mesh: the refit's scratch holds a region
    /// per refitted BLAS, in load order.
    fn release(&mut self, handle: MeshHandle) {
        if !self.meshes.remove(handle) {
            return;
        }
        let index = handle.index as usize;
        let allocation = self.allocations[index]
            .take()
            .expect("a live index holds a Mesh's allocation");
        for (arena, range) in self.arenas_mut().into_iter().zip(allocation.ranges) {
            arena.free(range);
        }
        self.mesh_blases.remove(handle);
        tracing::debug!(?handle, "Mesh freed");
    }

    /// The loaded Meshes, as prepare reads them.
    pub fn meshes(&self) -> &LoadedMeshes {
        &self.meshes
    }

    pub fn vertex_arena(&self) -> &wgpu::Buffer {
        &self.vertex_arena.buffer
    }

    /// The cooked index streams, which BLAS builds and the Probe update read.
    pub fn index_arena(&self) -> &wgpu::Buffer {
        &self.index_arena.buffer
    }

    /// Each Mesh's `MeshData`, at its Handle's index.
    pub fn mesh_table(&self) -> &wgpu::Buffer {
        &self.mesh_table
    }

    /// The Meshes' `MeshletData`.
    pub fn meshlet_arena(&self) -> &wgpu::Buffer {
        &self.meshlet_arena.buffer
    }

    pub fn meshlet_vertex_arena(&self) -> &wgpu::Buffer {
        &self.meshlet_vertex_arena.buffer
    }

    pub fn meshlet_triangle_arena(&self) -> &wgpu::Buffer {
        &self.meshlet_triangle_arena.buffer
    }

    fn arenas(&self) -> [&Arena; 5] {
        [
            &self.vertex_arena,
            &self.index_arena,
            &self.meshlet_arena,
            &self.meshlet_vertex_arena,
            &self.meshlet_triangle_arena,
        ]
    }

    fn arenas_mut(&mut self) -> [&mut Arena; 5] {
        [
            &mut self.vertex_arena,
            &mut self.index_arena,
            &mut self.meshlet_arena,
            &mut self.meshlet_vertex_arena,
            &mut self.meshlet_triangle_arena,
        ]
    }

    /// Bytes of the Arenas that hold Meshes.
    pub fn arena_bytes_in_use(&self) -> u64 {
        self.arenas().iter().map(|arena| arena.bytes_in_use).sum()
    }

    pub fn get(&self, handle: MeshHandle) -> Option<&Mesh> {
        self.meshes.get(handle)
    }
}

/// The Meshes a Mesh pool holds, each at its Handle's index, with what
/// prepare reads of them; a Handle whose Mesh was freed finds none.
#[derive(Default)]
pub struct LoadedMeshes {
    generations: Generations,
    /// Each Mesh, at its Handle's index; a freed one's stays until a later
    /// Mesh takes its index.
    meshes: Vec<Mesh>,
}

impl LoadedMeshes {
    pub fn get(&self, handle: MeshHandle) -> Option<&Mesh> {
        self.generations
            .live(handle.index, handle.generation)
            .then(|| &self.meshes[handle.index as usize])
    }

    /// Meshes freed since the first insert: once it moves, an Instance may
    /// name an index whose Mesh is gone.
    pub fn frees(&self) -> u64 {
        self.generations.frees()
    }

    /// Whether `capacity` Meshes are loaded, so `insert` must not be called.
    pub(crate) fn full(&self, capacity: u32) -> bool {
        self.generations.full(capacity)
    }

    /// Puts `mesh` at a free index, the last freed or else a fresh one, and
    /// returns its Handle.
    pub(crate) fn insert(&mut self, mesh: Mesh) -> MeshHandle {
        let (index, generation) = self.generations.take();
        if index as usize == self.meshes.len() {
            self.meshes.push(mesh);
        } else {
            self.meshes[index as usize] = mesh;
        }
        MeshHandle { index, generation }
    }

    /// The Handle of the Mesh at `index`, or None when none is.
    pub(crate) fn handle_at(&self, index: u32) -> Option<MeshHandle> {
        let generation = self.generations.live_generation(index)?;
        Some(MeshHandle { index, generation })
    }

    /// Frees `handle`'s index, so `handle` finds nothing again; false,
    /// changing nothing, when it finds no Mesh.
    pub(crate) fn remove(&mut self, handle: MeshHandle) -> bool {
        self.generations.free(handle.index, handle.generation)
    }
}

/// The Meshes' BLASes, by Handle: each is built from its Mesh's ranges of
/// the vertex and index Arenas, then compacted unless it is refitted.
struct MeshBlases {
    device: wgpu::Device,
    vertex_arena: wgpu::Buffer,
    index_arena: wgpu::Buffer,
    /// Each Mesh's BLAS, at its Handle's index; none for a Mesh no ray
    /// traces.
    blases: Vec<Option<HeldBlas>>,
    /// The Meshes whose BLAS the GPU has not finished building and
    /// compacting, in load order.
    awaiting_compaction: Vec<AwaitingCompaction>,
    /// The BLASes of the Meshes loaded as `MeshUse::Refitted`.
    refitted: Vec<MeshBlas>,
    /// Bytes of the BLASes compacted, as built, and of the others.
    compacted_blas_bytes: u64,
    uncompacted_blas_bytes: u64,
    /// The BLASes' bytes, the compacted ones' at `compacted_blas_fraction`
    /// of theirs.
    blas_charge: Charge,
    compacted_blas_fraction: f64,
}

impl MeshBlases {
    fn new(
        device: &wgpu::Device,
        memory: &GpuMemory,
        vertex_arena: &Arena,
        index_arena: &Arena,
    ) -> Self {
        Self {
            device: device.clone(),
            vertex_arena: wgpu::Buffer::clone(&vertex_arena.buffer),
            index_arena: wgpu::Buffer::clone(&index_arena.buffer),
            blases: Vec::new(),
            awaiting_compaction: Vec::new(),
            refitted: Vec::new(),
            compacted_blas_bytes: 0,
            uncompacted_blas_bytes: 0,
            blas_charge: memory.charge(GpuMemoryKind::AccelerationStructures, 0),
            compacted_blas_fraction: memory.compacted_blas_fraction(),
        }
    }

    /// Records into `staging` the build of the BLAS of `mesh`, just loaded
    /// as `handle` with the entry `mesh_data`, where `mesh_use` has rays
    /// trace it; with `deferred`, `compact` does not wait for it.
    fn build(
        &mut self,
        staging: &mut LoadStaging,
        handle: MeshHandle,
        mesh: &CookedMesh,
        mesh_data: &MeshData,
        mesh_use: MeshUse,
        deferred: bool,
    ) {
        let index = handle.index as usize;
        if index == self.blases.len() {
            self.blases.push(None);
        }
        if !mesh_use.traced() {
            return;
        }
        let geometry = wgpu::BlasTriangleGeometrySizeDescriptor {
            vertex_format: wgpu::VertexFormat::Float32x3,
            vertex_count: mesh.vertices.len() as u32,
            index_format: Some(wgpu::IndexFormat::Uint32),
            index_count: Some(mesh.indices.len() as u32),
            flags: wgpu::AccelerationStructureGeometryFlags::OPAQUE,
        };
        let refitted = mesh_use == MeshUse::Refitted;
        let flags = if refitted {
            REFITTED_BLAS_FLAGS
        } else {
            wgpu::AccelerationStructureFlags::PREFER_FAST_TRACE
                | wgpu::AccelerationStructureFlags::ALLOW_COMPACTION
        };
        let built_bytes = blas_bytes(&self.device, &self.vertex_arena, flags, &geometry);
        let blas = self.device.create_blas(
            &wgpu::CreateBlasDescriptor {
                label: Some("Mesh BLAS"),
                flags,
                update_mode: wgpu::AccelerationStructureUpdateMode::Build,
            },
            wgpu::BlasGeometrySizeDescriptors::Triangles {
                descriptors: vec![geometry.clone()],
            },
        );
        let mesh_blas = MeshBlas {
            blas,
            geometry,
            first_vertex: mesh_data.first_vertex,
            first_index: mesh_data.first_index,
        };
        staging.build_blas(&self.blas_build_entry(&mesh_blas));

        self.blases[index] = Some(HeldBlas {
            blas: mesh_blas.blas.clone(),
            built_bytes,
            compacted: false,
        });
        if refitted {
            self.refitted.push(mesh_blas);
        } else {
            self.awaiting_compaction.push(AwaitingCompaction {
                handle,
                deferred,
                stage: CompactionStage::Recorded,
            });
        }
        self.uncompacted_blas_bytes += built_bytes;
        self.charge_blases();
    }

    /// The build of `blas` from its ranges of the vertex and index Arenas:
    /// the position leads each vertex, and the cooked indices count from the
    /// Mesh's first vertex.
    fn blas_build_entry<'a>(&'a self, blas: &'a MeshBlas) -> wgpu::BlasBuildEntry<'a> {
        wgpu::BlasBuildEntry {
            blas: &blas.blas,
            geometry: wgpu::BlasGeometries::TriangleGeometries(vec![wgpu::BlasTriangleGeometry {
                size: &blas.geometry,
                vertex_buffer: &self.vertex_arena,
                first_vertex: blas.first_vertex,
                vertex_stride: size_of::<CookedVertex>() as u64,
                index_buffer: Some(&self.index_arena),
                first_index: Some(blas.first_index),
                transform_buffer: None,
                transform_buffer_offset: None,
            }]),
        }
    }

    fn refitted(&self) -> &[MeshBlas] {
        &self.refitted
    }

    fn poll_or_await(&mut self, settle: bool) {
        if settle {
            for awaiting in &mut self.awaiting_compaction {
                awaiting.deferred = false;
            }
        } else if !self.awaiting_compaction.is_empty()
            && let Err(error) = self.device.poll(wgpu::PollType::Poll)
        {
            tracing::error!(%error, "polling for BLAS builds and compaction failed");
        }
    }

    fn ready(&self, handle: MeshHandle) -> bool {
        self.awaiting_compaction.iter().all(|awaiting| {
            awaiting.handle != handle
                || matches!(&awaiting.stage, CompactionStage::Finishing(finished)
                    if finished.load(Ordering::Acquire))
        })
    }

    fn compact(&mut self, queue: &wgpu::Queue) -> bool {
        if self.awaiting_compaction.is_empty() {
            return false;
        }
        let waits = (self.awaiting_compaction.iter()).any(|awaiting| !awaiting.deferred);
        self.advance_compaction(queue);
        if !waits {
            return false;
        }
        // One wait ends the builds, the next the compacted copies.
        for _ in 0..2 {
            if let Err(error) = self.device.poll(wgpu::PollType::wait_indefinitely()) {
                tracing::error!(%error, "waiting for BLAS builds and compaction failed");
            }
            self.advance_compaction(queue);
        }
        for awaiting in self.awaiting_compaction.drain(..) {
            tracing::warn!(
                mesh = awaiting.handle.index,
                "BLAS not compacted: not ready after its build"
            );
        }
        true
    }

    /// Takes each BLAS awaiting compaction as far as the GPU has got: has
    /// its compaction prepared; once built, compacts it; and forgets it once
    /// the GPU has finished every submission up to its compacted copy's.
    fn advance_compaction(&mut self, queue: &wgpu::Queue) {
        self.awaiting_compaction
            .retain(|awaiting| match &awaiting.stage {
                CompactionStage::Finishing(finished) => !finished.load(Ordering::Acquire),
                _ => true,
            });
        let mut finishing: Option<Arc<AtomicBool>> = None;
        for awaiting in &mut self.awaiting_compaction {
            let index = awaiting.handle.index as usize;
            let Some(held) = &mut self.blases[index] else {
                continue;
            };
            match &awaiting.stage {
                CompactionStage::Recorded => {
                    let prepared = Arc::new(OnceLock::new());
                    let outcome = prepared.clone();
                    held.blas.prepare_compaction_async(move |result| {
                        let _ = outcome.set(result.is_ok());
                    });
                    awaiting.stage = CompactionStage::Building(prepared);
                }
                CompactionStage::Building(prepared) => {
                    let Some(&built) = prepared.get() else {
                        continue;
                    };
                    if built && held.blas.ready_for_compaction() {
                        held.blas = queue.compact_blas(&held.blas);
                        held.compacted = true;
                        self.uncompacted_blas_bytes -= held.built_bytes;
                        self.compacted_blas_bytes += held.built_bytes;
                    } else {
                        tracing::warn!(
                            mesh = awaiting.handle.index,
                            "BLAS not compacted: not ready after its build"
                        );
                    }
                    let finished = finishing.get_or_insert_with(Arc::default).clone();
                    awaiting.stage = CompactionStage::Finishing(finished);
                }
                CompactionStage::Finishing(_) => {}
            }
        }
        if let Some(finished) = finishing {
            self.charge_blases();
            // The copies wait in the queue's pending writes until a submit.
            queue.submit(std::iter::empty());
            queue.on_submitted_work_done(move || finished.store(true, Ordering::Release));
        }
    }

    fn get(&self, handle: MeshHandle) -> Option<&wgpu::Blas> {
        (self.blases[handle.index as usize].as_ref()).map(|held| &held.blas)
    }

    /// Drops the BLAS of `handle`'s Mesh, if it has one.
    fn remove(&mut self, handle: MeshHandle) {
        let Some(held) = self.blases[handle.index as usize].take() else {
            return;
        };
        self.awaiting_compaction
            .retain(|awaiting| awaiting.handle != handle);
        if held.compacted {
            self.compacted_blas_bytes -= held.built_bytes;
        } else {
            self.uncompacted_blas_bytes -= held.built_bytes;
        }
        self.charge_blases();
    }

    fn charge_blases(&mut self) {
        let compacted_bytes =
            (self.compacted_blas_bytes as f64 * self.compacted_blas_fraction).round() as u64;
        let bytes = compacted_bytes + self.uncompacted_blas_bytes;
        self.blas_charge
            .set(GpuMemoryKind::AccelerationStructures, bytes);
    }
}

/// A Mesh's BLAS, and its bytes as built, compacted or not.
struct HeldBlas {
    blas: wgpu::Blas,
    built_bytes: u64,
    compacted: bool,
}

/// A Mesh whose BLAS the GPU has not finished building and compacting.
struct AwaitingCompaction {
    handle: MeshHandle,
    deferred: bool,
    stage: CompactionStage,
}

enum CompactionStage {
    /// Its build is recorded into a staging, its compaction not prepared.
    Recorded,
    /// Its compaction is prepared: whether it may be compacted, once the
    /// GPU has built it.
    Building(Arc<OnceLock<bool>>),
    /// Its compacted copy, if any, is submitted: whether the GPU has
    /// finished every submission up to that one.
    Finishing(Arc<AtomicBool>),
}

/// The Meshes loaded by Asset ID for a shared use, by Handle: the Mesh pool
/// frees the Mesh of each Handle `free_least_recently_used` gives back.
#[derive(Default)]
struct SharedMeshes {
    /// Each Mesh loaded by Asset ID for a shared use.
    asset_handles: HashMap<(AssetId, MeshUse), SharedMesh>,
    /// The shared Meshes no load uses any more, which stay loaded until a
    /// refused load frees them.
    unused: Unused<(AssetId, MeshUse)>,
    /// The Asset IDs of the Meshes freed since `take_freed`.
    freed: Vec<AssetId>,
    /// Meshes freed to make room since `take_frame_frees`.
    frame_frees: usize,
    /// Of `frame_frees`, those `free_least_recently_used` made, which stop
    /// once they reach `ENTRIES_FREED_PER_FRAME`.
    capped_frees: usize,
    /// Meshes `load_asset` refused since `take_refusals`.
    refusals: u32,
}

impl SharedMeshes {
    /// The Handle of the Mesh `id` kept for `mesh_use`, counting one more
    /// user of it.
    fn add_user(&mut self, id: AssetId, mesh_use: MeshUse) -> Option<MeshHandle> {
        let shared = self.asset_handles.get_mut(&(id, mesh_use))?;
        shared.users += 1;
        if let Some(since) = shared.unused_since.take() {
            self.unused.remove(since);
        }
        Some(shared.handle)
    }

    fn handle(&self, id: AssetId, mesh_use: MeshUse) -> Option<MeshHandle> {
        (self.asset_handles.get(&(id, mesh_use))).map(|shared| shared.handle)
    }

    /// Counts one user fewer of the Mesh `id` kept for `mesh_use`; one left
    /// with none stays kept, the most recently used of the unused Meshes.
    fn remove_user(&mut self, id: AssetId, mesh_use: MeshUse) {
        let Some(shared) = self.asset_handles.get_mut(&(id, mesh_use)) else {
            return;
        };
        if shared.users == 0 {
            return;
        }
        shared.users -= 1;
        if shared.users == 0 {
            shared.unused_since = Some(self.unused.push((id, mesh_use)));
        }
    }

    #[cfg(test)]
    fn users(&self, id: AssetId, mesh_use: MeshUse) -> u32 {
        self.asset_handles
            .get(&(id, mesh_use))
            .map_or(0, |shared| shared.users)
    }

    /// Keeps `handle`, the Mesh `id` just loaded for `mesh_use`, for
    /// `add_user` with one user, and `materials`, the Material Asset IDs its
    /// Primitives name, unless the Mesh is bent.
    fn insert(
        &mut self,
        id: AssetId,
        mesh_use: MeshUse,
        handle: MeshHandle,
        materials: impl IntoIterator<Item = AssetId>,
    ) {
        if !mesh_use.shared() {
            return;
        }
        let shared = SharedMesh {
            handle,
            users: 1,
            unused_since: None,
            materials: materials.into_iter().collect(),
        };
        self.asset_handles.insert((id, mesh_use), shared);
    }

    fn count_refusal(&mut self) {
        self.refusals += 1;
    }

    /// Forgets the least recently used unused Mesh, kept for `mesh_use` when
    /// one is given, pushing its Material Asset IDs onto `released_materials`,
    /// and returns its Handle; None when none is unused or its frees since
    /// `take_frame_frees` reached `ENTRIES_FREED_PER_FRAME`.
    fn free_least_recently_used(
        &mut self,
        mesh_use: Option<MeshUse>,
        released_materials: &mut Vec<AssetId>,
    ) -> Option<MeshHandle> {
        if self.capped_frees >= ENTRIES_FREED_PER_FRAME {
            return None;
        }
        let handle = self.free_past_the_frames_cap(mesh_use, released_materials)?;
        self.capped_frees += 1;
        Some(handle)
    }

    /// `free_least_recently_used`, whatever the frame freed already.
    fn free_past_the_frames_cap(
        &mut self,
        mesh_use: Option<MeshUse>,
        released_materials: &mut Vec<AssetId>,
    ) -> Option<MeshHandle> {
        let wanted = |&(_, loaded_for): &(AssetId, MeshUse)| {
            mesh_use.is_none_or(|mesh_use| mesh_use == loaded_for)
        };
        let key = self.unused.pop_least_recent_where(wanted)?;
        let shared = self
            .asset_handles
            .remove(&key)
            .expect("an unused Mesh is shared");
        released_materials.extend(shared.materials);
        self.freed.push(key.0);
        self.frame_frees += 1;
        Some(shared.handle)
    }

    fn take_freed(&mut self) -> Vec<AssetId> {
        std::mem::take(&mut self.freed)
    }

    fn take_frame_frees(&mut self) -> usize {
        self.capped_frees = 0;
        std::mem::take(&mut self.frame_frees)
    }

    fn take_refusals(&mut self) -> u32 {
        std::mem::take(&mut self.refusals)
    }
}

/// A Mesh loaded by Asset ID for a shared use: its Handle, how many loads
/// returned it, less those `remove_user` took back, when its last user left,
/// and the Material Asset IDs its Primitives name, which count it as a user.
struct SharedMesh {
    handle: MeshHandle,
    users: u32,
    unused_since: Option<u64>,
    materials: Vec<AssetId>,
}

/// Why `load_for` refused a Mesh.
#[derive(Debug)]
pub enum MeshRefusal {
    TableFull {
        capacity: u32,
    },
    /// The elements it needed of each Arena, and each one's longest free
    /// range, in `MeshPool::arenas` order.
    ArenaShort {
        counts: [usize; 5],
        longest_free_ranges: [u32; 5],
    },
}

impl MeshRefusal {
    pub fn log(self) {
        match self {
            MeshRefusal::TableFull { capacity } => {
                tracing::error!(capacity, "Mesh refused: the Mesh table is full");
            }
            MeshRefusal::ArenaShort {
                counts: [vertices, indices, meshlets, meshlet_vertices, triangles],
                longest_free_ranges:
                    [
                        longest_free_vertex_range,
                        longest_free_index_range,
                        longest_free_meshlet_range,
                        longest_free_meshlet_vertex_range,
                        longest_free_meshlet_triangle_range,
                    ],
            } => tracing::error!(
                vertices,
                indices,
                meshlets,
                meshlet_vertices,
                triangles,
                longest_free_vertex_range,
                longest_free_index_range,
                longest_free_meshlet_range,
                longest_free_meshlet_vertex_range,
                longest_free_meshlet_triangle_range,
                "Mesh refused: an Arena's longest free range is too short"
            ),
        }
    }
}

/// A pool's unused entries in the order their last users left, keyed by
/// the tick `push` returned, so the least recently used comes first.
pub(crate) struct Unused<Key> {
    order: BTreeMap<u64, Key>,
    next_tick: u64,
}

impl<Key> Default for Unused<Key> {
    fn default() -> Self {
        Self {
            order: BTreeMap::new(),
            next_tick: 0,
        }
    }
}

impl<Key> Unused<Key> {
    /// Adds `key` as the most recently used, returning its tick.
    pub(crate) fn push(&mut self, key: Key) -> u64 {
        let tick = self.next_tick;
        self.next_tick += 1;
        self.order.insert(tick, key);
        tick
    }

    /// Takes out the key `push` returned `tick` for.
    pub(crate) fn remove(&mut self, tick: u64) {
        self.order.remove(&tick);
    }

    /// Takes out the least recently used key that `wanted` holds for.
    pub(crate) fn pop_least_recent_where(&mut self, wanted: impl Fn(&Key) -> bool) -> Option<Key> {
        let tick = *self.order.iter().find(|(_, key)| wanted(key))?.0;
        self.order.remove(&tick)
    }
}

/// What freeing a loaded Mesh gives back: its range of each Arena, in
/// `MeshPool::arenas` order.
struct MeshAllocation {
    ranges: [offset_allocator::Allocation; 5],
    /// Its widest Primitive's radius, where every Primitive of its LOD 0 is thin.
    thin_radius_metres: Option<f32>,
    far_proxy: bool,
}

/// The indices of a pool's table, each with the generation its Handles
/// carry: a freed index's generation moves on, so no earlier Handle finds
/// the entry a later take puts there.
#[derive(Default)]
pub(crate) struct Generations {
    indices: Vec<IndexGeneration>,
    free: Vec<u32>,
    frees: u64,
}

#[derive(Clone, Copy)]
struct IndexGeneration {
    generation: u32,
    live: bool,
}

impl Generations {
    /// Whether `capacity` indices are live, so `take` must not be called.
    pub(crate) fn full(&self, capacity: u32) -> bool {
        self.free.is_empty() && self.indices.len() as u32 >= capacity
    }

    /// A free index, the last freed or else a fresh one, made live, and its
    /// generation.
    pub(crate) fn take(&mut self) -> (u32, u32) {
        let index = self.free.pop().unwrap_or_else(|| {
            self.indices.push(IndexGeneration {
                generation: 0,
                live: false,
            });
            self.indices.len() as u32 - 1
        });
        let taken = &mut self.indices[index as usize];
        taken.live = true;
        (index, taken.generation)
    }

    /// Whether `index` is live in `generation`.
    pub(crate) fn live(&self, index: u32, generation: u32) -> bool {
        self.live_generation(index) == Some(generation)
    }

    /// The generation `index` is live in, or None when it is free.
    pub(crate) fn live_generation(&self, index: u32) -> Option<u32> {
        let held = self.indices.get(index as usize)?;
        held.live.then_some(held.generation)
    }

    /// Frees `index` when it is live in `generation`, moving its generation
    /// on; false, changing nothing, otherwise.
    pub(crate) fn free(&mut self, index: u32, generation: u32) -> bool {
        if !self.live(index, generation) {
            return false;
        }
        let freed = &mut self.indices[index as usize];
        freed.live = false;
        freed.generation = freed.generation.wrapping_add(1);
        self.free.push(index);
        self.frees += 1;
        true
    }

    /// Indices freed since the first take.
    pub(crate) fn frees(&self) -> u64 {
        self.frees
    }
}

/// The elements `mesh`, loaded for `mesh_use`, takes in each Arena, in the
/// order of `PoolCapacities`' Arenas.
pub(crate) fn arena_elements(mesh: &CookedMesh, mesh_use: MeshUse) -> [usize; 5] {
    let meshlets = || {
        drawn_lods(mesh, mesh_use)
            .flat_map(|(_, _, primitives)| primitives)
            .flat_map(|primitive| &primitive.meshlets)
    };
    // Only BLAS builds and the Probe update's hits, on traced Meshes alone, read the index stream.
    let indices = if mesh_use.traced() {
        mesh.indices.len()
    } else {
        0
    };
    [
        mesh.vertices.len(),
        indices,
        meshlets().count(),
        meshlets().map(|meshlet| meshlet.vertices.len()).sum(),
        meshlets().map(|meshlet| meshlet.triangles.len()).sum(),
    ]
}

/// Each of `mesh`'s Primitives' LOD 0 surface area in mesh space, in
/// Primitive order.
fn primitive_areas(mesh: &CookedMesh) -> Vec<f32> {
    let position = |index: u32| glam::Vec3::from(mesh.vertices[index as usize].position);
    (mesh.primitives.iter())
        .map(|primitive| {
            let first_index = primitive.first_index as usize;
            let indices = &mesh.indices[first_index..][..primitive.index_count as usize];
            let triangles = indices.as_chunks::<3>().0.iter();
            let area = |&[first, second, third]: &[u32; 3]| {
                let first_edge = position(second) - position(first);
                first_edge.cross(position(third) - position(first)).length() / 2.0
            };
            triangles.map(area).sum()
        })
        .collect()
}

/// The LODs of `mesh` whose Meshlets a load for `mesh_use` keeps, as
/// `CookedMesh::lods` gives them: every LOD of a Mesh a pass draws, else none.
fn drawn_lods(
    mesh: &CookedMesh,
    mesh_use: MeshUse,
) -> impl Iterator<Item = (f32, &[u32], &[CookedPrimitive])> {
    let lod_count = if mesh_use.drawn() { usize::MAX } else { 0 };
    mesh.lods().take(lod_count)
}

/// A range of each of `counts` elements in each of `arenas`, or None, with
/// every Arena as it was, when one's longest free range is too short.
fn allocate_all<const N: usize>(
    mut arenas: [&mut Arena; N],
    counts: [usize; N],
) -> Option<[offset_allocator::Allocation; N]> {
    let mut ranges = Vec::with_capacity(N);
    for (arena, count) in arenas.iter_mut().zip(counts) {
        match arena.allocate(count) {
            Some(range) => ranges.push(range),
            None => break,
        }
    }
    if ranges.len() < N {
        for (arena, range) in arenas.iter_mut().zip(ranges) {
            arena.free(range);
        }
        return None;
    }
    ranges.try_into().ok()
}

/// A GPU buffer of fixed capacity, never grown, sub-allocated in ranges of
/// elements by `offset-allocator` (ADR 0017).
struct Arena {
    buffer: Counted<wgpu::Buffer>,
    allocator: offset_allocator::Allocator,
    element_bytes: u64,
    bytes_in_use: u64,
}

impl Arena {
    fn new(
        device: &wgpu::Device,
        memory: &GpuMemory,
        label: &str,
        usage: wgpu::BufferUsages,
        element_bytes: u64,
        capacity_bytes: u64,
    ) -> Self {
        // wgpu-hal's largest buffer on DX12, and on Linux and Android Vulkan
        // other than NVIDIA's (ADR 0017).
        assert!(
            capacity_bytes < 1 << 31,
            "an Arena of {capacity_bytes} bytes is past 2^31 - 1"
        );
        Self {
            buffer: memory.create_buffer(
                device,
                GpuMemoryKind::GeometryArenas,
                &wgpu::BufferDescriptor {
                    label: Some(label),
                    size: capacity_bytes,
                    usage: usage | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                },
            ),
            allocator: offset_allocator::Allocator::new((capacity_bytes / element_bytes) as u32),
            element_bytes,
            bytes_in_use: 0,
        }
    }

    /// A range of `count` elements, or None when `longest_free_range` is
    /// shorter.
    fn allocate(&mut self, count: usize) -> Option<offset_allocator::Allocation> {
        let allocation = self.allocator.allocate(u32::try_from(count).ok()?)?;
        self.bytes_in_use +=
            u64::from(self.allocator.allocation_size(allocation)) * self.element_bytes;
        Some(allocation)
    }

    fn free(&mut self, allocation: offset_allocator::Allocation) {
        self.bytes_in_use -=
            u64::from(self.allocator.allocation_size(allocation)) * self.element_bytes;
        self.allocator.free(allocation);
    }

    /// Writes `bytes` from element `first_element` on.
    fn write(&self, staging: &mut LoadStaging, first_element: u32, bytes: &[u8]) {
        let offset = u64::from(first_element) * self.element_bytes;
        staging.write(&self.buffer, offset, bytes);
    }

    /// Elements in the longest range `allocate` can return.
    fn longest_free_range(&self) -> u32 {
        self.allocator.storage_report().largest_free_region
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use std::io::Write;
    use std::sync::{Arc, LazyLock, Mutex};

    use super::*;
    use crate::assets::material::MaterialData;
    use crate::bench::grouped;
    use crate::capture::submit_and_map;
    use crate::cooked::{CookedLod, CookedMeshlet};
    use crate::gpu::GpuContext;
    use crate::stats::gpu_memory::tests::gpu_memory;

    /// Room for four 28-byte vertices, or 28 indices.
    const CAPACITY: u64 = 4 * 28;

    pub(crate) const ADR_0017: &str = include_str!(
        "../../docs/adr/0017-textures-stream-by-mip-geometry-lives-in-fixed-arenas.md"
    );

    /// The checked-in capacities with every Arena of `bytes`.
    fn arenas_of(bytes: u64) -> PoolCapacities {
        PoolCapacities {
            vertex_arena_bytes: bytes,
            index_arena_bytes: bytes,
            meshlet_arena_bytes: bytes,
            meshlet_vertex_arena_bytes: bytes,
            meshlet_triangle_arena_bytes: bytes,
            ..PoolCapacities::checked_in()
        }
    }

    #[test]
    fn the_checked_in_budgets_give_these_pool_capacities() {
        let capacities = PoolCapacities::checked_in();
        assert_eq!(
            capacities,
            PoolCapacities {
                vertex_arena_bytes: 55_197_040,
                index_arena_bytes: 10_905_188,
                meshlet_arena_bytes: 922_744,
                meshlet_vertex_arena_bytes: 11_156_848,
                meshlet_triangle_arena_bytes: 5_704_252,
                meshes: 16_371,
                materials: 222,
                far_proxy_materials: 285,
                texture_classes_per_channel: 13_107,
            }
        );
        let vertex_arena_bytes = grouped(capacities.vertex_arena_bytes as f64, 0);
        let mesh_bytes = grouped(GEOMETRY_BYTES_PER_MESH as f64, 0);
        let material_bytes = grouped(TEXTURE_POOL_BYTES_PER_MATERIAL as f64, 0);
        for quote in [
            format!("the vertex Arena at {vertex_arena_bytes} bytes"),
            format!("an entry per {mesh_bytes} bytes"),
            format!("an entry per {material_bytes} bytes"),
        ] {
            assert!(ADR_0017.contains(&quote), "ADR 0017 lacks `{quote}`");
        }
    }

    /// Budgets for two Meshes make a Mesh table of two and Arenas in their
    /// shares of 10,248 bytes: a third triangle, which the Arenas have room
    /// for, is refused and logged.
    #[test]
    fn a_mesh_past_the_mesh_table_its_budget_sizes_is_refused() {
        let Some(context) = gpu_context() else {
            return;
        };
        let capacities = PoolCapacities::from_budgets(&GpuMemoryBudgets {
            geometry_arenas: 2 * GEOMETRY_BYTES_PER_MESH,
            ..GpuMemoryBudgets::each(0)
        });
        let mut staging = LoadStaging::new(context.device.clone());
        let memory = gpu_memory(&context);
        let mut pool = MeshPool::new(&context.device, &memory, &capacities);
        let bytes_by_kind = memory.bytes_by_kind();
        assert_eq!(bytes_by_kind[GpuMemoryKind::GeometryArenas as usize], 10240);
        assert_eq!(
            bytes_by_kind[GpuMemoryKind::SceneAndPassBuffers as usize],
            2 * size_of::<MeshData>() as u64
        );
        let triangle = mesh(3, vec![0, 1, 2]);
        for _ in 0..2 {
            load(&mut pool, &mut staging, &triangle, &[None]).expect("a triangle fits");
        }
        let (handle, log) = logged(|| load(&mut pool, &mut staging, &triangle, &[None]));
        assert!(handle.is_none(), "a Mesh past the Mesh table loaded");
        assert!(
            log.contains("the Mesh table is full"),
            "not logged: {log:?}"
        );
    }

    /// A one-Primitive Mesh of `vertex_count` vertices and `indices`, its
    /// whole triangles one Meshlet.
    pub(crate) fn mesh(vertex_count: usize, indices: Vec<u32>) -> CookedMesh {
        let (triangles, _) = indices.as_chunks::<3>();
        let meshlets = CookedMeshlet::split(triangles, [triangles.len()]).expect("one Meshlet");
        CookedMesh {
            vertices: vec![CookedVertex::default(); vertex_count],
            primitives: vec![CookedPrimitive {
                first_index: 0,
                index_count: indices.len() as u32,
                material: None,
                texel_density: 0.0,
                thin_radius_metres: None,
                meshlets,
            }],
            indices,
            coarser_lods: Vec::new(),
            bounds: [[0.0; 3]; 2],
        }
    }

    /// Loads `mesh` into `pool` to be drawn and traced, as `load_for` loads
    /// it, its refusal logged.
    pub(crate) fn load(
        pool: &mut MeshPool,
        staging: &mut LoadStaging,
        mesh: &CookedMesh,
        materials: &[Option<MaterialHandle>],
    ) -> Option<MeshHandle> {
        pool.load_for(staging, mesh, materials, MeshUse::DrawnAndTraced, false)
            .map_err(MeshRefusal::log)
            .ok()
    }

    #[test]
    fn a_mesh_loaded_twice_keeps_one_entry_unless_it_is_bent() {
        let Some(context) = gpu_context() else {
            return;
        };
        let mut staging = LoadStaging::new(context.device.clone());
        let mut pool = MeshPool::new(
            &context.device,
            &gpu_memory(&context),
            &PoolCapacities::checked_in(),
        );
        let triangle = mesh(3, vec![0, 1, 2]);
        let mut load = |id, mesh_use| {
            pool.load_asset(
                &mut staging,
                AssetId(id),
                &triangle,
                &[None],
                mesh_use,
                false,
                &mut Vec::new(),
            )
            .expect("a triangle fits")
            .index
        };
        let handles = [
            MeshUse::DrawnAndTraced,
            MeshUse::DrawnAndTraced,
            MeshUse::Traced,
            MeshUse::Traced,
            MeshUse::Drawn,
            MeshUse::Drawn,
            MeshUse::Refitted,
            MeshUse::Refitted,
        ]
        .map(|mesh_use| load(1, mesh_use));
        let other = load(2, MeshUse::DrawnAndTraced);

        assert_eq!(handles, [0, 0, 1, 1, 2, 3, 4, 5]);
        assert_eq!(other, 6);
        assert_eq!(pool.allocations.len(), 7);
    }

    /// A Mesh of two Primitives, loaded after another Mesh, reaches the
    /// tables as the GPU reads them: its entry at its Handle, then each of
    /// its Meshlets, its Thin Primitive's last, with its Primitive's Material
    /// ID and thin radius, whose triangles' corners pull the Mesh's own
    /// vertices from the vertex Arena, each Primitive's in cooked order.
    #[test]
    fn a_meshs_meshlets_reach_the_tables_with_their_primitives_material_ids_thin_ones_last() {
        let Some(context) = gpu_context() else {
            return;
        };
        let mut staging = LoadStaging::new(context.device.clone());
        let mut pool = MeshPool::new(
            &context.device,
            &gpu_memory(&context),
            &PoolCapacities::checked_in(),
        );
        load(&mut pool, &mut staging, &mesh(3, vec![0, 1, 2]), &[None]).expect("a triangle fits");
        // Each vertex's x is its index, so a pulled vertex names itself.
        let vertex = |x| CookedVertex {
            position: [x, 1.0, 2.0],
            ..CookedVertex::default()
        };
        let indices = vec![0, 1, 2, 2, 1, 3];
        let primitive = |first_index: usize| CookedPrimitive {
            first_index: first_index as u32,
            index_count: 3,
            material: None,
            texel_density: first_index as f32,
            thin_radius_metres: (first_index == 0).then_some(0.5),
            meshlets: CookedMeshlet::split(&[[0, 1, 2], [2, 1, 3]][first_index / 3..][..1], [1])
                .expect("one Meshlet"),
        };
        let two_primitives = CookedMesh {
            vertices: (0..4).map(|index| vertex(index as f32)).collect(),
            indices: indices.clone(),
            primitives: vec![primitive(0), primitive(3)],
            coarser_lods: Vec::new(),
            bounds: [[-1.0, -2.0, -3.0], [4.0, 5.0, 6.0]],
        };
        let material = MaterialHandle {
            index: 5,
            generation: 0,
        };
        let handle = load(
            &mut pool,
            &mut staging,
            &two_primitives,
            &[Some(material), None],
        )
        .expect("the Mesh fits");
        staging.submit(&context.queue);
        assert_eq!(pool.get(handle).unwrap().texel_densities, [0.0, 3.0]);
        assert_eq!(pool.thin_radius_metres(handle), None);

        let mesh_table: Vec<MeshData> = read_storage(&context, &pool.mesh_table, 2);
        let mesh_data = mesh_table[handle.index as usize];
        assert_eq!(mesh_data.lod_count, 1);
        assert_eq!(
            (mesh_data.meshlet_counts[0], mesh_data.triangle_counts[0]),
            (2, 2)
        );
        assert_eq!(mesh_data.thin_triangle_counts[0], 1);
        assert_eq!(
            [mesh_data.bounds_min, mesh_data.bounds_max],
            two_primitives.bounds
        );
        let meshlets: Vec<MeshletData> = read_storage(&context, &pool.meshlet_arena.buffer, 64);
        let meshlet_vertices: Vec<u32> =
            read_storage(&context, &pool.meshlet_vertex_arena.buffer, 64);
        let triangles: Vec<u32> = read_storage(&context, &pool.meshlet_triangle_arena.buffer, 64);
        let vertices: Vec<CookedVertex> = read_storage(&context, &pool.vertex_arena.buffer, 64);
        let mut pulled = Vec::new();
        for (meshlet_in_mesh, (material_id, thin_radius_metres)) in
            [(NO_MATERIAL, 0.0), (material.index(), 0.5)]
                .into_iter()
                .enumerate()
        {
            let meshlet = meshlets[mesh_data.first_meshlets[0] as usize + meshlet_in_mesh];
            assert_eq!(meshlet.material_id, material_id);
            assert_eq!(meshlet.thin_radius_metres, thin_radius_metres);
            assert_eq!(
                meshlet.first_triangle,
                mesh_data.first_triangles[0] + meshlet_in_mesh as u32
            );
            let corners = triangles[meshlet.first_triangle as usize].to_le_bytes();
            for &corner in &corners[..3] {
                let vertex = meshlet_vertices[(meshlet.first_vertex + u32::from(corner)) as usize];
                pulled.push(vertices[vertex as usize].position[0] as u32);
            }
        }
        assert_eq!(pulled, [&indices[3..], &indices[..3]].concat());
    }

    /// A Mesh's Bounce colour weighs each Primitive's Material by its
    /// Primitive's area: 9 m² of red and 1 m² of blue give 0.9 red and 0.1
    /// blue, not half of each.
    #[test]
    fn a_meshs_bounce_colour_weighs_its_primitives_materials_by_area() {
        let Some(context) = gpu_context() else {
            return;
        };
        let memory = gpu_memory(&context);
        let capacities = PoolCapacities::checked_in();
        let mut staging = LoadStaging::new(context.device.clone());
        let mut mesh_pool = MeshPool::new(&context.device, &memory, &capacities);
        let mut material_pool =
            MaterialPool::new(&context.device, &memory, &mut staging, &capacities, false);
        let mut material_of = |base_color| {
            let data = MaterialData {
                base_color,
                ..bytemuck::Zeroable::zeroed()
            };
            material_pool.insert(&mut staging, data)
        };
        let materials = [
            material_of([1.0, 0.0, 0.0, 1.0]),
            material_of([0.0, 0.0, 1.0, 1.0]),
        ];
        let right_triangle = |width: f32, height: f32| {
            [[0.0, 0.0, 0.0], [width, 0.0, 0.0], [0.0, height, 0.0]].map(|position| CookedVertex {
                position,
                ..CookedVertex::default()
            })
        };
        let primitive = |first_index: u32| CookedPrimitive {
            first_index,
            index_count: 3,
            material: None,
            texel_density: 0.0,
            thin_radius_metres: None,
            meshlets: CookedMeshlet::split(&[[first_index, first_index + 1, first_index + 2]], [1])
                .expect("one Meshlet"),
        };
        let two_areas = CookedMesh {
            vertices: [right_triangle(6.0, 3.0), right_triangle(2.0, 1.0)].concat(),
            indices: (0..6).collect(),
            primitives: vec![primitive(0), primitive(3)],
            coarser_lods: Vec::new(),
            bounds: [[0.0; 3], [6.0, 3.0, 0.0]],
        };
        let handle =
            load(&mut mesh_pool, &mut staging, &two_areas, &materials).expect("the Mesh fits");

        let expected = BounceColour {
            diffuse_colour: glam::vec3(0.9, 0.0, 0.1),
            emissive: glam::Vec3::ZERO,
        };
        assert_eq!(
            mesh_pool.bounce_colour(handle.index, &material_pool),
            expected.packed()
        );
    }

    /// A Mesh loaded after a refitted one, so that its index and ranges are not
    /// the first, gives back its Arena ranges and its BLAS's bytes when freed;
    /// the next Mesh loaded takes its index in a new generation, which the
    /// freed Handle does not find, and its entry in the Mesh table is the new
    /// one.
    #[test]
    fn a_freed_meshs_index_takes_the_next_mesh_and_refuses_the_old_handle() {
        let Some(context) = gpu_context() else {
            return;
        };
        let memory = gpu_memory(&context);
        let acceleration_structure_bytes =
            || memory.bytes_by_kind()[GpuMemoryKind::AccelerationStructures as usize];
        let mut staging = LoadStaging::new(context.device.clone());
        let mut pool = MeshPool::new(&context.device, &memory, &PoolCapacities::checked_in());
        pool.load_for(
            &mut staging,
            &mesh(3, vec![0, 1, 2]),
            &[None],
            MeshUse::Refitted,
            false,
        )
        .expect("a triangle fits");
        let arena_bytes_in_use = pool.arena_bytes_in_use();
        let blas_bytes = acceleration_structure_bytes();
        let freed = pool
            .load_asset(
                &mut staging,
                AssetId(1),
                &mesh(4, vec![0, 1, 2, 2, 1, 3]),
                &[None],
                MeshUse::DrawnAndTraced,
                false,
                &mut Vec::new(),
            )
            .expect("a quad fits");
        let quad_arena_bytes = pool.arena_bytes_in_use() - arena_bytes_in_use;
        assert!(acceleration_structure_bytes() > blas_bytes);

        pool.remove_user(AssetId(1), MeshUse::DrawnAndTraced);
        pool.free_least_recently_used(None, &mut Vec::new());
        assert_eq!(pool.arena_bytes_in_use(), arena_bytes_in_use);
        assert_eq!(acceleration_structure_bytes(), blas_bytes);
        assert!(pool.get(freed).is_none() && pool.blas(freed).is_none());
        assert_eq!(pool.handle_at(freed.index), None);
        assert_eq!(pool.users(AssetId(1), MeshUse::DrawnAndTraced), 0);
        assert_eq!(pool.meshes().frees(), 1);

        let mut bounds = [[0.0; 3], [1.0; 3]];
        let mut replacement = mesh(4, vec![0, 1, 2, 2, 1, 3]);
        replacement.bounds = bounds;
        let loaded = load(&mut pool, &mut staging, &replacement, &[None]).expect("a quad fits");
        assert_eq!(loaded.index, freed.index);
        assert_ne!(loaded, freed);
        assert!(pool.get(freed).is_none() && pool.blas(freed).is_none());
        assert!(pool.get(loaded).is_some() && pool.blas(loaded).is_some());
        assert_eq!(pool.handle_at(loaded.index), Some(loaded));
        assert_eq!(
            pool.arena_bytes_in_use(),
            arena_bytes_in_use + quad_arena_bytes
        );
        staging.submit(&context.queue);
        let mesh_table: Vec<MeshData> = read_storage(&context, &pool.mesh_table, 2);
        let entry = mesh_table[loaded.index as usize];
        bounds = [entry.bounds_min, entry.bounds_max];
        assert_eq!(bounds, replacement.bounds);
        assert_eq!(entry.triangle_counts[0], 2);
    }

    /// A Mesh of two Primitives and two LODs, the coarser keeping no triangle
    /// of the second Primitive, loaded after another Mesh, reaches the tables
    /// with each LOD's Meshlets, whose corners pull that LOD's triangles and
    /// which keep their Primitives' Material IDs, each LOD's ranges and LOD
    /// error in its entry, and LOD 0's indices alone in the index Arena;
    /// freed, it gives every range back. Loaded to be traced alone, it keeps
    /// no LOD.
    #[test]
    fn a_mesh_loads_every_lods_meshlets_and_frees_them_with_it() {
        let Some(context) = gpu_context() else {
            return;
        };
        let mut staging = LoadStaging::new(context.device.clone());
        let mut pool = MeshPool::new(
            &context.device,
            &gpu_memory(&context),
            &PoolCapacities::checked_in(),
        );
        load(&mut pool, &mut staging, &mesh(3, vec![0, 1, 2]), &[None]).expect("a triangle fits");
        let arena_bytes_in_use = pool.arena_bytes_in_use();
        let index_arena_bytes_in_use = pool.index_arena.bytes_in_use;
        let primitive = |first_index: u32, triangles: &[[u32; 3]]| CookedPrimitive {
            first_index,
            index_count: 3 * triangles.len() as u32,
            material: None,
            texel_density: 0.0,
            thin_radius_metres: None,
            meshlets: CookedMeshlet::split(
                triangles,
                (!triangles.is_empty()).then_some(triangles.len()),
            )
            .expect("one Meshlet, or none"),
        };
        let lod_indices = [vec![0, 1, 2, 2, 1, 3], vec![0, 1, 3]];
        let two_lods = CookedMesh {
            // Each vertex's x is its index, so a pulled vertex names itself.
            vertices: (0..4)
                .map(|index| CookedVertex {
                    position: [index as f32, 0.0, 0.0],
                    ..CookedVertex::default()
                })
                .collect(),
            indices: lod_indices[0].clone(),
            primitives: vec![primitive(0, &[[0, 1, 2]]), primitive(3, &[[2, 1, 3]])],
            coarser_lods: vec![CookedLod {
                error_metres: 0.5,
                indices: lod_indices[1].clone(),
                primitives: vec![primitive(0, &[[0, 1, 3]]), primitive(3, &[])],
            }],
            bounds: [[0.0; 3]; 2],
        };
        assert_eq!(
            MeshPool::written_bytes(&two_lods, MeshUse::DrawnAndTraced),
            (4 * size_of::<CookedVertex>()
                + 6 * 4
                + 3 * size_of::<MeshletData>()
                + 3 * 3 * 4
                + 3 * 4
                + size_of::<MeshData>()) as u64
        );
        let material = MaterialHandle {
            index: 5,
            generation: 0,
        };
        let materials = [Some(material), None];
        let handle = pool
            .load_asset(
                &mut staging,
                AssetId(1),
                &two_lods,
                &materials,
                MeshUse::DrawnAndTraced,
                false,
                &mut Vec::new(),
            )
            .expect("two triangles fit");
        staging.submit(&context.queue);
        assert_eq!(
            pool.index_arena.bytes_in_use - index_arena_bytes_in_use,
            6 * 4
        );

        let mesh_data =
            read_storage::<MeshData>(&context, &pool.mesh_table, 2)[handle.index as usize];
        assert_eq!(mesh_data.lod_count, 2);
        assert_eq!(mesh_data.meshlet_counts, [2, 1, 0, 0, 0, 0, 0, 0]);
        assert_eq!(mesh_data.triangle_counts, [2, 1, 0, 0, 0, 0, 0, 0]);
        assert_eq!(mesh_data.lod_errors_metres[..2], [0.0, 0.5]);
        let meshlets: Vec<MeshletData> = read_storage(&context, &pool.meshlet_arena.buffer, 64);
        let meshlet_vertices: Vec<u32> =
            read_storage(&context, &pool.meshlet_vertex_arena.buffer, 64);
        let triangles: Vec<u32> = read_storage(&context, &pool.meshlet_triangle_arena.buffer, 64);
        let vertices: Vec<CookedVertex> = read_storage(&context, &pool.vertex_arena.buffer, 64);
        let lod_material_ids = [vec![material.index(), NO_MATERIAL], vec![material.index()]];
        for (lod, (indices, material_ids)) in lod_indices.iter().zip(&lod_material_ids).enumerate()
        {
            let first_meshlet = mesh_data.first_meshlets[lod] as usize;
            let lod_meshlets = &meshlets[first_meshlet..][..mesh_data.meshlet_counts[lod] as usize];
            assert_eq!(
                lod_meshlets[0].first_triangle,
                mesh_data.first_triangles[lod]
            );
            let mut pulled = Vec::new();
            for (meshlet, &material_id) in lod_meshlets.iter().zip(material_ids) {
                assert_eq!(meshlet.material_id, material_id, "LOD {lod}");
                for triangle in 0..meshlet.triangle_count {
                    let corners =
                        triangles[(meshlet.first_triangle + triangle) as usize].to_le_bytes();
                    for &corner in &corners[..3] {
                        let vertex =
                            meshlet_vertices[(meshlet.first_vertex + u32::from(corner)) as usize];
                        pulled.push(vertices[vertex as usize].position[0] as u32);
                    }
                }
            }
            assert_eq!(&pulled, indices, "LOD {lod}");
        }

        pool.remove_user(AssetId(1), MeshUse::DrawnAndTraced);
        pool.free_least_recently_used(None, &mut Vec::new());
        assert_eq!(pool.arena_bytes_in_use(), arena_bytes_in_use);

        let meshlet_bytes_in_use = pool.meshlet_arena.bytes_in_use;
        let traced = pool
            .load_for(&mut staging, &two_lods, &materials, MeshUse::Traced, false)
            .expect("two triangles fit");
        staging.submit(&context.queue);
        assert_eq!(pool.meshlet_arena.bytes_in_use, meshlet_bytes_in_use);
        let traced_data =
            read_storage::<MeshData>(&context, &pool.mesh_table, 2)[traced.index as usize];
        assert_eq!(traced_data.lod_count, 0);
        assert_eq!(traced_data.meshlet_counts, [0; 8]);
    }

    /// Arenas full of Meshes whose last users left: the next load frees the
    /// one whose last user left first, takes its ranges and succeeds, giving
    /// back the Material its Primitive named; the freed Handle finds nothing,
    /// and with every Mesh used again a load is refused.
    #[test]
    fn a_load_into_full_arenas_frees_the_least_recently_used_unused_mesh() {
        let Some(context) = gpu_context() else {
            return;
        };
        let mut staging = LoadStaging::new(context.device.clone());
        let mut pool = MeshPool::new(&context.device, &gpu_memory(&context), &arenas_of(CAPACITY));
        let mut released = Vec::new();
        let mut load = |pool: &mut MeshPool, released: &mut Vec<AssetId>, id| {
            let mut two_vertices = mesh(2, vec![0, 1, 1]);
            two_vertices.primitives[0].material = Some(AssetId(id + 100));
            let material = MaterialHandle {
                index: id as u32,
                generation: 0,
            };
            pool.load_asset(
                &mut staging,
                AssetId(id),
                &two_vertices,
                &[Some(material)],
                MeshUse::DrawnAndTraced,
                false,
                released,
            )
        };
        let first = load(&mut pool, &mut released, 1).expect("two vertices fit");
        let second = load(&mut pool, &mut released, 2).expect("two more fit");
        let second_vertices = pool.get(second).unwrap().vertices.clone();
        pool.remove_user(AssetId(2), MeshUse::DrawnAndTraced);
        pool.remove_user(AssetId(1), MeshUse::DrawnAndTraced);

        let third = load(&mut pool, &mut released, 3).expect("an unused Mesh is freed");
        assert!(pool.get(second).is_none() && pool.blas(second).is_none());
        assert!(pool.get(first).is_some());
        assert_eq!(pool.get(third).unwrap().vertices, second_vertices);
        assert_eq!(pool.add_user(AssetId(2), MeshUse::DrawnAndTraced), None);
        assert_eq!(released, [AssetId(102)]);
        assert_eq!(pool.take_freed(), [AssetId(2)]);

        assert_eq!(
            pool.add_user(AssetId(1), MeshUse::DrawnAndTraced),
            Some(first)
        );
        let (refused, log) = logged(|| load(&mut pool, &mut released, 4));
        assert!(refused.is_none(), "a Mesh in use was freed");
        assert!(log.contains("Mesh refused"), "not logged: {log:?}");
        assert!(pool.get(first).is_some() && pool.get(third).is_some());
        assert!(pool.take_freed().is_empty());
    }

    fn handle(index: u32) -> MeshHandle {
        MeshHandle {
            index,
            generation: 0,
        }
    }

    #[test]
    fn a_shared_mesh_counts_its_users_up_and_down_and_stays_kept_with_none() {
        let mut shared = SharedMeshes::default();
        shared.insert(AssetId(1), MeshUse::DrawnAndTraced, handle(7), []);
        let users = |shared: &SharedMeshes| shared.users(AssetId(1), MeshUse::DrawnAndTraced);
        assert_eq!(
            shared.add_user(AssetId(1), MeshUse::DrawnAndTraced),
            Some(handle(7))
        );
        assert_eq!(shared.add_user(AssetId(1), MeshUse::Traced), None);
        assert_eq!(users(&shared), 2);
        for users_left in [1, 0, 0] {
            shared.remove_user(AssetId(1), MeshUse::DrawnAndTraced);
            assert_eq!(users(&shared), users_left);
        }
        shared.remove_user(AssetId(2), MeshUse::DrawnAndTraced);
        assert_eq!(
            shared.handle(AssetId(1), MeshUse::DrawnAndTraced),
            Some(handle(7))
        );
        let mut released = Vec::new();
        assert_eq!(
            shared.free_least_recently_used(None, &mut released),
            Some(handle(7))
        );
        assert_eq!(shared.free_least_recently_used(None, &mut released), None);
    }

    #[test]
    fn the_least_recently_used_unused_mesh_is_freed_first_of_its_use_or_of_any() {
        let mut shared = SharedMeshes::default();
        let kept = [
            (1, MeshUse::DrawnAndTraced),
            (2, MeshUse::Traced),
            (3, MeshUse::DrawnAndTraced),
            (4, MeshUse::FarProxy),
        ];
        for (id, mesh_use) in kept {
            shared.insert(AssetId(id.into()), mesh_use, handle(id), []);
        }
        for (id, mesh_use) in [kept[2], kept[1], kept[0]] {
            shared.remove_user(AssetId(id.into()), mesh_use);
        }
        shared.add_user(AssetId(3), MeshUse::DrawnAndTraced);
        shared.remove_user(AssetId(3), MeshUse::DrawnAndTraced);

        let mut free = |mesh_use| shared.free_least_recently_used(mesh_use, &mut Vec::new());
        assert_eq!(free(Some(MeshUse::DrawnAndTraced)), Some(handle(1)));
        assert_eq!(free(Some(MeshUse::FarProxy)), None);
        assert_eq!(free(None), Some(handle(2)));
        assert_eq!(free(Some(MeshUse::Traced)), None);
        assert_eq!(free(None), Some(handle(3)));
        assert_eq!(free(None), None);
        assert_eq!(shared.take_freed(), [AssetId(1), AssetId(2), AssetId(3)]);
        assert_eq!(shared.handle(AssetId(1), MeshUse::DrawnAndTraced), None);
        assert_eq!(
            shared.add_user(AssetId(4), MeshUse::FarProxy),
            Some(handle(4))
        );
    }

    #[test]
    fn a_frame_frees_unused_meshes_up_to_its_cap_and_its_counts_renew_when_taken() {
        let mut shared = SharedMeshes::default();
        let cap = ENTRIES_FREED_PER_FRAME as u32;
        for index in 0..=cap + 2 {
            shared.insert(AssetId(index.into()), MeshUse::Traced, handle(index), []);
            shared.remove_user(AssetId(index.into()), MeshUse::Traced);
        }
        assert_eq!(
            shared.free_past_the_frames_cap(None, &mut Vec::new()),
            Some(handle(0))
        );
        let mut free = || shared.free_least_recently_used(None, &mut Vec::new());
        for index in 1..=cap {
            assert_eq!(free(), Some(handle(index)));
        }
        assert_eq!(free(), None);
        assert_eq!(
            shared.free_past_the_frames_cap(None, &mut Vec::new()),
            Some(handle(cap + 1))
        );
        assert_eq!(shared.take_frame_frees(), ENTRIES_FREED_PER_FRAME + 2);
        assert_eq!(
            shared.free_least_recently_used(None, &mut Vec::new()),
            Some(handle(cap + 2))
        );
        assert_eq!(shared.take_frame_frees(), 1);
        assert_eq!(shared.take_frame_frees(), 0);
        shared.count_refusal();
        shared.count_refusal();
        assert_eq!(shared.take_refusals(), 2);
        assert_eq!(shared.take_refusals(), 0);
    }

    #[test]
    fn a_freed_mesh_gives_back_the_material_asset_ids_its_primitives_name() {
        let mut shared = SharedMeshes::default();
        let materials = [AssetId(10), AssetId(11)];
        shared.insert(AssetId(1), MeshUse::DrawnAndTraced, handle(0), materials);
        shared.remove_user(AssetId(1), MeshUse::DrawnAndTraced);
        let mut released = vec![AssetId(9)];
        assert_eq!(
            shared.free_least_recently_used(None, &mut released),
            Some(handle(0))
        );
        assert_eq!(released, [AssetId(9), AssetId(10), AssetId(11)]);
        assert_eq!(shared.take_freed(), [AssetId(1)]);
        assert!(shared.take_freed().is_empty());
    }

    #[test]
    fn a_bent_mesh_is_never_kept_for_sharing() {
        let mut shared = SharedMeshes::default();
        let uses = [
            MeshUse::Drawn,
            MeshUse::Refitted,
            MeshUse::DrawnAndTraced,
            MeshUse::Traced,
            MeshUse::FarProxy,
        ];
        for (index, mesh_use) in (0..).zip(uses) {
            shared.insert(AssetId(1), mesh_use, handle(index), [AssetId(10)]);
        }
        assert_eq!(
            uses.map(|mesh_use| shared.add_user(AssetId(1), mesh_use)),
            [
                None,
                None,
                Some(handle(2)),
                Some(handle(3)),
                Some(handle(4))
            ]
        );
    }

    /// A Mesh loaded after one whose triangle is degenerate, so that its
    /// ranges of the vertex and index Arenas start past their first elements,
    /// is traced where its triangle is once its BLAS is built and compacted;
    /// each BLAS counts the bytes its driver gives for a triangle's, then
    /// the ledger's fraction of them.
    #[test]
    fn a_meshs_blas_holds_its_triangle_from_its_arena_ranges_and_is_compacted() {
        let Some(context) = gpu_context() else {
            return;
        };
        let memory = GpuMemory::new(false, 0.25);
        let acceleration_structure_bytes =
            || memory.bytes_by_kind()[GpuMemoryKind::AccelerationStructures as usize];
        let mut staging = LoadStaging::new(context.device.clone());
        let mut pool = MeshPool::new(&context.device, &memory, &PoolCapacities::checked_in());
        load(&mut pool, &mut staging, &mesh(3, vec![0, 0, 0]), &[None]).expect("a triangle fits");
        let handle =
            load(&mut pool, &mut staging, &triangle_about_x(), &[None]).expect("a triangle fits");
        let triangle_bytes = blas_bytes(
            &context.device,
            pool.vertex_arena(),
            wgpu::AccelerationStructureFlags::PREFER_FAST_TRACE
                | wgpu::AccelerationStructureFlags::ALLOW_COMPACTION,
            &wgpu::BlasTriangleGeometrySizeDescriptor {
                vertex_format: wgpu::VertexFormat::Float32x3,
                vertex_count: 3,
                index_format: Some(wgpu::IndexFormat::Uint32),
                index_count: Some(3),
                flags: wgpu::AccelerationStructureGeometryFlags::OPAQUE,
            },
        );
        assert!(triangle_bytes > 0);
        assert_eq!(acceleration_structure_bytes(), 2 * triangle_bytes);
        staging.submit(&context.queue);
        pool.compact_blases(&context.queue);
        assert_eq!(
            acceleration_structure_bytes(),
            (2.0 * triangle_bytes as f64 * 0.25).round() as u64
        );

        let blas = pool.blas(handle).expect("the triangle's BLAS");
        assert_eq!(
            trace_triangle_about_x(&context, blas),
            [Some(7), None, None]
        );
    }

    /// A TLAS built once `compact_blases` returns holds the compacted BLAS
    /// while other devices load the GPU, as parallel tests do: no barrier
    /// orders a TLAS build after the copies that write its BLASes, so
    /// `compact_blases` waits for them.
    #[test]
    fn a_tlas_built_after_compaction_holds_its_blas_while_other_devices_load_the_gpu() {
        load_and_trace_on_eight_devices(false);
    }

    /// A TLAS built once a deferred BLAS is ready holds the compacted BLAS
    /// while other devices load the GPU: `compact_blases` waits for none, and
    /// the BLAS is ready only once the GPU has finished its compacted copy.
    #[test]
    fn a_tlas_built_once_a_deferred_blas_is_ready_holds_it_while_other_devices_load_the_gpu() {
        load_and_trace_on_eight_devices(true);
    }

    /// Eight threads, each with its own device, load and trace a triangle 25
    /// times, its BLAS deferred with `defer`.
    fn load_and_trace_on_eight_devices(defer: bool) {
        if gpu_context().is_none() {
            return;
        }
        let load_and_trace = || {
            let context = gpu_context().expect("a GPU adapter, as found above");
            let mut staging = LoadStaging::new(context.device.clone());
            // Room for its 25 triangles; eight pools of full Arenas would
            // take 660 MiB.
            let mut pool = MeshPool::new(
                &context.device,
                &gpu_memory(&context),
                &PoolCapacities {
                    meshes: 25,
                    ..arenas_of(4 << 10)
                },
            );
            (0..25)
                .map(|_| {
                    let handle = pool
                        .load_for(
                            &mut staging,
                            &triangle_about_x(),
                            &[None],
                            MeshUse::DrawnAndTraced,
                            defer,
                        )
                        .expect("a triangle fits");
                    staging.submit(&context.queue);
                    assert_eq!(pool.compact_blases(&context.queue), !defer);
                    assert_eq!(pool.blas_ready(handle), !defer);
                    let waiting_since = std::time::Instant::now();
                    while !pool.blas_ready(handle) {
                        assert!(waiting_since.elapsed().as_secs() < 60, "the BLAS is ready");
                        std::thread::yield_now();
                        pool.poll_or_await_blases(false);
                        assert!(!pool.compact_blases(&context.queue));
                        // As a frame's later submissions: none may end the wait early.
                        let later = context.device.create_command_encoder(&Default::default());
                        context.queue.submit(std::iter::once(later.finish()));
                    }
                    let blas = pool.blas(handle).expect("the triangle's BLAS");
                    trace_triangle_about_x(&context, blas)
                })
                .collect::<Vec<_>>()
        };
        std::thread::scope(|scope| {
            let threads: Vec<_> = (0..8).map(|_| scope.spawn(load_and_trace)).collect();
            for thread in threads {
                for traced in thread.join().expect("a tracing thread finishes") {
                    assert_eq!(traced, [Some(7), None, None]);
                }
            }
        });
    }

    /// What `trace_down` finds at a point on `triangle_about_x`'s triangle and
    /// at two points off it, in a TLAS of `blas` alone, tagged 7.
    fn trace_triangle_about_x(context: &GpuContext, blas: &wgpu::Blas) -> Vec<Option<u32>> {
        let mut tlas = context.device.create_tlas(&wgpu::CreateTlasDescriptor {
            label: Some("Test TLAS"),
            max_instances: 1,
            flags: wgpu::AccelerationStructureFlags::empty(),
            update_mode: wgpu::AccelerationStructureUpdateMode::Build,
        });
        let identity = [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0];
        let flags = wgpu::AccelerationStructureInstanceFlags::empty();
        tlas[0] = Some(wgpu::TlasInstance::new(blas, identity, 7, 0xff, 0, flags));
        let mut encoder = context.device.create_command_encoder(&Default::default());
        encoder.build_acceleration_structures(std::iter::empty(), std::iter::once(&tlas));
        context.queue.submit(std::iter::once(encoder.finish()));
        let points = [[0.8, 0.0, 0.0], [0.0, 0.0, 0.0], [0.8, 0.5, 0.0]];
        trace_down(context, &tlas, &points)
    }

    /// A one-Primitive Mesh of a triangle about (0.8, 0) in mesh space, at
    /// z 0, with the bounds that hold it.
    pub(crate) fn triangle_about_x() -> CookedMesh {
        let mut triangle = mesh(3, vec![0, 1, 2]);
        triangle.bounds = [[0.6, -0.2, 0.0], [1.0, 0.2, 0.0]];
        triangle.vertices = [[0.6, -0.2], [1.0, -0.2], [0.8, 0.2]]
            .map(|[x, y]| CookedVertex {
                position: [x, y, 0.0],
                ..CookedVertex::default()
            })
            .to_vec();
        triangle
    }

    /// What a ray down -Z from 1 m above each of `points`, in `tlas`'s
    /// frame, hits within 2 m: the tag of the Instance it hits.
    pub(crate) fn trace_down(
        context: &GpuContext,
        tlas: &wgpu::Tlas,
        points: &[[f32; 3]],
    ) -> Vec<Option<u32>> {
        let device = &context.device;
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Trace Down"),
            source: wgpu::ShaderSource::Wgsl(
                "enable wgpu_ray_query;
                @group(0) @binding(0) var tlas: acceleration_structure;
                @group(0) @binding(1) var<storage, read> points: array<vec4<f32>>;
                @group(0) @binding(2) var<storage, read_write> tags: array<u32>;
                @compute @workgroup_size(1)
                fn trace_down(@builtin(global_invocation_id) invocation: vec3<u32>) {
                    let origin = points[invocation.x].xyz + vec3(0.0, 0.0, 1.0);
                    let down = vec3(0.0, 0.0, -1.0);
                    let ray = RayDesc(RAY_FLAG_NONE, 0xffu, 0.0, 2.0, origin, down);
                    var query: ray_query;
                    rayQueryInitialize(&query, tlas, ray);
                    while rayQueryProceed(&query) {}
                    let hit = rayQueryGetCommittedIntersection(&query);
                    let missed = hit.kind == RAY_QUERY_INTERSECTION_NONE;
                    tags[invocation.x] = select(hit.instance_custom_data, 0xffffffffu, missed);
                }"
                .into(),
            ),
        });
        let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("Trace Down"),
            layout: None,
            module: &module,
            entry_point: Some("trace_down"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            cache: None,
        });
        let points: Vec<[f32; 4]> = points.iter().map(|&[x, y, z]| [x, y, z, 0.0]).collect();
        let point_buffer = wgpu::util::DeviceExt::create_buffer_init(
            device,
            &wgpu::util::BufferInitDescriptor {
                label: Some("Trace Down Points"),
                contents: bytemuck::cast_slice(&points),
                usage: wgpu::BufferUsages::STORAGE,
            },
        );
        let size = (points.len() * size_of::<u32>()) as wgpu::BufferAddress;
        let buffer_of = |usage| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("Trace Down Tags"),
                size,
                usage,
                mapped_at_creation: false,
            })
        };
        let tags = buffer_of(wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC);
        let read = buffer_of(wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ);
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Trace Down"),
            layout: &pipeline.get_bind_group_layout(0),
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: tlas.as_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: point_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: tags.as_entire_binding(),
                },
            ],
        });
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor::default());
            pass.set_pipeline(&pipeline);
            pass.set_bind_group(0, &bind_group, &[]);
            pass.dispatch_workgroups(points.len() as u32, 1, 1);
        }
        encoder.copy_buffer_to_buffer(&tags, 0, &read, 0, size);
        submit_and_map(context, encoder, &read).expect("read the tags back");
        let words = read.get_mapped_range(..).expect("mapped");
        bytemuck::cast_slice::<u8, u32>(&words)
            .iter()
            .map(|&tag| (tag != u32::MAX).then_some(tag))
            .collect()
    }

    /// The first `count` elements of `buffer`, a storage buffer, as a shader
    /// reads them.
    pub(crate) fn read_storage<T: bytemuck::Pod>(
        context: &GpuContext,
        buffer: &wgpu::Buffer,
        count: usize,
    ) -> Vec<T> {
        let device = &context.device;
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Storage Read-back"),
            source: wgpu::ShaderSource::Wgsl(
                "@group(0) @binding(0) var<storage, read> source: array<u32>;
                @group(0) @binding(1) var<storage, read_write> copy: array<u32>;
                @compute @workgroup_size(64)
                fn copy_words(@builtin(global_invocation_id) invocation: vec3<u32>) {
                    if invocation.x < arrayLength(&copy) {
                        copy[invocation.x] = source[invocation.x];
                    }
                }"
                .into(),
            ),
        });
        let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("Storage Read-back"),
            layout: None,
            module: &module,
            entry_point: Some("copy_words"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            cache: None,
        });
        let size = (count * size_of::<T>()) as wgpu::BufferAddress;
        let buffer_of = |usage| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("Storage Read-back"),
                size,
                usage,
                mapped_at_creation: false,
            })
        };
        let copy = buffer_of(wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC);
        let read = buffer_of(wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ);
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Storage Read-back"),
            layout: &pipeline.get_bind_group_layout(0),
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: copy.as_entire_binding(),
                },
            ],
        });
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor::default());
            pass.set_pipeline(&pipeline);
            pass.set_bind_group(0, &bind_group, &[]);
            pass.dispatch_workgroups((size as u32 / 4).div_ceil(64), 1, 1);
        }
        encoder.copy_buffer_to_buffer(&copy, 0, &read, 0, size);
        submit_and_map(context, encoder, &read).expect("read the storage buffer back");
        let words = read.get_mapped_range(..).expect("mapped");
        bytemuck::cast_slice(&words).to_vec()
    }

    /// A headless context, or `None` after saying so on a machine without a
    /// GPU adapter, where these tests skip.
    pub(crate) fn gpu_context() -> Option<GpuContext> {
        match pollster::block_on(GpuContext::headless()) {
            Ok(context) => Some(context),
            Err(error) if error.is::<wgpu::RequestAdapterError>() => {
                // Not `eprintln!`, which libtest captures from passing tests.
                writeln!(std::io::stderr(), "skipped: no GPU adapter: {error}").ok();
                None
            }
            Err(error) => panic!("headless GPU context failed: {error:#}"),
        }
    }

    #[test]
    fn a_mesh_past_capacity_is_refused_and_logged_and_changes_nothing() {
        let context = match pollster::block_on(GpuContext::headless()) {
            Ok(context) => context,
            Err(error) if error.is::<wgpu::RequestAdapterError>() => {
                // Not `eprintln!`, which libtest captures from passing tests.
                writeln!(std::io::stderr(), "skipped: no GPU adapter: {error}").ok();
                return;
            }
            Err(error) => panic!("headless GPU context failed: {error:#}"),
        };
        let mut staging = LoadStaging::new(context.device.clone());
        let memory = gpu_memory(&context);
        let mut pool = MeshPool::new(&context.device, &memory, &arenas_of(CAPACITY));
        load(&mut pool, &mut staging, &mesh(3, vec![0, 1, 2]), &[None]).expect("a triangle fits");
        let gpu_memory_bytes = memory.bytes_by_kind();
        let arena_bytes_in_use = pool.arena_bytes_in_use();

        // One vertex past the vertex Arena, then one index past the index
        // Arena while the vertices fit.
        for past_capacity in [mesh(2, vec![0, 1, 0]), mesh(1, vec![0; 26])] {
            let (handle, log) = logged(|| load(&mut pool, &mut staging, &past_capacity, &[None]));
            assert!(handle.is_none(), "a Mesh past capacity loaded");
            assert!(log.contains("Mesh refused"), "not logged: {log:?}");
            assert_eq!(memory.bytes_by_kind(), gpu_memory_bytes);
            assert_eq!(pool.arena_bytes_in_use(), arena_bytes_in_use);
        }
        // The second refusal gave back the last vertex it took.
        load(&mut pool, &mut staging, &mesh(1, vec![0, 0, 0]), &[None])
            .expect("the last vertex fits");
    }

    #[test]
    fn logged_reads_an_event_a_thread_without_a_subscriber_reached_first() {
        fn warn() {
            tracing::warn!("reached from two threads");
        }
        let ((), log) = logged(|| {
            std::thread::spawn(warn)
                .join()
                .expect("the other thread warns");
            warn();
        });
        assert!(log.contains("reached from two threads"), "{log:?}");
    }

    /// What `run` returns, and the text of the events it logged, `debug!`
    /// and `trace!` aside.
    pub(crate) fn logged<T>(run: impl FnOnce() -> T) -> (T, String) {
        logged_to(tracing::Level::INFO, run)
    }

    /// What `run` returns, and the text of the events it logged, down to
    /// `level`.
    pub(crate) fn logged_to<T>(level: tracing::Level, run: impl FnOnce() -> T) -> (T, String) {
        #[derive(Clone, Default)]
        struct Log(Arc<Mutex<Vec<u8>>>);
        impl Write for Log {
            fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
                self.0.lock().unwrap().extend_from_slice(bytes);
                Ok(bytes.len())
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }
        // No capture is the only dispatcher (tokio-rs/tracing#3611 [ref:tracing-issue-3611]).
        static STANDING_DISPATCHER: LazyLock<tracing::Dispatch> =
            LazyLock::new(|| tracing::Dispatch::new(tracing::subscriber::NoSubscriber::default()));
        LazyLock::force(&STANDING_DISPATCHER);
        let log = Log::default();
        let subscriber = tracing_subscriber::fmt()
            .with_max_level(level)
            .with_writer({
                let log = log.clone();
                move || log.clone()
            })
            .with_ansi(false)
            .finish();
        let result = tracing::subscriber::with_default(subscriber, run);
        let text = String::from_utf8_lossy(&log.0.lock().unwrap()).into_owned();
        (result, text)
    }
}
