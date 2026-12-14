use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::assets::{Mesh, MeshPool};
use crate::cooked::CHUNK_EDGE_METRES;
use crate::render::bind_groups::{DYNAMIC_TLAS_MARKERS, compute_pipeline, pipeline_layout};
use crate::render::instance::ANCHOR_CELL_SIZE;
use crate::render::readback::PassQueries;
use crate::render::{CameraUniform, FrameData, InstanceData, shaders};
use crate::stats::{Counted, GpuMemory, GpuMemoryKind};

/// Moving Instances the dynamic TLAS holds: those in the lowest slots, so
/// which ones changes only as they spawn and despawn; any past it are left
/// out, so they cast no shadow, and are counted and warned about. Fixed, and
/// held in the acceleration structures' Budget.
pub const DYNAMIC_TLAS_CAPACITY: u32 = 10_000;

/// The dynamic TLAS's build's name in frame stats: the GPU time from the end
/// of the marker before it to the start of the marker after it.
pub(crate) const DYNAMIC_TLAS_BUILD: &str = "dynamic_tlas_build";

/// NVIDIA's PCI vendor ID (the PCI ID Repository's `pci.ids`
/// [ref:pci-vendor-id-nvidia]), which Vulkan [ref:vulkan-vendorid-pci] and
/// DXGI [ref:dxgi-adapter-desc2-vendorid] both report, the latter through
/// wgpu-hal's DX12 adapter [ref:wgpu-30-dx12-vendor-id].
pub(crate) const NVIDIA_VENDOR: u32 = 0x10DE;

/// The fraction of its built bytes a compacted BLAS keeps on `adapter`, as
/// measured there: an estimate, since wgpu-core keeps the compacted size it
/// reads crate-private [ref:wgpu-30-blas-compacted-size-private], and reading
/// it again takes a query recorded through wgpu-hal outside wgpu's tracking
/// and another wait. NVIDIA's on an NVIDIA GPU, on any backend; lavapipe's on
/// any other Vulkan adapter, software or not; and the M4 Pro's on any other,
/// as the Budgets' reference machine (ADR 0013).
pub fn compacted_blas_fraction(adapter: &wgpu::AdapterInfo) -> f64 {
    if adapter.vendor == NVIDIA_VENDOR {
        // The RTX 2070 SUPER on Vulkan (NVIDIA 621.01), bytes a triangle by
        // wgpu's allocator report (`docs/performance.md`, Measurements
        // behind the code).
        29.2 / 70.7
    } else if adapter.backend == wgpu::Backend::Vulkan {
        // lavapipe (Mesa 25.2.8) leaves a compacted BLAS as it was built
        // (`docs/research/source-audit.md`, lavapipe's figures).
        1.0
    } else {
        // The M4 Pro on Metal, bytes a triangle by `currentAllocatedSize`
        // (`docs/research/global-illumination-and-lighting.md`).
        45.5 / 94.0
    }
}

/// Bytes of a BLAS of `geometry` built with `flags` on `device`: the size its
/// driver gives through wgpu-hal, asked as wgpu-core asks it to create the
/// BLAS. `input` is any buffer of `device`'s with a BLAS or TLAS input usage,
/// which the query names in place of wgpu-core's zero buffer: Metal's
/// requires one [ref:wgpu-hal-30-metal-instances-buffer-unwrap].
pub fn blas_bytes(
    device: &wgpu::Device,
    input: &wgpu::Buffer,
    flags: wgpu::AccelerationStructureFlags,
    geometry: &wgpu::BlasTriangleGeometrySizeDescriptor,
) -> u64 {
    built_bytes(device, input, flags, Geometry::Triangles(geometry))
}

/// Bytes of a TLAS of `descriptor` on `device`: the size its driver gives
/// through wgpu-hal, asked as wgpu-core asks it to create the TLAS, and
/// wgpu-core's buffer of its Instances. `input` is as `blas_bytes` takes it.
pub fn tlas_bytes(
    device: &wgpu::Device,
    input: &wgpu::Buffer,
    descriptor: &wgpu::CreateTlasDescriptor<'_>,
) -> u64 {
    built_bytes(
        device,
        input,
        descriptor.flags,
        Geometry::Instances(descriptor.max_instances),
    )
}

enum Geometry<'a> {
    Triangles(&'a wgpu::BlasTriangleGeometrySizeDescriptor),
    Instances(u32),
}

fn built_bytes(
    device: &wgpu::Device,
    input: &wgpu::Buffer,
    flags: wgpu::AccelerationStructureFlags,
    geometry: Geometry<'_>,
) -> u64 {
    let bytes: Option<u64> = None;
    #[cfg(target_vendor = "apple")]
    let bytes =
        bytes.or_else(|| hal_built_bytes::<wgpu::hal::api::Metal>(device, input, flags, &geometry));
    #[cfg(any(
        windows,
        target_os = "linux",
        target_os = "android",
        target_os = "freebsd"
    ))]
    let bytes = bytes
        .or_else(|| hal_built_bytes::<wgpu::hal::api::Vulkan>(device, input, flags, &geometry));
    #[cfg(windows)]
    let bytes =
        bytes.or_else(|| hal_built_bytes::<wgpu::hal::api::Dx12>(device, input, flags, &geometry));
    bytes.unwrap_or_else(|| {
        tracing::error!("Acceleration structure counted as 0 bytes: its backend has no size query");
        0
    })
}

/// `built_bytes` on backend `A`, or None when `device` is not `A`'s, through
/// wgpu-hal's size query [ref:wgpu-30-device-as-hal] [ref:wgpu-hal-30-build-sizes].
/// Each geometry is as wgpu-core gives it to the same query
/// [ref:wgpu-30-blas-size-at-create] [ref:wgpu-30-tlas-size-at-create], and
/// the Instance buffer a slot of wgpu-hal's Instance encoding each, for at
/// least one slot [ref:wgpu-30-tlas-instance-buffer]
/// [ref:wgpu-hal-31-metal-instance-bytes] [ref:wgpu-hal-30-instance-bytes].
fn hal_built_bytes<A: wgpu::hal::Api>(
    device: &wgpu::Device,
    input: &wgpu::Buffer,
    flags: wgpu::AccelerationStructureFlags,
    geometry: &Geometry<'_>,
) -> Option<u64> {
    use wgpu::hal::{self, Device as _};
    // SAFETY: neither object is destroyed through its handle.
    let (hal_device, hal_buffer) = unsafe { (device.as_hal::<A>()?, input.as_hal::<A>()?) };
    let buffer = Some(&*hal_buffer);
    let entries = match *geometry {
        Geometry::Triangles(triangles) => hal::AccelerationStructureEntries::Triangles(vec![
            hal::AccelerationStructureTriangles {
                vertex_buffer: buffer,
                vertex_format: triangles.vertex_format,
                first_vertex: 0,
                vertex_count: triangles.vertex_count,
                vertex_stride: 0,
                indices: triangles.index_format.zip(triangles.index_count).map(
                    |(format, count)| hal::AccelerationStructureTriangleIndices {
                        format,
                        buffer,
                        offset: 0,
                        count,
                    },
                ),
                transform: flags
                    .contains(wgpu::AccelerationStructureFlags::USE_TRANSFORM)
                    .then(|| hal::AccelerationStructureTriangleTransform {
                        buffer: &*hal_buffer,
                        offset: 0,
                    }),
                flags: triangles.flags,
            },
        ]),
        Geometry::Instances(count) => {
            hal::AccelerationStructureEntries::Instances(hal::AccelerationStructureInstances {
                buffer,
                offset: 0,
                count,
            })
        }
    };
    // SAFETY: the descriptor names live buffers only, as wgpu-core's does.
    let sizes = unsafe {
        hal_device.get_acceleration_structure_build_sizes(
            &hal::GetAccelerationStructureBuildSizesDescriptor {
                entries: &entries,
                flags,
            },
        )
    };
    let instance_buffer_bytes = match *geometry {
        Geometry::Triangles(_) => 0,
        Geometry::Instances(count) => {
            let mut instance = Vec::new();
            hal_device.tlas_instance_to_bytes(
                hal::TlasInstance {
                    transform: [0.0; 12],
                    custom_data: 0,
                    mask: 0,
                    flags: wgpu::AccelerationStructureInstanceFlags::empty(),
                    blas_address: 0,
                    pipeline_intersection_data_offset: 0,
                },
                &mut instance,
            );
            instance.len() as u64 * u64::from(count.max(1))
        }
    };
    Some(sizes.acceleration_structure_size + instance_buffer_bytes)
}

/// Anchor cells, along any axis, between the camera's Anchor and the bound
/// static TLAS's past which a build re-anchors it, and runs though no static
/// Instance changed: a Chunk's edge. Within it, the camera adds less than
/// 320 m to what a shadow ray composes in the TLAS's frame, and less than
/// 4.9 mm to its offset.
const REANCHOR_CELLS: i32 = (CHUNK_EDGE_METRES / ANCHOR_CELL_SIZE) as i32;

/// Frames a Far proxy's entry change waits for a build that another change
/// or a re-anchor starts before it starts one itself.
const FAR_PROXY_BUILD_WAIT_FRAMES: u64 = 120;

/// The radius of its placed bounding sphere a static Instance needs, per
/// metre of its distance from the camera past the slack, to be kept.
const KEPT_RADIUS_PER_METRE: f64 = 0.01;

/// How far the camera strays from where every static Instance was last
/// judged before each is judged again: two Anchor cells.
const JUDGED_AGAIN_PAST_METRES: f64 = 2.0 * ANCHOR_CELL_SIZE;

/// Frames a judgement of every static Instance spreads over, a share of
/// slots in each.
const JUDGING_FRAMES: u32 = 8;

/// The slack: how far the camera may be from where it judged a static
/// Instance while that verdict stands: `JUDGED_AGAIN_PAST_METRES`, then an
/// Anchor cell while the judgement that follows spreads over
/// `JUDGING_FRAMES`, for a camera that moves no faster.
const JUDGING_SLACK_METRES: f64 = JUDGED_AGAIN_PAST_METRES + ANCHOR_CELL_SIZE;

/// Spent change lists the static TLAS keeps for later frames' changes: the
/// largest.
const SPENT_CHANGE_LISTS: usize = 4;

/// Bytes of the changes a frame's static writes can make from which they
/// fill a spent change list in place of a fresh one.
const SPENT_CHANGE_LIST_LEAST_BYTES: usize = 64 * 1024;

/// Bytes a TLAS build uploads per filled entry on `backend`: the backend's
/// own instance record, which wgpu-core converts each to and stages
/// [ref:wgpu-31-tlas-instance-staging].
fn tlas_entry_upload_bytes(backend: wgpu::Backend) -> u64 {
    match backend {
        // `MTLIndirectAccelerationStructureInstanceDescriptor`
        // [ref:metal-indirect-instance-descriptor].
        wgpu::Backend::Metal => 72,
        // `VkAccelerationStructureInstanceKHR`
        // [ref:vulkan-acceleration-structure-instance],
        // `D3D12_RAYTRACING_INSTANCE_DESC`
        // [ref:d3d12-raytracing-instance-desc].
        _ => 64,
    }
}

/// The static TLAS (ADR 0020): each static Instance in an entry of its own,
/// but those small for their distance from the camera (`Verdict`), tagged
/// with its slot, in a frame whose origin is the corner of an Anchor:
/// the camera's when the first static Instance took an entry, or when a
/// build last re-anchored it (ADR 0014). Two TLASes hold it: rays
/// trace the bound one while a worker thread brings the spare up to date
/// and records its build, which the main thread submits (ADR 0016), and the
/// spare is bound from the frame after that submit. A frame that changes a
/// static Instance or frees one's slot starts a build once the spare is
/// idle, as does a frame whose camera's Anchor is more than
/// `REANCHOR_CELLS` from the bound TLAS's along an axis. A Far proxy's entry
/// change starts none of its own while frames pace themselves: it joins the
/// next build, and starts one once it is `FAR_PROXY_BUILD_WAIT_FRAMES` old,
/// as Far proxies cross the View distance several times a second and every
/// build is of every entry. Both are built
/// empty at creation, so rays can always query them, and take the camera's
/// Anchor with no build until a static Instance takes an entry.
pub struct StaticTlas {
    bound: AnchoredTlas,
    /// Which of the two `bound` is: 0 for the one bound at creation.
    bound_index: usize,
    spare: Option<Spare>,
    /// The entry changes each TLAS's entries lack, by TLAS, oldest first;
    /// the bound one's are those its last build lacked.
    behind: [Vec<ChangeBatch>; 2],
    /// Change lists both TLASes have taken, emptied, the largest of which a
    /// later frame's changes fill in place of a fresh one; past
    /// `SPENT_CHANGE_LISTS`, the smallest go to the next worker, which frees
    /// them.
    spent_changes: Vec<Vec<EntryChange>>,
    /// The number of the newest Frame data it took.
    frame: u64,
    capacity: u32,
    /// The entry each slot's static Instance holds, by slot, up to the
    /// highest slot that held one.
    entry_by_slot: Vec<Option<u32>>,
    /// Entries emptied since they were filled, taken before fresh ones.
    free_entries: Vec<u32>,
    /// One past the highest entry filled.
    end: u32,
    /// Static Instances it had no free entry for, by slot, which take the
    /// entries still free after a later frame's writes, lowest slot first.
    left_out: BTreeMap<u32, StaticInstance>,
    /// Whether each slot's static Instance is a Far proxy's, by slot, up to
    /// the highest slot that held one.
    far_proxy_by_slot: Vec<bool>,
    /// Bytes each filled entry uploads per build.
    entry_upload_bytes: u64,
    /// The verdict on each static Instance but a Far proxy's, by slot, up
    /// to the highest slot that held one.
    verdicts: Vec<Option<Verdict>>,
    /// The placement of each slot with a verdict, by slot, which one that
    /// turns back to kept takes its entry with.
    judged_placements: Vec<Option<JudgedPlacement>>,
    /// The camera's position when the latest judgement started.
    judged_from: Option<InstancePosition>,
    /// The judgement still spreading over its frames, if one is.
    judging: Option<Judging>,
    /// Static Instances left out as small for their distance.
    small_left_out: u32,
}

/// Whether a static Instance is left out as small for its distance from the
/// camera, with what decides it.
#[derive(Clone, Copy)]
struct Verdict {
    /// The centre of its Mesh's box, placed.
    centre: InstancePosition,
    /// The distance from the camera within which it is kept: its placed
    /// bounding sphere's radius over `KEPT_RADIUS_PER_METRE`, plus the
    /// slack.
    kept_within_metres: f32,
    left_out: bool,
}

/// A judgement of every static Instance, from `StaticTlas::judged_from`.
struct Judging {
    next_slot: u32,
    slots_per_frame: u32,
    /// Whether it, or a judgement it took over from, changed an entry, which
    /// starts a build when it ends.
    changed: bool,
}

/// One of the static TLAS's two TLASes, in the frame whose origin is the
/// corner of `anchor`, with the position of each entry's Instance, from
/// which a build that moves `anchor` composes every entry's translation
/// anew.
struct AnchoredTlas {
    tlas: Counted<wgpu::Tlas>,
    anchor: [i32; 3],
    /// By entry, up to the highest entry filled; an emptied entry's is stale.
    positions: Vec<InstancePosition>,
}

/// An Instance's position: its Anchor and its offset from that cell's corner
/// (ADR 0014).
#[derive(Clone, Copy, Default)]
struct InstancePosition {
    anchor: [i32; 3],
    offset: [f32; 3],
}

impl InstancePosition {
    fn of(instance: &InstanceData) -> Self {
        Self {
            anchor: instance.anchor,
            offset: instance.offset,
        }
    }

    fn distance_metres(&self, other: &Self) -> f64 {
        glam::DVec3::from_array(std::array::from_fn(|axis| {
            let cells = i64::from(self.anchor[axis]) - i64::from(other.anchor[axis]);
            cells as f64 * ANCHOR_CELL_SIZE + f64::from(self.offset[axis])
                - f64::from(other.offset[axis])
        }))
        .length()
    }
}

