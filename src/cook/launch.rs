//! What a dev launch cooks (ADR 0018): each Asset it loads whose Blob is
//! missing or stale, as it loads it, with every Asset that one names.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use super::{
    CookSettings, Referrer, Sources, dangling_references, fetch, is_fresh, mesh_blob, read_sources,
};
use crate::ReferenceScene;
use crate::assets::{AssetLoader, MaterialChannel, MaterialHandle, MeshHandle};
use crate::cooked::{AssetId, CookedCache, CookedChunk};

/// Loads through another loader, first cooking each Asset a load asks for,
/// and each Asset it names, whose Blob is missing or stale.
pub(crate) struct CookingLoader<'a> {
    loader: &'a mut dyn AssetLoader,
    cache: &'a CookedCache,
    cook: LaunchCook,
}

/// What a launch cooks from: its scene's sources, and each Asset it has
/// checked.
pub(crate) struct LaunchCook {
    settings: CookSettings,
    scene: ReferenceScene,
    sources: Sources,
    /// Where each Asset this cook may write lies in `sources`.
    entry_by_id: HashMap<AssetId, SourceEntry>,
    /// Each Asset checked so far, once per launch.
    checked: HashSet<AssetId>,
}

/// An Asset by its kind and its index in `Sources`.
#[derive(Copy, Clone)]
enum SourceEntry {
    Material(usize),
    Mesh(usize),
    Chunk(usize),
    /// The Far proxy of the Chunk at this index, or a Blob baked with it.
    FarProxy(usize),
    Texture(usize),
}

impl<'a> CookingLoader<'a> {
    /// A loader of `scene`'s Assets through `loader` that cooks them from
    /// `assets` into `cache` as they load, fetching an absent fetched source
    /// first. It reads the scene's sources and cooks nothing yet.
    pub(crate) fn new(
        scene: ReferenceScene,
        assets: &Path,
        cache: &'a CookedCache,
        settings: CookSettings,
        loader: &'a mut dyn AssetLoader,
    ) -> anyhow::Result<Self> {
        fetch::fetch_for_launch(assets, scene.source_files());
        let sources = read_sources(assets, &[scene], Some(scene.source_files()))?;
        Ok(Self::from_sources(scene, sources, cache, settings, loader))
    }

    /// A loader that cooks `scene`'s Assets from `sources`; a Chunk they
    /// keep is never cooked.
    fn from_sources(
        scene: ReferenceScene,
        sources: Sources,
        cache: &'a CookedCache,
        settings: CookSettings,
        loader: &'a mut dyn AssetLoader,
    ) -> Self {
        let materials = sources.materials.iter().enumerate();
        let materials = materials.map(|(index, (id, ..))| (*id, SourceEntry::Material(index)));
        let meshes = sources.meshes.iter().enumerate();
        let meshes = meshes.map(|(index, (id, ..))| (*id, SourceEntry::Mesh(index)));
        let chunks = sources.chunks.iter().enumerate();
        let chunks = chunks.map(|(index, (scene, coordinates))| {
            (scene.chunk_id(*coordinates), SourceEntry::Chunk(index))
        });
        let far_proxies = (sources.chunks.iter().enumerate())
            .filter(|(_, (scene, _))| scene.far_field_ground().is_some())
            .flat_map(|(index, (scene, coordinates))| {
                let baked = scene.far_proxy_baked_ids(*coordinates);
                let ids = [scene.far_proxy_id(*coordinates)].into_iter().chain(baked);
                ids.map(move |id| (id, SourceEntry::FarProxy(index)))
            });
        let textures = sources.textures.iter().enumerate();
        let textures = textures.map(|(index, texture)| (texture.id, SourceEntry::Texture(index)));
        let entry_by_id = materials
            .chain(meshes)
            .chain(chunks)
            .chain(far_proxies)
            .chain(textures)
            .collect();
        let cook = LaunchCook {
            settings,
            scene,
            sources,
            entry_by_id,
            checked: HashSet::new(),
        };
        Self {
            loader,
            cache,
            cook,
        }
    }

    /// Each source the launch could not read, whose Blobs stay as they are.
    pub(crate) fn absent_sources(&self) -> &[String] {
        &self.cook.sources.absent
    }