impl Verdict {
    /// The verdict on the static Instance of `instance_data` placing `mesh`,
    /// judged from `judged_from`.
    fn of(instance_data: &InstanceData, mesh: &Mesh, judged_from: &InstancePosition) -> Self {
        let [lowest, highest] = mesh.bounds.map(glam::Vec3::from);
        let [x_axis, y_axis, z_axis] = instance_data
            .rotation_scale
            .map(|column| glam::Vec4::from(column).truncate());
        let box_centre = 0.5 * (lowest + highest);
        let placed = x_axis * box_centre.x + y_axis * box_centre.y + z_axis * box_centre.z;
        let centre = InstancePosition {
            anchor: instance_data.anchor,
            offset: (glam::Vec3::from(instance_data.offset) + placed).to_array(),
        };
        let largest_scale = [x_axis, y_axis, z_axis]
            .map(glam::Vec3::length_squared)
            .into_iter()
            .fold(0.0, f32::max)
            .sqrt();
        let radius_metres = 0.5 * (highest - lowest).length() * largest_scale;
        let kept_within_metres =
            (f64::from(radius_metres) / KEPT_RADIUS_PER_METRE + JUDGING_SLACK_METRES) as f32;
        let mut verdict = Self {
            centre,
            kept_within_metres,
            left_out: false,
        };
        verdict.left_out = verdict.leaves_out_from(judged_from);
        verdict
    }

    fn leaves_out_from(&self, judged_from: &InstancePosition) -> bool {
        self.centre.distance_metres(judged_from) > f64::from(self.kept_within_metres)
    }
}

/// A static Instance as an entry takes it: its TLAS Instance, whose
/// translation the TLAS composes from `position` in its own frame.
#[derive(Clone)]
struct StaticInstance {
    tlas_instance: wgpu::TlasInstance,
    position: InstancePosition,
}

/// Pushes `change` onto `changes`, first making room for `room` changes
/// when it is full, so a frame's changes grow at most once per walk.
fn push_change(changes: &mut Vec<EntryChange>, change: EntryChange, room: usize) {
    if changes.len() == changes.capacity() {
        changes.reserve(room);
    }
    changes.push(change);
}

/// Splits all but the `SPENT_CHANGE_LISTS` largest of `lists` off them.
fn split_off_smallest_lists(lists: &mut Vec<Vec<EntryChange>>) -> Vec<Vec<EntryChange>> {
    lists.sort_unstable_by_key(|changes| std::cmp::Reverse(changes.capacity()));
    lists.split_off(SPENT_CHANGE_LISTS.min(lists.len()))
}

/// What a judged static Instance's `StaticInstance` is made again from.
#[derive(Clone, Copy)]
struct JudgedPlacement {
    /// The Mesh's index in the Mesh pool.
    mesh: u32,
    /// Its transform, unplaced.
    transform: [f32; 12],
    position: InstancePosition,
}

impl JudgedPlacement {
    /// The static Instance in `slot` that it places, with its Mesh's BLAS
    /// from `mesh_pool`; `None` if the Mesh has none.
    fn instance(&self, slot: u32, mesh_pool: &MeshPool) -> Option<StaticInstance> {
        let handle = mesh_pool.handle_at(self.mesh)?;
        Some(StaticInstance {
            tlas_instance: tlas_instance(
                mesh_pool.blas(handle)?,
                self.transform,
                slot,
                mesh_pool.thin_radius_metres(handle),
            ),
            position: self.position,
        })
    }
}

/// The TLAS that is not bound.
enum Spare {
    /// On the main thread.
    Idle(AnchoredTlas),
    /// On the worker, which takes the entry changes it lacks and, when it
    /// builds, takes it to the bound TLAS's Anchor, or to the camera's once
    /// that is more than `REANCHOR_CELLS` away, and records its build.
    /// `built_from` is the frame of the earliest change the bound TLAS lacks
    /// that starts a build; `uploaded_bytes`, what its build uploads.
    Working {
        worker: std::thread::JoinHandle<Work>,
        built_from: Option<u64>,
        uploaded_bytes: u64,
    },
    /// Its build submitted, bound from the next frame.
    Submitted {
        tlas: AnchoredTlas,
        built_from: Option<u64>,
    },
}

/// What the worker hands back.
struct Work {
    tlas: AnchoredTlas,
    build: Option<wgpu::CommandBuffer>,
    time: Duration,
    /// The change lists of at least `SPENT_CHANGE_LIST_LEAST_BYTES` it took
    /// after the other TLAS, emptied.
    spent_changes: Vec<Vec<EntryChange>>,
}

/// The entry changes of one frame, and whether one of them starts a build:
/// any but a Far proxy's.
struct ChangeBatch {
    frame: u64,
    changes: Arc<Vec<EntryChange>>,
    starts_build: bool,
}

struct EntryChange {
    entry: u32,
    instance: Option<StaticInstance>,
}

/// What a static TLAS's update did on the main thread's behalf.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct StaticTlasUpdate {
    /// The worker's time on the build the update submitted: taking the
    /// entry changes, recording and finishing.
    pub build_time: Option<Duration>,
    /// When the update bound a newly built TLAS that brings a change that
    /// starts a build, the frames since the earliest such change it brings:
    /// how long a newly loaded Chunk's Instances waited to be traced.
    pub frames_until_traced: Option<u32>,
    /// The bytes the build the update submitted uploads: every filled
    /// entry's instance record; zero when it submitted none.
    pub uploaded_bytes: u64,
}

impl StaticTlas {
    /// An empty static TLAS of `capacity` entries, both TLASes counted in
    /// `memory` and built at once through `queue`.
    pub fn new(
        device: &wgpu::Device,
        memory: &GpuMemory,
        queue: &wgpu::Queue,
        capacity: u32,
    ) -> Self {
        let create = |label| AnchoredTlas {
            tlas: memory.create_tlas(
                device,
                &wgpu::CreateTlasDescriptor {
                    label: Some(label),
                    max_instances: capacity,
                    // Rebuilt only when its Instances change or it re-anchors,
                    // traced every frame.
                    flags: wgpu::AccelerationStructureFlags::PREFER_FAST_TRACE,
                    update_mode: wgpu::AccelerationStructureUpdateMode::Build,
                },
            ),
            anchor: [0; 3],
            positions: Vec::new(),
        };
        let bound = create("Static TLAS 0");
        let spare = create("Static TLAS 1");
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("Static TLAS Encoder"),
        });
        encoder.build_acceleration_structures(std::iter::empty(), [&*bound.tlas, &*spare.tlas]);
        queue.submit(std::iter::once(encoder.finish()));
        Self {
            bound,
            bound_index: 0,
            spare: Some(Spare::Idle(spare)),
            behind: [Vec::new(), Vec::new()],
            spent_changes: Vec::new(),
            frame: 0,
            capacity,
            entry_by_slot: Vec::new(),
            free_entries: Vec::new(),
            end: 0,
            left_out: BTreeMap::new(),
            far_proxy_by_slot: Vec::new(),
            entry_upload_bytes: tlas_entry_upload_bytes(device.adapter_info().backend),
            verdicts: Vec::new(),
            judged_placements: Vec::new(),
            judged_from: None,
            judging: None,
            small_left_out: 0,
        }
    }

    /// Takes `frame`'s Instance writes as entry changes stamped with its
    /// number, each static one's BLAS from `mesh_pool`; binds the spare if
    /// its build was submitted in the
    /// frame before; collects the worker's result, submitting its build
    /// through `queue`; and hands the idle spare to a new worker on
    /// `device` when either TLAS lacks a change or the bound one is to
    /// re-anchor at `frame`'s camera. With `wait`, it waits for that worker,
    /// and a Far proxy's entry change starts a build as any other does, so
    /// no frame depends on the worker's timing or on the frames before it.
    pub fn update(
        &mut self,
        frame: &FrameData,
        mesh_pool: &MeshPool,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        wait: bool,
    ) -> StaticTlasUpdate {
        self.frame = frame.number;
        self.follow_the_camera_while_empty(frame.camera.anchor);
        let probe_started = crate::stats::ProbeStart::now();
        let (changes, starts_build) = self.entry_changes(frame, mesh_pool, wait);
        crate::stats::probe("st.entry_changes", probe_started);
        if !changes.is_empty() || starts_build {
            let changes = Arc::new(changes);
            for behind in &mut self.behind {
                behind.push(ChangeBatch {
                    frame: self.frame,
                    changes: changes.clone(),
                    starts_build: starts_build || wait,
                });
            }
        } else if changes.capacity() > 0 {
            self.spent_changes.push(changes);
        }
        let mut update = StaticTlasUpdate::default();
        if let Some(Spare::Submitted { .. }) = self.spare {
            let Some(Spare::Submitted { tlas, built_from }) = self.spare.take() else {
                unreachable!("matched")
            };
            let unbound = std::mem::replace(&mut self.bound, tlas);
            self.bound_index = 1 - self.bound_index;
            self.spare = Some(Spare::Idle(unbound));
            update.frames_until_traced =
                built_from.map(|built_from| (self.frame - built_from) as u32);
        }
        loop {
            self.collect(queue, wait, &mut update);
            let probe_started = crate::stats::ProbeStart::now();
            if !self.start(device, frame.camera.anchor) || !wait {
                break;
            }
            crate::stats::probe("st.start", probe_started);
        }
        crate::stats::probe_count("st.spent_lists", self.spent_changes.len() as u64);
        crate::stats::probe_count(
            "st.spent_entries",
            (self.spent_changes.iter())
                .map(|changes| changes.capacity() as u64)
                .sum(),
        );
        update
    }

    /// Moves both TLASes to `camera_anchor` while no static Instance has
    /// taken an entry, which needs no build.
    fn follow_the_camera_while_empty(&mut self, camera_anchor: [i32; 3]) {
        if self.end == 0
            && let Some(Spare::Idle(spare)) = &mut self.spare
        {
            self.bound.anchor = camera_anchor;
            spare.anchor = camera_anchor;
        }
    }

    /// The entry changes of `frame`'s Instance writes and of the running
    /// judgement's share, its entries taken and freed as its static
    /// Instances need, and whether one of them starts a build: a write's but
    /// a Far proxy's, or the judgement's once it ends. With `at_once`, a
    /// judgement that starts ends in the same frame.
    fn entry_changes(
        &mut self,
        frame: &FrameData,
        mesh_pool: &MeshPool,
        at_once: bool,
    ) -> (Vec<EntryChange>, bool) {
        let mut static_writes_left: usize = (frame.instance_writes.iter())
            .filter(|write| !write.moving)
            .map(|write| write.instances.len())
            .sum();
        let largest_index = (0..self.spent_changes.len())
            .max_by_key(|&index| self.spent_changes[index].capacity())
            .filter(|&index| {
                static_writes_left * size_of::<EntryChange>() >= SPENT_CHANGE_LIST_LEAST_BYTES
                    && self.spent_changes[index].capacity() >= static_writes_left
            });
        let mut changes =
            largest_index.map_or_else(Vec::new, |index| self.spent_changes.swap_remove(index));
        let mut starts_build = false;
        let was_leaving_out = !self.left_out.is_empty();
        let judged_from = self.judge_again_once_strayed(&frame.camera, at_once);
        for write in &frame.instance_writes {
            let instances = &frame.instances[write.instances.clone()];
            for (slot, instance) in (write.first_slot..).zip(instances) {
                let room = static_writes_left;
                static_writes_left -= usize::from(!write.moving);
                // A freed slot's Instance has no Mesh, so no BLAS.
                let blas = (!write.moving)
                    .then(|| {
                        let handle = mesh_pool.handle_at(instance.mesh)?;
                        debug_assert!(
                            mesh_pool.blas_ready(handle),
                            "a static Instance placed before its Mesh's BLAS is ready"
                        );
                        Some((
                            mesh_pool.blas(handle)?,
                            mesh_pool.thin_radius_metres(handle),
                            mesh_pool.is_far_proxy(handle),
                            mesh_pool.get(handle)?,
                        ))
                    })
                    .flatten();
                let held_far_proxy =
                    (self.far_proxy_by_slot.get_mut(slot as usize)).is_some_and(std::mem::take);
                let Some((blas, thin_radius_metres, far_proxy, mesh)) = blas else {
                    self.forget_judged(slot);
                    if let Some(entry) = self.release(slot) {
                        starts_build |= !held_far_proxy;
                        push_change(
                            &mut changes,
                            EntryChange {
                                entry,
                                instance: None,
                            },
                            room,
                        );
                    }
                    continue;
                };
                if far_proxy {
                    self.forget_judged(slot);
                    let slot = slot as usize;
                    if slot >= self.far_proxy_by_slot.len() {
                        self.far_proxy_by_slot.resize(slot + 1, false);
                    }
                    self.far_proxy_by_slot[slot] = true;
                }
                let instance_data = instance;
                let transform = unplaced_transform(instance_data);
                let position = InstancePosition::of(instance_data);
                let instance = StaticInstance {
                    tlas_instance: tlas_instance(blas, transform, slot, thin_radius_metres),
                    position,
                };
                if !far_proxy {
                    let verdict = Verdict::of(instance_data, mesh, &judged_from);
                    let placement = JudgedPlacement {
                        mesh: instance_data.mesh,
                        transform,
                        position,
                    };
                    self.judge(slot, verdict, placement);
                    if verdict.left_out {
                        if let Some(entry) = self.release(slot) {
                            starts_build = true;
                            push_change(
                                &mut changes,
                                EntryChange {
                                    entry,
                                    instance: None,
                                },
                                room,
                            );
                        }
                        continue;
                    }
                }
                match self.entry_of(slot) {
                    Some(entry) => {
                        starts_build |= !far_proxy;
                        push_change(
                            &mut changes,
                            EntryChange {
                                entry,
                                instance: Some(instance),
                            },
                            room,
                        );
                    }
                    None => {
                        self.left_out.insert(slot, instance);
                    }
                }
            }
        }
        starts_build |= self.judge_share(&judged_from, mesh_pool, &mut changes);
        while !self.left_out.is_empty()
            && let Some(entry) = self.take_entry()
        {
            let (slot, instance) = self.left_out.pop_first().expect("not empty");
            self.hold(slot, entry);
            starts_build |= self.far_proxy_by_slot.get(slot as usize) != Some(&true);
            changes.push(EntryChange {
                entry,
                instance: Some(instance),
            });
        }
        if !was_leaving_out && !self.left_out.is_empty() {
            tracing::warn!(
                left_out = self.left_out.len(),
                capacity = self.capacity,
                "Static Instances left out of the static TLAS: it is full, so they cast no shadow"
            );
        }
        (changes, starts_build)
    }

    /// Takes the worker's result, with `wait` waiting for it, else once it
    /// is done, and submits its build through `queue`.
    fn collect(&mut self, queue: &wgpu::Queue, wait: bool, update: &mut StaticTlasUpdate) {
        let Some(Spare::Working { worker, .. }) = &self.spare else {
            return;
        };
        if !wait && !worker.is_finished() {
            return;
        }
        let Some(Spare::Working {
            worker,
            built_from,
            uploaded_bytes,
        }) = self.spare.take()
        else {
            unreachable!("matched")
        };
        let work = worker
            .join()
            .unwrap_or_else(|panic| std::panic::resume_unwind(panic));
        self.spent_changes.extend(work.spent_changes);
        self.spare = Some(match work.build {
            Some(build) => {
                let probe_started = crate::stats::ProbeStart::now();
                queue.submit(std::iter::once(build));
                crate::stats::probe("st.submit_build", probe_started);
                update.build_time = Some(work.time);
                update.uploaded_bytes = uploaded_bytes;
                Spare::Submitted {
                    tlas: work.tlas,
                    built_from,
                }
            }
            None => Spare::Idle(work.tlas),
        });
    }

    /// Hands the idle spare to a worker on `device` when its entries lack a
    /// change, the bound TLAS's build lacks one that starts a build or one
    /// `FAR_PROXY_BUILD_WAIT_FRAMES` old, or the bound TLAS's Anchor is
    /// more than `REANCHOR_CELLS` from `camera_anchor` along an axis. The
    /// worker records its build in the latter two cases, and re-anchors it
    /// at `camera_anchor` in the last alone. Returns whether it did.
    fn start(&mut self, device: &wgpu::Device, camera_anchor: [i32; 3]) -> bool {
        let spare_index = 1 - self.bound_index;
        let lacking = &self.behind[self.bound_index];
        let built_from = (lacking.iter())
            .find(|batch| batch.starts_build)
            .map(|batch| batch.frame);
        let waited = lacking
            .first()
            .is_some_and(|batch| self.frame - batch.frame >= FAR_PROXY_BUILD_WAIT_FRAMES);
        let camera_strayed = (0..3).any(|axis| {
            (i64::from(camera_anchor[axis]) - i64::from(self.bound.anchor[axis])).abs()
                > i64::from(REANCHOR_CELLS)
        });
        let records_build = built_from.is_some() || waited || camera_strayed;
        let build_anchor = if camera_strayed {
            camera_anchor
        } else {
            self.bound.anchor
        };
        if !matches!(self.spare, Some(Spare::Idle(_)))
            || (self.behind[spare_index].is_empty() && !records_build)
        {
            return false;
        }
        let Some(Spare::Idle(mut tlas)) = self.spare.take() else {
            unreachable!("matched")
        };
        let batches = std::mem::take(&mut self.behind[spare_index]);
        let filled_entries = u64::from(self.end) - self.free_entries.len() as u64;
        let uploaded_bytes = filled_entries * self.entry_upload_bytes;
        let device = records_build.then(|| device.clone());
        let evicted_changes = split_off_smallest_lists(&mut self.spent_changes);
        let worker = std::thread::Builder::new()
            .name("Static TLAS Worker".to_string())
            .spawn(move || {
                let started = Instant::now();
                let moved = device.is_some()
                    && std::mem::replace(&mut tlas.anchor, build_anchor) != build_anchor;
                for change in batches.iter().flat_map(|batch| batch.changes.iter()) {
                    tlas.apply(change);
                }
                drop(evicted_changes);
                let mut spent_changes: Vec<Vec<EntryChange>> = (batches.into_iter())
                    .filter_map(|batch| Arc::try_unwrap(batch.changes).ok())
                    .filter(|changes| {
                        changes.capacity() * size_of::<EntryChange>()
                            >= SPENT_CHANGE_LIST_LEAST_BYTES
                    })
                    .collect();
                spent_changes.iter_mut().for_each(Vec::clear);
                if moved {
                    tlas.place_every_entry();
                }
                let build = device.map(|device| {
                    let mut encoder =
                        device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
                            label: Some("Static TLAS Encoder"),
                        });
                    encoder.build_acceleration_structures(
                        std::iter::empty(),
                        std::iter::once(&*tlas.tlas),
                    );
                    encoder.finish()
                });
                Work {
                    tlas,
                    build,
                    time: started.elapsed(),
                    spent_changes,
                }
            })
            .expect("the OS starts a thread");
        self.spare = Some(Spare::Working {
            worker,
            built_from,
            uploaded_bytes,
        });
        true
    }

    /// The entry of `slot`'s static Instance, taking one if it has none;
    /// None when it is full.
    fn entry_of(&mut self, slot: u32) -> Option<u32> {
        self.left_out.remove(&slot);
        if let Some(entry) = self.entry_by_slot.get(slot as usize).copied().flatten() {
            return Some(entry);
        }
        let entry = self.take_entry()?;
        self.hold(slot, entry);
        Some(entry)
    }

    /// Frees `slot`'s entry, if it has one, and returns it; drops its
    /// Instance if left out.
    fn release(&mut self, slot: u32) -> Option<u32> {
        self.left_out.remove(&slot);
        let entry = self
            .entry_by_slot
            .get_mut(slot as usize)
            .and_then(Option::take)?;
        self.free_entries.push(entry);
        Some(entry)
    }

    fn hold(&mut self, slot: u32, entry: u32) {
        let slot = slot as usize;
        if slot >= self.entry_by_slot.len() {
            self.entry_by_slot.resize(slot + 1, None);
        }
        self.entry_by_slot[slot] = Some(entry);
    }

    /// A freed entry, else a fresh one, else None when it is full.
    fn take_entry(&mut self) -> Option<u32> {
        self.free_entries.pop().or_else(|| {
            let fresh = (self.end < self.capacity).then_some(self.end)?;
            self.end += 1;
            Some(fresh)
        })
    }

    /// Where the static Instances are judged from this frame: `camera`'s
    /// position, from which a judgement of every one starts, once it is
    /// more than `JUDGED_AGAIN_PAST_METRES` from where the last started. The
    /// judgement spreads over `JUDGING_FRAMES`, unless `at_once`.
    fn judge_again_once_strayed(
        &mut self,
        camera: &CameraUniform,
        at_once: bool,
    ) -> InstancePosition {
        let camera = InstancePosition {
            anchor: camera.anchor,
            offset: camera.offset,
        };
        let Some(judged_from) = self.judged_from else {
            self.judged_from = Some(camera);
            return camera;
        };
        if judged_from.distance_metres(&camera) <= JUDGED_AGAIN_PAST_METRES {
            return judged_from;
        }
        self.judged_from = Some(camera);
        self.judging = Some(Judging {
            next_slot: 0,
            slots_per_frame: if at_once {
                u32::MAX
            } else {
                (self.verdicts.len() as u32).div_ceil(JUDGING_FRAMES).max(1)
            },
            changed: (self.judging.take()).is_some_and(|judging| judging.changed),
        });
        camera
    }

    /// Holds `verdict` as `slot`'s, in place of any it had, on its static
    /// Instance placed as `placement`.
    fn judge(&mut self, slot: u32, verdict: Verdict, placement: JudgedPlacement) {
        let slot = slot as usize;
        if slot >= self.verdicts.len() {
            self.verdicts.resize(slot + 1, None);
            self.judged_placements.resize(slot + 1, None);
        }
        let was_left_out = self.verdicts[slot].is_some_and(|earlier| earlier.left_out);
        self.small_left_out =
            self.small_left_out + u32::from(verdict.left_out) - u32::from(was_left_out);
        self.verdicts[slot] = Some(verdict);
        self.judged_placements[slot] = Some(placement);
    }

    /// Drops `slot`'s verdict, if it has one.
    fn forget_judged(&mut self, slot: u32) {
        let Some(verdict) = (self.verdicts.get_mut(slot as usize)).and_then(Option::take) else {
            return;
        };
        self.judged_placements[slot as usize] = None;
        self.small_left_out -= u32::from(verdict.left_out);
    }

    /// Judges the running judgement's share of slots from `judged_from`,
    /// leaving out and taking back entries as their verdicts change; returns
    /// whether the judgement ended having changed one, which starts a build.
    /// Until then, its changes join the builds that others start.
    fn judge_share(
        &mut self,
        judged_from: &InstancePosition,
        mesh_pool: &MeshPool,
        changes: &mut Vec<EntryChange>,
    ) -> bool {
        let Some(mut judging) = self.judging.take() else {
            return false;
        };
        let end = (judging.next_slot.saturating_add(judging.slots_per_frame))
            .min(self.verdicts.len() as u32);
        for slot in judging.next_slot..end {
            let Some(verdict) = &mut self.verdicts[slot as usize] else {
                continue;
            };
            let left_out = verdict.leaves_out_from(judged_from);
            if left_out == verdict.left_out {
                continue;
            }
            let room = (end - slot) as usize;
            if left_out {
                verdict.left_out = true;
                self.small_left_out += 1;
                if let Some(entry) = self.release(slot) {
                    judging.changed = true;
                    push_change(
                        changes,
                        EntryChange {
                            entry,
                            instance: None,
                        },
                        room,
                    );
                }
            } else {
                let placement = self.judged_placements[slot as usize]
                    .expect("a slot with a verdict holds its placement");
                let Some(instance) = placement.instance(slot, mesh_pool) else {
                    tracing::warn!(
                        slot,
                        "a static Instance's Mesh has no BLAS: it stays left out"
                    );
                    continue;
                };
                verdict.left_out = false;
                self.small_left_out -= 1;
                match self.entry_of(slot) {
                    Some(entry) => {
                        judging.changed = true;
                        push_change(
                            changes,
                            EntryChange {
                                entry,
                                instance: Some(instance),
                            },
                            room,
                        );
                    }
                    None => {
                        self.left_out.insert(slot, instance);
                    }
                }
            }
        }
        judging.next_slot = end;
        if end < self.verdicts.len() as u32 {
            self.judging = Some(judging);
            return false;
        }
        judging.changed
    }

    /// Each TLAS's binding, by index, which stays valid as it is rebuilt in
    /// place: called before its first update, while neither is on the
    /// worker.
    pub fn bindings(&self) -> [wgpu::BindingResource<'_>; 2] {
        let Some(Spare::Idle(spare)) = &self.spare else {
            panic!("the spare is on the worker");
        };
        let mut bindings = [self.bound.tlas.as_binding(), spare.tlas.as_binding()];
        bindings.rotate_left(self.bound_index);
        bindings
    }

    /// Whether static Instances hold entries and rays trace none of them yet.
    pub fn awaits_its_first_build(&self) -> bool {
        self.end > 0 && self.bound.positions.is_empty()
    }

    /// The index of the TLAS rays trace this frame, as `bindings` orders
    /// them.
    pub fn bound_index(&self) -> usize {
        self.bound_index
    }

    /// The Anchor whose corner is the bound TLAS's frame's origin: the
    /// camera's when a build last re-anchored it, or in this frame's Frame
    /// data until a static Instance takes an entry.
    pub fn anchor(&self) -> [i32; 3] {
        self.bound.anchor
    }

    /// The newest Frame data whose static changes rays trace next frame.
    pub fn traced_through(&self) -> u64 {
        let traced_next = match self.spare {
            Some(Spare::Submitted { .. }) => 1 - self.bound_index,
            _ => self.bound_index,
        };
        self.traced_through_by(traced_next)
    }

    /// The newest Frame data whose static changes rays trace this frame,
    /// once it is updated.
    pub fn bound_traced_through(&self) -> u64 {
        self.traced_through_by(self.bound_index)
    }

    fn traced_through_by(&self, index: usize) -> u64 {
        let lacked = self.behind[index].first();
        lacked.map_or(self.frame, |batch| batch.frame.saturating_sub(1))
    }

    /// Static Instances it leaves out, as it is full.
    pub fn instances_left_out(&self) -> u32 {
        self.left_out.len() as u32
    }

    /// Static Instances it leaves out as small for their distance from the
    /// camera.
    pub fn small_instances_left_out(&self) -> u32 {
        self.small_left_out
    }
}

impl AnchoredTlas {
    /// Takes `change`, composing its Instance's translation in its frame.
    fn apply(&mut self, change: &EntryChange) {
        let entry = change.entry as usize;
        let instance = change.instance.as_ref().map(|instance| {
            if entry >= self.positions.len() {
                self.positions
                    .resize(entry + 1, InstancePosition::default());
            }
            self.positions[entry] = instance.position;
            let mut tlas_instance = instance.tlas_instance.clone();
            place(&mut tlas_instance.transform, instance.position, self.anchor);
            tlas_instance
        });
        *self
            .tlas
            .get_mut_single(entry)
            .expect("entries are taken under its capacity") = instance;
    }

    /// Composes every entry's translation anew in its frame.
    fn place_every_entry(&mut self) {
        let anchor = self.anchor;
        let entries = self
            .tlas
            .get_mut_slice(0..self.positions.len())
            .expect("positions are held for entries under its capacity");
        for (entry, &position) in entries.iter_mut().zip(&self.positions) {
            if let Some(instance) = entry {
                place(&mut instance.transform, position, anchor);
            }
        }
    }
}

/// The dynamic TLAS (ADR 0020): the Moving Instances that Frame data lists,
/// each tagged with its slot, rebuilt each frame in the static TLAS's frame,
/// so a ray composed once is traced against both. Its entries are filled
/// before the frame's uploads, which carry the box that holds them, and its
/// build goes in a command buffer of its own, so its recording and its
/// submit are timed on their own, between two markers that time it on the
/// GPU.
pub struct DynamicTlas {
    tlas: Counted<wgpu::Tlas>,
    /// Entries its last fill filled, from the first.
    filled: usize,
    /// The bytes the build of its last fill uploads, until `record` records
    /// it; none when that fill left nothing to build.
    unrecorded_upload_bytes: Option<u64>,
    /// Bytes each filled entry uploads per build.
    entry_upload_bytes: u64,
    /// One invocation that queries the TLAS, recorded on either side of its
    /// build: the GPU runs neither marker alongside the build, as it would a
    /// pass that does not touch the TLAS, and a pass that does nothing writes
    /// no timestamp on Metal.
    marker_pipeline: wgpu::ComputePipeline,
    /// Its group 3 (`DYNAMIC_TLAS_MARKERS`).
    marker_bind_group: wgpu::BindGroup,
    /// What the markers found, which nothing reads.
    _marker_result: Counted<wgpu::Buffer>,
    /// The encoder `prepare_encoder` created for the next `record`.
    encoder: Option<wgpu::CommandEncoder>,
    /// Where its last fill's entries fall seen along the first directional
    /// light, which `footprint_uploads` writes into the two buffers after it.
    footprint: DynamicFootprint,
    footprint_placement_buffer: Counted<wgpu::Buffer>,
    footprint_grid_buffer: Counted<wgpu::Buffer>,
}

impl DynamicTlas {
    /// An empty dynamic TLAS of `DYNAMIC_TLAS_CAPACITY` entries on
    /// `backend`, built through `queue` at once, so a marker never queries it
    /// unbuilt.
    pub fn new(
        device: &wgpu::Device,
        memory: &GpuMemory,
        queue: &wgpu::Queue,
        backend: wgpu::Backend,
    ) -> Self {
        let tlas = memory.create_tlas(
            device,
            &wgpu::CreateTlasDescriptor {
                label: Some("Dynamic TLAS"),
                max_instances: DYNAMIC_TLAS_CAPACITY,
                // Traced at every lit pixel, as the static TLAS is; ADR 0020's
                // per-frame cost was measured with this flag.
                flags: wgpu::AccelerationStructureFlags::PREFER_FAST_TRACE,
                update_mode: wgpu::AccelerationStructureUpdateMode::Build,
            },
        );
        let mut encoder = create_encoder(device);
        encoder.build_acceleration_structures(std::iter::empty(), std::iter::once(&*tlas));
        queue.submit(std::iter::once(encoder.finish()));
        let marker_result = memory.create_buffer(
            device,
            GpuMemoryKind::SceneAndPassBuffers,
            &wgpu::BufferDescriptor {
                label: Some("Dynamic TLAS Marker Result"),
                size: size_of::<u32>() as u64,
                usage: wgpu::BufferUsages::STORAGE,
                mapped_at_creation: false,
            },
        );
        let layout = DYNAMIC_TLAS_MARKERS.layout(device);
        let marker_bind_group = DYNAMIC_TLAS_MARKERS.bind_group(
            device,
            &layout,
            [
                ("dynamic_tlas", tlas.as_binding()),
                ("marker_result", marker_result.as_entire_binding()),
            ],
        );
        let shader = device.create_shader_module(shaders::DYNAMIC_TLAS_MARKER.descriptor());
        let groups = [(&DYNAMIC_TLAS_MARKERS, &layout)];
        let label = "Dynamic TLAS Marker Pipeline Layout";
        let pipeline_layout = pipeline_layout(device, label, &groups);
        let marker_pipeline =
            compute_pipeline(device, &pipeline_layout, &shader, "mark_dynamic_tlas", &[]);
        let footprint_buffer = |label, size, usage| {
            memory.create_buffer(
                device,
                GpuMemoryKind::SceneAndPassBuffers,
                &wgpu::BufferDescriptor {
                    label: Some(label),
                    size,
                    usage: usage | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                },
            )
        };
        let footprint_placement_buffer = footprint_buffer(
            "Dynamic Footprint Placement",
            size_of::<FootprintPlacement>() as u64,
            wgpu::BufferUsages::UNIFORM,
        );
        let footprint_grid_buffer = footprint_buffer(
            "Dynamic Footprint Grid",
            FOOTPRINT_GRID_BYTES,
            wgpu::BufferUsages::STORAGE,
        );
        Self {
            tlas,
            filled: 0,
            unrecorded_upload_bytes: None,
            entry_upload_bytes: tlas_entry_upload_bytes(backend),
            marker_pipeline,
            marker_bind_group,
            _marker_result: marker_result,
            encoder: None,
            footprint: DynamicFootprint::default(),
            footprint_placement_buffer,
            footprint_grid_buffer,
        }
    }