    /// What it cooks from, for the launch's later loads.
    pub(crate) fn into_cook(self) -> LaunchCook {
        self.cook
    }

    fn cook_for_spawn(&mut self, id: AssetId) -> anyhow::Result<()> {
        self.cook.cook_for_scene(self.cache, id)
    }
}

impl LaunchCook {
    /// Cooks `id` into `cache`, and each Asset it names, where missing or
    /// stale, as the scene names it.
    pub(crate) fn cook_for_scene(
        &mut self,
        cache: &CookedCache,
        id: AssetId,
    ) -> anyhow::Result<()> {
        self.cook_on_miss(cache, Referrer::Scene(self.scene), id)
    }

    /// Cooks `id`, which `referrer` names, and each Asset it names, into
    /// `cache` where the Blob is missing or stale. An ID this cook does not
    /// make warns, as the cook's dangling references do, unless its Blob may
    /// be one kept.
    fn cook_on_miss(
        &mut self,
        cache: &CookedCache,
        referrer: Referrer,
        id: AssetId,
    ) -> anyhow::Result<()> {
        if !self.checked.insert(id) {
            return Ok(());
        }
        let Some(&entry) = self.entry_by_id.get(&id) else {
            self.warn_unless_kept(cache, referrer, id);
            return Ok(());
        };
        let sources = &self.sources;
        match entry {
            SourceEntry::Material(index) => {
                let (_, cook_key, material) = &sources.materials[index];
                let textures = material.textures.iter().flatten();
                let named = textures.map(|texture| (Referrer::Material(id), *texture));
                let (named, cook_key) = (named.collect(), cook_key.clone());
                self.cook_after_named(cache, id, &cook_key, named, |sources| {
                    let (_, _, material) = &sources.materials[index];
                    Ok(material.to_blob())
                })
            }
            SourceEntry::Mesh(index) => {
                let (_, _, cook_key, primitives) = &sources.meshes[index];
                let materials = primitives.iter().filter_map(|(_, material)| *material);
                let named = materials.map(|material| (Referrer::Mesh(id), material));
                let (named, cook_key) = (named.collect(), cook_key.clone());
                self.cook_after_named(cache, id, &cook_key, named, |sources| {
                    let (_, name, _, primitives) = &sources.meshes[index];
                    mesh_blob(id, name, primitives)
                })
            }
            SourceEntry::Chunk(index) => {
                let (scene, coordinates) = sources.chunks[index];
                let generated = self.sources.chunk(scene, coordinates)?;
                let named: Vec<_> = generated.references().collect();
                if generated.kept {
                    self.sources.kept_chunks.push(id);
                    for (referrer, named) in named {
                        self.cook_on_miss(cache, referrer, named)?;
                    }
                    return Ok(());
                }
                self.cook_after_named(cache, id, &generated.cook_key, named, |_| {
                    generated.chunk.to_blob()
                })
            }
            SourceEntry::FarProxy(index) => {
                let (scene, coordinates) = sources.chunks[index];
                let settings = self.settings;
                let proxy = self.sources.far_proxy(scene, coordinates, &settings)?;
                if proxy.kept {
                    return Ok(());
                }
                self.checked.extend(proxy.baked);
                self.checked.insert(proxy.id);
                for (referrer, named) in proxy.references.clone() {
                    self.cook_on_miss(cache, referrer, named)?;
                }
                if !proxy.is_fresh(cache) {
                    (self.sources).cook_far_proxy(cache, &settings, scene, coordinates, &proxy)?;
                    tracing::debug!(asset = %proxy.id, "cooked on a miss");
                }
                Ok(())
            }
            SourceEntry::Texture(index) => {
                let settings = self.settings;
                let cook_key = (self.sources.texture_cook_key(id, &settings))
                    .expect("a Texture among the sources");
                self.cook_after_named(cache, id, &cook_key, Vec::new(), |sources| {
                    let threads =
                        std::thread::available_parallelism().map_or(1, |threads| threads.get());
                    sources.textures[index].cook(&settings, threads)
                })
            }
        }
    }