    /// Fills its entries with `frame`'s Moving Instances, each with its
    /// BLAS from `mesh_pool` and its transform from the corner of `anchor`,
    /// the static TLAS's, for `record` to build. Returns a box in that frame
    /// that holds every triangle they place, its lowest corner then its
    /// highest: each one's Mesh bounds, which hold every shape a bend gives
    /// it, placed by its transform; a point at the origin when they place
    /// none. Their footprint along `frame`'s first directional light waits
    /// for `footprint_uploads`.
    pub fn fill(
        &mut self,
        frame: &FrameData,
        mesh_pool: &MeshPool,
        anchor: [i32; 3],
    ) -> [[f32; 3]; 2] {
        // Prepare lists no more than its capacity.
        let listed = frame
            .moving_instances
            .iter()
            .take(DYNAMIC_TLAS_CAPACITY as usize);
        let filled = listed.len();
        let previously_filled = std::mem::replace(&mut self.filled, filled);
        let mut uploaded_entries = 0;
        let mut bounds: Option<[glam::Vec3; 2]> = None;
        let first_directional_light = (frame.light.directional_light_count > 0)
            .then(|| frame.lights.first())
            .flatten();
        self.footprint.begin(
            first_directional_light
                .and_then(|light| (-glam::Vec3::from(light.offset)).try_normalize()),
        );
        for (index, moving) in listed.enumerate() {
            let instance = &frame.instances[moving.instance];
            let mesh = mesh_pool.handle_at(instance.mesh).and_then(|handle| {
                let thin_radius_metres = mesh_pool.thin_radius_metres(handle);
                Some((
                    mesh_pool.blas(handle)?,
                    mesh_pool.get(handle)?,
                    thin_radius_metres,
                ))
            });
            self.tlas[index] = mesh.map(|(blas, mesh, thin_radius_metres)| {
                let transform = anchored_transform(instance, anchor);
                let [lowest, highest] = placed_bounds(&transform, mesh.bounds);
                self.footprint.add(&transform, mesh.bounds);
                bounds = Some(
                    bounds.map_or([lowest, highest], |[held_lowest, held_highest]| {
                        [held_lowest.min(lowest), held_highest.max(highest)]
                    }),
                );
                uploaded_entries += 1;
                tlas_instance(blas, transform, moving.slot, thin_radius_metres)
            });
        }
        for index in filled..previously_filled {
            self.tlas[index] = None;
        }
        self.unrecorded_upload_bytes = (filled > 0 || previously_filled > 0)
            .then_some(uploaded_entries * self.entry_upload_bytes);
        let bounds = bounds.unwrap_or_default();
        self.footprint
            .finish(bounds[0].abs().max(bounds[1].abs()).max_element());
        bounds.map(<[f32; 3]>::from)
    }

    /// The footprint its last fill placed, as the bytes of its placement's
    /// buffer and of its grid's, while it holds entries: a ray reads them
    /// only then.
    pub fn footprint_uploads(&self) -> impl Iterator<Item = (&wgpu::Buffer, u64, &[u8])> + Clone {
        let uploads = [
            (
                &*self.footprint_placement_buffer,
                0,
                bytemuck::bytes_of(self.footprint.placement()),
            ),
            (
                &*self.footprint_grid_buffer,
                0,
                bytemuck::cast_slice(self.footprint.grid()),
            ),
        ];
        uploads.into_iter().filter(|_| self.filled > 0)
    }

    /// The buffer of the footprint's placement, which `shadow_mask.wgsl`
    /// reads as a `FootprintPlacement`.
    pub fn footprint_placement_buffer(&self) -> &wgpu::Buffer {
        &self.footprint_placement_buffer
    }

    /// The buffer of the footprint's grid, a bit per cell.
    pub fn footprint_grid_buffer(&self) -> &wgpu::Buffer {
        &self.footprint_grid_buffer
    }

    /// Records the build of its last fill into a command buffer of
    /// `device`'s, between markers `queries` times, the end of the
    /// first and the start of the second. Returns the command buffer and the
    /// bytes the build uploads; `None` when that fill left nothing to build,
    /// as it held none and held none in the fill before, or was recorded.
    pub fn record(
        &mut self,
        device: &wgpu::Device,
        queries: Option<PassQueries<'_, '_>>,
    ) -> Option<(wgpu::CommandBuffer, u64)> {
        let uploaded_bytes = self.unrecorded_upload_bytes.take()?;
        let mut encoder = self
            .encoder
            .take()
            .unwrap_or_else(|| create_encoder(device));
        let [before, after] = queries.map_or([None, None], |queries| queries.bracket().map(Some));
        self.mark(&mut encoder, before);
        encoder.build_acceleration_structures(std::iter::empty(), std::iter::once(&*self.tlas));
        self.mark(&mut encoder, after);
        // wgpu-core creates a scratch buffer for each build as the encoder
        // finishes [ref:wgpu-30-tlas-scratch-per-build] (gfx-rs/wgpu#10881), and on
        // Vulkan and DX12 gpu-allocator's chunk map, keyed under a random hash
        // seed, grows in whichever frame its tombstones use up its growth room
        // [ref:gpu-allocator-0.28-chunk-map] [ref:hashbrown-0.16-rehash-grows],
        // so what this finish allocates is counted apart as well.
        let command_buffer = crate::stats::counting_as_tlas_build(|| encoder.finish());
        Some((command_buffer, uploaded_bytes))
    }

    /// Creates the encoder its next `record` records into, unless it holds
    /// one: called before the frame creates its own. A new encoder reuses
    /// the encoder the GPU finished with last [ref:wgpu-30-command-encoder-pool],
    /// and a frame submits the dynamic TLAS's build before its passes, so the
    /// build's encoder is released first. `Renderer::upload` retires the
    /// finished frames before the Ray scene calls this, so both are back in
    /// the pool
    /// even when the passes' submission retired the build before them.
    /// Created in this order, when no
    /// other submission takes an encoder, the two swap roles every frame, so
    /// every encoder the frames reuse records the frame's passes within its
    /// first two frames, and the state Metal keeps per encoder, which grows
    /// to the largest pipeline and bindings it recorded and never shrinks
    /// [ref:wgpu-hal-31-metal-command-state], has grown by then. Created in
    /// the other order, each keeps its role, until the GPU finishes a frame's
    /// build but not its passes before the next frame starts: that frame's
    /// passes then reuse the build's encoder, whose state grows in a frame
    /// the GPU's timing picks. An encoder held over a frame that builds
    /// nothing breaks the swap for a frame, harmlessly.
    pub fn prepare_encoder(&mut self, device: &wgpu::Device) {
        if self.encoder.is_none() {
            self.encoder = Some(create_encoder(device));
        }
    }

    /// Records a marker into `encoder`, timed into `timestamp_writes`; none
    /// without them. wgpu-core checks the first marker's query against the
    /// BLASes of the last build, so a BLAS rebuilt through wgpu since would
    /// fail the whole command buffer, build included.
    fn mark(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        timestamp_writes: Option<wgpu::ComputePassTimestampWrites<'_>>,
    ) {
        if timestamp_writes.is_none() {
            return;
        }
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("Dynamic TLAS Marker"),
            timestamp_writes,
        });
        pass.set_pipeline(&self.marker_pipeline);
        pass.set_bind_group(DYNAMIC_TLAS_MARKERS.index, &self.marker_bind_group, &[]);
        pass.dispatch_workgroups(1, 1, 1);
    }

    /// Its binding, which stays valid as it is rebuilt in place.
    pub fn binding(&self) -> wgpu::BindingResource<'_> {
        self.tlas.as_binding()
    }
}

/// How many of the narrowest width class's lower bound, 3.125 mm, a metre
/// holds; each class's bound is twice the one before.
pub(crate) const NARROWEST_SHADOW_CLASS_BOUNDS_PER_METRE: f32 = 320.0;

/// The width classes, an instance-mask bit each above the ordinary bit.
pub(crate) const SHADOW_WIDTH_CLASSES: u32 = 7;

/// An Instance's entry in a TLAS: `blas`, placed by `transform`
/// (`anchored_transform`) and tagged with its `slot`.
fn tlas_instance(
    blas: &wgpu::Blas,
    transform: [f32; 12],
    slot: u32,
    thin_radius_metres: Option<f32>,
) -> wgpu::TlasInstance {
    let mask = instance_mask(thin_radius_metres, &transform);
    let flags = wgpu::AccelerationStructureInstanceFlags::empty();
    let intersection_index = 0;
    wgpu::TlasInstance::new(blas, transform, slot, mask, intersection_index, flags)
}

/// A ray meets an entry whose mask shares a bit with its own
/// [ref:wgpu-31-tlas-instance-fields], so `shadow_ray_mask` reads these bits.
fn instance_mask(thin_radius_metres: Option<f32>, transform: &[f32; 12]) -> u8 {
    const ORDINARY_MASK: u8 = 1;
    let Some(radius_metres) = thin_radius_metres else {
        return ORDINARY_MASK;
    };
    let rows: [[f32; 4]; 3] = bytemuck::cast(*transform);
    let mut axis_scales = [0, 1, 2]
        .map(|column| glam::vec3(rows[0][column], rows[1][column], rows[2][column]).length());
    axis_scales.sort_by(f32::total_cmp);
    // The middle scale is the tube's radial one, whichever axis it runs along.
    let width_metres = 2.0 * radius_metres * axis_scales[1];
    let narrowest_bounds = (width_metres * NARROWEST_SHADOW_CLASS_BOUNDS_PER_METRE).max(1.0);
    let class = (narrowest_bounds as u32).ilog2();
    if class < SHADOW_WIDTH_CLASSES {
        2 << class
    } else {
        ORDINARY_MASK
    }
}

/// The share of a Mesh's largest coordinate its box grows by before it is
/// placed, for the bend pass's rounding: under Metal's fast math, sine errs
/// by up to 2^-13 within ±π [ref:msl-4.1-sin-fast-accuracy], and a bent
/// vertex, built from a few sines and cosines over its height and its
/// distance from the middle, lands off its exact shape by a few times that
/// share of its distance from the Mesh's origin, by estimate, as no
/// specification bounds cosine or angles past ±π, which an azimuth can be.
/// Every Mesh grows, as which ones bend is not known here.
const BEND_ROUNDING_SHARE: f32 = 0.00390625; // 2^-8

fn create_encoder(device: &wgpu::Device) -> wgpu::CommandEncoder {
    device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("Dynamic TLAS Encoder"),
    })
}

/// The box that holds `bounds`, a Mesh's box, its lowest corner then its
/// highest, grown by `BEND_ROUNDING_SHARE` and placed by `transform`, a TLAS
/// entry's rows: the box's centre placed, and each row's absolute values
/// over its half-extent either side.
fn placed_bounds(transform: &[f32; 12], bounds: [[f32; 3]; 2]) -> [glam::Vec3; 2] {
    let [lowest, highest] = bounds.map(glam::Vec3::from);
    let centre = 0.5 * (lowest + highest);
    let largest_coordinate = lowest.abs().max(highest.abs()).max_element();
    let half_extent = 0.5 * (highest - lowest) + BEND_ROUNDING_SHARE * largest_coordinate;
    let rows: [[f32; 4]; 3] = bytemuck::cast(*transform);
    let row = |axis: usize| glam::Vec4::from(rows[axis]).truncate();
    let placed_centre =
        glam::Vec3::from_array([0, 1, 2].map(|axis| row(axis).dot(centre) + rows[axis][3]));
    let reach = glam::Vec3::from_array([0, 1, 2].map(|axis| row(axis).abs().dot(half_extent)));
    [placed_centre - reach, placed_centre + reach]
}

/// The lowest and highest coordinate along `axis`, a unit vector, of
/// `bounds`, a Mesh's box, grown and placed by `transform` as
/// `placed_bounds` places it.
fn projected_interval(transform: &[f32; 12], bounds: [[f32; 3]; 2], axis: glam::Vec3) -> [f32; 2] {
    let [lowest, highest] = bounds.map(glam::Vec3::from);
    let centre = 0.5 * (lowest + highest);
    let largest_coordinate = lowest.abs().max(highest.abs()).max_element();
    let half_extent = 0.5 * (highest - lowest) + BEND_ROUNDING_SHARE * largest_coordinate;
    let rows: [[f32; 4]; 3] = bytemuck::cast(*transform);
    let row = |index: usize| glam::Vec4::from(rows[index]).truncate();
    let mesh_axis = axis.x * row(0) + axis.y * row(1) + axis.z * row(2);
    let middle = mesh_axis.dot(centre) + axis.dot(glam::vec3(rows[0][3], rows[1][3], rows[2][3]));
    let reach = mesh_axis.abs().dot(half_extent);
    [middle - reach, middle + reach]
}

/// Cells along each side of the dynamic footprint's grid.
const FOOTPRINT_CELLS_PER_SIDE: usize = 1024;

/// Words of the dynamic footprint's grid, a bit per cell.
const FOOTPRINT_GRID_WORDS: usize = FOOTPRINT_CELLS_PER_SIDE * FOOTPRINT_CELLS_PER_SIDE / 32;

/// Bytes of the dynamic footprint's grid, which a frame writes whole.
const FOOTPRINT_GRID_BYTES: u64 = (FOOTPRINT_GRID_WORDS * size_of::<u32>()) as u64;

/// Bytes a frame writes of the dynamic footprint: its placement and its grid.
pub(crate) const DYNAMIC_FOOTPRINT_BYTES: u64 =
    size_of::<FootprintPlacement>() as u64 + FOOTPRINT_GRID_BYTES;

/// A box's interval grows by this share of the largest coordinate the boxes
/// reach, and by `FOOTPRINT_SMALLEST_MARGIN_METRES` at least. The rounding of
/// the intervals here, a few times 2^-24 of the boxes' coordinates, of a
/// ray's cell on the GPU, a few times 2^-24 of its origin's, and the
/// difference between the grid's direction and the shader's, about 2^-20
/// over the ray's length to a box, lie well inside it, by estimate, for
/// origins and rays within the kilometres a Load radius spans.
const FOOTPRINT_MARGIN_SHARE: f32 = 1.0 / 16_384.0;
const FOOTPRINT_SMALLEST_MARGIN_METRES: f32 = 0.0625;

/// Where the dynamic footprint's grid lies, as `shadow_mask.wgsl` reads it:
/// each of its two axes across the light, in cells per metre, with its
/// offset in `w`, so a point's column and row are its dot products with them
/// plus those offsets, rounded down; and its columns and rows, none without a
/// grid.
#[repr(C)]
#[derive(Copy, Clone, Default, Debug, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct FootprintPlacement {
    pub first_axis: [f32; 4],
    pub second_axis: [f32; 4],
    pub cells: [u32; 2],
    pub _pad_cells: [u32; 2],
}

/// Where the Moving Instances' boxes fall, seen along the first directional
/// light: a bit per cell of a grid across the light, set where a box's
/// projection, grown by a margin, reaches the cell. A line along the light
/// through a clear cell, or off the grid, meets none of the boxes, so a
/// shadow ray toward the light from there skips the dynamic TLAS.
#[derive(Default)]
pub(crate) struct DynamicFootprint {
    placement: FootprintPlacement,
    /// Each row's cells, a row's first column in its first word's lowest
    /// bit.
    words: Vec<u32>,
    /// The grid's two axes across the light; none without one.
    axes: Option<[glam::Vec3; 2]>,
    /// Each box's lowest and highest coordinate along the first axis, then
    /// along the second.
    intervals: Vec<[f32; 4]>,
    /// Whether the placement and every word are 0, as none needs clearing.
    cleared: bool,
}

impl DynamicFootprint {
    /// Starts a grid across `direction`, a unit vector; none without one.
    pub(crate) fn begin(&mut self, direction: Option<glam::Vec3>) {
        self.intervals.clear();
        self.axes = direction.map(|direction| {
            let first_axis = direction.any_orthonormal_vector();
            [first_axis, direction.cross(first_axis)]
        });
    }

    /// Adds the box of `bounds`, a Mesh's, placed by `transform` as
    /// `placed_bounds` places it.
    pub(crate) fn add(&mut self, transform: &[f32; 12], bounds: [[f32; 3]; 2]) {
        if let Some(axes) = self.axes {
            let [first, second] = axes.map(|axis| projected_interval(transform, bounds, axis));
            self.intervals
                .push([first[0], first[1], second[0], second[1]]);
        }
    }

    /// Sets the cells the boxes reach, each grown by the margin for
    /// `largest_coordinate`, the largest of any box's coordinates, over the
    /// square whose corner is the lowest the boxes reach and that holds them;
    /// no cells without a box.
    pub(crate) fn finish(&mut self, largest_coordinate: f32) {
        if !self.cleared {
            self.placement = FootprintPlacement::default();
            self.words.clear();
            self.words.resize(FOOTPRINT_GRID_WORDS, 0);
            self.cleared = true;
        }
        let Some([first_axis, second_axis]) = self.axes.filter(|_| !self.intervals.is_empty())
        else {
            return;
        };
        self.cleared = false;
        let margin_metres =
            (FOOTPRINT_MARGIN_SHARE * largest_coordinate).max(FOOTPRINT_SMALLEST_MARGIN_METRES);
        let mut lowest = glam::Vec2::INFINITY;
        let mut highest = glam::Vec2::NEG_INFINITY;
        for interval in &mut self.intervals {
            *interval = [
                interval[0] - margin_metres,
                interval[1] + margin_metres,
                interval[2] - margin_metres,
                interval[3] + margin_metres,
            ];
            lowest = lowest.min(glam::vec2(interval[0], interval[2]));
            highest = highest.max(glam::vec2(interval[1], interval[3]));
        }
        let cells_per_metre = FOOTPRINT_CELLS_PER_SIDE as f32 / (highest - lowest).max_element();
        let row_words = FOOTPRINT_CELLS_PER_SIDE / 32;
        let cell = |metres: f32, lowest: f32| {
            (((metres - lowest) * cells_per_metre).max(0.0) as usize)
                .min(FOOTPRINT_CELLS_PER_SIDE - 1)
        };
        for interval in &self.intervals {
            let [first_column, last_column] =
                [interval[0], interval[1]].map(|metres| cell(metres, lowest.x));
            for row in cell(interval[2], lowest.y)..=cell(interval[3], lowest.y) {
                let row_start = row * row_words;
                set_cells(
                    &mut self.words[row_start..row_start + row_words],
                    first_column,
                    last_column,
                );
            }
        }
        let axis = |axis: glam::Vec3, lowest: f32| {
            (axis * cells_per_metre)
                .extend(-lowest * cells_per_metre)
                .to_array()
        };
        self.placement = FootprintPlacement {
            first_axis: axis(first_axis, lowest.x),
            second_axis: axis(second_axis, lowest.y),
            cells: [FOOTPRINT_CELLS_PER_SIDE as u32; 2],
            _pad_cells: [0; 2],
        };
    }

    /// The placement `finish` set.
    pub(crate) fn placement(&self) -> &FootprintPlacement {
        &self.placement
    }

    /// The grid's words `finish` set.
    pub(crate) fn grid(&self) -> &[u32] {
        &self.words
    }
}

/// Sets the bits of `row`'s cells from `first_column` to `last_column`, a
/// word at a time.
fn set_cells(row: &mut [u32], first_column: usize, last_column: usize) {
    let [first_word, last_word] = [first_column, last_column].map(|column| column / 32);
    let first_mask = u32::MAX << (first_column % 32);
    let last_mask = u32::MAX >> (31 - last_column % 32);
    if first_word == last_word {
        row[first_word] |= first_mask & last_mask;
    } else if first_word < last_word {
        row[first_word] |= first_mask;
        row[first_word + 1..last_word].fill(u32::MAX);
        row[last_word] |= last_mask;
    }
}

/// `instance`'s transform as rows of the 3×4 matrix a TLAS Instance holds,
/// its translation from `anchor`'s corner (`place`).
fn anchored_transform(instance: &InstanceData, anchor: [i32; 3]) -> [f32; 12] {
    let mut transform = unplaced_transform(instance);
    place(&mut transform, InstancePosition::of(instance), anchor);
    transform
}

/// `instance`'s transform as rows of the 3×4 matrix a TLAS Instance holds,
/// with no translation.
fn unplaced_transform(instance: &InstanceData) -> [f32; 12] {
    let [x_axis, y_axis, z_axis] = instance.rotation_scale;
    bytemuck::cast([0, 1, 2].map(|axis| [x_axis[axis], y_axis[axis], z_axis[axis], 0.0]))
}