    /// Cooks each Asset in `named`, then writes `id`'s Blob from `blob` under
    /// `cook_key` into `cache` where it is missing or stale.
    fn cook_after_named(
        &mut self,
        cache: &CookedCache,
        id: AssetId,
        cook_key: &str,
        named: Vec<(Referrer, AssetId)>,
        blob: impl FnOnce(&mut Sources) -> anyhow::Result<Vec<u8>>,
    ) -> anyhow::Result<()> {
        for (referrer, named) in named {
            self.cook_on_miss(cache, referrer, named)?;
        }
        if is_fresh(cache, id, cook_key) {
            return Ok(());
        }
        cache.write(id, cook_key, &blob(&mut self.sources)?)?;
        tracing::debug!(asset = %id, "cooked on a miss");
        Ok(())
    }

    /// Warns of `id`, which `referrer` names and this cook does not make, as
    /// the cook's dangling references do, unless its Blob may be one kept.
    fn warn_unless_kept(&self, cache: &CookedCache, referrer: Referrer, id: AssetId) {
        let may_be_kept = |reference: &(Referrer, AssetId)| self.sources.may_be_kept(reference);
        dangling_references(cache, &HashSet::new(), &[(referrer, id)], may_be_kept);
    }
}

impl AssetLoader for CookingLoader<'_> {
    fn material(&mut self, id: AssetId) -> anyhow::Result<MaterialHandle> {
        self.cook_for_spawn(id)?;
        self.loader.material(id)
    }

    fn texture(&mut self, channel: MaterialChannel, id: AssetId) -> anyhow::Result<u32> {
        self.cook_for_spawn(id)?;
        self.loader.texture(channel, id)
    }

    fn mesh(&mut self, id: AssetId) -> anyhow::Result<MeshHandle> {
        self.cook_for_spawn(id)?;
        self.loader.mesh(id)
    }

    fn bent_mesh(&mut self, id: AssetId) -> anyhow::Result<MeshHandle> {
        self.cook_for_spawn(id)?;
        self.loader.bent_mesh(id)
    }

    fn refitted_mesh(&mut self, id: AssetId) -> anyhow::Result<MeshHandle> {
        self.cook_for_spawn(id)?;
        self.loader.refitted_mesh(id)
    }

    fn shadow_proxy(&mut self, id: AssetId) -> anyhow::Result<MeshHandle> {
        self.cook_for_spawn(id)?;
        self.loader.shadow_proxy(id)
    }

    fn chunk(&mut self, id: AssetId) -> anyhow::Result<CookedChunk> {
        self.cook_for_spawn(id)?;
        self.loader.chunk(id)
    }

    fn remove_users(&mut self, meshes: &[AssetId], materials: &[AssetId]) {
        self.loader.remove_users(meshes, materials);
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use std::path::PathBuf;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;
    use crate::assets::pools::tests::{gpu_context, logged};
    use crate::assets::{MaterialPool, MeshPool, PoolCapacities, PoolLoader};
    use crate::cook::export::AssetRecorder;
    use crate::cook::{LoadedImage, TextureSource, chunk, mesh};
    use crate::cooked::CookedMaterial;
    use crate::render::LoadStaging;
    use crate::scenes::{ground_plane, sweep_material_name};
    use crate::stats::gpu_memory::tests::gpu_memory;
    use crate::streaming::load_chunk;

    const FARM_CHUNK: [i32; 2] = [-20, -11];

    /// A scratch directory for one test in one process.
    fn scratch(test: &str) -> PathBuf {
        let directory =
            std::env::temp_dir().join(format!("praxis-launch-{test}-{}", std::process::id()));
        std::fs::remove_dir_all(&directory).ok();
        directory
    }

    /// Runs `load` with a loader into fresh Pools from `cache`; without a
    /// GPU adapter, returns false and runs nothing.
    fn with_pool_loader(cache: &CookedCache, load: impl FnOnce(&mut PoolLoader)) -> bool {
        let Some(context) = gpu_context() else {
            return false;
        };
        let mut staging = LoadStaging::new(context.device.clone());
        let memory = gpu_memory(&context);
        let capacities = PoolCapacities::checked_in();
        let mut mesh_pool = MeshPool::new(&context.device, &memory, &capacities);
        let mut material_pool =
            MaterialPool::new(&context.device, &memory, &mut staging, &capacities, false);
        load(&mut PoolLoader {
            device: &context.device,
            staging: &mut staging,
            reader: cache,
            mesh_pool: &mut mesh_pool,
            material_pool: &mut material_pool,
            defers_blases: false,
        });
        true
    }

    /// The names of the files in `directory`, none when it is absent.
    fn file_names(directory: &Path) -> BTreeSet<String> {
        let Ok(entries) = std::fs::read_dir(directory) else {
            return BTreeSet::new();
        };
        let names = entries.map(|entry| entry.unwrap().file_name().into_string().unwrap());
        names.collect()
    }

    /// A launch cooks nothing before it loads. Loading one Chunk into an
    /// empty Cooked cache then cooks that Chunk and each Mesh, Material and
    /// Texture it names, and no other Blob: none of town's other 15 Chunks
    /// or the Meshes only they place, none of uv-grid's other 3, and none of
    /// `world`'s other 1,599 Chunks or the Textures only they name. town's
    /// Textures cook from the repository's fetched files, so it is skipped
    /// where they are absent, as the helmet is.
    #[test]
    fn loading_one_chunk_cooks_that_chunk_and_the_assets_it_names() {
        let repository_assets =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(crate::cook::ASSETS_DIRECTORY);
        let mut textures_cooked = 0;
        for scene in [
            ReferenceScene::Town,
            ReferenceScene::UvGrid,
            ReferenceScene::World,
        ] {
            let directory = scratch(&format!("one-chunk-{}", scene.name()));
            let assets = match scene {
                ReferenceScene::Town if repository_assets.join("town").exists() => {
                    repository_assets.clone()
                }
                ReferenceScene::Town => continue,
                _ => directory.join("assets"),
            };
            let cache_path = directory.join("cooked");
            let cache = CookedCache::new(&cache_path);
            let (coordinates, id) = ([0, 0], scene.chunk_id([0, 0]));
            let loaded = with_pool_loader(&cache, |pool_loader| {
                let settings = CookSettings::default();
                let mut loader =
                    CookingLoader::new(scene, &assets, &cache, settings, pool_loader).unwrap();
                assert_eq!(file_names(&cache_path.join("index")), BTreeSet::new());
                load_chunk(&mut loader, id, coordinates).unwrap();
            });
            if !loaded {
                return;
            }

            let chunk = cache.chunk(id).unwrap();
            let meshes = chunk.placements.iter().map(|placement| placement.mesh);
            let meshes: BTreeSet<_> = meshes.collect();
            let mut materials: BTreeSet<_> = chunk
                .placements
                .iter()
                .filter_map(|placement| placement.material)
                .collect();
            for mesh in &meshes {
                let primitives = cache.mesh(*mesh).unwrap().primitives;
                materials.extend(primitives.iter().filter_map(|primitive| primitive.material));
            }
            let mut textures = BTreeSet::new();
            for material in &materials {
                let named = cache.material(*material).unwrap().textures;
                textures.extend(named.into_iter().flatten());
            }
            textures_cooked += textures.len();
            let expected: BTreeSet<_> = [id]
                .into_iter()
                .chain(meshes)
                .chain(materials)
                .chain(textures)
                .collect();
            let expected_names: BTreeSet<_> = expected.iter().map(AssetId::to_string).collect();
            assert_eq!(file_names(&cache_path.join("index")), expected_names);
            let expected_blobs: BTreeSet<_> = expected
                .iter()
                .map(|id| cache.entry(*id).unwrap().blob)
                .collect();
            assert_eq!(file_names(&cache_path.join("blobs")), expected_blobs);
            std::fs::remove_dir_all(&directory).unwrap();
        }
        assert!(textures_cooked > 0, "no loaded Chunk named a Texture");
    }

    /// Open land's Far proxy, then a farm's, whose first Primitive has
    /// triangles.
    #[test]
    fn loading_a_far_proxy_cooks_it_its_grounds_material_what_is_baked_for_it_and_no_other_blob() {
        let scene = ReferenceScene::World;
        for (coordinates, baked) in [([0, 0], false), (FARM_CHUNK, true)] {
            let directory = scratch(&format!("far-proxy-{baked}"));
            let cache_path = directory.join("cooked");
            let cache = CookedCache::new(&cache_path);
            let mut recorder = AssetRecorder::default();
            let assets = directory.join("assets");
            let settings = CookSettings::default();
            let mut loader =
                CookingLoader::new(scene, &assets, &cache, settings, &mut recorder).unwrap();
            let id = scene.far_proxy_id(coordinates);
            loader.mesh(id).unwrap();

            let [shell, ground] = &cache.mesh(id).unwrap().primitives[..] else {
                panic!("a Far proxy has two Primitives");
            };
            let ground_material = ground.material.unwrap();
            cache.material(ground_material).unwrap();
            let mut expected = vec![id, ground_material];
            if baked {
                let [material, albedo, metallic_roughness] = scene.far_proxy_baked_ids(coordinates);
                assert_eq!(shell.material, Some(material));
                let textures = cache.material(material).unwrap().textures;
                assert_eq!(textures[MaterialChannel::Albedo as usize], Some(albedo));
                let named = textures[MaterialChannel::MetallicRoughness as usize];
                assert_eq!(named, Some(metallic_roughness));
                let albedo_atlas = cache.texture(albedo).unwrap();
                let metallic_roughness_atlas = cache.texture(metallic_roughness).unwrap();
                assert_eq!(albedo_atlas.format, wgpu::TextureFormat::Bc7RgbaUnormSrgb);
                assert_eq!(
                    metallic_roughness_atlas.format,
                    wgpu::TextureFormat::Bc5RgUnorm
                );
                for atlas in [&albedo_atlas, &metallic_roughness_atlas] {
                    assert_eq!((atlas.width, atlas.first_level), (atlas.height, 0));
                    assert_eq!(atlas.levels.len(), atlas.width.ilog2() as usize + 1);
                }
                let texels_per_metre = shell.texel_density * albedo_atlas.width as f32;
                assert!((texels_per_metre * 0.1473 - 0.5).abs() < 1e-3);
                expected.extend([material, albedo, metallic_roughness]);

                let material_entry = cache_path.join("index").join(material.to_string());
                std::fs::remove_file(material_entry).unwrap();
                let mut recorder = AssetRecorder::default();
                let mut next_launch =
                    CookingLoader::new(scene, &assets, &cache, settings, &mut recorder).unwrap();
                next_launch.material(material).unwrap();
                assert_eq!(cache.material(material).unwrap().textures, textures);
            } else {
                assert_eq!((shell.index_count, shell.material), (0, None));
            }
            let expected: BTreeSet<_> = expected.iter().map(AssetId::to_string).collect();
            assert_eq!(file_names(&cache_path.join("index")), expected);
            std::fs::remove_dir_all(&directory).unwrap();
        }
    }

    /// The sources of uv-grid's Mesh `plane`, `half_size` metres to each
    /// edge, and of its Chunk (0, 0), which places it at the World's origin.
    fn plane_sources(half_size: f32) -> Sources {
        let scene = ReferenceScene::UvGrid;
        let mesh = scene.mesh_id("plane");
        let primitives = vec![(ground_plane(half_size, 1.0), None)];
        Sources {
            mesh_bounds: HashMap::from([(mesh, chunk::source_bounds(&primitives))]),
            meshes: vec![(
                mesh,
                "plane".into(),
                mesh::cook_key(&primitives),
                primitives,
            )],
            chunks: vec![(scene, [0, 0])],
            ..Sources::default()
        }
    }

    /// A Mesh whose source changed after its Blob was cooked keeps that Blob
    /// through the launch's start, and re-cooks when a Chunk placing it
    /// loads, as does the Chunk, whose bounds grew with it.
    #[test]
    fn a_changed_mesh_re_cooks_when_a_chunk_placing_it_loads() {
        let directory = scratch("changed-mesh");
        let cache = CookedCache::new(directory.join("cooked"));
        let scene = ReferenceScene::UvGrid;
        let (mesh, chunk) = (scene.mesh_id("plane"), scene.chunk_id([0, 0]));
        let cook_keys = || [mesh, chunk].map(|id| cache.entry(id).unwrap().cook_key);
        let settings = CookSettings::default();
        let loaded = with_pool_loader(&cache, |pool_loader| {
            let sources = plane_sources(1.0);
            let mut loader =
                CookingLoader::from_sources(scene, sources, &cache, settings, pool_loader);
            load_chunk(&mut loader, chunk, [0, 0]).unwrap();
            let cooked = cook_keys();

            let mut changed = plane_sources(2.0);
            let chunk_key = changed.chunk(scene, [0, 0]).unwrap().cook_key;
            let (_, _, mesh_key, _) = &changed.meshes[0];
            let changed_keys = [mesh_key.clone(), chunk_key];
            assert_ne!(changed_keys, cooked);
            let mut loader =
                CookingLoader::from_sources(scene, changed, &cache, settings, pool_loader);
            assert_eq!(cook_keys(), cooked, "a launch cooked before it loaded");
            load_chunk(&mut loader, chunk, [0, 0]).unwrap();
            assert_eq!(cook_keys(), changed_keys);
        });
        if loaded {
            assert_eq!(cache.mesh(mesh).unwrap().bounds[1], [2.0, 0.0, 2.0]);
            assert_eq!(cache.chunk(chunk).unwrap().bounds[1].x, 2.0);
        }
        std::fs::remove_dir_all(&directory).ok();
    }

    fn counted_texture(id: AssetId, value: u8, generations: &Arc<AtomicUsize>) -> TextureSource {
        let generations = generations.clone();
        let generate = move || {
            generations.fetch_add(1, Ordering::Relaxed);
            LoadedImage {
                pixels: vec![value; 16 * 16 * 4],
                width: 16,
                height: 16,
            }
        };
        let name = "counted".to_owned();
        TextureSource::generated(id, MaterialChannel::Albedo, name, Arc::new(generate))
    }

    fn launch_cooking(cache: &CookedCache, texture: TextureSource, settings: CookSettings) {
        let id = texture.id;
        let sources = Sources {
            textures: vec![texture],
            ..Sources::default()
        };
        let mut recorder = AssetRecorder::default();
        let scene = ReferenceScene::UvGrid;
        let loader = CookingLoader::from_sources(scene, sources, cache, settings, &mut recorder);
        loader.into_cook().cook_for_scene(cache, id).unwrap();
    }

    #[test]
    fn a_launch_takes_a_held_cook_key_and_still_re_cooks_a_stale_blob_under_it() {
        let directory = scratch("process-key");
        let cache = CookedCache::new(directory.join("cooked"));
        let generations = Arc::new(AtomicUsize::new(0));
        let id = AssetId(0x1203_0001);
        let settings = CookSettings::default();
        let source = || counted_texture(id, 7, &generations).with_image_fixed_by_build();
        launch_cooking(&cache, source(), settings);
        assert_eq!(generations.load(Ordering::Relaxed), 2);
        let cook_key = cache.entry(id).unwrap().cook_key;
        launch_cooking(&cache, source(), settings);
        assert_eq!(generations.load(Ordering::Relaxed), 2);

        cache.write(id, "stale", b"stale").unwrap();
        launch_cooking(&cache, source(), settings);
        assert_eq!(cache.entry(id).unwrap().cook_key, cook_key);
        cache.texture(id).unwrap();
        assert_eq!(generations.load(Ordering::Relaxed), 3);
        std::fs::remove_dir_all(&directory).unwrap();
    }

    #[test]
    fn a_launch_with_other_settings_takes_no_key_of_another_launchs() {
        let directory = scratch("process-key-settings");
        let cache = CookedCache::new(directory.join("cooked"));
        let generations = Arc::new(AtomicUsize::new(0));
        let id = AssetId(0x1203_0002);
        let source = || counted_texture(id, 7, &generations).with_image_fixed_by_build();
        let cook_key = |texture_zstd_level| {
            launch_cooking(&cache, source(), CookSettings { texture_zstd_level });
            cache.entry(id).unwrap().cook_key
        };
        let keys = [1, 2].map(cook_key);
        assert_ne!(keys[0], keys[1]);
        assert_eq!(generations.load(Ordering::Relaxed), 4);
        std::fs::remove_dir_all(&directory).unwrap();
    }

    #[test]
    fn a_changed_texture_not_fixed_by_the_build_re_cooks_on_the_next_launch() {
        let directory = scratch("changed-texture");
        let cache = CookedCache::new(directory.join("cooked"));
        let generations = Arc::new(AtomicUsize::new(0));
        let id = AssetId(0x1203_0003);
        let mut cooked = Vec::new();
        for value in [7, 8] {
            launch_cooking(
                &cache,
                counted_texture(id, value, &generations),
                CookSettings::default(),
            );
            cooked.push(cache.texture(id).unwrap().levels);
        }
        assert_ne!(cooked[0], cooked[1]);
        std::fs::remove_dir_all(&directory).unwrap();
    }

    /// With SciFiHelmet absent, a launch keeps helmet's Chunk (-1, -1), whose
    /// Placements name SciFiHelmet's Mesh. Cooking that Chunk, as streaming
    /// does when it requests it, still re-cooks the stale Blob of a sweep
    /// Material the Chunk names, and writes no Blob of the Chunk's own.
    #[test]
    fn a_kept_chunk_re_cooks_a_stale_material_it_names() {
        let scene = ReferenceScene::Helmet;
        let directory = scratch("kept-chunk");
        let cache = CookedCache::new(directory.join("cooked"));
        let material = scene.material_id(&sweep_material_name(0.0, 0.1));
        let stale = CookedMaterial {
            base_color: [1.0; 4],
            metallic: 1.0,
            roughness: 0.9,
            emissive: [0.0; 3],
            normal_scale: 1.0,
            textures: [None; 5],
        };
        cache.write(material, "stale", &stale.to_blob()).unwrap();
        let mut recorder = AssetRecorder::default();
        let assets = directory.join("assets");
        let settings = CookSettings::default();
        let loader = CookingLoader::new(scene, &assets, &cache, settings, &mut recorder).unwrap();
        let chunk = scene.chunk_id([-1, -1]);
        loader.into_cook().cook_for_scene(&cache, chunk).unwrap();

        let cooked = cache.material(material).unwrap();
        assert_eq!((cooked.metallic, cooked.roughness), (0.0, 0.1));
        assert!(
            cache.entry(chunk).is_none(),
            "a kept Chunk's Blob was cooked"
        );
        std::fs::remove_dir_all(&directory).unwrap();
    }

    /// A Chunk placing a Mesh no source defines any more warns, naming the
    /// Chunk and the Mesh, and loads the Blob the Cooked cache still holds.
    #[test]
    fn a_chunk_placing_a_removed_mesh_warns_and_loads_its_stale_blob() {
        let directory = scratch("removed-mesh");
        let cache = CookedCache::new(directory.join("cooked"));
        let scene = ReferenceScene::UvGrid;
        let (mesh, chunk) = (scene.mesh_id("plane"), scene.chunk_id([0, 0]));
        let settings = CookSettings::default();
        with_pool_loader(&cache, |pool_loader| {
            let sources = plane_sources(1.0);
            let mut loader =
                CookingLoader::from_sources(scene, sources, &cache, settings, pool_loader);
            load_chunk(&mut loader, chunk, [0, 0]).unwrap();

            let chunks = plane_sources(1.0).chunks;
            let removed = Sources {
                chunks,
                ..Sources::default()
            };
            let mut loader =
                CookingLoader::from_sources(scene, removed, &cache, settings, pool_loader);
            let (loaded, log) = logged(|| load_chunk(&mut loader, chunk, [0, 0]));
            loaded.unwrap();
            let warning = "references an Asset ID this cook does not make";
            for expected in [
                warning,
                "Chunk (0, 0) of Reference scene uv-grid",
                &mesh.to_string(),
            ] {
                assert!(log.contains(expected), "{expected:?} missing from {log}");
            }
        });
        std::fs::remove_dir_all(&directory).ok();
    }
}