/// Sets `transform`'s translation to `position` from `anchor`'s corner,
/// composed in f64, so only the f32 result rounds (ADR 0014).
fn place(transform: &mut [f32; 12], position: InstancePosition, anchor: [i32; 3]) {
    for axis in 0..3 {
        let cells = i64::from(position.anchor[axis]) - i64::from(anchor[axis]);
        let translation = cells as f64 * ANCHOR_CELL_SIZE + f64::from(position.offset[axis]);
        transform[axis * 4 + 3] = translation as f32;
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use std::io::Write;

    use bevy_ecs::prelude::*;

    use super::*;
    use crate::assets::pools::Generations;
    use crate::assets::pools::tests::{load, logged, mesh, trace_down, triangle_about_x};
    use crate::assets::{MaterialHandle, MeshHandle, MeshUse, PoolCapacities};
    use crate::camera::Camera;
    use crate::components::{MaterialRef, MeshRef, Transform};
    use crate::cooked::AssetId;
    use crate::environment::Environment;
    use crate::gpu::GpuContext;
    use crate::render::instance::padded_columns;
    use crate::render::prepare::{FramePreparer, InstanceWrite, MovingInstance};
    use crate::render::{CameraUniform, LoadStaging, NO_MATERIAL, NO_MESH, RenderCapacities};
    use crate::stats::gpu_memory::tests::gpu_memory;
    use crate::streaming::chunks::ChunkPlacement;
    use crate::streaming::{LoadedChunk, LoadedChunks};
    use crate::time::FixedTime;
    use crate::transform::{PreviousWorldTransform, propagate_world_transforms};

    /// The camera's Anchor in the first frame: 100 km out, where an
    /// Instance's World position would round in f32 and its offset from the
    /// anchor does not.
    const LOAD_ANCHOR: [i32; 3] = [1562, 0, -3];

    /// An NVIDIA GPU's compacted BLASes are counted at NVIDIA's fraction on
    /// Vulkan and on DX12, lavapipe's, a CPU Vulkan adapter under Mesa's
    /// vendor ID (the Vulkan registry's `VK_VENDOR_ID_MESA`
    /// [ref:vulkan-vendor-id-mesa], which lavapipe reports
    /// [ref:lavapipe-vendor-id-mesa]), at lavapipe's, and an Apple GPU's on
    /// Metal at the M4 Pro's.
    #[test]
    fn the_compacted_blas_fraction_follows_the_adapter() {
        let adapter = |device_type, backend, vendor| wgpu::AdapterInfo {
            vendor,
            ..wgpu::AdapterInfo::new(device_type, backend)
        };
        let discrete = wgpu::DeviceType::DiscreteGpu;
        for (adapter, expected) in [
            (
                adapter(discrete, wgpu::Backend::Vulkan, 0x10DE),
                29.2 / 70.7,
            ),
            (adapter(discrete, wgpu::Backend::Dx12, 0x10DE), 29.2 / 70.7),
            (
                adapter(wgpu::DeviceType::Cpu, wgpu::Backend::Vulkan, 0x10005),
                1.0,
            ),
            (
                adapter(wgpu::DeviceType::IntegratedGpu, wgpu::Backend::Metal, 0),
                45.5 / 94.0,
            ),
        ] {
            assert_eq!(compacted_blas_fraction(&adapter), expected, "{adapter:?}");
        }
    }

    /// A Mesh pool holding `triangle_about_x`'s Mesh after another, its BLAS
    /// built and compacted.
    pub(crate) struct Triangle {
        pub(crate) context: GpuContext,
        pub(crate) mesh_pool: MeshPool,
        mesh: MeshHandle,
    }

    impl Triangle {
        /// None, after saying so, when there is no GPU.
        pub(crate) fn new() -> Option<Self> {
            let context = match pollster::block_on(GpuContext::headless()) {
                Ok(context) => context,
                Err(error) if error.is::<wgpu::RequestAdapterError>() => {
                    // Not `eprintln!`, which libtest captures from passing tests.
                    writeln!(std::io::stderr(), "skipped: no GPU adapter: {error}").ok();
                    return None;
                }
                Err(error) => panic!("headless GPU context failed: {error:#}"),
            };
            let mut staging = LoadStaging::new(context.device.clone());
            let mut mesh_pool = MeshPool::new(
                &context.device,
                &gpu_memory(&context),
                &PoolCapacities::checked_in(),
            );
            let mut load = |mesh| load(&mut mesh_pool, &mut staging, &mesh, &[None]);
            load(mesh(3, vec![0, 1, 2])).expect("a triangle fits");
            let mesh = load(triangle_about_x()).expect("a triangle fits");
            staging.submit(&context.queue);
            mesh_pool.compact_blases(&context.queue);
            Some(Self {
                context,
                mesh_pool,
                mesh,
            })
        }

        /// An Instance of the triangle with `rotation_scale`, its pivot at
        /// `offset` from the corner of `anchor`.
        pub(crate) fn instance(
            &self,
            anchor: [i32; 3],
            offset: [f32; 3],
            rotation_scale: glam::Mat3,
        ) -> InstanceData {
            InstanceData {
                rotation_scale: padded_columns(rotation_scale),
                normal_matrix: padded_columns(glam::Mat3::IDENTITY),
                anchor,
                material_id: NO_MATERIAL,
                offset,
                mesh: self.mesh.index,
            }
        }

        /// Updates `tlas` with Frame data that writes each of `writes`, a
        /// slot, its Instance and whether it is a Moving Instance, seen from
        /// a camera in `camera_anchor`, waiting for its worker; returns
        /// whether it rebuilt, after binding the build.
        fn update(
            &self,
            tlas: &mut StaticTlas,
            camera_anchor: [i32; 3],
            writes: Vec<(u32, InstanceData, bool)>,
        ) -> bool {
            let frame = FrameData {
                number: tlas.frame + 1,
                ..frame_writing(camera_anchor, writes)
            };
            self.update_from(tlas, &frame)
        }

        /// Updates `tlas` with `frame`, waiting for its worker; returns
        /// whether it rebuilt, after binding the build with an update that
        /// writes nothing, from the same camera.
        fn update_from(&self, tlas: &mut StaticTlas, frame: &FrameData) -> bool {
            let (device, queue) = (&self.context.device, &self.context.queue);
            let update = tlas.update(frame, &self.mesh_pool, device, queue, true);
            let rebuilt = update.build_time.is_some();
            let bound = tlas.bound_index();
            let unchanged = FrameData {
                camera: frame.camera,
                ..FrameData::default()
            };
            let binding = self.update_once(tlas, unchanged, true);
            let brought_change = !frame.instance_writes.is_empty();
            assert_eq!(
                binding.frames_until_traced,
                (rebuilt && brought_change).then_some(1)
            );
            assert_eq!(tlas.bound_index() != bound, rebuilt);
            assert_eq!(binding.build_time, None);
            rebuilt
        }

        fn update_once(
            &self,
            tlas: &mut StaticTlas,
            mut frame: FrameData,
            wait: bool,
        ) -> StaticTlasUpdate {
            let context = &self.context;
            frame.number = tlas.frame + 1;
            tlas.update(
                &frame,
                &self.mesh_pool,
                &context.device,
                &context.queue,
                wait,
            )
        }
    }

    /// Frame data that writes each of `writes`, a slot, its Instance and
    /// whether it is a Moving Instance, seen from a camera in
    /// `camera_anchor`.
    fn frame_writing(camera_anchor: [i32; 3], writes: Vec<(u32, InstanceData, bool)>) -> FrameData {
        let mut frame = FrameData {
            camera: CameraUniform {
                anchor: camera_anchor,
                ..CameraUniform::default()
            },
            ..FrameData::default()
        };
        for (slot, instance, moving) in writes {
            let index = frame.instances.len();
            frame.instances.push(instance);
            frame.instance_writes.push(InstanceWrite {
                first_slot: slot,
                instances: index..index + 1,
                moving,
            });
        }
        frame
    }

    /// Each Instance the bound static TLAS holds, by the slot its entry is
    /// tagged with: that slot and its transform.
    fn entries(tlas: &StaticTlas) -> Vec<(u32, [f32; 12])> {
        let mut entries: Vec<(u32, [f32; 12])> = tlas
            .bound
            .tlas
            .get()
            .iter()
            .flatten()
            .map(|instance| (instance.custom_data, instance.transform))
            .collect();
        entries.sort_unstable_by_key(|&(slot, _)| slot);
        entries
    }

    /// The slots of the Instances the static TLAS holds, in order.
    fn slots_held(tlas: &StaticTlas) -> Vec<u32> {
        entries(tlas).iter().map(|&(slot, _)| slot).collect()
    }

    /// The Instance a freed slot is written.
    fn freed() -> InstanceData {
        InstanceData {
            mesh: NO_MESH,
            ..bytemuck::Zeroable::zeroed()
        }
    }

    /// Frame data that writes each of `writes`, a slot and its static
    /// Instance, seen from a camera `camera_metres` along +X from the load
    /// Anchor's corner.
    fn seen_from(camera_metres: f64, writes: Vec<(u32, InstanceData)>) -> FrameData {
        let mut frame = FrameData {
            camera: CameraUniform {
                anchor: LOAD_ANCHOR,
                offset: [camera_metres as f32, 0.0, 0.0],
                ..CameraUniform::default()
            },
            ..FrameData::default()
        };
        for (slot, instance) in writes {
            let index = frame.instances.len();
            frame.instances.push(instance);
            frame.instance_writes.push(InstanceWrite {
                first_slot: slot,
                instances: index..index + 1,
                moving: false,
            });
        }
        frame
    }

    /// An entry's custom data is its slot, of which wgpu accepts only the
    /// lower 24 bits [ref:wgpu-31-tlas-instance-fields].
    #[test]
    fn every_slot_the_checked_in_budgets_give_fits_an_entrys_custom_data() {
        let capacities = RenderCapacities::checked_in();
        assert!(capacities.instances <= 1 << 24);
        assert!(capacities.static_tlas_instances <= 1 << 24);
    }

    #[test]
    fn the_static_tlas_holds_each_static_instance_tagged_with_its_slot_from_the_load_anchor() {
        let Some(triangle) = Triangle::new() else {
            return;
        };
        // Built empty at creation, it is not rebuilt for Moving Instances.
        let memory = gpu_memory(&triangle.context);
        let mut empty = StaticTlas::new(
            &triangle.context.device,
            &memory,
            &triangle.context.queue,
            8,
        );
        let moving = triangle.instance(LOAD_ANCHOR, [0.0; 3], glam::Mat3::IDENTITY);
        assert!(!triangle.update(&mut empty, LOAD_ANCHOR, vec![(0, moving, true)]));
        assert_eq!(
            trace_down(&triangle.context, &empty.bound.tlas, &[[0.8, 0.0, 0.0]]),
            [None]
        );
        assert!(!triangle.update(&mut empty, LOAD_ANCHOR, vec![(0, moving, true)]));

        let mut tlas = StaticTlas::new(
            &triangle.context.device,
            &memory,
            &triangle.context.queue,
            8,
        );
        // A quarter turn about +Z, then a scale by 2: +X goes to +2Y.
        let turned_and_doubled = glam::Mat3::from_cols(
            glam::vec3(0.0, 2.0, 0.0),
            glam::vec3(-2.0, 0.0, 0.0),
            glam::vec3(0.0, 0.0, 2.0),
        );
        let turned = triangle.instance([1563, -1, -3], [0.25, 63.5, 10.0], turned_and_doubled);
        let unturned = |x| triangle.instance(LOAD_ANCHOR, [x, 0.0, 0.0], glam::Mat3::IDENTITY);
        let writes = vec![
            (0, turned, false),
            (1, unturned(0.0), true),
            (2, unturned(5.0), false),
        ];
        assert!(triangle.update(&mut tlas, LOAD_ANCHOR, writes));
        // Rows of the 3×4 matrix, the translation from the load Anchor's
        // corner: one cell along +X, one down, plus the offset.
        let expected = vec![
            (
                0,
                [
                    0.0, -2.0, 0.0, 64.25, 2.0, 0.0, 0.0, -0.5, 0.0, 0.0, 2.0, 10.0,
                ],
            ),
            (
                2,
                [1.0, 0.0, 0.0, 5.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0],
            ),
        ];
        assert_eq!(entries(&tlas), expected);
        // On the GPU, the turned triangle lands at its pivot plus 2 × (0, 0.8),
        // where a transposed rotation would put it at (0, -1.6); the Moving
        // Instance's is not there.
        let points = [
            [64.25, 1.1, 10.0],
            [64.25, -2.1, 10.0],
            [0.8, 0.0, 0.0],
            [5.8, 0.0, 0.0],
        ];
        let traced = trace_down(&triangle.context, &tlas.bound.tlas, &points);
        assert_eq!(traced, [Some(0), None, None, Some(2)]);

        // The camera moves on, short of judging the Instances again, and
        // only the Moving Instance is written: no rebuild.
        let away = [LOAD_ANCHOR[0] + 1, LOAD_ANCHOR[1], LOAD_ANCHOR[2]];
        assert!(!triangle.update(&mut tlas, away, vec![(1, unturned(0.0), true)]));
        // A static spawn and a despawn each rebuild it in their frame.
        let writes = vec![(3, unturned(-4.0), false)];
        assert!(triangle.update(&mut tlas, LOAD_ANCHOR, writes));
        assert!(triangle.update(&mut tlas, LOAD_ANCHOR, vec![(2, freed(), false)]));
        let traced = trace_down(
            &triangle.context,
            &tlas.bound.tlas,
            &[[-3.2, 0.0, 0.0], points[3]],
        );
        assert_eq!(traced, [Some(3), None]);
        assert_eq!(slots_held(&tlas), [0, 3]);
        // Freeing a Moving Instance's slot leaves it as it was.
        assert!(!triangle.update(&mut tlas, LOAD_ANCHOR, vec![(1, freed(), false)]));
    }

    /// A build keeps the bound TLAS's Anchor under a camera within
    /// `REANCHOR_CELLS` of it, whatever it changes. A camera farther along an
    /// axis starts one with no change, which brings none to trace and
    /// composes every entry from the camera's Anchor, entries an earlier
    /// frame changed included.
    #[test]
    fn a_build_keeps_its_anchor_and_a_camera_past_a_chunks_edge_starts_one_that_re_anchors_it() {
        let Some(triangle) = Triangle::new() else {
            return;
        };
        let context = &triangle.context;
        let mut tlas = StaticTlas::new(&context.device, &gpu_memory(context), &context.queue, 8);
        // Large enough to be kept wherever the camera goes here.
        let scale = 16.0;
        let scaled = glam::Mat3::from_diagonal(glam::Vec3::splat(scale));
        let at = |x| triangle.instance(LOAD_ANCHOR, [x, 0.0, 0.0], scaled);
        let translations = |tlas: &StaticTlas| {
            entries(tlas)
                .into_iter()
                .map(|(slot, transform)| (slot, [transform[3], transform[7], transform[11]]))
                .collect::<Vec<_>>()
        };
        assert!(triangle.update(&mut tlas, LOAD_ANCHOR, vec![(0, at(5.0), false)]));
        assert_eq!(tlas.anchor(), LOAD_ANCHOR);
        assert_eq!(translations(&tlas), [(0, [5.0, 0.0, 0.0])]);

        let edge = [
            LOAD_ANCHOR[0] + REANCHOR_CELLS,
            LOAD_ANCHOR[1] - REANCHOR_CELLS,
            LOAD_ANCHOR[2] + REANCHOR_CELLS,
        ];
        assert!(!triangle.update(&mut tlas, edge, Vec::new()));
        assert!(triangle.update(&mut tlas, edge, vec![(0, at(5.0), false)]));
        assert_eq!(tlas.anchor(), LOAD_ANCHOR);
        assert_eq!(translations(&tlas), [(0, [5.0, 0.0, 0.0])]);
        let past = [edge[0] + 1, edge[1], edge[2]];
        assert!(triangle.update(&mut tlas, past, Vec::new()));
        assert_eq!(tlas.anchor(), past);
        let cells = REANCHOR_CELLS as f32 * ANCHOR_CELL_SIZE as f32;
        let placed = [5.0 - cells - ANCHOR_CELL_SIZE as f32, cells, -cells];
        assert_eq!(translations(&tlas), [(0, placed)]);
        let point = [placed[0] + 0.8 * scale, placed[1], placed[2]];
        assert_eq!(trace_down(context, &tlas.bound.tlas, &[point]), [Some(0)]);

        // The TLAS bound before the move catches up in its own frame, then
        // builds in the camera's.
        assert!(triangle.update(&mut tlas, LOAD_ANCHOR, vec![(1, at(-4.0), false)]));
        assert_eq!(tlas.anchor(), LOAD_ANCHOR);
        assert!(triangle.update(&mut tlas, LOAD_ANCHOR, vec![(2, at(1.0), false)]));
        assert_eq!(
            translations(&tlas),
            [
                (0, [5.0, 0.0, 0.0]),
                (1, [-4.0, 0.0, 0.0]),
                (2, [1.0, 0.0, 0.0])
            ]
        );
        let traced = trace_down(
            context,
            &tlas.bound.tlas,
            &[
                [5.0 + 0.8 * scale, 0.0, 0.0],
                [-4.0 + 0.8 * scale, 0.0, 0.0],
            ],
        );
        assert_eq!(traced, [Some(0), Some(1)]);
    }

    /// Each case's mask is a literal: the classes' lower bounds are 3.125,
    /// 6.25, 12.5, 25, 50, 100 and 200 mm, bits 1 to 7.
    #[test]
    fn an_entry_takes_the_bit_of_the_width_class_its_thin_mesh_falls_in() {
        let scaled = |x: f32, y: f32, z: f32| glam::Mat3::from_diagonal(glam::vec3(x, y, z));
        let turned = glam::Mat3::from_rotation_z(0.7);
        let cases: [(Option<f32>, glam::Mat3, u8); 15] = [
            (None, scaled(1.0, 1.0, 1.0), 0b0000_0001),
            (Some(0.001), scaled(1.0, 1.0, 1.0), 0b0000_0010),
            (Some(0.0015625), scaled(1.0, 1.0, 1.0), 0b0000_0010),
            (Some(0.004), scaled(1.0, 1.0, 1.0), 0b0000_0100),
            (Some(0.015), scaled(1.0, 1.0, 1.0), 0b0001_0000),
            (Some(0.025), scaled(1.0, 1.0, 1.0), 0b0010_0000),
            (Some(0.075), scaled(1.0, 1.0, 1.0), 0b0100_0000),
            (Some(0.1), scaled(1.0, 1.0, 1.0), 0b1000_0000),
            (Some(0.195), scaled(1.0, 1.0, 1.0), 0b1000_0000),
            (Some(0.2), scaled(1.0, 1.0, 1.0), 0b0000_0001),
            (Some(0.015), scaled(2.0, 2.0, 2.0), 0b0010_0000),
            (Some(0.015), scaled(0.5, 0.5, 0.5), 0b0000_1000),
            (Some(0.015), turned * scaled(10.0, 1.0, 1.0), 0b0001_0000),
            (Some(0.015), turned * scaled(0.5, 1.0, 1.0), 0b0001_0000),
            (Some(0.015), turned * scaled(1.0, 2.0, 2.0), 0b0010_0000),
        ];
        for (thin_radius_metres, matrix, expected) in cases {
            let rows = matrix.transpose().to_cols_array_2d();
            let transform: [f32; 12] = bytemuck::cast(rows.map(|[x, y, z]| [x, y, z, 0.0]));
            let mask = instance_mask(thin_radius_metres, &transform);
            assert_eq!(
                mask, expected,
                "a thin radius of {thin_radius_metres:?} m placed by {matrix} takes {mask:08b}, not {expected:08b}"
            );
        }
    }

    /// The dynamic TLAS's fill returns the box that holds each Moving
    /// Instance's Mesh bounds, grown for the bend pass's rounding, where its
    /// transform from the static TLAS's Anchor places them, and a point at the origin once it holds none. A
    /// fill leaves one build to record, but an empty fill after an empty one.
    #[test]
    fn the_dynamic_tlas_returns_the_box_that_holds_its_moving_instances_bounds() {
        let Some(triangle) = Triangle::new() else {
            return;
        };
        let context = &triangle.context;
        let mut tlas = DynamicTlas::new(
            &context.device,
            &gpu_memory(context),
            &context.queue,
            context.backend(),
        );
        // A quarter turn about +Z, then a scale by 2: +X goes to +2Y.
        let turned_and_doubled = glam::Mat3::from_cols(
            glam::vec3(0.0, 2.0, 0.0),
            glam::vec3(-2.0, 0.0, 0.0),
            glam::vec3(0.0, 0.0, 2.0),
        );
        let frame = FrameData {
            instances: vec![
                triangle.instance([1563, -1, -3], [0.25, 63.5, 10.0], turned_and_doubled),
                triangle.instance(LOAD_ANCHOR, [-4.0, 0.0, 0.0], glam::Mat3::IDENTITY),
            ],
            moving_instances: vec![
                MovingInstance {
                    slot: 0,
                    instance: 0,
                },
                MovingInstance {
                    slot: 7,
                    instance: 1,
                },
            ],
            ..FrameData::default()
        };
        let [lowest, highest] = tlas.fill(&frame, &triangle.mesh_pool, LOAD_ANCHOR);
        // The triangle spans 0.6 to 1.0 in X and ±0.2 in Y, and its box
        // grows by 2^-8 of 1.0 m on every side. The turned one is doubled
        // and turned about its pivot at (64.25, -0.5, 10.0); the unturned
        // one sits 4 m below the Anchor's corner in X.
        let grown = BEND_ROUNDING_SHARE;
        let expected = [
            [-3.4 - grown, -0.2 - grown, -grown],
            [64.65 + 2.0 * grown, 1.5 + 2.0 * grown, 10.0 + 2.0 * grown],
        ];
        for (actual, expected) in [lowest, highest].iter().zip(expected) {
            let distance = glam::Vec3::from(*actual).distance(glam::Vec3::from(expected));
            assert!(distance < 1e-5, "{actual:?}, expected {expected:?}");
        }
        let built =
            |tlas: &mut DynamicTlas| tlas.record(&context.device, None).map(|(_, bytes)| bytes);
        assert_eq!(built(&mut tlas), Some(2 * tlas.entry_upload_bytes));
        assert_eq!(built(&mut tlas), None);

        let empty = FrameData::default();
        assert_eq!(
            tlas.fill(&empty, &triangle.mesh_pool, LOAD_ANCHOR),
            [[0.0; 3]; 2]
        );
        assert_eq!(built(&mut tlas), Some(0));
        tlas.fill(&empty, &triangle.mesh_pool, LOAD_ANCHOR);
        assert_eq!(built(&mut tlas), None);
    }

    /// Each span, within a word, across words and reversed, sets exactly
    /// its own cells, as the per-cell loop it replaced did.
    #[test]
    fn set_cells_sets_its_span_and_keeps_every_other_bit() {
        let spans = [
            (0, 0),
            (5, 5),
            (31, 31),
            (33, 62),
            (31, 32),
            (0, 31),
            (32, 63),
            (3, 70),
            (0, 1023),
            (1000, 1023),
            (40, 3),
            (9, 4),
        ];
        let bits_before = 0x8000_0001;
        for (first_column, last_column) in spans {
            let mut row = vec![bits_before; FOOTPRINT_CELLS_PER_SIDE / 32];
            set_cells(&mut row, first_column, last_column);
            for column in 0..FOOTPRINT_CELLS_PER_SIDE {
                let was_set = (bits_before >> (column % 32)) & 1 == 1;
                let expected = was_set || (first_column..=last_column).contains(&column);
                let set = (row[column / 32] >> (column % 32)) & 1 == 1;
                assert_eq!(
                    set, expected,
                    "{first_column}..={last_column}, column {column}"
                );
            }
        }
    }

    /// Turned, stretched and placed boxes, and a light along no axis: a line
    /// along the light through any point of a cell the footprint leaves
    /// clear, or off its grid, meets none of the boxes, each tested in its
    /// own frame; and the line through each box's centre lies in a cell it
    /// sets. The cells beside a set cell are each read at 25 points, where
    /// the bound is tightest, and one cell in 97 of the others at its centre.
    #[test]
    fn a_line_along_the_light_through_a_clear_cell_meets_no_box() {
        let direction = glam::vec3(0.3, -0.8, 0.5).normalize();
        let bounds = [[-0.5, -0.2, -1.0], [0.7, 0.3, 0.4]];
        let boxes: Vec<(glam::Mat3, glam::Vec3)> = [
            (
                glam::Vec3::X,
                0.0,
                glam::vec3(1.0, 1.0, 1.0),
                glam::vec3(0.0, 0.0, 0.0),
            ),
            (
                glam::Vec3::Y,
                0.7,
                glam::vec3(3.0, 0.5, 1.0),
                glam::vec3(12.5, 3.0, -4.0),
            ),
            (
                glam::Vec3::Z,
                2.1,
                glam::vec3(0.2, 4.0, 0.3),
                glam::vec3(-30.0, 8.0, 25.0),
            ),
            (
                glam::vec3(1.0, 1.0, 0.0).normalize(),
                -1.2,
                glam::vec3(1.5, 1.5, 6.0),
                glam::vec3(40.0, -2.0, 9.0),
            ),
            (
                glam::vec3(-2.0, 1.0, 3.0).normalize(),
                2.9,
                glam::vec3(0.05, 0.05, 2.0),
                glam::vec3(5.0, 20.0, 30.0),
            ),
        ]
        .map(|(axis, angle, scale, position)| {
            (
                glam::Mat3::from_axis_angle(axis, angle) * glam::Mat3::from_diagonal(scale),
                position,
            )
        })
        .into();
        let transform = |(matrix, position): &(glam::Mat3, glam::Vec3)| -> [f32; 12] {
            bytemuck::cast([0, 1, 2].map(|row| matrix.row(row).extend(position[row]).to_array()))
        };
        let mut footprint = DynamicFootprint::default();
        footprint.begin(Some(direction));
        let mut largest_coordinate = 0.0f32;
        for placed in &boxes {
            footprint.add(&transform(placed), bounds);
            let [lowest, highest] = placed_bounds(&transform(placed), bounds);
            largest_coordinate =
                largest_coordinate.max(lowest.abs().max(highest.abs()).max_element());
        }
        footprint.finish(largest_coordinate);

        let placement = *footprint.placement();
        let bits = footprint.grid();
        let [columns, rows] = placement.cells.map(|cells| cells as i64);
        assert_eq!([columns, rows], [FOOTPRINT_CELLS_PER_SIDE as i64; 2]);
        let row_words = (columns as usize).div_ceil(32);
        let is_set = |column: i64, row: i64| {
            (0..columns).contains(&column)
                && (0..rows).contains(&row)
                && (bits[row as usize * row_words + column as usize / 32] >> (column % 32)) & 1 == 1
        };
        let [first_axis, second_axis] =
            [placement.first_axis, placement.second_axis].map(glam::Vec4::from);
        let cells_per_metre = f64::from(first_axis.truncate().length());
        let point = |column: f64, row: f64| {
            let along = |axis: glam::Vec4, cell: f64| {
                axis.truncate().as_dvec3() * (cell - f64::from(axis.w)) / cells_per_metre.powi(2)
            };
            along(first_axis, column) + along(second_axis, row)
        };
        let meets_a_box = |origin: glam::DVec3| {
            boxes.iter().any(|(matrix, position)| {
                let inverse = matrix.as_dmat3().inverse();
                let local_origin = inverse * (origin - position.as_dvec3());
                let local_direction = inverse * direction.as_dvec3();
                let (mut nearest, mut farthest) = (f64::NEG_INFINITY, f64::INFINITY);
                for axis in 0..3 {
                    let [low, high] = [bounds[0][axis], bounds[1][axis]].map(f64::from);
                    if local_direction[axis] == 0.0 {
                        if !(low..=high).contains(&local_origin[axis]) {
                            return false;
                        }
                        continue;
                    }
                    let [entry, exit] =
                        [low, high].map(|face| (face - local_origin[axis]) / local_direction[axis]);
                    nearest = nearest.max(entry.min(exit));
                    farthest = farthest.min(entry.max(exit));
                }
                nearest <= farthest
            })
        };

        let mut clear_cells_read = 0;
        for row in -2..rows + 2 {
            for column in -2..columns + 2 {
                if is_set(column, row) {
                    continue;
                }
                let beside_a_set_cell = (-1..=1)
                    .any(|row_step| (-1..=1).any(|step| is_set(column + step, row + row_step)));
                let fractions: &[f64] = if beside_a_set_cell {
                    &[0.0, 0.25, 0.5, 0.75, 0.999]
                } else if (row * columns + column).rem_euclid(97) == 0 {
                    &[0.5]
                } else {
                    continue;
                };
                clear_cells_read += 1;
                for &across in fractions {
                    for &down in fractions {
                        let origin = point(column as f64 + across, row as f64 + down);
                        assert!(
                            !meets_a_box(origin),
                            "the line through {origin} in clear cell ({column}, {row}) meets a box"
                        );
                    }
                }
            }
        }
        assert!(clear_cells_read > 1000, "{clear_cells_read}");
        for (matrix, position) in &boxes {
            let centre = *matrix
                * (0.5 * (glam::Vec3::from(bounds[0]) + glam::Vec3::from(bounds[1])))
                + *position;
            let [column, row] = [first_axis, second_axis]
                .map(|axis| (axis.truncate().dot(centre) + axis.w).floor() as i64);
            assert!(
                is_set(column, row),
                "the box at {position} sets no cell under its centre"
            );
        }
    }

    /// The fewest static writes whose changes fill a spent change list.
    fn writes_filling_a_spent_list() -> usize {
        SPENT_CHANGE_LIST_LEAST_BYTES.div_ceil(size_of::<EntryChange>())
    }

    /// Writes of `count` static `instance`s, in slots from `first_slot`.
    fn static_writes(
        first_slot: u32,
        count: usize,
        instance: InstanceData,
    ) -> Vec<(u32, InstanceData, bool)> {
        (first_slot..)
            .take(count)
            .map(|slot| (slot, instance, false))
            .collect()
    }

    /// Where each of the static TLAS's spent change lists keeps its changes.
    fn spent_lists(tlas: &StaticTlas) -> Vec<*const EntryChange> {
        (tlas.spent_changes.iter())
            .map(|changes| changes.as_ptr())
            .collect()
    }

    #[test]
    fn a_frames_many_changes_fill_the_list_both_tlases_took_from_an_earlier_one() {
        let Some(triangle) = Triangle::new() else {
            return;
        };
        let context = &triangle.context;
        let many = writes_filling_a_spent_list();
        let capacity = 2 * many as u32;
        let mut tlas = StaticTlas::new(
            &context.device,
            &gpu_memory(context),
            &context.queue,
            capacity,
        );
        let instance = triangle.instance(LOAD_ANCHOR, [0.0; 3], glam::Mat3::IDENTITY);
        assert!(triangle.update(&mut tlas, LOAD_ANCHOR, static_writes(0, many, instance)));
        let lists_after_first_frame = spent_lists(&tlas);
        assert_eq!(
            lists_after_first_frame.len(),
            1,
            "both TLASes took the frame's changes"
        );
        let second_frame = static_writes(many as u32, many, instance);
        assert!(triangle.update(&mut tlas, LOAD_ANCHOR, second_frame));
        assert_eq!(spent_lists(&tlas), lists_after_first_frame);
        assert!(tlas.spent_changes.iter().all(Vec::is_empty));
        assert_eq!(slots_held(&tlas), (0..capacity).collect::<Vec<_>>());
    }

    #[test]
    fn frames_the_largest_spent_list_is_not_for_leave_it_to_later_frames() {
        let Some(triangle) = Triangle::new() else {
            return;
        };
        let context = &triangle.context;
        let many = writes_filling_a_spent_list();
        let capacity = 5 * many as u32;
        let mut tlas = StaticTlas::new(
            &context.device,
            &gpu_memory(context),
            &context.queue,
            capacity,
        );
        let instance = triangle.instance(LOAD_ANCHOR, [0.0; 3], glam::Mat3::IDENTITY);
        assert!(triangle.update(&mut tlas, LOAD_ANCHOR, static_writes(0, many, instance)));
        let lists_after_first_frame = spent_lists(&tlas);
        let few = static_writes(many as u32, 1, instance);
        triangle.update_once(&mut tlas, frame_writing(LOAD_ANCHOR, few), false);
        assert_eq!(spent_lists(&tlas), lists_after_first_frame, "few changes");
        let more = static_writes(many as u32 + 1, 2 * many, instance);
        triangle.update_once(&mut tlas, frame_writing(LOAD_ANCHOR, more), false);
        assert_eq!(
            spent_lists(&tlas),
            lists_after_first_frame,
            "more changes than it holds"
        );
        for _ in 0..3 {
            triangle.update_once(&mut tlas, frame_writing(LOAD_ANCHOR, Vec::new()), true);
        }
        assert!(
            tlas.behind.iter().all(Vec::is_empty),
            "both TLASes took every change"
        );
        assert!(
            (tlas.spent_changes.iter()).all(|changes| changes.capacity() >= many),
            "the few changes' list is freed"
        );
        assert_eq!(tlas.spent_changes.len(), 2);
        let as_many = static_writes(3 * many as u32 + 1, many, instance);
        triangle.update_once(&mut tlas, frame_writing(LOAD_ANCHOR, as_many), false);
        assert_eq!(
            spent_lists(&tlas),
            lists_after_first_frame,
            "a frame either list holds takes the larger"
        );
    }

    #[test]
    fn a_frame_whose_writes_change_no_entry_gives_back_the_spent_list_it_took() {
        let Some(triangle) = Triangle::new() else {
            return;
        };
        let context = &triangle.context;
        let many = writes_filling_a_spent_list();
        let mut tlas = StaticTlas::new(
            &context.device,
            &gpu_memory(context),
            &context.queue,
            many as u32,
        );
        let instance = triangle.instance(LOAD_ANCHOR, [0.0; 3], glam::Mat3::IDENTITY);
        assert!(triangle.update(&mut tlas, LOAD_ANCHOR, static_writes(0, many, instance)));
        let lists_after_first_frame = spent_lists(&tlas);
        let left_out = static_writes(many as u32, many, instance);
        triangle.update_once(&mut tlas, frame_writing(LOAD_ANCHOR, left_out), false);
        assert_eq!(tlas.instances_left_out(), many as u32);
        assert_eq!(spent_lists(&tlas), lists_after_first_frame);
    }

    #[test]
    fn the_static_tlas_keeps_its_largest_spent_lists() {
        let mut lists: Vec<Vec<EntryChange>> = [3, 9, 1, 7, 5, 2].map(Vec::with_capacity).into();
        let evicted = split_off_smallest_lists(&mut lists);
        let capacities = |lists: &[Vec<EntryChange>]| -> Vec<usize> {
            lists.iter().map(Vec::capacity).collect()
        };
        assert_eq!(capacities(&lists), [9, 7, 5, 3]);
        assert_eq!(capacities(&evicted), [2, 1]);
    }

    /// Without waiting, a frame never records a build: the worker builds the
    /// spare while rays trace the bound TLAS, the frame that finds it done
    /// submits it, and the next binds it, from which rays answer from it.
    /// The other TLAS then takes the change too, and builds it with the
    /// next.
    #[test]
    fn the_spare_swaps_in_the_frame_after_its_build_is_submitted() {
        let Some(triangle) = Triangle::new() else {
            return;
        };
        let context = &triangle.context;
        let mut tlas = StaticTlas::new(&context.device, &gpu_memory(context), &context.queue, 8);
        let at = |x| triangle.instance(LOAD_ANCHOR, [x, 0.0, 0.0], glam::Mat3::IDENTITY);
        let frame = |writes: Vec<(u32, InstanceData)>| {
            let mut frame = FrameData {
                camera: CameraUniform {
                    anchor: LOAD_ANCHOR,
                    ..CameraUniform::default()
                },
                ..FrameData::default()
            };
            for (slot, instance) in writes {
                let index = frame.instances.len();
                frame.instances.push(instance);
                frame.instance_writes.push(InstanceWrite {
                    first_slot: slot,
                    instances: index..index + 1,
                    moving: false,
                });
            }
            frame
        };
        let points = [[0.8, 0.0, 0.0], [5.8, 0.0, 0.0]];
        let mut expected_index = 0;
        for (slot, x, traced) in [(0, 0.0, [Some(0), None]), (1, 5.0, [Some(0), Some(1)])] {
            let mut update = triangle.update_once(&mut tlas, frame(vec![(slot, at(x))]), false);
            let mut frames = 1;
            while update.build_time.is_none() {
                assert_eq!(update.frames_until_traced, None);
                assert_eq!(tlas.bound_index(), expected_index);
                std::thread::sleep(Duration::from_millis(1));
                update = triangle.update_once(&mut tlas, frame(Vec::new()), false);
                frames += 1;
                assert!(frames < 10_000, "the worker never finished");
            }
            assert_eq!(tlas.bound_index(), expected_index);
            let unbuilt = trace_down(context, &tlas.bound.tlas, &points);
            assert_eq!(unbuilt[slot as usize], None);
            let binding = triangle.update_once(&mut tlas, frame(Vec::new()), false);
            expected_index = 1 - expected_index;
            assert_eq!(tlas.bound_index(), expected_index);
            assert_eq!(binding.frames_until_traced, Some(frames));
            assert_eq!(trace_down(context, &tlas.bound.tlas, &points), traced);
            // The unbound TLAS takes the change on the worker, and records
            // no build: the bound one lacks none.
            while !matches!(tlas.spare, Some(Spare::Idle(_))) {
                let update = triangle.update_once(&mut tlas, frame(Vec::new()), false);
                assert_eq!(update, StaticTlasUpdate::default());
            }
        }
    }

    /// Without waiting, a Far proxy's entry change starts no build for
    /// `FAR_PROXY_BUILD_WAIT_FRAMES`, then starts one, which the frames
    /// until a change is traced do not count. Another Instance's change
    /// starts a build in its own frame, which brings the Far proxy's change
    /// before it and counts from its own frame, as does its release, which
    /// brings a Far proxy's. Waiting, a Far proxy's change is built in its
    /// own frame.
    #[test]
    fn a_far_proxys_entry_change_waits_for_another_build_or_its_frames() {
        let Some(mut triangle) = Triangle::new() else {
            return;
        };
        let mut staging = LoadStaging::new(triangle.context.device.clone());
        let far_proxy_mesh = (triangle.mesh_pool)
            .load_for(
                &mut staging,
                &triangle_about_x(),
                &[None],
                MeshUse::FarProxy,
                false,
            )
            .unwrap_or_else(|_| panic!("a triangle fits"));
        staging.submit(&triangle.context.queue);
        triangle.mesh_pool.compact_blases(&triangle.context.queue);
        let context = &triangle.context;
        let mut tlas = StaticTlas::new(&context.device, &gpu_memory(context), &context.queue, 8);
        let ordinary = |x| triangle.instance(LOAD_ANCHOR, [x, 0.0, 0.0], glam::Mat3::IDENTITY);
        let far_proxy = |x| InstanceData {
            mesh: far_proxy_mesh.index,
            ..ordinary(x)
        };
        let frame = |writes: Vec<(u32, InstanceData)>| {
            let mut frame = FrameData {
                camera: CameraUniform {
                    anchor: LOAD_ANCHOR,
                    ..CameraUniform::default()
                },
                ..FrameData::default()
            };
            for (slot, instance) in writes {
                let index = frame.instances.len();
                frame.instances.push(instance);
                frame.instance_writes.push(InstanceWrite {
                    first_slot: slot,
                    instances: index..index + 1,
                    moving: false,
                });
            }
            frame
        };
        let update = |tlas: &mut StaticTlas, writes: Vec<(u32, InstanceData)>| {
            std::thread::sleep(Duration::from_millis(1));
            triangle.update_once(tlas, frame(writes), false)
        };
        let building = |tlas: &StaticTlas| !matches!(tlas.spare, Some(Spare::Idle(_)));
        // The updates that write nothing until one submits a build, and what
        // the next, which binds it, reports.
        let bind = |tlas: &mut StaticTlas| {
            let mut frames = 1;
            while update(tlas, Vec::new()).build_time.is_none() {
                frames += 1;
                assert!(frames < 10_000, "no build was submitted");
            }
            let binding = update(tlas, Vec::new());
            while building(tlas) {
                update(tlas, Vec::new());
            }
            (frames, binding)
        };
        let points = [[0.8, 0.0, 0.0], [5.8, 0.0, 0.0], [10.8, 0.0, 0.0]];
        let traced = |tlas: &StaticTlas| trace_down(context, &tlas.bound.tlas, &points);

        update(&mut tlas, vec![(0, far_proxy(0.0))]);
        for _ in 1..FAR_PROXY_BUILD_WAIT_FRAMES {
            assert_eq!(update(&mut tlas, Vec::new()).build_time, None);
        }
        assert!(
            !building(&tlas),
            "the worker took the change without a build"
        );
        assert_eq!(update(&mut tlas, Vec::new()).build_time, None);
        assert!(
            building(&tlas),
            "the build starts once the change has waited"
        );
        let (_, binding) = bind(&mut tlas);
        assert_eq!(binding.frames_until_traced, None);
        assert_eq!(traced(&tlas), [Some(0), None, None]);

        update(&mut tlas, vec![(1, far_proxy(5.0))]);
        while building(&tlas) {
            update(&mut tlas, Vec::new());
        }
        update(&mut tlas, vec![(2, ordinary(10.0))]);
        assert!(matches!(
            tlas.spare,
            Some(Spare::Working {
                built_from: Some(_),
                ..
            })
        ));
        let (frames, binding) = bind(&mut tlas);
        assert_eq!(binding.frames_until_traced, Some(frames + 1));
        assert_eq!(traced(&tlas), [Some(0), Some(1), Some(2)]);

        update(&mut tlas, vec![(1, freed())]);
        for _ in 0..10 {
            assert_eq!(update(&mut tlas, Vec::new()).build_time, None);
        }
        update(&mut tlas, vec![(2, freed())]);
        let (frames, binding) = bind(&mut tlas);
        assert_eq!(binding.frames_until_traced, Some(frames + 1));
        assert_eq!(traced(&tlas), [Some(0), None, None]);

        let waited = triangle.update_once(&mut tlas, frame(vec![(1, far_proxy(5.0))]), true);
        assert!(waited.build_time.is_some());
    }

    #[test]
    fn it_traces_through_a_frame_once_the_build_that_holds_its_changes_is_submitted() {
        let Some(mut triangle) = Triangle::new() else {
            return;
        };
        let mut staging = LoadStaging::new(triangle.context.device.clone());
        let (pool, mesh) = (&mut triangle.mesh_pool, triangle_about_x());
        let far_proxy_mesh = pool
            .load_for(&mut staging, &mesh, &[None], MeshUse::FarProxy, false)
            .unwrap_or_else(|_| panic!("a triangle fits"));
        staging.submit(&triangle.context.queue);
        triangle.mesh_pool.compact_blases(&triangle.context.queue);
        let context = &triangle.context;
        let mut tlas = StaticTlas::new(&context.device, &gpu_memory(context), &context.queue, 8);
        let ordinary = triangle.instance([0; 3], [0.0; 3], glam::Mat3::IDENTITY);
        let far_proxy = InstanceData {
            mesh: far_proxy_mesh.index,
            ..ordinary
        };
        let update = |tlas: &mut StaticTlas, writes: &[(u32, InstanceData)], wait: bool| {
            std::thread::sleep(Duration::from_millis(1));
            let instance_writes = (0..writes.len()).map(|index| InstanceWrite {
                first_slot: writes[index].0,
                instances: index..index + 1,
                moving: false,
            });
            let frame = FrameData {
                instances: writes.iter().map(|write| write.1).collect(),
                instance_writes: instance_writes.collect(),
                ..FrameData::default()
            };
            triangle.update_once(tlas, frame, wait)
        };
        let placed = [(0, ordinary), (1, far_proxy), (2, ordinary)];
        for writes in [&placed[..], &[], &[(2, freed())], &[]] {
            update(&mut tlas, writes, true);
            assert_eq!(tlas.traced_through(), tlas.frame);
        }

        let frames_until_submitted = |tlas: &mut StaticTlas, slot: u32| {
            update(tlas, &[(slot, freed())], false);
            let freed_in = tlas.frame;
            let mut frames = 0;
            loop {
                assert_eq!(tlas.traced_through(), freed_in - 1);
                if update(tlas, &[], false).build_time.is_some() {
                    break;
                }
                frames += 1;
                assert!(frames < 10_000, "no build was submitted");
            }
            let bound = tlas.bound_index();
            assert_eq!(tlas.traced_through(), tlas.frame);
            while !matches!(tlas.spare, Some(Spare::Idle(_))) {
                update(tlas, &[], false);
                assert_eq!(tlas.traced_through(), tlas.frame);
            }
            assert!(tlas.bound_index() != bound);
            frames
        };
        frames_until_submitted(&mut tlas, 0);
        assert!(frames_until_submitted(&mut tlas, 1) >= FAR_PROXY_BUILD_WAIT_FRAMES);
    }

    /// Its entries are not its Instances' slots: a static Instance in a slot
    /// past its capacity takes an entry while one is free, and is traced.
    #[test]
    fn a_static_instance_in_a_slot_past_its_capacity_is_traced() {
        let Some(triangle) = Triangle::new() else {
            return;
        };
        let mut tlas = StaticTlas::new(
            &triangle.context.device,
            &gpu_memory(&triangle.context),
            &triangle.context.queue,
            2,
        );
        let at = |x| triangle.instance(LOAD_ANCHOR, [x, 0.0, 0.0], glam::Mat3::IDENTITY);
        let writes = vec![(0, at(0.0), true), (5, at(5.0), false)];
        assert!(triangle.update(&mut tlas, LOAD_ANCHOR, writes));
        let points = [[0.8, 0.0, 0.0], [5.8, 0.0, 0.0]];
        let traced = trace_down(&triangle.context, &tlas.bound.tlas, &points);
        assert_eq!(traced, [None, Some(5)]);
        assert_eq!(tlas.instances_left_out(), 0);
    }

    /// Prepare's Frame data gives it exactly the static Instances of the
    /// loaded Chunks not held and of the static spawned Renderables: neither
    /// a Moving Instance, a despawned Renderable's nor a held Chunk's.
    #[test]
    fn it_holds_the_loaded_chunks_and_the_static_renderables_static_instances() {
        let Some(triangle) = Triangle::new() else {
            return;
        };
        let mut material_generations = Generations::default();
        let (index, generation) = material_generations.take();
        let material = MaterialHandle { index, generation };
        let mut world = World::new();
        world.insert_resource(Camera::new());
        world.insert_resource(FixedTime::default());
        world.insert_resource(Environment::default());
        let at = |x| Transform::from_translation(glam::dvec3(x, 0.0, 0.0));
        let placement = |x| ChunkPlacement {
            transform: at(x),
            mesh: triangle.mesh,
            material: Some(material),
        };
        world.insert_resource(LoadedChunks(vec![LoadedChunk {
            id: AssetId(1),
            placements: vec![placement(0.0), placement(4.0)],
            lights: Vec::new(),
            coordinates: [0, 0],
            meshes: Vec::new(),
            materials: Vec::new(),
            held: false,
        }]));
        let renderable = |x| (at(x), MeshRef(triangle.mesh), MaterialRef(material));
        world.spawn(renderable(8.0));
        world.spawn((renderable(12.0), PreviousWorldTransform::default()));
        let despawned = world.spawn(renderable(16.0)).id();
        let mut propagation = Schedule::default();
        propagation.add_systems(propagate_world_transforms);
        let mut preparer = FramePreparer::new(&mut world, RenderCapacities::checked_in());
        let mut tlas = StaticTlas::new(
            &triangle.context.device,
            &gpu_memory(&triangle.context),
            &triangle.context.queue,
            8,
        );
        let mut update = |world: &mut World, tlas: &mut StaticTlas| {
            propagation.run(world);
            let meshes = triangle.mesh_pool.meshes();
            let frame = preparer.prepare(world, meshes, &material_generations, u64::MAX, 1.0);
            triangle.update_from(tlas, frame);
            let written = frame.instance_writes.iter().flat_map(|write| {
                write.first_slot..write.first_slot + write.instances.len() as u32
            });
            let moving = frame.moving_instances.iter().map(|moving| moving.slot);
            (written.collect::<Vec<u32>>(), moving.collect::<Vec<u32>>())
        };
        let (written, moving) = update(&mut world, &mut tlas);
        assert_eq!(written, [0, 1, 2, 3, 4]);
        let mut static_slots: Vec<u32> = written
            .into_iter()
            .filter(|slot| !moving.contains(slot))
            .collect();
        assert_eq!(static_slots.len(), 4);
        assert_eq!(slots_held(&tlas), static_slots);
        world.despawn(despawned);
        let (written, moving) = update(&mut world, &mut tlas);
        let freed: Vec<u32> = written
            .into_iter()
            .filter(|slot| !moving.contains(slot))
            .collect();
        assert_eq!(freed.len(), 1);
        assert!(static_slots.contains(&freed[0]));
        static_slots.retain(|slot| !freed.contains(slot));
        assert_eq!(slots_held(&tlas), static_slots);

        // A held Chunk's Placements draw nothing and leave the TLAS, and
        // return when it is drawn again.
        world.resource_mut::<LoadedChunks>().0[0].held = true;
        let (mut written, moving) = update(&mut world, &mut tlas);
        written.retain(|slot| !moving.contains(slot));
        assert_eq!(written, [0, 1]);
        let renderables_only: Vec<u32> = static_slots
            .iter()
            .copied()
            .filter(|slot| !written.contains(slot))
            .collect();
        assert_eq!(slots_held(&tlas), renderables_only);
        world.resource_mut::<LoadedChunks>().0[0].held = false;
        update(&mut world, &mut tlas);
        assert_eq!(slots_held(&tlas), static_slots);
    }

    /// Only a full static TLAS leaves a static Instance out: one left out
    /// takes the first entry another frees.
    #[test]
    fn static_instances_past_its_capacity_are_left_out_counted_and_warned_about_once() {
        let Some(triangle) = Triangle::new() else {
            return;
        };
        let mut tlas = StaticTlas::new(
            &triangle.context.device,
            &gpu_memory(&triangle.context),
            &triangle.context.queue,
            2,
        );
        let instance = triangle.instance(LOAD_ANCHOR, [0.0; 3], glam::Mat3::IDENTITY);
        let ((), log) = logged(|| {
            let writes = (0..4).map(|slot| (slot, instance, false)).collect();
            triangle.update(&mut tlas, LOAD_ANCHOR, writes);
            assert_eq!(tlas.instances_left_out(), 2);
            triangle.update(&mut tlas, LOAD_ANCHOR, vec![(3, freed(), false)]);
            assert_eq!(tlas.instances_left_out(), 1);
            triangle.update(&mut tlas, LOAD_ANCHOR, vec![(2, instance, false)]);
            assert_eq!(tlas.instances_left_out(), 1);
            assert!(triangle.update(&mut tlas, LOAD_ANCHOR, vec![(0, freed(), false)]));
            assert_eq!(tlas.instances_left_out(), 0);
        });
        assert_eq!(slots_held(&tlas), [1, 2]);
        let warnings = log.matches("left out of the static TLAS").count();
        assert_eq!(warnings, 1, "{log}");
    }

    /// A static Instance whose placed bounding sphere is small for its
    /// distance from the camera is left out, counted apart from those a full
    /// TLAS has no room for, and comes back once the camera strays a Chunk's
    /// edge to within the slack of it; a Far proxy's never is.
    #[test]
    fn a_small_far_static_instance_is_left_out_until_the_camera_nears_it_and_a_far_proxys_never_is()
    {
        let Some(mut triangle) = Triangle::new() else {
            return;
        };
        let mut staging = LoadStaging::new(triangle.context.device.clone());
        let far_proxy_mesh = (triangle.mesh_pool)
            .load_for(
                &mut staging,
                &triangle_about_x(),
                &[None],
                MeshUse::FarProxy,
                false,
            )
            .unwrap_or_else(|_| panic!("a triangle fits"));
        staging.submit(&triangle.context.queue);
        triangle.mesh_pool.compact_blases(&triangle.context.queue);
        let context = &triangle.context;
        let mut tlas = StaticTlas::new(&context.device, &gpu_memory(context), &context.queue, 8);
        // The triangle's bounding sphere: about (0.8, 0, 0), of radius 0.2√2.
        let kept_within = |scale: f64| {
            scale * 0.2 * std::f64::consts::SQRT_2 / KEPT_RADIUS_PER_METRE + JUDGING_SLACK_METRES
        };
        // Scaled by `scale`, its sphere's centre `centre` metres along +X
        // from the load Anchor's corner.
        let at = |centre: f64, scale: f32| {
            let pivot = centre - 0.8 * f64::from(scale);
            let scaled = glam::Mat3::from_diagonal(glam::Vec3::splat(scale));
            triangle.instance(LOAD_ANCHOR, [pivot as f32, 0.0, 0.0], scaled)
        };
        let far_proxy = |centre| InstanceData {
            mesh: far_proxy_mesh.index,
            ..at(centre, 1.0)
        };
        let update =
            |tlas: &mut StaticTlas, camera_metres: f64, writes: Vec<(u32, InstanceData)>| {
                triangle.update_once(tlas, seen_from(camera_metres, writes), true);
            };
        // Every frame a judgement spreads over, then one that binds its build.
        let judge = |tlas: &mut StaticTlas, camera_metres: f64| {
            for _ in 0..=JUDGING_FRAMES {
                update(tlas, camera_metres, Vec::new());
            }
        };

        let small = kept_within(1.0);
        assert!(kept_within(40.0) > 1000.0);
        let writes = vec![
            (0, at(small - 1.0, 1.0)),
            (1, at(small + 1.0, 1.0)),
            (2, at(1000.0, 1.0)),
            (3, at(1000.0, 40.0)),
            (4, far_proxy(1000.0)),
        ];
        update(&mut tlas, 0.0, writes);
        update(&mut tlas, 0.0, Vec::new());
        assert_eq!(slots_held(&tlas), [0, 3, 4]);
        assert_eq!(tlas.small_instances_left_out(), 2);
        assert_eq!(tlas.instances_left_out(), 0);

        // Within two Anchor cells of where it judged, it judges nothing again,
        // though slot 1 is now well within its reach.
        judge(&mut tlas, JUDGED_AGAIN_PAST_METRES - 1.0);
        assert_eq!(slots_held(&tlas), [0, 3, 4]);

        // Past it, slots 0 and 1 fall behind and slot 2 comes back.
        let camera_metres = 1000.0 - small + 50.0;
        assert!(camera_metres - (small + 1.0) > small);
        judge(&mut tlas, camera_metres);
        assert_eq!(slots_held(&tlas), [2, 3, 4]);
        assert_eq!(tlas.small_instances_left_out(), 2);
        assert_eq!(
            entries(&tlas)[0],
            (2, anchored_transform(&at(1000.0, 1.0), tlas.bound.anchor))
        );

        // A rewritten or freed slot is judged anew: freed, it counts no more.
        update(
            &mut tlas,
            camera_metres,
            vec![(0, freed()), (1, at(1000.0, 1.0))],
        );
        update(&mut tlas, camera_metres, Vec::new());
        assert_eq!(slots_held(&tlas), [1, 2, 3, 4]);
        assert_eq!(tlas.small_instances_left_out(), 0);
    }

    /// A judgement that starts as the camera strays two Anchor cells takes a
    /// share of the slots each frame over `JUDGING_FRAMES`, however far the
    /// camera went, but judges every one at once in a frame that waits for
    /// the worker.
    #[test]
    fn a_judgement_spreads_over_its_frames_unless_the_frame_waits() {
        let Some(triangle) = Triangle::new() else {
            return;
        };
        let context = &triangle.context;
        let left_out_by_frame = |cameras_metres: &[f64], wait: bool| {
            let mut tlas =
                StaticTlas::new(&context.device, &gpu_memory(context), &context.queue, 8);
            let behind = triangle.instance(LOAD_ANCHOR, [-100.0, 0.0, 0.0], glam::Mat3::IDENTITY);
            let writes = (0..3).map(|slot| (slot, behind)).collect();
            triangle.update_once(&mut tlas, seen_from(0.0, writes), wait);
            assert_eq!(tlas.small_instances_left_out(), 0);
            (cameras_metres.iter())
                .map(|&camera_metres| {
                    triangle.update_once(&mut tlas, seen_from(camera_metres, Vec::new()), wait);
                    tlas.small_instances_left_out()
                })
                .collect::<Vec<u32>>()
        };
        // Each is left out from there, a frame judging one slot.
        let strayed = 150.0;
        assert!(strayed > JUDGED_AGAIN_PAST_METRES && strayed <= JUDGING_SLACK_METRES);
        assert_eq!(left_out_by_frame(&[strayed; 3], false), [1, 2, 3]);
        assert_eq!(left_out_by_frame(&[strayed], true), [3]);
        let jumped = 10.0 * JUDGING_SLACK_METRES;
        assert_eq!(left_out_by_frame(&[jumped; 3], false), [1, 2, 3]);
    }

    /// A spread judgement that changed an entry starts a build in its last
    /// frame alone, even when that frame's share changes none, and even when
    /// the camera strayed again and started another judgement before it
    /// ended.
    #[test]
    fn a_spread_judgement_starts_a_build_when_it_ends() {
        let Some(triangle) = Triangle::new() else {
            return;
        };
        let context = &triangle.context;
        let mut tlas = StaticTlas::new(&context.device, &gpu_memory(context), &context.queue, 8);
        let at = |x| triangle.instance(LOAD_ANCHOR, [x, 0.0, 0.0], glam::Mat3::IDENTITY);
        let writes = vec![(0, at(-100.0)), (1, at(150.0))];
        triangle.update_once(&mut tlas, seen_from(0.0, writes), true);
        triangle.update_once(&mut tlas, seen_from(0.0, Vec::new()), true);
        assert_eq!(slots_held(&tlas), [0, 1]);
        let starts_build_by_frame = [150.0, 300.0, 300.0].map(|camera_metres| {
            triangle.update_once(&mut tlas, seen_from(camera_metres, Vec::new()), false);
            (tlas.behind[tlas.bound_index].iter()).any(|batch| batch.starts_build)
        });
        assert_eq!(starts_build_by_frame, [false, false, true]);
        let mut frames = 0;
        loop {
            std::thread::sleep(Duration::from_millis(1));
            let update = triangle.update_once(&mut tlas, seen_from(300.0, Vec::new()), false);
            if update.build_time.is_some() {
                break;
            }
            frames += 1;
            assert!(
                frames < FAR_PROXY_BUILD_WAIT_FRAMES,
                "no build was submitted"
            );
        }
        while !matches!(tlas.spare, Some(Spare::Idle(_))) {
            triangle.update_once(&mut tlas, seen_from(300.0, Vec::new()), false);
        }
        triangle.update_once(&mut tlas, seen_from(300.0, Vec::new()), false);
        assert_eq!(slots_held(&tlas), [1]);
    }
}
