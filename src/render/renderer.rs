use std::time::Instant;

use crate::assets::{MaterialPool, MeshPool, PoolCapacities};
use crate::bench::Budgets;
use crate::camera::FIELD_OF_VIEW;
use crate::gpu::GpuContext;
use crate::render::acceleration_structures::{DYNAMIC_FOOTPRINT_BYTES, DYNAMIC_TLAS_BUILD};
use crate::render::bend_pass::{BEND_CAPACITY, BEND_PASS, BendData, BendPass};
use crate::render::bind_groups::{FRAME, MATERIALS, SCENE_GEOMETRY};
use crate::render::blas_refit::BLAS_REFIT_PASS;
use crate::render::buffer_view_pass::{BufferView, BufferViewPass, BufferViewTargetGroups};
use crate::render::contact_pass::{CONTACT_PASS, ContactPass, ContactTargetGroups};
use crate::render::culling_pass::{
    CullingPass, CullingPhase, CullingTargetGroups, DrawCapacity, SCAN_BLOCK_SIZE,
};
use crate::render::depth_pyramid_pass::{
    DEPTH_PYRAMID_PASS, DepthPyramidPass, DepthPyramidTargetGroups,
};
use crate::render::froxel_pass::{FROXEL_PASS, FroxelPass};
use crate::render::light_count_pass::{LightCountPass, LightCountTargetGroups};
use crate::render::main_pass::{
    DEPTH_PREPASS, LIT_PASS, MainPass, MainTargetGroups, PHASE_TWO_DEPTH_PASS,
};
use crate::render::near_ray_pass::{NearRayPass, NearRayTargetGroups};
use crate::render::occlusion_prototype::OcclusionOptions;
use crate::render::probe_update_pass::ProbeCascade;
use crate::render::probe_update_pass::{PROBE_UPDATE_PASS, ProbeUpdatePass};
use crate::render::probe_view_pass::ProbeViewPass;
use crate::render::probes::CASCADE_COUNT;
use crate::render::ray_scene::{RayScene, create_frame_encoder};
use crate::render::readback::GpuStatsReadback;
use crate::render::shadow_mask_pass::{SHADOW_MASK_PASS, ShadowMaskPass, ShadowMaskTargetGroups};
use crate::render::sky_pass::{SKY_PASS, SkyPass, SkyUniform};
use crate::render::targets::RenderTargets;
use crate::render::tonemapping_pass::{TONEMAPPING_PASS, TonemappingPass, TonemappingTargetGroups};
use crate::render::{
    CameraUniform, FRAMES_IN_FLIGHT, FrameData, FrameStaging, InstanceData, LightData,
    LightUniform, LoadStaging,
};
use crate::stats::{
    Counted, FrameRecorder, GpuFrameStats, GpuMemory, GpuMemoryBudgets, GpuMemoryKind,
};

/// The passes `render` records, in order, each timed from its start, or a
/// render pass from the latest end of the passes before it that it waits on
/// if later, to its end, after the dynamic TLAS's build, timed from the end
/// of the marker before it, or of the frame before's last pass if later, to
/// the start of the marker after it in frames that build it.
/// The bend pass runs in frames that bend Meshes, and the BLAS refit, timed
/// from the end of the bend pass to the start of the marker after it, in
/// those frames with the crowd's refit form; phase two's depth pass, the
/// shadow mask pass and the contact pass only with shadow rays on, the
/// contact pass only with the contact term on as well, the Probe
/// update only with the Probes on, and the sky pass only in frames with a
/// sky. The rebuild form, an oracle, times neither its rebuild nor its build.
pub(crate) const TIMED_PASSES: [&str; 17] = [
    DYNAMIC_TLAS_BUILD,
    BEND_PASS,
    BLAS_REFIT_PASS,
    CullingPhase::One.slots_label(),
    CullingPhase::One.triangles_label(),
    FROXEL_PASS,
    DEPTH_PREPASS,
    DEPTH_PYRAMID_PASS,
    CullingPhase::Two.slots_label(),
    CullingPhase::Two.triangles_label(),
    PHASE_TWO_DEPTH_PASS,
    SHADOW_MASK_PASS,
    CONTACT_PASS,
    SKY_PASS,
    LIT_PASS,
    TONEMAPPING_PASS,
    PROBE_UPDATE_PASS,
];

/// The CPU stage that waits for newly loaded Meshes' BLASes to build and
/// compact, recorded only on frames that wait.
pub(crate) const BLAS_COMPACTION: &str = "blas_compaction";

/// The Render switches a Renderer is created with and keeps. The defaults are
/// what ships; capture and bench take others, for equivalence checks and
/// A/Bs.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct RenderSwitches {
    /// Whether the culling pass draws only the Instances whose Mesh bounds
    /// reach into the view frustum, and in phase two only those the depth
    /// pyramid does not hide, rather than every Instance in use.
    pub culling: bool,
    /// Whether the lit pass shades each pixel with the point lights its
    /// Froxel's list holds, rather than every point light (brute force).
    pub froxel_lights: bool,
    /// Whether the shadow mask pass traces a hard shadow ray at each pixel
    /// toward each light that reaches it, against the static and dynamic
    /// TLAS (ADR 0020), for the lit pass to read, rather than light every
    /// pixel the light faces.
    pub shadow_rays: bool,
    /// Whether the contact pass finds the Contact term, by which the lit
    /// pass scales indirect light, with shadow rays on, as it ships. Off, the
    /// pass does not run and the lit pass applies no term.
    pub contact_term: bool,
    /// Whether a compute pass after the frame's others counts into the GPU
    /// stats the pixels where the frame drew a surface at the first sample,
    /// with the point lights the surface's Froxel lists and those whose
    /// range reaches it, from the depth the main pass then keeps. Off, as it
    /// ships, nothing counts them.
    pub count_point_lights: bool,
    /// The form the `crowd` scene's figures, which the GPU bends each frame,
    /// take in the TLAS.
    pub crowd_form: CrowdForm,
    /// Whether every Texture holds back the mips finer than its Resident
    /// tail, so it samples its tail alone, as one whose finer mips have not
    /// arrived. Off, as it ships, a Texture's finer mips stream in by
    /// priority (ADR 0017).
    pub residency: bool,
    /// Whether a frame that hands the static TLAS's spare to its worker
    /// waits for it, and a Far proxy's entry change starts a build as any
    /// other does, so which frame binds a build never depends on the
    /// worker's timing, as a capture needs. Off, as it ships, a frame takes
    /// the worker's result once it is done.
    pub wait_for_static_tlas: bool,
    /// The LOD every Instance draws, the coarsest its Mesh has where it has
    /// none so coarse, rather than the one the culling pass selects for it:
    /// `Some(0)` draws LOD 0 alone. `None`, as it ships, selects.
    pub forced_lod: Option<u32>,
    /// Whether the Renderer creates the Cascades of Probes and updates one each
    /// frame (ADR 0020), as it ships. Off, it creates none, and every surface
    /// takes the scene's ambient illuminance, the sky light alone.
    pub probes: bool,
    /// Whether the Probe update goes on once every Cascade is filled, with the
    /// Probes on. Off, it then records no work until a Cascade is unfilled
    /// again, and the Probes keep what they hold while their Cascades follow
    /// the camera as they would, so the lit pass reads them as with it on: the
    /// frame a bench prices the update against. On, as it ships.
    pub probe_update: bool,
    /// Whether the lit pass draws each Probe of the finest Cascade as a small
    /// sphere, a white Lambertian surface lit by the light the Probe holds
    /// from each direction, or magenta where it is disabled, with the Probes
    /// on. Off, as it ships, nothing is drawn or created for it.
    pub probe_view: bool,
    /// The buffer a pass after the tonemapping pass draws over the target
    /// as an image, from the depth the main pass then keeps; for the
    /// indirect view, the lit pass also writes the Probes' light alone in
    /// place of the frame's. `None`, as it ships, the target keeps the
    /// frame's display colour.
    pub buffer_view: Option<BufferView>,
    /// Millimetres the place the Probes' lookup boxes follow stands off the
    /// camera along each World axis while it stands still, with the Probes
    /// on; the Cascades still stand about the camera, which draws from where
    /// it is. Zero, as it ships.
    pub probe_lookup_shift_millimetres: [i32; 3],
}

/// How the shapes the GPU bends Meshes to each frame reach the TLAS (ADR
/// 0020): the proxies M11 builds on, and refit and its oracle, rebuild, kept
/// behind the switch as the shapes' reference.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum CrowdForm {
    /// The bent Meshes have no BLAS: rigid shadow proxies, one per bone,
    /// cast their shadows as Moving Instances.
    #[default]
    Proxies,
    /// Each bent Mesh's BLAS is refitted to its bent shape each frame
    /// through wgpu-hal, and its Instance is a Moving Instance. Metal only:
    /// wgpu-core rebuilds BLASes but never updates them.
    Refit,
    /// As `Refit`, each BLAS rebuilt through wgpu instead: what refit must
    /// match, on any backend.
    Rebuild,
}

impl CrowdForm {
    pub const ALL: [Self; 3] = [Self::Proxies, Self::Refit, Self::Rebuild];

    /// Its name on the command line.
    pub fn name(self) -> &'static str {
        match self {
            Self::Proxies => "proxies",
            Self::Refit => "refit",
            Self::Rebuild => "rebuild",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|form| form.name() == name)
    }

    /// Why it cannot run on `backend`, if it cannot.
    pub fn unavailable_on(self, backend: wgpu::Backend) -> Option<&'static str> {
        (self == CrowdForm::Refit && backend != wgpu::Backend::Metal)
            .then_some("the crowd's refit form updates BLASes through wgpu-hal on Metal only")
    }
}

impl Default for RenderSwitches {
    fn default() -> Self {
        Self {
            culling: true,
            froxel_lights: true,
            shadow_rays: true,
            contact_term: true,
            count_point_lights: false,
            crowd_form: CrowdForm::Proxies,
            residency: false,
            wait_for_static_tlas: false,
            forced_lod: None,
            probes: true,
            probe_update: true,
            probe_view: false,
            buffer_view: None,
            probe_lookup_shift_millimetres: [0; 3],
        }
    }
}

impl RenderSwitches {
    /// What shaders read of the switches, by the name of the WGSL `override`
    /// that every shader module declares for it, with its value as a pipeline
    /// sets it: a switch each, `CONTACT_TERM` whether the lit pass applies the
    /// Contact term, so `contact_term` with shadow rays on, and
    /// `INDIRECT_VIEW`, whether `buffer_view` is the indirect view.
    pub(crate) fn constants(&self) -> [(&'static str, f64); 5] {
        let indirect_view = self.buffer_view == Some(BufferView::Indirect);
        [
            ("CULLING", f64::from(u8::from(self.culling))),
            ("FROXEL_LIGHTS", f64::from(u8::from(self.froxel_lights))),
            ("SHADOW_RAYS", f64::from(u8::from(self.shadow_rays))),
            (
                "CONTACT_TERM",
                f64::from(u8::from(self.shadow_rays && self.contact_term)),
            ),
            ("INDIRECT_VIEW", f64::from(u8::from(indirect_view))),
        ]
    }

    /// Whether a Renderer with these switches can run `pass`, of
    /// `TIMED_PASSES`.
    pub(crate) fn can_time(&self, pass: &str) -> bool {
        pass != PROBE_UPDATE_PASS || self.probes
    }
}

/// The LOD threshold: the pixels a LOD error may span on the target where the
/// culling pass draws its LOD.
const LOD_THRESHOLD_PIXELS: f32 = 1.0;

/// The LOD error, in metres, the LOD threshold allows a metre from the camera
/// on a target `height` pixels high, which a pixel there spans
/// 2 tan(fov / 2) / `height` of [ref:meshoptimizer-1.3-lod-selection].
fn lod_error_per_metre(height: u32) -> f32 {
    LOD_THRESHOLD_PIXELS * pixel_size_per_metre(height)
}

/// What a pixel spans, in metres, a metre from the camera on a target
/// `height` pixels high.
fn pixel_size_per_metre(height: u32) -> f32 {
    2.0 * (0.5 * FIELD_OF_VIEW).tan() / height as f32
}

/// Thousandths of the scene and pass buffers' Budget the Instance slots take.
const INSTANCE_SLOTS_PER_MILLE: u64 = 300;

/// Thousandths of the scene and pass buffers' Budget the lights take.
const LIGHTS_PER_MILLE: u64 = 1;

/// Thousandths of the acceleration structures' Budget the static TLAS's two
/// TLASes take.
const STATIC_TLAS_PER_MILLE: u64 = 570;

/// Bytes a scan block of Instance slots takes: each slot's Instance, offsets
/// and visibility bit, and the block's offsets.
const INSTANCE_SCAN_BLOCK_BYTES: u64 = SCAN_BLOCK_SIZE as u64
    * (size_of::<InstanceData>() + size_of::<[u32; 4]>()) as u64
    + size_of::<[u32; 4]>() as u64
    + SCAN_BLOCK_SIZE as u64 / u8::BITS as u64;

/// The most bytes a TLAS entry costs, its driver's bytes and wgpu-core's
/// Instance record: 288.4 on the M4 Pro, 240 on lavapipe and 238.2 on the
/// RTX 2070 SUPER.
pub(crate) const TLAS_BYTES_PER_INSTANCE: u64 = 289;

/// What the Instance buffer, the light buffer and the static TLAS hold,
/// derived from the GPU memory Budgets at device creation, which assembles
/// the culling pass's shader module with the Instance slots: each its share
/// of its kind's Budget at its real bytes per entry, the Instance slots in
/// whole scan blocks (ADR 0013).
/// The rest of the scene and pass buffers' Budget holds the Mesh and Material
/// tables and the passes' buffers of fixed size, and the rest of the
/// acceleration structures' the dynamic TLAS and the BLASes. Beside them,
/// the bytes a frame's streamed loads write into the load staging (ADR 0017).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RenderCapacities {
    /// Slots the Instance buffer holds.
    pub instances: u32,
    /// Lights the light buffer holds, directional and point lights together.
    pub lights: u32,
    /// Static Instances the static TLAS holds, whatever their slots: one
    /// past them is left out, so it casts no shadow, and is counted and
    /// warned about. In wgpu a TLAS rebuild's CPU time grows with its
    /// capacity, filled or not.
    pub static_tlas_instances: u32,
    /// A frame's share of what the frame staging's slots leave of the
    /// staging Budget: a frame's load staging is in use until the GPU has
    /// run its copies, so the frames in flight and the one being written
    /// hold at most that rest between them, as a slot each where the load
    /// staging keeps slots.
    pub load_bytes_per_frame: u64,
}

impl RenderCapacities {
    /// The capacities `budgets` give.
    pub fn from_budgets(budgets: &GpuMemoryBudgets) -> Self {
        let share = |budget: u64, per_mille: u64| budget * per_mille / 1000;
        let entries = |bytes: u64, bytes_per_entry: u64| {
            u32::try_from(bytes / bytes_per_entry).unwrap_or(u32::MAX)
        };
        // Past the blocks' offsets, the phase's two entries.
        let instance_bytes = share(budgets.scene_and_pass_buffers, INSTANCE_SLOTS_PER_MILLE)
            .saturating_sub(2 * size_of::<[u32; 4]>() as u64);
        let instances = entries(instance_bytes, INSTANCE_SCAN_BLOCK_BYTES) * SCAN_BLOCK_SIZE;
        let lights = entries(
            share(budgets.scene_and_pass_buffers, LIGHTS_PER_MILLE),
            size_of::<LightData>() as u64,
        );
        let frames = FRAMES_IN_FLIGHT as u64 + 1;
        let frame_staging_bytes = frames * Self::most_uploaded_bytes(instances, lights);
        Self {
            instances,
            lights,
            static_tlas_instances: entries(
                share(budgets.acceleration_structures, STATIC_TLAS_PER_MILLE),
                2 * TLAS_BYTES_PER_INSTANCE,
            ),
            load_bytes_per_frame: budgets.staging.saturating_sub(frame_staging_bytes) / frames,
        }
    }

    /// The most one frame uploads with the Probes off: every buffer `upload`
    /// writes, in full.
    fn most_uploaded_bytes(instances: u32, lights: u32) -> u64 {
        (size_of::<CameraUniform>()
            + size_of::<LightUniform>()
            + size_of::<u32>()
            + size_of::<SkyUniform>()
            + BEND_CAPACITY as usize * size_of::<BendData>()) as u64
            + u64::from(lights) * size_of::<LightData>() as u64
            + u64::from(instances) * size_of::<InstanceData>() as u64
            + DYNAMIC_FOOTPRINT_BYTES
    }

    /// These capacities with the Probes on, whose update each frame also
    /// uploads to: the load staging's share gives up the most it uploads.
    fn with_probes(self) -> Self {
        let uploaded_bytes = ProbeUpdatePass::most_uploaded_bytes();
        Self {
            load_bytes_per_frame: self.load_bytes_per_frame - uploaded_bytes,
            ..self
        }
    }

    /// The capacities of `Budgets::checked_in`.
    pub fn checked_in() -> Self {
        Self::from_budgets(&Budgets::checked_in().gpu_memory_bytes_by_kind)
    }
}

/// The buffers the Renderer creates, writes in `upload` and binds into
/// `FRAME` and `SCENE_GEOMETRY`; a pass binds the camera, the light uniform
/// or the lights into a group of its own.
pub struct SharedBuffers {
    /// The frame's `CameraUniform`.
    pub camera: Counted<wgpu::Buffer>,
    /// The frame's `LightUniform`.
    pub light: Counted<wgpu::Buffer>,
    /// A `LightData` per light.
    pub lights: Counted<wgpu::Buffer>,
    /// An `InstanceData` per Instance slot.
    pub instances: Counted<wgpu::Buffer>,
}

impl SharedBuffers {
    /// The buffers, the lights and the Instances at the fixed sizes
    /// `capacities` give, which never grow.
    fn new(
        device: &wgpu::Device,
        memory: &GpuMemory,
        capacities: &RenderCapacities,
    ) -> SharedBuffers {
        let buffer = |label, size, usage| {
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
        SharedBuffers {
            camera: buffer(
                "Camera Buffer",
                size_of::<CameraUniform>() as u64,
                wgpu::BufferUsages::UNIFORM,
            ),
            light: buffer(
                "Light Uniform Buffer",
                size_of::<LightUniform>() as u64,
                wgpu::BufferUsages::UNIFORM,
            ),
            lights: buffer(
                "Light Buffer",
                u64::from(capacities.lights) * size_of::<LightData>() as u64,
                wgpu::BufferUsages::STORAGE,
            ),
            instances: buffer(
                "Instance Buffer",
                u64::from(capacities.instances) * size_of::<InstanceData>() as u64,
                wgpu::BufferUsages::STORAGE,
            ),
        }
    }
}

/// Draws Frame data into a target view, the window's surface or an offscreen
/// texture, from GPU resources and Pools it owns; it reads no ECS World. It
/// holds the bind groups passes share, the render targets and the Ray scene,
/// which orders the BLAS refit and the dynamic TLAS's build after the bend
/// pass, and calls the passes in ADR 0019's order.
pub struct Renderer {
    pub(crate) device: wgpu::Device,
    pub(crate) queue: wgpu::Queue,
    bound_targets: BoundTargets,
    bend_pass: BendPass,
    froxel_pass: FroxelPass,
    culling_pass: CullingPass,
    main_pass: MainPass,
    shadow_mask_pass: ShadowMaskPass,
    contact_pass: ContactPass,
    /// With near rays among the occlusion prototype's options.
    near_ray_pass: Option<NearRayPass>,
    /// Whether the frame traces shadow rays, which the shadow mask pass,
    /// the contact pass and phase two's depth pass run for.
    shadow_rays: bool,
    /// Whether the contact pass runs, with shadow rays on.
    contact_term: bool,
    depth_pyramid_pass: DepthPyramidPass,
    tonemapping_pass: TonemappingPass,
    /// With the `count_point_lights` Render switch on.
    light_count_pass: Option<LightCountPass>,
    /// With the `buffer_view` Render switch naming a buffer.
    buffer_view_pass: Option<BufferViewPass>,
    /// With the `probes` Render switch on.
    probe_update: Option<ProbeUpdatePass>,
    /// With the `probes` and `probe_view` Render switches on.
    probe_view: Option<ProbeViewPass>,
    sky_pass: SkyPass,
    shared_buffers: SharedBuffers,
    /// The camera, the lights and the Froxel lists (`FRAME`).
    frame_bind_group: wgpu::BindGroup,
    pub(crate) mesh_pool: MeshPool,
    pub(crate) material_pool: MaterialPool,
    pub(crate) load_staging: LoadStaging,
    /// The Instances, the vertex Arena and the Mesh pool's tables
    /// (`SCENE_GEOMETRY`).
    scene_geometry_bind_group: wgpu::BindGroup,
    capacities: RenderCapacities,
    ray_scene: RayScene,
    memory: GpuMemory,
    /// Set when a frame's uploads failed after it queued Instance writes,
    /// which then never landed: the next prepare must write every Instance.
    lost_instance_writes: bool,
    /// Set when this frame's uploads were lost: the camera and the Probe
    /// update's uniform are an earlier frame's, and a pool's upload may have
    /// landed while the Instances naming its entries did not, so the frame
    /// updates no Probes.
    uploads_lost_this_frame: bool,
    /// The Instance slot count the culling pass reads, as last uploaded.
    uploaded_instance_slot_count: u32,
    frame_staging: FrameStaging,
    /// The frame's encoder from `upload`, holding its upload copies, until
    /// `render` takes it to record the frame's passes and submit them.
    frame_encoder: Option<wgpu::CommandEncoder>,
    gpu_stats: GpuStatsReadback,
    /// How long `render` waits before it submits the frame's encoder, so
    /// the GPU can finish the frame's earlier submissions first.
    #[cfg(test)]
    pub(crate) pause_before_frame_submit: std::time::Duration,
}

/// What a target size fixes: the render targets, the scalars derived from
/// their size, and the bind groups of every pass that reads a target, which
/// that pass records with.
struct BoundTargets {
    render_targets: RenderTargets,
    aspect_ratio: f32,
    /// `lod_error_per_metre` of the targets' height.
    lod_error_per_metre: f32,
    /// `pixel_size_per_metre` of the targets' height.
    pixel_size_per_metre: f32,
    culling: CullingTargetGroups,
    depth_pyramid: DepthPyramidTargetGroups,
    main: MainTargetGroups,
    shadow_mask: ShadowMaskTargetGroups,
    contact: ContactTargetGroups,
    near_rays: Option<NearRayTargetGroups>,
    tonemapping: TonemappingTargetGroups,
    /// With the `count_point_lights` Render switch on.
    light_count: Option<LightCountTargetGroups>,
    /// With the `buffer_view` Render switch naming a buffer.
    buffer_view: Option<BufferViewTargetGroups>,
}

impl BoundTargets {
    /// Render targets of `width` × `height`, both non-zero, and what each
    /// pass binds of them.
    #[expect(clippy::too_many_arguments)]
    fn new(
        device: &wgpu::Device,
        memory: &GpuMemory,
        width: u32,
        height: u32,
        culling_pass: &CullingPass,
        depth_pyramid_pass: &DepthPyramidPass,
        main_pass: &MainPass,
        shadow_mask_pass: &ShadowMaskPass,
        contact_pass: &ContactPass,
        near_ray_pass: Option<&NearRayPass>,
        tonemapping_pass: &TonemappingPass,
        light_count_pass: Option<&LightCountPass>,
        buffer_view_pass: Option<&BufferViewPass>,
    ) -> BoundTargets {
        let render_targets = RenderTargets::new(device, memory, width, height);
        BoundTargets {
            aspect_ratio: width as f32 / height as f32,
            lod_error_per_metre: lod_error_per_metre(height),
            pixel_size_per_metre: pixel_size_per_metre(height),
            culling: culling_pass.target_groups(device, &render_targets),
            depth_pyramid: depth_pyramid_pass.target_groups(device, &render_targets),
            main: main_pass.target_groups(device, &render_targets),
            shadow_mask: shadow_mask_pass.target_groups(device, &render_targets),
            contact: contact_pass.target_groups(device, &render_targets),
            near_rays: near_ray_pass.map(|pass| pass.target_groups(device, &render_targets)),
            tonemapping: tonemapping_pass.target_groups(device, &render_targets),
            light_count: light_count_pass.map(|pass| pass.target_groups(device, &render_targets)),
            buffer_view: buffer_view_pass.map(|pass| pass.target_groups(device, &render_targets)),
            render_targets,
        }
    }
}

impl Renderer {
    /// A Renderer with empty Pools that draws into `width` × `height` views of
    /// `target_format`, both non-zero, as `switches` set. The format is not
    /// sRGB: the tonemapping pass encodes sRGB itself.
    pub fn new(
        context: &GpuContext,
        target_format: wgpu::TextureFormat,
        width: u32,
        height: u32,
        switches: RenderSwitches,
    ) -> Renderer {
        Self::with_draw_capacity(
            context,
            target_format,
            width,
            height,
            switches,
            DrawCapacity::FIXED,
        )
    }

    /// As `new`, with a frame's draw of `draw_capacity`.
    fn with_draw_capacity(
        context: &GpuContext,
        target_format: wgpu::TextureFormat,
        width: u32,
        height: u32,
        switches: RenderSwitches,
        draw_capacity: DrawCapacity,
    ) -> Renderer {
        let _span = tracing::info_span!("renderer_init").entered();

        let device = context.device.clone();
        let queue = context.queue.clone();
        let memory = GpuMemory::for_adapter(&context.adapter.get_info());
        let frame_bind_group_layout = FRAME.layout(&device);
        let scene_geometry_bind_group_layout = SCENE_GEOMETRY.layout(&device);

        // Material-as-ID: one bind group (SSBO + per-channel texture arrays +
        // samplers) serves every material. Created before the main pass
        // because its pipeline layout references its bind group layout.
        let pool_capacities = PoolCapacities::checked_in();
        let capacities = if switches.probes {
            RenderCapacities::checked_in().with_probes()
        } else {
            RenderCapacities::checked_in()
        };
        let mut load_staging = LoadStaging::new(device.clone());
        let material_pool = MaterialPool::new(
            &device,
            &memory,
            &mut load_staging,
            &pool_capacities,
            switches.residency,
        );

        let culling_pass = CullingPass::new(
            &device,
            &memory,
            &[
                (&FRAME, &frame_bind_group_layout),
                (&SCENE_GEOMETRY, &scene_geometry_bind_group_layout),
            ],
            draw_capacity,
            &capacities,
            switches,
        );

        let shared_buffers = SharedBuffers::new(&device, &memory, &capacities);
        let froxel_pass = FroxelPass::new(&device, &memory, &shared_buffers);
        let light_count_pass = switches
            .count_point_lights
            .then(|| LightCountPass::new(&device, &shared_buffers, &froxel_pass));
        let buffer_view_pass = switches.buffer_view.map(|view| {
            BufferViewPass::new(&device, target_format, &shared_buffers, &froxel_pass, view)
        });
        let frame_bind_group = FRAME.bind_group(
            &device,
            &frame_bind_group_layout,
            [
                ("camera", shared_buffers.camera.as_entire_binding()),
                ("light", shared_buffers.light.as_entire_binding()),
                ("lights", shared_buffers.lights.as_entire_binding()),
                (
                    "froxel_lists",
                    froxel_pass.froxel_lists().as_entire_binding(),
                ),
            ],
        );

        let mesh_pool = MeshPool::new(&device, &memory, &pool_capacities);
        let bend_pass = BendPass::new(&device, &memory, mesh_pool.vertex_arena());

        let ray_scene = RayScene::new(
            &device,
            &memory,
            &queue,
            context.backend(),
            switches,
            &capacities,
        );
        let sky_pass = SkyPass::new(&device, &memory);
        let probe_update = (switches.probes).then(|| {
            ProbeUpdatePass::new(
                &device,
                &memory,
                ray_scene.layout(),
                &shared_buffers,
                &mesh_pool,
                &material_pool,
                &sky_pass,
                !switches.probe_update,
                glam::IVec3::from(switches.probe_lookup_shift_millimetres).as_dvec3() / 1000.0,
            )
        });
        let probe_view = (probe_update.as_ref())
            .filter(|_| switches.probe_view)
            .map(|probe_update| ProbeViewPass::new(&device, &shared_buffers, probe_update));
        let main_pass = MainPass::new(
            &device,
            &[
                (&FRAME, &frame_bind_group_layout),
                (&MATERIALS, &material_pool.bind_group_layout),
                (&SCENE_GEOMETRY, &scene_geometry_bind_group_layout),
            ],
            &culling_pass,
            probe_update.as_ref(),
            &sky_pass,
            switches,
        );
        // The most a frame uploads: every buffer `upload` writes, in full.
        let uploaded_buffers = [
            &*shared_buffers.camera,
            &shared_buffers.light,
            &shared_buffers.lights,
            &shared_buffers.instances,
            culling_pass.instance_slot_count(),
            bend_pass.bends(),
            sky_pass.uniform(),
        ]
        .into_iter()
        .chain([
            ray_scene.dynamic_footprint_placement(),
            ray_scene.dynamic_footprint_grid(),
        ]);
        let most_probe_bytes = ProbeUpdatePass::most_uploaded_bytes();
        let probe_bytes = probe_update.as_ref().map_or(0, |_| most_probe_bytes);
        let uploaded_bytes = uploaded_buffers.map(wgpu::Buffer::size).sum::<u64>() + probe_bytes;
        let frame_staging = FrameStaging::new(&memory, uploaded_bytes);
        let scene_geometry_bind_group = SCENE_GEOMETRY.bind_group(
            &device,
            &scene_geometry_bind_group_layout,
            [
                ("instances", shared_buffers.instances.as_entire_binding()),
                ("vertices", mesh_pool.vertex_arena().as_entire_binding()),
                ("meshes", mesh_pool.mesh_table().as_entire_binding()),
                ("meshlets", mesh_pool.meshlet_arena().as_entire_binding()),
                (
                    "meshlet_vertices",
                    mesh_pool.meshlet_vertex_arena().as_entire_binding(),
                ),
                (
                    "meshlet_triangles",
                    mesh_pool.meshlet_triangle_arena().as_entire_binding(),
                ),
            ],
        );

        let shadow_mask_pass = ShadowMaskPass::new(
            &device,
            &memory,
            &ray_scene,
            &shared_buffers,
            &froxel_pass,
            &culling_pass,
            switches,
        );
        let cascades_buffer = probe_update.as_ref().map_or_else(
            || {
                device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("No Cascades"),
                    size: size_of::<[ProbeCascade; CASCADE_COUNT]>() as u64,
                    usage: wgpu::BufferUsages::UNIFORM,
                    mapped_at_creation: false,
                })
            },
            |probe_update| probe_update.cascades_buffer().clone(),
        );
        let contact_pass = ContactPass::new(&device, &shared_buffers, cascades_buffer);
        let near_ray_pass = (probe_update.as_ref())
            .filter(|_| {
                switches.shadow_rays
                    && switches.contact_term
                    && OcclusionOptions::from_environment().traces()
            })
            .map(|probe_update| NearRayPass::new(&device, ray_scene.layout(), probe_update));
        let depth_pyramid_pass = DepthPyramidPass::new(&device);
        let tonemapping_pass =
            TonemappingPass::new(&device, &memory, target_format, &mut load_staging);
        let gpu_stats = GpuStatsReadback::new(&device, queue.get_timestamp_period());
        let bound_targets = BoundTargets::new(
            &device,
            &memory,
            width,
            height,
            &culling_pass,
            &depth_pyramid_pass,
            &main_pass,
            &shadow_mask_pass,
            &contact_pass,
            near_ray_pass.as_ref(),
            &tonemapping_pass,
            light_count_pass.as_ref(),
            buffer_view_pass.as_ref(),
        );

        Self {
            mesh_pool,
            material_pool,
            load_staging,
            device,
            queue,
            bound_targets,
            bend_pass,
            froxel_pass,
            culling_pass,
            main_pass,
            shadow_mask_pass,
            contact_pass,
            near_ray_pass,
            shadow_rays: switches.shadow_rays,
            contact_term: switches.contact_term,
            depth_pyramid_pass,
            tonemapping_pass,
            light_count_pass,
            buffer_view_pass,
            probe_update,
            probe_view,
            sky_pass,
            shared_buffers,
            frame_bind_group,
            scene_geometry_bind_group,
            ray_scene,
            capacities,
            memory,
            lost_instance_writes: false,
            uploads_lost_this_frame: false,
            uploaded_instance_slot_count: 0,
            frame_staging,
            frame_encoder: None,
            gpu_stats,
            #[cfg(test)]
            pause_before_frame_submit: std::time::Duration::ZERO,
        }
    }

    /// Matches a new target size, both non-zero.
    pub fn resize(&mut self, width: u32, height: u32) {
        self.bound_targets = BoundTargets::new(
            &self.device,
            &self.memory,
            width,
            height,
            &self.culling_pass,
            &self.depth_pyramid_pass,
            &self.main_pass,
            &self.shadow_mask_pass,
            &self.contact_pass,
            self.near_ray_pass.as_ref(),
            &self.tonemapping_pass,
            self.light_count_pass.as_ref(),
            self.buffer_view_pass.as_ref(),
        );
    }

    /// The width of the target over its height.
    pub fn aspect_ratio(&self) -> f32 {
        self.bound_targets.aspect_ratio
    }

    /// The shadow mask the last frame's shadow mask pass wrote.
    pub(crate) fn shadow_mask(&self) -> &wgpu::Texture {
        self.bound_targets.render_targets.shadow_mask().texture()
    }

    /// The irradiance its Cascades' Probes hold, with the `probes` Render
    /// switch on.
    pub(crate) fn probe_irradiance(&self) -> Option<&wgpu::Texture> {
        Some(self.probe_update.as_ref()?.cascades().irradiance())
    }

    /// Holds the next frame as `ProbeUpdatePass::hold_next_frame` does; never
    /// with the `probes` Render switch off.
    pub(crate) fn hold_for_probes(&mut self) -> bool {
        (self.probe_update.as_mut()).is_some_and(ProbeUpdatePass::hold_next_frame)
    }

    /// Resets the Probes as `ProbeUpdatePass::reset` does, with the `probes`
    /// Render switch on.
    pub(crate) fn reset_probes(&mut self, arrival: u64) {
        if let Some(probe_update) = &mut self.probe_update {
            probe_update.reset(arrival);
        }
    }

    /// Whether the frame last uploaded has a Cascade the lookup reads none
    /// of, with the `probes` Render switch on.
    pub(crate) fn probes_unfilled(&self) -> Option<bool> {
        Some(self.probe_update.as_ref()?.unfilled())
    }

    /// The depth moments its Cascades' Probes hold, with the `probes` Render
    /// switch on.
    pub(crate) fn probe_depth_moments(&self) -> Option<&wgpu::Texture> {
        Some(self.probe_update.as_ref()?.cascades().depth_moments())
    }

    /// Its Cascades' Probes' words, with the `probes` Render switch on.
    #[cfg(test)]
    pub(crate) fn probe_states(&self) -> Option<&wgpu::Buffer> {
        Some(self.probe_update.as_ref()?.cascades().states())
    }

    /// What its Instance buffer, light buffer and static TLAS hold, which
    /// the Frame data it draws must fit.
    pub fn capacities(&self) -> RenderCapacities {
        self.capacities
    }

    /// Grows its frame staging to the most a frame uploads, so no frame
    /// creates staging.
    pub fn grow_frame_staging_to_largest(&mut self) {
        self.frame_staging.grow_to_largest(&self.device);
    }

    /// Keeps load staging slots of a frame's load bytes, so a frame's
    /// streamed loads within them create no staging.
    pub fn keep_load_staging_slots(&mut self) {
        let slot_bytes = self.capacities.load_bytes_per_frame;
        self.load_staging.keep_slots(&self.memory, slot_bytes);
    }

    /// Hands `frame`'s static Instance changes to the static TLAS, which
    /// binds, submits and starts its builds on its own, and records the
    /// copies of `frame`'s uniforms, the camera's with the static TLAS's
    /// Anchor, the Instances it writes, its bends and its Instance slot
    /// count, if it changed, into the frame's encoder, which `render` submits; every
    /// upload is followed by a render. First it retires the frames the GPU
    /// has finished [ref:wgpu-30-poll-retires], so which encoder records what
    /// never depends on which of this frame's submissions would have found
    /// them finished; then it submits the loads staged since the last frame,
    /// and, when they loaded Meshes whose BLASes are not deferred, waits for
    /// the GPU to build their BLASes and to compact them.
    pub fn upload(&mut self, frame: &FrameData, recorder: &mut FrameRecorder) {
        let started = Instant::now();
        // wgpu reuses the encoder retired last, so retire before taking any.
        if let Err(error) = self.device.poll(wgpu::PollType::Poll) {
            tracing::error!(%error, "retiring finished frames failed");
        }
        debug_assert!(
            self.frame_encoder.is_none(),
            "an upload whose frame was not rendered"
        );
        // Loads staged since the last frame land before its copies and
        // draws, and their BLASes are compacted before the static TLAS
        // takes them: a deferred one's Instances are placed once it is.
        recorder.counters.uploaded_bytes += self.load_staging.submit(&self.queue);
        let compacting = Instant::now();
        let compaction_time = if self.mesh_pool.compact_blases(&self.queue) {
            recorder.stage(BLAS_COMPACTION, compacting)
        } else {
            std::time::Duration::ZERO
        };
        // Its stages are not the upload's.
        let (mut encoder, ray_scene_frame, ray_scene_time) =
            self.ray_scene
                .begin_frame(frame, &self.mesh_pool, &self.device, &self.queue, recorder);
        let started = started + compaction_time + ray_scene_time;
        let [dynamic_tlas_bounds_min, dynamic_tlas_bounds_max] = ray_scene_frame.dynamic_bounds;
        let camera = CameraUniform {
            lod_error_per_metre: self.bound_targets.lod_error_per_metre,
            pixel_size_per_metre: self.bound_targets.pixel_size_per_metre,
            tlas_anchor: ray_scene_frame.anchor,
            dynamic_tlas_entries: ray_scene_frame.dynamic_entries,
            dynamic_tlas_bounds_min,
            dynamic_tlas_bounds_max,
            ..frame.camera
        };
        let instance_size = std::mem::size_of::<InstanceData>() as wgpu::BufferAddress;
        let instance_uploads = frame.instance_writes.iter().map(|write| {
            (
                &*self.shared_buffers.instances,
                u64::from(write.first_slot) * instance_size,
                bytemuck::cast_slice(&frame.instances[write.instances.clone()]),
            )
        });
        let slot_count_upload = (frame.instance_slot_count != self.uploaded_instance_slot_count)
            .then(|| {
                let buffer = self.culling_pass.instance_slot_count();
                (buffer, 0, bytemuck::bytes_of(&frame.instance_slot_count))
            });
        let light_upload = (!frame.lights.is_empty()).then(|| {
            (
                &*self.shared_buffers.lights,
                0,
                bytemuck::cast_slice(&frame.lights),
            )
        });
        let bend_upload = (!frame.bends.is_empty()).then(|| {
            (
                self.bend_pass.bends(),
                0,
                bytemuck::cast_slice(&frame.bends),
            )
        });
        let probe_uploads = self
            .probe_update
            .as_mut()
            .map(|probe_update| probe_update.frame_uploads(frame));
        let sky_upload = frame
            .sky
            .as_ref()
            .map(|sky| (self.sky_pass.uniform(), 0, bytemuck::bytes_of(sky)));
        let uploads = [
            (&*self.shared_buffers.camera, 0, bytemuck::bytes_of(&camera)),
            (
                &*self.shared_buffers.light,
                0,
                bytemuck::bytes_of(&frame.light),
            ),
        ]
        .into_iter()
        .chain(light_upload)
        .chain(bend_upload)
        .chain(instance_uploads)
        .chain(slot_count_upload)
        .chain(probe_uploads.into_iter().flatten())
        .chain(sky_upload)
        .chain(self.ray_scene.footprint_uploads());
        let uploaded_bytes = self
            .frame_staging
            .write(&self.device, &mut encoder, uploads);
        recorder.counters.uploaded_bytes += uploaded_bytes;
        recorder.counters.instance_slots_in_use = frame.instance_slot_count;
        // 0 bytes: the staging slot failed to map, as logged, and the
        // frame's writes never land.
        self.uploads_lost_this_frame = uploaded_bytes == 0;
        if self.uploads_lost_this_frame {
            self.lost_instance_writes |= !frame.instances.is_empty();
        } else {
            recorder.counters.instances_written += frame.instances.len() as u32;
            self.uploaded_instance_slot_count = frame.instance_slot_count;
        }
        self.frame_encoder = Some(encoder);
        recorder.stage("upload", started);
    }

    /// Draws `frame`, uploaded by `upload`, into `target`, a view in the
    /// format and size this Renderer renders to, timing its passes for
    /// `gpu_frame_stats`, which reads them back a few frames later, and
    /// submits it after the dynamic TLAS's build, if it has one, which the
    /// Ray scene records into a command buffer of its own; with BLAS
    /// updates, the Ray scene submits the frame's commands up to its bend
    /// pass and the updates before the build. Returns the frame's submission,
    /// or None when it did not start.
    pub fn render(
        &mut self,
        frame: &FrameData,
        target: &wgpu::TextureView,
        recorder: &mut FrameRecorder,
    ) -> Option<wgpu::SubmissionIndex> {
        let started = Instant::now();
        let mut encoder = self
            .frame_encoder
            .take()
            .unwrap_or_else(|| create_frame_encoder(&self.device));
        self.material_pool.refresh_bind_group(&self.device);

        let mut timestamps = self.gpu_stats.begin_frame(&mut encoder, recorder);
        // Bent Meshes take their shapes before any pass reads their vertices.
        let bent = self
            .bend_pass
            .record(&mut encoder, &frame.bends, &mut timestamps);
        let encoding = started.elapsed();
        // Their BLASes take them too, then the dynamic TLAS's build is
        // recorded, both timed apart from the frame's: `encode` resumes
        // after them.
        self.ray_scene.record_builds(
            &mut encoder,
            bent,
            &self.mesh_pool,
            &self.device,
            &self.queue,
            &mut timestamps,
            recorder,
        );
        let started = Instant::now() - encoding;
        let culling_bind_groups = [
            (&FRAME, &self.frame_bind_group),
            (&SCENE_GEOMETRY, &self.scene_geometry_bind_group),
        ];
        self.culling_pass.record(
            &mut encoder,
            &self.bound_targets.culling,
            &culling_bind_groups,
            frame,
            CullingPhase::One,
            &mut timestamps,
        );
        // After the first culling dispatch, so ADR 0019's gate, which spans
        // from it to the end of the lit pass, counts the lights' culling.
        self.froxel_pass.record(&mut encoder, &mut timestamps);
        let bind_groups = [
            (&FRAME, &self.frame_bind_group),
            (&MATERIALS, &self.material_pool.bind_group),
            (&SCENE_GEOMETRY, &self.scene_geometry_bind_group),
        ];
        self.main_pass.record_depth_pass(
            &mut encoder,
            &self.bound_targets.render_targets,
            &self.bound_targets.main,
            &bind_groups,
            CullingPhase::One,
            &mut timestamps,
        );
        self.depth_pyramid_pass.record(
            &mut encoder,
            &self.bound_targets.depth_pyramid,
            &mut timestamps,
        );
        self.culling_pass.record(
            &mut encoder,
            &self.bound_targets.culling,
            &culling_bind_groups,
            frame,
            CullingPhase::Two,
            &mut timestamps,
        );
        if self.shadow_rays {
            self.main_pass.record_depth_pass(
                &mut encoder,
                &self.bound_targets.render_targets,
                &self.bound_targets.main,
                &bind_groups,
                CullingPhase::Two,
                &mut timestamps,
            );
            self.shadow_mask_pass.record(
                &mut encoder,
                &self.bound_targets.shadow_mask,
                self.ray_scene.bind_group(),
                &mut timestamps,
            );
            if self.contact_term {
                if let Some(probe_update) = &self.probe_update
                    && self.near_ray_pass.is_some()
                {
                    encoder.clear_buffer(probe_update.counts(), 0, None);
                }
                self.contact_pass.record(
                    &mut encoder,
                    &self.bound_targets.contact,
                    |pass| {
                        if let Some(near_ray_pass) = &self.near_ray_pass
                            && let Some(target_groups) = &self.bound_targets.near_rays
                            && let Some(probe_update) = &self.probe_update
                        {
                            near_ray_pass.record(
                                pass,
                                target_groups,
                                self.ray_scene.bind_group(),
                                probe_update,
                            );
                        }
                    },
                    &mut timestamps,
                );
            }
        }
        // Here, not at the frame's start: rewriting the tables waits for the
        // frame before's lit pass and Probe update, which read them.
        if frame.sky.is_some() {
            self.sky_pass
                .record(&mut encoder, &mut timestamps, &self.shared_buffers);
        }
        self.main_pass.record_lit_pass(
            &mut encoder,
            &self.bound_targets.render_targets,
            &self.bound_targets.main,
            &bind_groups,
            frame.background,
            frame.sky.is_some(),
            self.probe_view.as_ref(),
            &mut timestamps,
        );
        recorder.counters.draw_calls +=
            u32::from(self.probe_view.is_some()) + u32::from(frame.sky.is_some());
        self.tonemapping_pass.record(
            &mut encoder,
            &self.bound_targets.tonemapping,
            target,
            &mut timestamps,
        );
        if let Some(probe_update) = &mut self.probe_update {
            if self.uploads_lost_this_frame {
                encoder.clear_buffer(probe_update.counts(), 0, None);
            } else {
                probe_update.record(
                    &mut encoder,
                    &self.ray_scene,
                    self.near_ray_pass.is_some(),
                    &mut timestamps,
                    recorder,
                );
            }
        }
        // Untimed, after the passes the frame's GPU time spans.
        if let Some(light_count_pass) = &self.light_count_pass
            && let Some(target_groups) = &self.bound_targets.light_count
        {
            light_count_pass.record(&mut encoder, target_groups);
        }
        if let Some(buffer_view_pass) = &self.buffer_view_pass
            && let Some(target_groups) = &self.bound_targets.buffer_view
        {
            buffer_view_pass.record(&mut encoder, target_groups, target);
            recorder.counters.draw_calls += 1;
        }
        // The depth pre-pass draws phase one's draw, and phase two's depth
        // pass or the lit pass phase two's into depth, then the lit pass both
        // phases', each with one indirect call, and each phase's again for
        // its Thin Primitives and small Instances; the tonemapping pass
        // draws one triangle.
        recorder.counters.draw_calls += 8;
        self.gpu_stats.end_frame(
            &mut encoder,
            self.culling_pass.frame_draw(),
            self.froxel_pass.light_counts(),
            self.shadow_mask_pass.shadow_mask_lights_overflowed(),
            self.probe_update.as_ref().map(ProbeUpdatePass::counts),
        );

        let command_buffer = encoder.finish();
        recorder.stage("encode", started);

        // Its own submit, timed on its own: the dynamic build's CPU cost is
        // its recording and its submit (ADR 0020).
        self.ray_scene.submit_build(&self.queue, recorder);

        #[cfg(test)]
        std::thread::sleep(self.pause_before_frame_submit);
        let started = Instant::now();
        let submission = self.queue.submit(std::iter::once(command_buffer));
        recorder.stage("submit", started);
        submission
    }

    /// One past the last frame whose submission completed, as far as the
    /// submissions and polls since have seen.
    #[cfg(test)]
    pub(crate) fn frames_completed(&self) -> u64 {
        self.gpu_stats.frames_completed()
    }

    /// How many frames it has rendered: one past the number of the last.
    pub(crate) fn frames_rendered(&self) -> u64 {
        self.gpu_stats.frames_recorded()
    }

    /// The GPU stats of earlier frames that the last `render` or
    /// `flush_gpu_frame_stats` read back, by frame number, counted from 0.
    pub fn gpu_frame_stats(&self) -> &[GpuFrameStats] {
        self.gpu_stats.read_back()
    }

    /// Waits until the GPU stats of every frame rendered are read back,
    /// for `gpu_frame_stats`: the end of a run.
    pub fn flush_gpu_frame_stats(&mut self) -> anyhow::Result<()> {
        self.gpu_stats.flush(&self.device, &self.queue)
    }

    /// The newest Frame data whose static changes rays trace next frame.
    pub fn traced_through(&self) -> u64 {
        self.ray_scene.traced_through()
    }

    /// Whether Instance writes were lost since the last call; if so, the
    /// next prepare must write every Instance again.
    pub fn take_lost_instance_writes(&mut self) -> bool {
        std::mem::take(&mut self.lost_instance_writes)
    }

    /// wgpu's allocator report total, a diagnostic only; Metal has none.
    pub fn allocator_report_bytes(&self) -> Option<u64> {
        self.device
            .generate_allocator_report()
            .map(|report| report.total_allocated_bytes)
    }

    /// Bytes of the buffers and textures this Renderer created, its Pools
    /// included, and of its acceleration structures, by kind in
    /// `GpuMemoryKind::ALL`'s order; the render target is the caller's. The
    /// GPU stats readback's buffers are left out, since they measure the
    /// frame rather than hold it.
    pub fn gpu_memory_bytes_by_kind(&self) -> [u64; GpuMemoryKind::COUNT] {
        self.memory.bytes_by_kind()
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use std::io::Write;

    use bevy_ecs::prelude::*;
    use bevy_ecs::system::RunSystemOnce;

    use super::*;
    use crate::assets::material::MaterialData;
    use crate::assets::pools::tests::{ADR_0017, load, logged, read_storage, triangle_about_x};
    use crate::assets::{MaterialHandle, MeshHandle, MeshUse};
    use crate::bench::grouped;
    use crate::camera::{Camera, ev100_for_exposure, projection_matrix};
    use crate::capture::{read_back, read_back_layer};
    use crate::components::{MeshRef, Transform};
    #[cfg(feature = "cook")]
    use crate::cooked::{AssetId, CookedCache, CookedMaterial, CookedTexture, level_bytes};
    use crate::cooked::{
        CookedLod, CookedMesh, CookedMeshlet, CookedPrimitive, CookedVertex, MESHLET_MAX_VERTICES,
    };
    use crate::environment::Environment;
    use crate::render::culling_pass::FrameDraw;
    use crate::render::depth_pyramid_pass::tests::{read_depth_samples, read_texture};
    use crate::render::froxel_pass::{
        FIRST_FROXEL_SLICE_DEPTH, FROXEL_COLUMNS, FROXEL_COUNT, FROXEL_LIGHT_CAPACITY, FROXEL_ROWS,
        FROXEL_SLICES, FROXEL_SLICES_PER_OCTAVE,
    };
    use crate::render::instance::{ANCHOR_CELL_SIZE, anchor_and_offset, padded_columns};
    use crate::render::interior_volumes::InteriorBox;
    use crate::render::light_grid::{LIGHT_GRID_CELL_LIGHTS, LIGHT_GRID_COUNTS};
    use crate::render::prepare::{InstanceWrite, MovingInstance};
    use crate::render::probe_update_pass::{PROBE_RAYS, PROBES_PER_FRAME, probe_ray_directions};
    use crate::render::probes::{
        CASCADE_SPACINGS_METRES, CascadePlace, DEPTH_MOMENTS_SIDE_TEXELS, IRRADIANCE_SIDE_TEXELS,
        PROBE_COUNT, PROBE_COUNTS, depth_moments_by_probe, irradiance_by_probe,
    };
    use crate::render::ray_scene::tests::trace_down;
    use crate::render::shadow_mask_pass::SHADOW_MASK_LIGHTS;
    use crate::render::sky_pass::tests::table_texels;
    use crate::render::sky_pass::{PLANET_RADIUS_KM, SKY_VIEW_SIZE, TOP_OF_ATMOSPHERE_ILLUMINANCE};
    use crate::render::{DYNAMIC_TLAS_CAPACITY, FramePreparer, NO_MATERIAL, NO_MESH};
    use crate::scenes::ReferenceScene;
    use crate::streaming::chunks::ChunkPlacement;
    use crate::streaming::{LoadedChunk, ResidentFarProxies};
    use crate::time::FixedTime;
    use crate::transform::propagate_world_transforms;

    const TARGET_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
    const SIZE: u32 = 16;
    /// Emissive red, green and blue exposed to 1, as GT7 shows them:
    /// Polyphony's sample implementation gives 0.948 red, 0.875 green with
    /// 0.027 red, and 0.855 blue, which sRGB encodes as 249.1, 240.5 with
    /// 46.1, and 238.0. The dither moves each channel by up to a step.
    const RED: [u8; 4] = [249, 0, 0, 255];
    const GREEN: [u8; 4] = [46, 240, 0, 255];
    const BLUE: [u8; 4] = [0, 0, 238, 255];

    /// Whether `pixel` shows `colour`, each channel within the dither's step.
    fn shows(pixel: [u8; 4], colour: [u8; 4]) -> bool {
        pixel
            .iter()
            .zip(colour)
            .all(|(&channel, expected)| channel.abs_diff(expected) <= 1)
    }

    #[test]
    fn the_checked_in_budgets_give_these_render_capacities() {
        let capacities = RenderCapacities::checked_in();
        assert_eq!(
            capacities,
            RenderCapacities {
                instances: 488_448,
                lights: 4893,
                static_tlas_instances: 264_720,
                load_bytes_per_frame: 26_508_977,
            }
        );
        let slot_bytes = INSTANCE_SCAN_BLOCK_BYTES as f64 / f64::from(SCAN_BLOCK_SIZE);
        let slot_quote = format!("at {} bytes a slot", grouped(slot_bytes, 1));
        let slots_quote = format!(
            " {} slots at the checked-in Budgets",
            grouped(f64::from(capacities.instances), 0)
        );
        let adr_0003 = include_str!("../../docs/adr/0003-persistent-scene-transform-buffer.md");
        for quote in [&slot_quote, &slots_quote] {
            assert!(adr_0003.contains(quote), "ADR 0003 lacks `{quote}`");
        }
        assert!(
            ADR_0017.contains(&slot_quote),
            "ADR 0017 lacks `{slot_quote}`"
        );
    }

    /// At the checked-in Budgets, what the Renderer creates of the geometry
    /// Arenas, the acceleration structures and the scene and pass buffers
    /// fits their Budgets, its TLASes at no more than
    /// `TLAS_BYTES_PER_INSTANCE` an entry; and its frame staging's slots at
    /// their largest, with the load staging's slots, fit the staging Budget.
    #[test]
    fn what_the_renderer_creates_fits_the_checked_in_budgets() {
        let Some(context) = gpu_context() else {
            return;
        };
        let mut renderer = Renderer::new(
            &context,
            TARGET_FORMAT,
            SIZE,
            SIZE,
            RenderSwitches::default(),
        );
        renderer.grow_frame_staging_to_largest();
        renderer.keep_load_staging_slots();
        let budgets = Budgets::checked_in().gpu_memory_bytes_by_kind;
        let created = renderer.gpu_memory_bytes_by_kind();
        for kind in [
            GpuMemoryKind::GeometryArenas,
            GpuMemoryKind::AccelerationStructures,
            GpuMemoryKind::SceneAndPassBuffers,
        ] {
            let bytes = created[kind as usize];
            assert!(bytes <= budgets.of(kind), "{}: {bytes}", kind.name());
        }
        let capacities = renderer.capacities();
        let tlas_entries = 2 * capacities.static_tlas_instances + DYNAMIC_TLAS_CAPACITY;
        let size_query_inputs = 3 * 64;
        assert!(
            created[GpuMemoryKind::AccelerationStructures as usize]
                <= u64::from(tlas_entries) * TLAS_BYTES_PER_INSTANCE + size_query_inputs
        );
        let frames = FRAMES_IN_FLIGHT as u64 + 1;
        let staging = created[GpuMemoryKind::Staging as usize];
        assert!(staging <= budgets.staging, "{staging}");
        assert!(
            staging > frames * renderer.frame_staging.max_slot_size,
            "{staging}"
        );
    }

    #[test]
    fn renders_hand_built_frame_data_without_a_world() {
        let Some(context) = gpu_context() else {
            return;
        };
        let mut renderer = Renderer::new(
            &context,
            TARGET_FORMAT,
            SIZE,
            SIZE,
            RenderSwitches {
                probes: false,
                ..RenderSwitches::default()
            },
        );
        let frame = triangle_frame(&mut renderer);
        let (image, recorder, _) = render_frame(&context, &mut renderer, &frame, SIZE, SIZE);

        assert_eq!(recorder.counters.draw_calls, 8);
        assert!(shows(image.get_pixel(SIZE / 2, SIZE / 2).0, RED));
        // The Frame data's background, exposed (0.1, 0.2, 0.3), as GT7 shows
        // it in tests/capture.rs.
        let corner = image.get_pixel(0, 0).0;
        assert!(shows(corner, [88, 123, 149, 255]), "corner {corner:?}");
    }

    #[test]
    fn a_resized_renderer_draws_as_one_created_at_its_new_size() {
        let Some(context) = gpu_context() else {
            return;
        };
        // Wider than tall, so swapped sides would show.
        let (width, height) = (24, 20);
        let mut resized = Renderer::new(
            &context,
            TARGET_FORMAT,
            SIZE,
            SIZE,
            RenderSwitches::default(),
        );
        let frame = triangle_frame(&mut resized);
        // A frame at the first size before the resize, as a window draws.
        render_frame(&context, &mut resized, &frame, SIZE, SIZE);
        resized.resize(width, height);
        let (resized_image, ..) = render_frame(&context, &mut resized, &frame, width, height);

        let mut created = Renderer::new(
            &context,
            TARGET_FORMAT,
            width,
            height,
            RenderSwitches::default(),
        );
        let frame = triangle_frame(&mut created);
        let (created_image, ..) = render_frame(&context, &mut created, &frame, width, height);

        assert_eq!(resized.aspect_ratio(), 1.2);
        assert!(shows(resized_image.get_pixel(width / 2, height / 2).0, RED));
        assert!(
            resized_image == created_image,
            "the resized Renderer drew another image than one created at its size"
        );
    }

    /// A white quad over the left half of the view under three point lights
    /// that reach it, so its lit pixels list point lights, once with the
    /// `count_point_lights` Render switch on and once with shadow rays off.
    /// After a frame at another size and a resize, a Renderer's next frame
    /// is the image and the GPU counts of the second frame of one created at
    /// the new size, whose first frame left it the same Instance visible.
    #[test]
    fn a_resized_renderer_counts_lights_and_draws_without_shadow_rays_as_one_created_at_its_size() {
        let Some(context) = gpu_context() else {
            return;
        };
        let (width, height) = (24, 20);
        let view_proj = projection_matrix(1.0) * Camera::new().view_matrix();
        let lit_frame = |renderer: &mut Renderer| {
            let white = renderer
                .material_pool
                .insert(
                    &mut renderer.load_staging,
                    MaterialData {
                        base_color: [1.0; 4],
                        metallic_roughness: [0.0, 1.0, 0.0, 0.0],
                        emissive: [0.0, 0.0, 0.0, 1.0],
                        layers: [MaterialPool::DEFAULT_LAYER; 4],
                        extra: [MaterialPool::DEFAULT_LAYER, 0, 0, 0],
                    },
                )
                .expect("a Material fits");
            let quad = load_quad(renderer);
            let left_half = InstanceData {
                rotation_scale: padded_columns(glam::Mat3::from_diagonal(glam::vec3(
                    3.0, 4.0, 1.0,
                ))),
                offset: [-1.5, 0.0, -1.8],
                ..instance(quad, white.index(), [0.0, 0.0])
            };
            let lights = [[-0.3, 0.0, -0.8], [0.3, 0.0, -0.8], [0.0, 0.3, -0.8]];
            FrameData {
                camera: CameraUniform {
                    view_proj: view_proj.to_cols_array_2d(),
                    exposure: 1.0,
                    ..CameraUniform::default()
                },
                light: LightUniform {
                    point_light_count: lights.len() as u32,
                    ..LightUniform::default()
                },
                lights: lights
                    .map(|offset| LightData {
                        range: 10.0,
                        offset,
                        intensity: [0.3; 3],
                        ..LightData::default()
                    })
                    .to_vec(),
                ..frame_of(vec![left_half])
            }
        };
        let counts = |gpu: GpuFrameStats| {
            [
                gpu.instances_drawn,
                gpu.triangles_drawn,
                gpu.phase_two_triangles_drawn,
                gpu.instances_overflowed,
                gpu.froxel_lights_overflowed,
                gpu.shadow_mask_lights_overflowed,
                gpu.lit_pixels,
                gpu.listed_point_lights,
                gpu.reaching_point_lights,
            ]
        };
        let counting = RenderSwitches {
            count_point_lights: true,
            ..RenderSwitches::default()
        };
        let unshadowed = RenderSwitches {
            shadow_rays: false,
            ..RenderSwitches::default()
        };
        for switches in [counting, unshadowed] {
            let mut resized = Renderer::new(&context, TARGET_FORMAT, SIZE, SIZE, switches);
            let frame = lit_frame(&mut resized);
            render_frame(&context, &mut resized, &frame, SIZE, SIZE);
            resized.resize(width, height);
            let (resized_image, _, resized_gpu) =
                render_frame(&context, &mut resized, &frame, width, height);

            let mut created = Renderer::new(&context, TARGET_FORMAT, width, height, switches);
            let frame = lit_frame(&mut created);
            render_frame(&context, &mut created, &frame, width, height);
            let (created_image, _, created_gpu) =
                render_frame(&context, &mut created, &frame, width, height);

            let covered = u32::from(switches.count_point_lights) * width / 2 * height;
            let counted = [resized_gpu.lit_pixels, resized_gpu.listed_point_lights];
            assert_eq!(counted, [covered, 3 * covered], "{switches:?}");
            assert_eq!(counts(resized_gpu), counts(created_gpu), "{switches:?}");
            assert!(
                resized_image == created_image,
                "{switches:?}: the resized Renderer drew another image than one created at its size"
            );
        }
    }

    /// Two squares of a Texture whose mip 0 and Resident tail are distinct
    /// colours, each 32 pixels wide over 16 and 128 of its mip 0's 512
    /// texels, so sampled magnified at mip 0 and at mip 2, clear of the
    /// mips around them. With the residency switch the Texture holds back
    /// its finer mips and both show its tail, never mip 0 nor Layer 0's
    /// white. Without it the Texture moves to its whole chain's class, mip 0
    /// written beside the tail copied from the tail's class, and the frame
    /// counts the copy in `uploaded_bytes`.
    #[cfg(feature = "cook")]
    #[test]
    fn a_texture_held_to_its_resident_tail_samples_the_tail_and_a_moved_one_every_mip() {
        let Some(context) = gpu_context() else {
            return;
        };
        let directory =
            std::env::temp_dir().join(format!("praxis-resident-tail-{}", std::process::id()));
        let cache = mip_coloured_cache(&directory);
        let size = 64;
        let render = |residency| {
            let switches = RenderSwitches {
                residency,
                probes: false,
                ..RenderSwitches::default()
            };
            let mut renderer = Renderer::new(&context, TARGET_FORMAT, size, size, switches);
            let material = renderer
                .material_pool
                .load(
                    &renderer.device,
                    &mut renderer.load_staging,
                    &cache,
                    MIP_COLOURED_MATERIAL,
                )
                .expect("the Material loads");
            let magnified = load_uv_square(&mut renderer, 16.0 / 512.0);
            let minified = load_uv_square(&mut renderer, 128.0 / 512.0);
            let frame = frame_of(vec![
                instance(magnified, material.index(), [-0.5, 0.0]),
                instance(minified, material.index(), [0.5, 0.0]),
            ]);
            let (image, recorder, _) = render_frame(&context, &mut renderer, &frame, size, size);
            let pixels = [16, 48].map(|x| image.get_pixel(x, size / 2).0);
            (pixels, recorder.counters.uploaded_bytes)
        };
        let (held, held_bytes) = render(true);
        let (moved, moved_bytes) = render(false);
        std::fs::remove_dir_all(&directory).ok();

        assert!(
            held.iter().all(|&pixel| shows(pixel, GREEN)),
            "held to its tail: {held:?}"
        );
        assert!(shows(moved[0], RED), "moved, mip 0: {:?}", moved[0]);
        assert!(shows(moved[1], GREEN), "moved, mip 2: {:?}", moved[1]);
        // The 144-byte camera and 32-byte light uniforms, two 128-byte
        // Instances and the 4-byte Instance slot count; moved, also the
        // tail's 16-byte blocks: 64², 32², … 2² of them, then 1 at each of
        // the last three mips.
        let frame_bytes = 144 + 32 + 2 * 128 + 4;
        let tail_bytes = 16 * (4096 + 1024 + 256 + 64 + 16 + 4 + 3);
        assert_eq!(held_bytes, frame_bytes);
        assert_eq!(moved_bytes, frame_bytes + tail_bytes);
    }

    /// Two Instances of a Mesh whose Primitives name a red and a green
    /// Material, the upper one drawn with them, the lower one overriding them
    /// with blue: the Mesh pool's tables give each Primitive's Meshlets its
    /// Material ID, unless its Instance overrides it.
    #[test]
    fn each_primitive_draws_with_its_own_material_unless_its_instance_overrides_it() {
        let Some(context) = gpu_context() else {
            return;
        };
        let mut renderer = Renderer::new(
            &context,
            TARGET_FORMAT,
            SIZE,
            SIZE,
            RenderSwitches {
                probes: false,
                ..RenderSwitches::default()
            },
        );
        let [red, green, blue] = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]]
            .map(|emissive| emissive_material(&mut renderer, emissive));
        let mesh = load_triangles(
            &mut renderer,
            &[[-0.5, 0.0], [0.5, 0.0]],
            &[Some(red), Some(green)],
        );
        let frame = frame_of(vec![
            instance(mesh, NO_MATERIAL, [0.0, 0.5]),
            instance(mesh, blue.index(), [0.0, -0.5]),
        ]);
        let (image, recorder, _) = render_frame(&context, &mut renderer, &frame, SIZE, SIZE);

        assert_eq!(recorder.counters.draw_calls, 8);
        let quarters = [(4, 4), (12, 4), (4, 12), (12, 12)].map(|(x, y)| image.get_pixel(x, y).0);
        let expected = [RED, GREEN, BLUE, BLUE];
        assert!(
            quarters
                .iter()
                .zip(expected)
                .all(|(&pixel, colour)| shows(pixel, colour)),
            "{quarters:?}"
        );
    }

    /// Twice the Instances of a two-triangle Mesh draw twice the Instances
    /// and triangles, read back from the GPU, in the same draw calls: two in
    /// the depth pre-pass, two in phase two's depth pass, three in the lit
    /// pass and one in the tonemapping pass.
    #[test]
    fn doubling_the_instances_doubles_instances_and_triangles_drawn_not_draw_calls() {
        let Some(context) = gpu_context() else {
            return;
        };
        let switches = RenderSwitches {
            probes: false,
            ..RenderSwitches::default()
        };
        let mut renderer = Renderer::new(&context, TARGET_FORMAT, SIZE, SIZE, switches);
        let red = emissive_material(&mut renderer, [1.0, 0.0, 0.0]);
        let mesh = load_triangles(&mut renderer, &[[-0.5, 0.0], [0.5, 0.0]], &[Some(red); 2]);
        let mut drawn = |instances: u32| {
            let frame = frame_of(vec![
                instance(mesh, NO_MATERIAL, [0.0, 0.0]);
                instances as usize
            ]);
            let (_, recorder, gpu) = render_frame(&context, &mut renderer, &frame, SIZE, SIZE);
            (
                gpu.instances_drawn,
                gpu.triangles_drawn,
                recorder.counters.draw_calls,
            )
        };

        assert_eq!(drawn(3), (3, 6, 8));
        assert_eq!(drawn(6), (6, 12, 8));
    }

    /// Instances past a block of the culling pass's scans, and past a row of
    /// its dispatches, where the draw holds the indices of all but the last.
    /// None culled, each draws from its own offsets until the draw is full,
    /// then none do, with a warning, and the last is counted as overflowed.
    /// Culled, the off-screen ones leave room for the last two, so none
    /// overflows and nothing warns, though the Instances in use would not
    /// fit.
    #[test]
    fn a_frame_past_the_draws_capacity_draws_what_fits_and_warns_only_of_drawn_overflow() {
        let Some(context) = gpu_context() else {
            return;
        };
        const INSTANCES: u32 = 70_000;
        let capacity = DrawCapacity {
            meshlet_records: INSTANCES,
            packed_indices: 3 * (INSTANCES - 1),
        };
        for switches in [
            RenderSwitches {
                culling: false,
                ..RenderSwitches::default()
            },
            RenderSwitches::default(),
        ] {
            let mut renderer = Renderer::with_draw_capacity(
                &context,
                TARGET_FORMAT,
                SIZE,
                SIZE,
                switches,
                capacity,
            );
            let red = emissive_material(&mut renderer, [1.0, 0.0, 0.0]);
            let mesh = load_triangles(&mut renderer, &[[0.0, 0.0]], &[Some(red)]);
            // Every Instance but the last two is outside the target; those
            // two are drawn above and below its centre.
            let instances = (0..INSTANCES)
                .map(|slot| {
                    let offset = match INSTANCES - slot {
                        2 => [0.0, 0.5],
                        1 => [0.0, -0.5],
                        _ => [5.0, 5.0],
                    };
                    instance(mesh, NO_MATERIAL, offset)
                })
                .collect();
            let frame = frame_of(instances);
            let ((image, _, gpu), log) =
                logged(|| render_frame(&context, &mut renderer, &frame, SIZE, SIZE));

            let culled = switches.culling;
            assert!(shows(image.get_pixel(SIZE / 2, 4).0, RED));
            assert_eq!(shows(image.get_pixel(SIZE / 2, 12).0, RED), culled);
            assert_eq!(log.contains("The frame's draw is full"), !culled, "{log}");
            let drawn = (
                gpu.instances_drawn,
                gpu.triangles_drawn,
                gpu.instances_overflowed,
            );
            let expected = if culled {
                (2, 2, 0)
            } else {
                (INSTANCES - 1, INSTANCES - 1, 1)
            };
            assert_eq!(drawn, expected, "{switches:?}");
        }
    }

    /// Quads seen from the origin: a near one over the upper left quarter of
    /// the view, one wholly behind it, one partly behind it, one turned to
    /// reach through it, and one apart. Phase two draws all five in the first
    /// frame, against an empty pyramid; from the third, it culls the hidden
    /// one, which Frame stats count out, and draws the one partly behind and
    /// the one whose nearest corner is in front; when the near one moves
    /// behind the camera, phase two draws the hidden one again in that frame.
    /// Every frame draws the image culling off draws. The Renderer is created
    /// at another size and resized first, so a pyramid, or a culling bind
    /// group, left at the old size would cull wrongly.
    #[test]
    fn an_instance_hidden_behind_a_nearer_one_is_culled_by_phase_two_until_it_reappears() {
        let Some(context) = gpu_context() else {
            return;
        };
        let camera = CameraUniform {
            view_proj: (projection_matrix(1.0) * Camera::new().view_matrix()).to_cols_array_2d(),
            exposure: 1.0,
            ..CameraUniform::default()
        };
        // Each frame's image and Instances drawn.
        let frames = |switches| {
            let mut renderer = Renderer::new(&context, TARGET_FORMAT, 24, 24, switches);
            renderer.resize(SIZE, SIZE);
            let [red, green, blue] = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]]
                .map(|emissive| emissive_material(&mut renderer, emissive));
            let quad = load_quad(&mut renderer);
            // A quad of `size` metres turned `turn` radians about +Y, centred
            // at `centre`.
            let placed = |material: MaterialHandle, centre: [f32; 3], size: f32, turn: f32| {
                let rotation_scale = glam::Mat3::from_rotation_y(turn)
                    * glam::Mat3::from_diagonal(glam::vec3(size, size, 1.0));
                InstanceData {
                    rotation_scale: padded_columns(rotation_scale),
                    offset: centre,
                    ..instance(quad, material.index(), [0.0, 0.0])
                }
            };
            let hidden = placed(green, [-1.0, 1.0, -6.0], 0.8, 0.0);
            let partly_hidden = placed(blue, [0.0, 1.0, -6.0], 0.5, 0.0);
            // Its left edge 0.22 m in front of the near quad, its right edge
            // as far behind it.
            let through = placed(blue, [-0.93, 0.6, -3.0], 0.5, std::f32::consts::FRAC_PI_3);
            let apart = placed(red, [1.2, -0.6, -6.0], 0.5, 0.0);
            [-3.0, -3.0, -3.0, 5.0].map(|near_z| {
                let near = placed(red, [-1.0, 1.0, near_z], 2.0, 0.0);
                let frame = FrameData {
                    camera,
                    ..frame_of(vec![near, hidden, partly_hidden, through, apart])
                };
                let (image, _, gpu) = render_frame(&context, &mut renderer, &frame, SIZE, SIZE);
                (image, gpu.instances_drawn)
            })
        };
        let culled = frames(RenderSwitches::default());
        let unculled = frames(RenderSwitches {
            culling: false,
            ..RenderSwitches::default()
        });

        let drawn = |frames: &[(image::RgbaImage, u32); 4]| frames.clone().map(|(_, drawn)| drawn);
        // The near one is behind the camera in the last frame.
        assert_eq!(drawn(&culled), [5, 5, 4, 4]);
        assert_eq!(drawn(&unculled), [5, 5, 5, 5]);
        // A pixel the hidden quad covers: the near quad's red, then its green.
        assert!(shows(culled[2].0.get_pixel(4, 4).0, RED));
        assert!(shows(culled[3].0.get_pixel(4, 4).0, GREEN));
        for (frame, (culled, unculled)) in culled.iter().zip(&unculled).enumerate() {
            assert!(
                culled.0 == unculled.0,
                "frame {frame} differs with culling off"
            );
        }
    }

    /// Two Instances, the lower one out of view, then moved into it: in the
    /// frame it enters, phase one draws the upper one, visible the frame
    /// before, and phase two the lower one, into depth before the lit pass
    /// shades both, which draws the image culling off draws; in the next
    /// frame, phase one draws both and phase two none.
    #[test]
    fn an_instance_entering_the_view_is_drawn_by_phase_two_in_the_frame_it_enters() {
        let Some(context) = gpu_context() else {
            return;
        };
        // Each frame's image, and its draw's index count and phase two's
        // first index and count.
        let frames = |switches| {
            let mut renderer = Renderer::new(&context, TARGET_FORMAT, SIZE, SIZE, switches);
            let red = emissive_material(&mut renderer, [1.0, 0.0, 0.0]);
            let mesh = load_triangles(&mut renderer, &[[0.0, 0.0]], &[Some(red)]);
            let upper = instance(mesh, NO_MATERIAL, [0.0, 0.5]);
            [[5.0, -0.5], [0.0, -0.5], [0.0, -0.5]].map(|lower| {
                let frame = frame_of(vec![upper, instance(mesh, NO_MATERIAL, lower)]);
                let (image, ..) = render_frame(&context, &mut renderer, &frame, SIZE, SIZE);
                let [draw] =
                    read_storage::<FrameDraw>(&context, renderer.culling_pass.frame_draw(), 1)[..]
                else {
                    unreachable!("one frame's draw");
                };
                let phase_two = draw.phase_two_draw;
                (
                    image,
                    draw.draw.index_count,
                    phase_two.first_index,
                    phase_two.index_count,
                )
            })
        };
        let culled = frames(RenderSwitches::default());
        let unculled = frames(RenderSwitches {
            culling: false,
            ..RenderSwitches::default()
        });

        let [
            (_, out_of_view, ..),
            (entering, both, entering_first, entering_count),
            (_, _, _, after),
        ] = &culled;
        assert_eq!((*out_of_view, *both), (3, 6));
        assert_eq!((*entering_first, *entering_count, *after), (3, 3, 0));
        assert!(shows(entering.get_pixel(SIZE / 2, 12).0, RED));
        for (frame, (culled, unculled)) in culled.iter().zip(&unculled).enumerate() {
            assert!(
                culled.0 == unculled.0,
                "frame {frame} differs with culling off"
            );
        }
    }

    /// What stands between the light and the floor in
    /// `shadows_fall_from_both_tlas_and_shadow_rays_off_draw_none`.
    #[derive(Clone, Copy)]
    enum Occluder {
        Absent,
        Static,
        Moving,
        /// Its slot freed after it moved, so it is listed no more.
        Freed,
    }

    /// A white floor ahead of the camera, under a directional light shining
    /// the way the camera looks, and a square behind the camera, out of
    /// view, that hides the light from the floor's middle: its shadow rays
    /// darken the middle and leave the corners as the frame without the
    /// square draws them, and with shadow rays off, the frame draws that
    /// unshadowed image. The square shadows alike as a Moving Instance,
    /// from the dynamic TLAS, until the frame that frees it.
    #[test]
    fn shadows_fall_from_both_tlas_and_shadow_rays_off_draw_none() {
        let Some(context) = gpu_context() else {
            return;
        };
        let camera = CameraUniform {
            view_proj: (projection_matrix(1.0) * Camera::new().view_matrix()).to_cols_array_2d(),
            exposure: 1.0,
            ..CameraUniform::default()
        };
        let light = LightUniform {
            ambient_illuminance: [0.1, 0.1, 0.1, 0.0],
            directional_light_count: 1,
            ..LightUniform::default()
        };
        // Shining the way the camera looks: a directional light's offset
        // holds the direction it shines along.
        let sun = LightData {
            offset: [0.0, 0.0, -1.0],
            intensity: [1.0; 3],
            ..LightData::default()
        };
        // One image per frame, each frame's occluder as given, rendered in
        // turn by one Renderer. After the first, which anchors the static
        // TLAS, the camera's position is given from the next Anchor cell
        // over: the same position, so the same image, as long as both TLAS
        // trace in one frame.
        let images = |switches, occluders: &[Occluder]| {
            let switches = RenderSwitches {
                wait_for_static_tlas: true,
                // The term goes with shadow rays, so an image with rays on
                // would carry it and one with rays off would not.
                contact_term: false,
                ..switches
            };
            let mut renderer = Renderer::new(&context, TARGET_FORMAT, SIZE, SIZE, switches);
            let white = renderer
                .material_pool
                .insert(
                    &mut renderer.load_staging,
                    MaterialData {
                        base_color: [1.0; 4],
                        metallic_roughness: [0.0, 1.0, 0.0, 0.0],
                        emissive: [0.0, 0.0, 0.0, 1.0],
                        layers: [MaterialPool::DEFAULT_LAYER; 4],
                        extra: [MaterialPool::DEFAULT_LAYER, 0, 0, 0],
                    },
                )
                .expect("a Material fits");
            let quad = load_quad(&mut renderer);
            // A square of `size` metres facing the camera at `distance` ahead
            // of it, which is behind it when negative.
            let square = |size: f32, distance: f32| InstanceData {
                rotation_scale: padded_columns(glam::Mat3::from_diagonal(glam::vec3(
                    size, size, 1.0,
                ))),
                offset: [0.0, 0.0, -distance],
                ..instance(quad, white.index(), [0.0, 0.0])
            };
            // The floor fills the view, 1.66 m across at 2 m; the square's
            // shadow covers its middle metre.
            let floor = square(4.0, 2.0);
            let occluder = square(1.0, -1.0);
            let freed = InstanceData {
                mesh: NO_MESH,
                ..bytemuck::Zeroable::zeroed()
            };
            occluders
                .iter()
                .enumerate()
                .map(|(index, &occluder_state)| {
                    let mut frame = match occluder_state {
                        Occluder::Absent => frame_of(vec![floor]),
                        Occluder::Static => frame_of(vec![floor, occluder]),
                        Occluder::Moving => FrameData {
                            instance_writes: [(0, false), (1, true)]
                                .map(|(slot, moving)| InstanceWrite {
                                    first_slot: slot as u32,
                                    instances: slot..slot + 1,
                                    moving,
                                })
                                .into(),
                            moving_instances: vec![MovingInstance {
                                slot: 1,
                                instance: 1,
                            }],
                            ..frame_of(vec![floor, occluder])
                        },
                        Occluder::Freed => frame_of(vec![floor, freed]),
                    };
                    (frame.camera, frame.light, frame.lights) = (camera, light, vec![sun]);
                    if index > 0 {
                        frame.camera.anchor = [1, 0, 0];
                        frame.camera.offset = [-(ANCHOR_CELL_SIZE as f32), 0.0, 0.0];
                    }
                    render_traced_frame(&context, &mut renderer, &mut frame, SIZE, SIZE).0
                })
                .collect::<Vec<_>>()
        };
        let image = |switches, occluder| images(switches, &[occluder]).remove(0);
        let shadowed = image(RenderSwitches::default(), Occluder::Static);
        let unshadowed = image(RenderSwitches::default(), Occluder::Absent);
        let untraced = image(
            RenderSwitches {
                shadow_rays: false,
                ..RenderSwitches::default()
            },
            Occluder::Static,
        );

        // The shadowed middle sees the ambient term alone, about a quarter as
        // bright once tonemapped: far more than the dither's step darker.
        let middle = |image: &image::RgbaImage| image.get_pixel(SIZE / 2, SIZE / 2).0;
        assert!(
            middle(&shadowed)[0].saturating_add(32) < middle(&unshadowed)[0],
            "{:?} not darker than {:?}",
            middle(&shadowed),
            middle(&unshadowed)
        );
        assert_eq!(shadowed.get_pixel(0, 0), unshadowed.get_pixel(0, 0));
        assert!(
            untraced == unshadowed,
            "with shadow rays off, the frame drew another image than the unshadowed one"
        );
        let moved = images(
            RenderSwitches::default(),
            &[Occluder::Moving, Occluder::Moving, Occluder::Freed],
        );
        assert!(
            moved[0] == shadowed,
            "a Moving Instance shadowed otherwise than a static one"
        );
        assert!(
            moved[1] == shadowed,
            "the dynamic TLAS left the static TLAS's frame as the camera's Anchor changed"
        );
        assert!(
            moved[2] == unshadowed,
            "a freed Moving Instance still shadows"
        );
    }

    /// A white floor ahead of the camera, under a directional light shining
    /// the way the camera looks, and a square 0.1 m in front of the floor,
    /// turned away from the camera, so the main pass culls it while shadow
    /// rays meet it. Both stand at the origin and again 160 Anchor cells
    /// (10,240 m) along +X. Seen from the origin, then from 10,240 m with
    /// nothing written, the floor's middle is shadowed alike: the static
    /// TLAS re-anchors at the camera, where a shadow ray's offset from the
    /// first Anchor, 156 mm, would have started it past the square.
    #[test]
    fn an_occluder_nearer_than_the_first_anchors_ray_offset_shadows_ten_km_away() {
        let Some(context) = gpu_context() else {
            return;
        };
        const FAR_ANCHOR: [i32; 3] = [160, 0, 0];
        let images = |switches| {
            let switches = RenderSwitches {
                wait_for_static_tlas: true,
                ..switches
            };
            let mut renderer = Renderer::new(&context, TARGET_FORMAT, SIZE, SIZE, switches);
            let white = renderer
                .material_pool
                .insert(
                    &mut renderer.load_staging,
                    MaterialData {
                        base_color: [1.0; 4],
                        metallic_roughness: [0.0, 1.0, 0.0, 0.0],
                        emissive: [0.0, 0.0, 0.0, 1.0],
                        layers: [MaterialPool::DEFAULT_LAYER; 4],
                        extra: [MaterialPool::DEFAULT_LAYER, 0, 0, 0],
                    },
                )
                .expect("a Material fits");
            let quad = load_quad(&mut renderer);
            let square = |anchor, size: f32, facing: f32, distance: f32| InstanceData {
                rotation_scale: padded_columns(glam::Mat3::from_diagonal(glam::vec3(
                    facing * size,
                    size,
                    facing,
                ))),
                anchor,
                offset: [0.0, 0.0, -distance],
                ..instance(quad, white.index(), [0.0, 0.0])
            };
            let instances = [[0; 3], FAR_ANCHOR]
                .into_iter()
                .flat_map(|anchor| {
                    [
                        square(anchor, 4.0, 1.0, 2.0),
                        square(anchor, 1.0, -1.0, 1.9),
                    ]
                })
                .collect();
            let mut frame = frame_of(instances);
            frame.camera = CameraUniform {
                view_proj: (projection_matrix(1.0) * Camera::new().view_matrix())
                    .to_cols_array_2d(),
                exposure: 1.0,
                ..CameraUniform::default()
            };
            frame.light = LightUniform {
                ambient_illuminance: [0.1, 0.1, 0.1, 0.0],
                directional_light_count: 1,
                ..LightUniform::default()
            };
            frame.lights = vec![LightData {
                offset: [0.0, 0.0, -1.0],
                intensity: [1.0; 3],
                ..LightData::default()
            }];
            let near = render_traced_frame(&context, &mut renderer, &mut frame, SIZE, SIZE).0;
            frame.instance_writes.clear();
            frame.camera.anchor = FAR_ANCHOR;
            let far = render_traced_frame(&context, &mut renderer, &mut frame, SIZE, SIZE).0;
            assert_eq!(renderer.ray_scene.anchor(), FAR_ANCHOR);
            (near, far)
        };
        let (near, far) = images(RenderSwitches::default());
        let (untraced, _) = images(RenderSwitches {
            shadow_rays: false,
            ..RenderSwitches::default()
        });

        let middle = |image: &image::RgbaImage| image.get_pixel(SIZE / 2, SIZE / 2).0;
        assert!(
            middle(&near)[0].saturating_add(32) < middle(&untraced)[0],
            "{:?} not darker than {:?}",
            middle(&near),
            middle(&untraced)
        );
        assert!(far == near, "10,240 m away, the floor is lit otherwise");
    }

    /// A white floor ahead of the camera, lit by a point light 1 m behind
    /// the camera, and a square 0.2 m across behind the camera, out of view:
    /// between the light and the floor, it darkens the floor's middle; beyond
    /// the light, which ends each shadow ray, the frame is the one without it.
    #[test]
    fn a_point_lights_shadow_ray_ends_at_the_light() {
        let Some(context) = gpu_context() else {
            return;
        };
        let camera = CameraUniform {
            view_proj: (projection_matrix(1.0) * Camera::new().view_matrix()).to_cols_array_2d(),
            exposure: 1.0,
            ..CameraUniform::default()
        };
        let light = LightUniform {
            ambient_illuminance: [0.1, 0.1, 0.1, 0.0],
            point_light_count: 1,
            ..LightUniform::default()
        };
        // 3 m from the floor's middle, which it gives about 1 lux.
        let point = LightData {
            range: 10.0,
            offset: [0.0, 0.0, 1.0],
            intensity: [9.0; 3],
            ..LightData::default()
        };
        // The frame with the square, if any, this far behind the camera.
        let image = |behind: Option<f32>| {
            let mut renderer = Renderer::new(
                &context,
                TARGET_FORMAT,
                SIZE,
                SIZE,
                RenderSwitches {
                    wait_for_static_tlas: true,
                    ..RenderSwitches::default()
                },
            );
            let white = renderer
                .material_pool
                .insert(
                    &mut renderer.load_staging,
                    MaterialData {
                        base_color: [1.0; 4],
                        metallic_roughness: [0.0, 1.0, 0.0, 0.0],
                        emissive: [0.0, 0.0, 0.0, 1.0],
                        layers: [MaterialPool::DEFAULT_LAYER; 4],
                        extra: [MaterialPool::DEFAULT_LAYER, 0, 0, 0],
                    },
                )
                .expect("a Material fits");
            let quad = load_quad(&mut renderer);
            // A square of `size` metres facing +Z at `distance` ahead of the
            // camera, which looks down -Z, or behind it when negative.
            let square = |size: f32, distance: f32| InstanceData {
                rotation_scale: padded_columns(glam::Mat3::from_diagonal(glam::vec3(
                    size, size, 1.0,
                ))),
                offset: [0.0, 0.0, -distance],
                ..instance(quad, white.index(), [0.0, 0.0])
            };
            let mut instances = vec![square(4.0, 2.0)];
            instances.extend(behind.map(|distance| square(0.2, -distance)));
            let mut frame = FrameData {
                camera,
                light,
                lights: vec![point],
                ..frame_of(instances)
            };
            render_traced_frame(&context, &mut renderer, &mut frame, SIZE, SIZE).0
        };
        let unoccluded = image(None);
        // 0.5 m from the light, its shadow covers the floor's middle 1.2 m; 1 m
        // beyond the light, an unbounded ray would find it from the middle
        // 0.6 m.
        let between = image(Some(0.5));
        let beyond = image(Some(2.0));

        let middle = |image: &image::RgbaImage| image.get_pixel(SIZE / 2, SIZE / 2).0;
        assert!(
            middle(&between)[0].saturating_add(32) < middle(&unoccluded)[0],
            "{:?} not darker than {:?}",
            middle(&between),
            middle(&unoccluded)
        );
        assert!(
            beyond == unoccluded,
            "a square beyond the point light shadowed the floor"
        );
    }

    /// A white floor ahead of the camera, lit by `lights`, directional lights
    /// first, and white `rectangles`, each its centre, relative to the
    /// camera, its width and height in metres, and how far it turns, in
    /// radians, from facing the camera about the vertical axis: behind
    /// the camera, out of view, a rectangle between the floor's middle and
    /// the light that lights it, as
    /// `shadows_fall_from_both_tlas_and_shadow_rays_off_draw_none` and
    /// `a_point_lights_shadow_ray_ends_at_the_light` place them, shadows it.
    /// The Renderer that drew it, the image, the frame's GPU stats and what
    /// it logged.
    fn shadowed_floor(
        context: &GpuContext,
        lights: &[LightData],
        rectangles: &[([f32; 3], [f32; 2], f32)],
    ) -> (Renderer, image::RgbaImage, GpuFrameStats, String) {
        let mut renderer = Renderer::new(
            context,
            TARGET_FORMAT,
            SIZE,
            SIZE,
            RenderSwitches {
                wait_for_static_tlas: true,
                ..RenderSwitches::default()
            },
        );
        let white = renderer
            .material_pool
            .insert(
                &mut renderer.load_staging,
                MaterialData {
                    base_color: [1.0; 4],
                    metallic_roughness: [0.0, 1.0, 0.0, 0.0],
                    emissive: [0.0, 0.0, 0.0, 1.0],
                    layers: [MaterialPool::DEFAULT_LAYER; 4],
                    extra: [MaterialPool::DEFAULT_LAYER, 0, 0, 0],
                },
            )
            .expect("a Material fits");
        let quad = load_quad(&mut renderer);
        // The quad, facing +Z, toward the camera, which looks down -Z, until
        // turned; its normal turns with it, as scaling it in its own plane
        // leaves the normal as it is.
        let rectangle = |centre: [f32; 3], [width, height]: [f32; 2], turn: f32| {
            let rotation = glam::Mat3::from_rotation_y(turn);
            InstanceData {
                rotation_scale: padded_columns(
                    rotation * glam::Mat3::from_diagonal(glam::vec3(width, height, 1.0)),
                ),
                normal_matrix: padded_columns(rotation),
                offset: centre,
                ..instance(quad, white.index(), [0.0, 0.0])
            }
        };
        let mut instances = vec![rectangle([0.0, 0.0, -FLOOR_DISTANCE], [4.0; 2], 0.0)];
        instances.extend(
            rectangles
                .iter()
                .map(|&(centre, size, turn)| rectangle(centre, size, turn)),
        );
        // A directional light has no range.
        let directional_light_count = lights.iter().filter(|light| light.range == 0.0).count();
        let mut frame = FrameData {
            camera: CameraUniform {
                view_proj: (projection_matrix(1.0) * Camera::new().view_matrix())
                    .to_cols_array_2d(),
                exposure: 1.0,
                ..CameraUniform::default()
            },
            light: LightUniform {
                ambient_illuminance: [0.1, 0.1, 0.1, 0.0],
                directional_light_count: directional_light_count as u32,
                point_light_count: (lights.len() - directional_light_count) as u32,
                ..LightUniform::default()
            },
            lights: lights.to_vec(),
            ..frame_of(instances)
        };
        let ((image, _, gpu), log) =
            logged(|| render_traced_frame(context, &mut renderer, &mut frame, SIZE, SIZE));
        (renderer, image, gpu, log)
    }

    /// How far ahead of the camera `shadowed_floor`'s floor lies, along the
    /// view axis: inside a Froxel slice, not at its edge.
    const FLOOR_DISTANCE: f32 = 2.25;

    /// Shining the way the camera looks; a directional light's offset holds
    /// the direction it shines along.
    const SUN: LightData = LightData {
        anchor: [0; 3],
        range: 0.0,
        offset: [0.0, 0.0, -1.0],
        bounces: 0,
        intensity: [1.0; 3],
        _pad_intensity: 0,
    };

    /// The pixel's word in the shadow mask's first layer, its two halves: a
    /// bit per light, the first the sun's, which the square hides from the
    /// floor's middle and not from its corner, then the slice of the Froxel
    /// whose lights the bits follow, the floor's, in the second half's top
    /// bits.
    #[test]
    fn the_shadow_mask_holds_each_lights_bit_and_its_froxels_slice() {
        let Some(context) = gpu_context() else {
            return;
        };
        let (renderer, ..) = shadowed_floor(&context, &[SUN], &[([0.0, 0.0, 1.0], [1.0; 2], 0.0)]);
        let halves: Vec<u32> = read_texture(
            &context,
            "@group(0) @binding(0) var source: texture_2d_array<u32>;
            @group(0) @binding(1) var<storage, read_write> values: array<u32>;
            @compute @workgroup_size(1)
            fn copy(@builtin(global_invocation_id) texel: vec3<u32>) {
                let word = textureLoad(source, texel.xy, 0, 0);
                let first = 2u * (texel.y * textureDimensions(source).x + texel.x);
                values[first] = word.r;
                values[first + 1u] = word.g;
            }",
            renderer.bound_targets.render_targets.shadow_mask(),
            [SIZE, SIZE],
            2,
        )
        .into_iter()
        .map(f32::to_bits)
        .collect();

        let octaves = (FLOOR_DISTANCE / FIRST_FROXEL_SLICE_DEPTH).log2();
        let slice = (octaves * FROXEL_SLICES_PER_OCTAVE).floor() as u32 + 1;
        let second_half = slice << (SHADOW_MASK_LIGHTS - 32);
        let word = |x: u32, y: u32| {
            let first = 2 * (y * SIZE + x) as usize;
            [halves[first], halves[first + 1]]
        };
        assert_eq!(word(SIZE / 2, SIZE / 2), [1, second_half]);
        assert_eq!(word(0, 0), [0, second_half]);
    }

    #[test]
    fn a_shadow_ray_passes_a_back_face_within_its_instances_lod_error_and_no_other() {
        #[derive(Clone, Copy, PartialEq)]
        enum TracedFace {
            OwnBack,
            OwnFront,
            AnotherMeshBack,
            ShadowProxyBack,
        }
        let Some(context) = gpu_context() else {
            return;
        };
        let lod_error = 2.0 * std::f32::consts::FRAC_PI_8.tan() * FLOOR_DISTANCE / SIZE as f32;
        const INSTANCE_SCALE: f32 = 4.0;
        let towards_camera = [[0, 1, 2], [0, 2, 3]];
        let away_from_camera = [[0, 2, 1], [0, 3, 2]];
        let square = |first_vertex: u32, triangles: [[u8; 3]; 2]| {
            let indices: Vec<u32> = triangles
                .iter()
                .flatten()
                .map(|&corner| first_vertex + u32::from(corner))
                .collect();
            let primitive = CookedPrimitive {
                first_index: 0,
                index_count: 6,
                material: None,
                texel_density: 0.0,
                thin_radius_metres: None,
                meshlets: vec![CookedMeshlet {
                    vertices: (first_vertex..first_vertex + 4).collect(),
                    triangles: triangles.to_vec(),
                }],
            };
            (indices, vec![primitive])
        };
        let two_squares =
            |drawn_height: f32, traced_height: f32, traced: [[u8; 3]; 2], error_metres: f32| {
                let corners = [[-0.5, -0.5], [0.5, -0.5], [0.5, 0.5], [-0.5, 0.5]];
                let (indices, primitives) = square(4, traced);
                let (drawn_indices, drawn_primitives) = square(0, towards_camera);
                CookedMesh {
                    vertices: [drawn_height, traced_height]
                        .into_iter()
                        .flat_map(|height| {
                            corners.map(|[x, y]| CookedVertex {
                                position: [x, y, height],
                                uv: [0.0, 0.0],
                                qtangent: [0, 0, 0, i16::MAX],
                            })
                        })
                        .collect(),
                    indices,
                    primitives,
                    coarser_lods: vec![
                        CookedLod {
                            error_metres,
                            indices: drawn_indices.clone(),
                            primitives: drawn_primitives.clone(),
                        },
                        CookedLod {
                            error_metres: 1000.0,
                            indices: drawn_indices,
                            primitives: drawn_primitives,
                        },
                    ],
                    bounds: [
                        [-0.5, -0.5, drawn_height.min(traced_height)],
                        [0.5, 0.5, drawn_height.max(traced_height)],
                    ],
                }
            };
        let pixels_hidden = |light_turn: f32, lift_in_lod_errors: f32, traced_face: TracedFace| {
            let switches = RenderSwitches {
                forced_lod: Some(1),
                wait_for_static_tlas: true,
                ..RenderSwitches::default()
            };
            let mut renderer = Renderer::new(&context, TARGET_FORMAT, SIZE, SIZE, switches);
            let lift = lift_in_lod_errors * lod_error;
            let floor_lift = match traced_face {
                TracedFace::OwnBack | TracedFace::OwnFront => lift,
                TracedFace::AnotherMeshBack | TracedFace::ShadowProxyBack => 0.0,
            };
            let floor_facing = if traced_face == TracedFace::OwnFront {
                away_from_camera
            } else {
                towards_camera
            };
            let floor = two_squares(0.0, floor_lift, floor_facing, lod_error / INSTANCE_SCALE);
            let mut meshes = vec![(floor, MeshUse::DrawnAndTraced)];
            match traced_face {
                TracedFace::AnotherMeshBack => meshes.push((
                    two_squares(-0.5, lift, towards_camera, 0.0),
                    MeshUse::DrawnAndTraced,
                )),
                TracedFace::ShadowProxyBack => meshes.push((
                    two_squares(lift, lift, towards_camera, 0.0),
                    MeshUse::Traced,
                )),
                TracedFace::OwnBack | TracedFace::OwnFront => {}
            }
            let instances = meshes
                .iter()
                .map(|(mesh, mesh_use)| {
                    let handle = renderer
                        .mesh_pool
                        .load_for(&mut renderer.load_staging, mesh, &[None], *mesh_use, false)
                        .expect("the Mesh fits");
                    InstanceData {
                        rotation_scale: padded_columns(glam::Mat3::from_diagonal(glam::vec3(
                            INSTANCE_SCALE,
                            INSTANCE_SCALE,
                            1.0,
                        ))),
                        offset: [0.0, 0.0, -FLOOR_DISTANCE],
                        ..instance(handle, NO_MATERIAL, [0.0, 0.0])
                    }
                })
                .collect();
            let mut frame = FrameData {
                camera: CameraUniform {
                    view_proj: (projection_matrix(1.0) * Camera::new().view_matrix())
                        .to_cols_array_2d(),
                    exposure: 1.0,
                    ..CameraUniform::default()
                },
                light: LightUniform {
                    directional_light_count: 1,
                    ..LightUniform::default()
                },
                lights: vec![LightData {
                    offset: [-light_turn.sin(), 0.0, -light_turn.cos()],
                    ..SUN
                }],
                ..frame_of(instances)
            };
            render_traced_frame(&context, &mut renderer, &mut frame, SIZE, SIZE);
            read_back(&context, renderer.shadow_mask())
                .expect("the shadow mask read back")
                .as_chunks::<8>()
                .0
                .iter()
                .filter(|word| word[0] & 1 == 1)
                .count() as u32
        };
        let oblique_turn = std::f32::consts::FRAC_PI_3;
        assert_eq!(pixels_hidden(0.0, 0.9, TracedFace::OwnBack), 0);
        assert_eq!(pixels_hidden(0.0, 2.6, TracedFace::OwnBack), 0);
        assert_eq!(pixels_hidden(0.0, 4.0, TracedFace::OwnBack), SIZE * SIZE);
        assert_eq!(pixels_hidden(oblique_turn, 2.0, TracedFace::OwnBack), 0);
        assert_eq!(
            pixels_hidden(oblique_turn, 4.0, TracedFace::OwnBack),
            SIZE * SIZE
        );
        assert_eq!(pixels_hidden(0.0, 0.9, TracedFace::OwnFront), SIZE * SIZE);
        assert_eq!(
            pixels_hidden(0.0, 0.9, TracedFace::AnotherMeshBack),
            SIZE * SIZE
        );
        assert_eq!(pixels_hidden(0.0, 0.9, TracedFace::ShadowProxyBack), 0);
        assert_eq!(pixels_hidden(0.0, 2.0, TracedFace::ShadowProxyBack), 0);
        assert_eq!(
            pixels_hidden(0.0, 4.0, TracedFace::ShadowProxyBack),
            SIZE * SIZE
        );
    }

    /// A panel 1.5 m ahead whose right edge crosses a pixel's middle, over
    /// the floor, under the sun and a square behind the camera whose shadow
    /// covers either the panel there and not the floor, or the floor and not
    /// the panel: the edge pixel's two left samples show the panel and its
    /// two right ones the floor (`SAMPLE_OFFSETS`), so it resolves between
    /// the panel left of it and the floor right of it, each fragment shaded
    /// with its own surface's shadow, whichever surface the shadow covers.
    #[test]
    fn an_edge_pixel_resolves_between_a_shadowed_surface_and_a_lit_one() {
        let Some(context) = gpu_context() else {
            return;
        };
        // The edge crosses the middle of column 13, where a point at 1 m
        // ahead of the camera lies 0.285 m right of its axis: the panel's
        // side there lies 0.43 m right of it, the floor's 0.64 m, and the
        // floor's in the next column 0.76 m.
        let (column, row) = (13, SIZE / 2);
        let panel_distance = 1.5;
        let half_view = (std::f32::consts::FRAC_PI_4 / 2.0).tan();
        let across = ((column as f32 + 0.5) / SIZE as f32 * 2.0 - 1.0) * half_view;
        let edge = across * panel_distance;
        let panel = (
            [(edge - 1.0) / 2.0, 0.0, -panel_distance],
            [1.0 + edge, 1.0],
            0.0,
        );
        // The square's shadow, the sun shining along the view: from 0.5 m
        // left of the axis to 0.5 m right of it, over the panel's side, or
        // from 0.5 m to 0.8 m right of it, over the floor's.
        for (square, panel_shadowed) in [
            (([0.0, 0.0, 1.0], [1.0; 2], 0.0), true),
            (([0.65, 0.0, 1.0], [0.3, 1.0], 0.0), false),
        ] {
            let (_, image, ..) = shadowed_floor(&context, &[SUN], &[square, panel]);

            let red = |column| image.get_pixel(column, row).0[0];
            let (panel, edge, floor) = (red(column - 1), red(column), red(column + 1));
            let (shadowed, lit) = if panel_shadowed {
                (panel, floor)
            } else {
                (floor, panel)
            };
            // Far more than the dither's step from either.
            assert!(
                shadowed.saturating_add(16) < edge && edge.saturating_add(16) < lit,
                "the edge pixel {edge} is not between the panel {panel} and the floor {floor}"
            );
        }
    }

    /// A panel seen nearly edge-on, as a figure's silhouette is, turned 10°
    /// past side-on from a sun that shines from the left and lights the
    /// floor: its far end crosses a pixel's middle 2 m ahead, so the pixel's
    /// two left samples show the panel and its two right ones the floor
    /// (`SAMPLE_OFFSETS`). The floor there lies off the panel's plane by
    /// under a pixel's width, so the pixel shows one surface by depth, whose
    /// nearest sample turns from the sun. It resolves between the panel,
    /// which only ambient light reaches, and the lit floor, and so it does
    /// under a point light the panel turns from.
    #[test]
    fn an_edge_pixel_of_a_panel_seen_edge_on_resolves_between_it_and_the_lit_floor() {
        let Some(context) = gpu_context() else {
            return;
        };
        let (column, row) = (2, SIZE / 2);
        let half_view = (std::f32::consts::FRAC_PI_4 / 2.0).tan();
        let across = ((column as f32 + 0.5) / SIZE as f32 * 2.0 - 1.0) * half_view;
        // Turned 100° from facing the camera, the panel runs from its far
        // end, on the pixel's middle 2 m ahead, toward the camera to 1 m
        // ahead.
        let turn = 100_f32.to_radians();
        let along = glam::vec3(turn.cos(), 0.0, -turn.sin());
        let (far_distance, near_distance) = (2.0, 1.0);
        let length = (far_distance - near_distance) / turn.sin();
        let far_end = glam::vec3(across * far_distance, 0.0, -far_distance);
        let panel = (
            (far_end - along * length / 2.0).to_array(),
            [length, 1.0],
            turn,
        );
        let sun = LightData {
            offset: [1.0, 0.0, -1.0],
            ..SUN
        };
        // A point light 2 m left of the panel's far end, level with the
        // camera: the panel turns from it too, and its rays to the floor
        // pass left of the panel's far end.
        let point = LightData {
            range: 10.0,
            offset: (far_end + glam::vec3(-2.0, 0.0, far_distance)).to_array(),
            intensity: [9.0; 3],
            ..LightData::default()
        };
        for (light, name) in [(sun, "sun"), (point, "point light")] {
            let (_, image, ..) = shadowed_floor(&context, &[light], &[panel]);

            let red = |column| image.get_pixel(column, row).0[0];
            let (panel, edge, floor) = (red(column - 1), red(column), red(column + 1));
            // Far more than the dither's step from either.
            assert!(
                panel.saturating_add(16) < edge && edge.saturating_add(16) < floor,
                "under the {name}, the edge pixel {edge} is not between the panel {panel} and \
                 the floor {floor}"
            );
        }
    }

    /// The floor under the sun and a rectangle behind the camera whose
    /// shadow's right edge crosses a pixel's middle: the pixel's two left
    /// samples lie in the shadow and its two right ones outside it
    /// (`SAMPLE_OFFSETS`), so it resolves between the shadowed pixel left of
    /// it and the lit one right of it.
    #[test]
    fn a_pixel_split_by_a_suns_shadow_edge_resolves_between_shadow_and_light() {
        let Some(context) = gpu_context() else {
            return;
        };
        let (column, row) = (5, SIZE / 2);
        let half_view = (std::f32::consts::FRAC_PI_4 / 2.0).tan();
        let across = ((column as f32 + 0.5) / SIZE as f32 * 2.0 - 1.0) * half_view;
        let edge = across * FLOOR_DISTANCE;
        // From 1.5 m left of the axis, past the view's side, to the edge.
        let rectangle = ([(edge - 1.5) / 2.0, 0.0, 1.0], [edge + 1.5, 1.0], 0.0);
        let (_, image, ..) = shadowed_floor(&context, &[SUN], &[rectangle]);

        let red = |column| image.get_pixel(column, row).0[0];
        let (shadowed, edge, lit) = (red(column - 1), red(column), red(column + 1));
        // Far more than the dither's step from either.
        assert!(
            shadowed.saturating_add(16) < edge && edge.saturating_add(16) < lit,
            "the edge pixel {edge} is not between the shadowed {shadowed} and the lit {lit}"
        );
    }

    /// The mask holds no bit for a light past SHADOW_MASK_LIGHTS: the sun
    /// after as many unlit directional lights, or a point light after them,
    /// casts no shadow, so the frame is the one without the square, and each
    /// pixel it lights is counted and warned about.
    #[test]
    fn a_light_past_the_shadow_masks_bits_casts_no_shadow_and_is_counted() {
        let Some(context) = gpu_context() else {
            return;
        };
        let unlit = LightData {
            intensity: [0.0; 3],
            ..SUN
        };
        // 1 m behind the camera, 3 m from the floor's middle.
        let point = LightData {
            range: 10.0,
            offset: [0.0, 0.0, 1.0],
            intensity: [9.0; 3],
            ..LightData::default()
        };
        // The sun's square, 1 m across 1 m behind the camera, and the point
        // light's, 0.2 m across 0.5 m behind it, between it and the floor.
        for (light, square) in [
            (SUN, ([0.0, 0.0, 1.0], [1.0; 2], 0.0)),
            (point, ([0.0, 0.0, 0.5], [0.2; 2], 0.0)),
        ] {
            let mut lights = vec![unlit; SHADOW_MASK_LIGHTS as usize];
            lights.push(light);
            let (_, unshadowed, ..) = shadowed_floor(&context, &lights, &[]);
            let (_, past, gpu, log) = shadowed_floor(&context, &lights, &[square]);
            assert!(
                past == unshadowed,
                "a light past the mask's bits shadowed the floor"
            );
            // The floor fills the view, and the light reaches all of it.
            assert_eq!(gpu.shadow_mask_lights_overflowed, SIZE * SIZE);
            assert!(log.contains("The shadow mask is full"), "{log}");
        }
    }

    /// Two Renderables, the right one then despawned: its slot, which still
    /// holds its last Instance, draws nothing from the next frame.
    #[test]
    fn a_despawned_renderables_freed_slot_draws_nothing() {
        let Some(context) = gpu_context() else {
            return;
        };
        let mut renderer = Renderer::new(
            &context,
            TARGET_FORMAT,
            SIZE,
            SIZE,
            RenderSwitches::default(),
        );
        let red = emissive_material(&mut renderer, [1.0, 0.0, 0.0]);
        // A triangle facing the camera, 1.5 m ahead of it.
        let mesh = load_triangles(&mut renderer, &[[0.0, 0.0]], &[Some(red)]);
        let mut world = World::new();
        // Exposed to 1, so the emissive reaches the target as it is.
        world.insert_resource(Camera {
            ev100: ev100_for_exposure(1.0),
            ..Camera::new()
        });
        world.insert_resource(FixedTime::default());
        world.insert_resource(Environment::default());
        let mut preparer = FramePreparer::new(&mut world, renderer.capacities());
        let [_, right] = [-0.5, 0.5].map(|x| {
            let transform = Transform::from_translation(glam::dvec3(x, 0.0, 0.0));
            world.spawn((transform, MeshRef(mesh))).id()
        });
        // The red pixels of each half of the frame `prepare` makes.
        let mut red_pixels = |world: &mut World, renderer: &mut Renderer| -> [usize; 2] {
            world.run_system_once(propagate_world_transforms).unwrap();
            let frame = preparer.prepare(
                world,
                renderer.mesh_pool.meshes(),
                renderer.material_pool.generations(),
                renderer.traced_through(),
                1.0,
            );
            let (image, ..) = render_frame(&context, renderer, frame, SIZE, SIZE);
            [0..SIZE / 2, SIZE / 2..SIZE].map(|columns| {
                image
                    .enumerate_pixels()
                    .filter(|(x, _, pixel)| columns.contains(x) && shows(pixel.0, RED))
                    .count()
            })
        };

        let [left, before] = red_pixels(&mut world, &mut renderer);
        assert!(left > 0 && before > 0, "{left} and {before} red pixels");
        world.despawn(right);
        assert_eq!(red_pixels(&mut world, &mut renderer), [left, 0]);
    }

    /// The Mesh a ray's hit reads through the entry it meets, None on a miss.
    fn mesh_read_at_the_origin(
        context: &GpuContext,
        renderer: &mut Renderer,
        preparer: &mut FramePreparer,
        world: &mut World,
    ) -> Option<u32> {
        world.run_system_once(propagate_world_transforms).unwrap();
        let frame = preparer.prepare(
            world,
            renderer.mesh_pool.meshes(),
            renderer.material_pool.generations(),
            renderer.traced_through(),
            1.0,
        );
        render_frame(context, renderer, frame, SIZE, SIZE);
        let slot = trace_down(context, &renderer.ray_scene, &[[0.8, 0.0, 0.0]])[0]? as usize;
        let instances = &renderer.shared_buffers.instances;
        Some(read_storage::<InstanceData>(context, instances, slot + 1)[slot].mesh)
    }

    #[test]
    fn a_ray_through_a_freed_instances_entry_reads_no_mesh_until_the_entry_is_dropped() {
        let Some(context) = gpu_context() else {
            return;
        };
        for (far_proxy, frees_mesh) in [(false, false), (false, true), (true, false)] {
            let case = format!("far proxy {far_proxy}, frees its Mesh {frees_mesh}");
            let switches = RenderSwitches::default();
            let mut renderer = Renderer::new(&context, TARGET_FORMAT, SIZE, SIZE, switches);
            let material = Some(emissive_material(&mut renderer, [1.0, 0.0, 0.0]));
            let load = |renderer: &mut Renderer, id: u128, mesh_use| {
                let (pool, staging) = (&mut renderer.mesh_pool, &mut renderer.load_staging);
                let (id, mesh) = (crate::cooked::AssetId(id), triangle_about_x());
                pool.load_asset(
                    staging,
                    id,
                    &mesh,
                    &[material],
                    mesh_use,
                    false,
                    &mut Vec::new(),
                )
                .expect("a triangle fits")
            };
            let old_use = match far_proxy {
                true => MeshUse::FarProxy,
                false => MeshUse::DrawnAndTraced,
            };
            let old_mesh = load(&mut renderer, 1, old_use);
            let mut world = World::new();
            world.insert_resource(Camera::new());
            world.insert_resource(FixedTime::default());
            world.insert_resource(Environment::default());
            world.insert_resource(ResidentFarProxies::default());
            let mut preparer = FramePreparer::new(&mut world, renderer.capacities());
            let at = |x: f64| Transform::from_translation(glam::dvec3(x, 0.0, 0.0));
            let chunk = |mesh, x: f64| LoadedChunk {
                id: crate::cooked::AssetId(x as u128),
                coordinates: [0, 0],
                placements: vec![ChunkPlacement {
                    transform: at(x),
                    mesh,
                    material,
                }],
                lights: Vec::new(),
                meshes: Vec::new(),
                materials: Vec::new(),
                held: false,
            };
            let place = |world: &mut World, mesh, x: f64| {
                if far_proxy {
                    let mut far_proxies = world.resource_mut::<ResidentFarProxies>();
                    far_proxies.0.push(chunk(mesh, x));
                    return None;
                }
                Some(world.spawn((at(x), MeshRef(mesh))).id())
            };
            let old = place(&mut world, old_mesh, 0.0);
            let read =
                |world: &mut World, renderer: &mut Renderer, preparer: &mut FramePreparer| {
                    mesh_read_at_the_origin(&context, renderer, preparer, world)
                };
            let mut frames = 0;
            while read(&mut world, &mut renderer, &mut preparer) != Some(old_mesh.index) {
                frames += 1;
                assert!(frames < 1_000, "{case}: its entry was never traced");
            }

            let vertices = |renderer: &Renderer, mesh| {
                let mesh = renderer.mesh_pool.meshes().get(mesh);
                mesh.map(|mesh| mesh.vertices.clone())
            };
            let old_vertices = vertices(&renderer, old_mesh);
            world.resource_mut::<ResidentFarProxies>().0.clear();
            if frees_mesh {
                let pool = &mut renderer.mesh_pool;
                pool.remove_user(crate::cooked::AssetId(1), old_use);
                assert!(pool.free_least_recently_used(None, &mut Vec::new()));
            } else if let Some(old) = old {
                world.despawn(old);
            }
            let read_in_the_frame_that_freed_it = read(&mut world, &mut renderer, &mut preparer);
            assert_eq!(read_in_the_frame_that_freed_it, Some(NO_MESH), "{case}");
            let other_mesh = load(&mut renderer, 2, old_use);
            assert_eq!(other_mesh.index == old_mesh.index, frees_mesh, "{case}");
            if frees_mesh {
                assert_eq!(vertices(&renderer, other_mesh), old_vertices);
                let mut renderable = world.entity_mut(old.expect("a Renderable"));
                renderable.insert((MeshRef(other_mesh), at(5.0)));
            } else {
                place(&mut world, other_mesh, 5.0);
            }
            let mut frames = 0;
            while let Some(mesh) = read(&mut world, &mut renderer, &mut preparer) {
                assert_eq!(mesh, NO_MESH, "{case}: {frames} frames after another");
                frames += 1;
                assert!(frames < 1_000, "{case}: its entry was never dropped");
            }

            let slots = preparer.frame().instance_slot_count;
            place(&mut world, other_mesh, 10.0);
            read(&mut world, &mut renderer, &mut preparer);
            assert_eq!(preparer.frame().instance_slot_count, slots, "{case}");
        }
    }

    /// Nine point lights over a white matte quad that fills the view, each
    /// 0.1 m in front of it in a 3 × 3 grid 0.5 m apart, reaching 0.2 m: each
    /// lights the quad under it, which stays dark between them, so lights
    /// past the four the light uniform held reach the pixels they light.
    /// Lit through Froxel lists, the image is the one brute force draws.
    #[test]
    fn nine_point_lights_each_light_the_surface_under_them() {
        let Some(context) = gpu_context() else {
            return;
        };
        const SIDE: u32 = 48;
        let view_proj = projection_matrix(1.0) * Camera::new().view_matrix();
        let grid = [-0.5, 0.0, 0.5];
        let centres: Vec<glam::Vec3> = grid
            .iter()
            .flat_map(|&y| grid.map(|x| glam::vec3(x, y, -2.0)))
            .collect();
        let image_with = |switches| {
            let mut renderer = Renderer::new(&context, TARGET_FORMAT, SIDE, SIDE, switches);
            let white = renderer
                .material_pool
                .insert(
                    &mut renderer.load_staging,
                    MaterialData {
                        base_color: [1.0; 4],
                        metallic_roughness: [0.0, 1.0, 0.0, 0.0],
                        emissive: [0.0, 0.0, 0.0, 1.0],
                        layers: [MaterialPool::DEFAULT_LAYER; 4],
                        extra: [MaterialPool::DEFAULT_LAYER, 0, 0, 0],
                    },
                )
                .expect("a Material fits");
            let quad = load_quad(&mut renderer);
            let wall = InstanceData {
                rotation_scale: padded_columns(glam::Mat3::from_diagonal(glam::vec3(
                    2.0, 2.0, 1.0,
                ))),
                offset: [0.0, 0.0, -2.0],
                ..instance(quad, white.index(), [0.0, 0.0])
            };
            let lights = centres
                .iter()
                .map(|centre| LightData {
                    range: 0.2,
                    offset: (*centre + glam::Vec3::Z * 0.1).to_array(),
                    intensity: [0.01; 3],
                    ..LightData::default()
                })
                .collect();
            let frame = FrameData {
                camera: CameraUniform {
                    view_proj: view_proj.to_cols_array_2d(),
                    exposure: 1.0,
                    ..CameraUniform::default()
                },
                light: LightUniform {
                    point_light_count: 9,
                    ..LightUniform::default()
                },
                lights,
                ..frame_of(vec![wall])
            };
            render_frame(&context, &mut renderer, &frame, SIDE, SIDE).0
        };
        let image = image_with(RenderSwitches::default());
        let brute_force = image_with(RenderSwitches {
            froxel_lights: false,
            ..RenderSwitches::default()
        });

        // The red of the pixel at `position`, on the quad.
        let red_at = |position: glam::Vec3| {
            let clip = view_proj * position.extend(1.0);
            let normalised = clip.truncate() / clip.w;
            let x = (normalised.x + 1.0) / 2.0 * SIDE as f32;
            let y = (1.0 - normalised.y) / 2.0 * SIDE as f32;
            image.get_pixel(x as u32, y as u32).0[0]
        };
        let lit: Vec<u8> = centres.iter().map(|&centre| red_at(centre)).collect();
        let between = red_at(glam::vec3(0.25, 0.25, -2.0));
        assert!(lit.iter().all(|&red| red > 50), "{lit:?}");
        assert!(between <= 1, "{between} between the lights");
        assert!(
            image == brute_force,
            "Froxel lights differ from brute force"
        );
    }

    /// A white quad over the left half of the view, 1.8 m away, and point
    /// lights. With the `count_point_lights` Render switch on, the light
    /// count pass counts each pixel the quad covers, with the lights its
    /// Froxel lists and those whose range reaches the quad there: three in
    /// front reaching past it, listed and reaching everywhere; one just
    /// behind it, within its Froxels' slice of depth but short of it, listed
    /// in some and reaching none. Off, nothing counts them.
    #[test]
    fn the_light_count_pass_counts_the_point_lights_each_lit_pixel_lists_and_is_reached_by() {
        let Some(context) = gpu_context() else {
            return;
        };
        const SIDE: u32 = 48;
        let view_proj = projection_matrix(1.0) * Camera::new().view_matrix();
        let counts_with = |switches, lights: &[([f32; 3], f32)]| {
            let mut renderer = Renderer::new(&context, TARGET_FORMAT, SIDE, SIDE, switches);
            let white = renderer
                .material_pool
                .insert(
                    &mut renderer.load_staging,
                    MaterialData {
                        base_color: [1.0; 4],
                        metallic_roughness: [0.0, 1.0, 0.0, 0.0],
                        emissive: [0.0, 0.0, 0.0, 1.0],
                        layers: [MaterialPool::DEFAULT_LAYER; 4],
                        extra: [MaterialPool::DEFAULT_LAYER, 0, 0, 0],
                    },
                )
                .expect("a Material fits");
            let quad = load_quad(&mut renderer);
            // Its right edge on the view's axis, between two columns of
            // pixels.
            let left_half = InstanceData {
                rotation_scale: padded_columns(glam::Mat3::from_diagonal(glam::vec3(
                    3.0, 4.0, 1.0,
                ))),
                offset: [-1.5, 0.0, -1.8],
                ..instance(quad, white.index(), [0.0, 0.0])
            };
            let frame = FrameData {
                camera: CameraUniform {
                    view_proj: view_proj.to_cols_array_2d(),
                    exposure: 1.0,
                    ..CameraUniform::default()
                },
                light: LightUniform {
                    point_light_count: lights.len() as u32,
                    ..LightUniform::default()
                },
                lights: lights
                    .iter()
                    .map(|&(offset, range)| LightData {
                        range,
                        offset,
                        intensity: [0.01; 3],
                        ..LightData::default()
                    })
                    .collect(),
                ..frame_of(vec![left_half])
            };
            let (_, _, gpu) = render_frame(&context, &mut renderer, &frame, SIDE, SIDE);
            (
                gpu.lit_pixels,
                gpu.listed_point_lights,
                gpu.reaching_point_lights,
            )
        };
        let counting = RenderSwitches {
            count_point_lights: true,
            ..RenderSwitches::default()
        };
        let covered = SIDE / 2 * SIDE;
        let reaching = [
            ([-0.3, 0.0, -0.8], 10.0),
            ([0.3, 0.0, -0.8], 10.0),
            ([0.0, 0.3, -0.8], 10.0),
        ];
        assert_eq!(
            counts_with(counting, &reaching),
            (covered, 3 * covered, 3 * covered)
        );
        let (lit, listed, reached) = counts_with(counting, &[([-0.3, 0.0, -1.95], 0.1)]);
        assert!(
            (lit, reached) == (covered, 0) && listed > 0,
            "{lit} lit pixels, {listed} listed and {reached} reaching the light behind the quad"
        );
        assert_eq!(counts_with(RenderSwitches::default(), &reaching), (0, 0, 0));
    }

    /// The sun, then point lights about a camera 100 km out, turned, among
    /// them more than a Froxel's list holds at one spot. Against a CPU
    /// assignment in f64 of every light to every Froxel whose bounds its
    /// range reaches into, each Froxel's list holds exactly its lights, in
    /// light order, up to its capacity, and Frame stats count the lights
    /// past it, with a warning; no buffer grows.
    #[test]
    fn each_froxel_lists_the_point_lights_whose_range_reaches_into_its_bounds() {
        let Some(context) = gpu_context() else {
            return;
        };
        let camera = Camera {
            position: glam::dvec3(100_000.3, 20.0, -70_000.6),
            yaw: 0.4,
            pitch: -0.2,
            ..Camera::new()
        };
        let view_proj = projection_matrix(16.0 / 9.0) * camera.view_matrix();
        let forward = camera.forward().as_dvec3();
        let up = camera.right().cross(camera.forward()).as_dvec3();
        let right = camera.right().as_dvec3();
        // The unit normal of the plane through the camera that holds the
        // screen rectangles' sides at `side` in normalised device
        // coordinates, across the screen in x, or down it in y, pointing to
        // higher coordinates; unprojected in f64 from points on it.
        let inverse = view_proj.as_dmat4().inverse();
        let side_normal = |side: f64, in_x: bool| {
            let unproject = |at: f64, along: f64| {
                let normalised = if in_x {
                    glam::dvec4(at, along, 0.5, 1.0)
                } else {
                    glam::dvec4(along, at, 0.5, 1.0)
                };
                let point = inverse * normalised;
                point.truncate() / point.w
            };
            let normal = unproject(side, -1.0).cross(unproject(side, 1.0));
            normal.normalize() * normal.dot(unproject(side + 1.0, 0.0)).signum()
        };
        let sides = |rectangles: u32, in_x: bool| -> Vec<glam::DVec3> {
            (0..=rectangles)
                .map(|side| side_normal(2.0 * f64::from(side) / f64::from(rectangles) - 1.0, in_x))
                .collect()
        };
        let (column_sides, row_sides) = (sides(FROXEL_COLUMNS, true), sides(FROXEL_ROWS, false));
        // Where each slice starts, in view depth; the last reaches to
        // infinity.
        let slice_starts: Vec<f64> = (0..FROXEL_SLICES)
            .map(|slice| match slice {
                0 => 0.0,
                _ => {
                    let octaves = f64::from(slice - 1) / f64::from(FROXEL_SLICES_PER_OCTAVE);
                    f64::from(FIRST_FROXEL_SLICE_DEPTH) * octaves.exp2()
                }
            })
            .chain([f64::INFINITY])
            .collect();
        // Per light, whether its range reaches past each column's and each
        // row's lower side and higher side, and which slices; `None` where
        // a side or slice boundary is within 1 mm of its reach, and 1 cm
        // more a kilometre out, past what f32 rounding moves, so no verdict
        // is a tie.
        let reaches = |centre: glam::DVec3, range: f64| {
            let margin = 1e-3 + 1e-5 * centre.length();
            let past = |normals: &[glam::DVec3]| -> Option<Vec<(bool, bool)>> {
                normals
                    .iter()
                    .map(|normal| {
                        let distance = normal.dot(centre);
                        let clear =
                            (distance + range).abs() > margin && (distance - range).abs() > margin;
                        clear.then_some((distance >= -range, distance <= range))
                    })
                    .collect()
            };
            let depth = forward.dot(centre);
            let clear = slice_starts.iter().all(|start| {
                (depth + range - start).abs() > margin && (depth - range - start).abs() > margin
            });
            let slices: Vec<bool> = slice_starts
                .windows(2)
                .map(|bounds| depth + range >= bounds[0] && depth - range <= bounds[1])
                .collect();
            Some((
                past(&column_sides)?,
                past(&row_sides)?,
                clear.then_some(slices)?,
            ))
        };
        // Uniform in [0, 1), from a fixed-seed generator.
        let mut seed: u64 = 0xf70e;
        let mut random = move || {
            seed = seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            (seed >> 11) as f64 / (1u64 << 53) as f64
        };
        // From 5 m behind the camera to 80 m ahead, and one in ten 1 to 5 km
        // ahead, in the last slices, reaching five times as far.
        let scattered = std::iter::from_fn(|| {
            let far = random() < 0.1;
            let distance = match far {
                true => 1_000.0 + 4_000.0 * random(),
                false => 85.0 * random() - 5.0,
            };
            let [across, along_up] =
                [(); 2].map(|_| (0.6 * distance.abs() + 3.0) * (2.0 * random() - 1.0));
            let range = (0.2 + 11.8 * random()) * if far { 5.0 } else { 1.0 };
            Some((forward * distance + right * across + up * along_up, range))
        });
        // More than a list holds, 7.3 m ahead, each reaching 0.4 m.
        let overflowing = std::iter::repeat_n(
            (forward * 7.3 + right * 0.31 + up * 0.17, 0.4),
            FROXEL_LIGHT_CAPACITY as usize + 5,
        );
        let placed: Vec<(glam::DVec3, f64, _)> = scattered
            .filter_map(|(centre, range)| Some((centre, range, reaches(centre, range)?)))
            .take(300)
            .chain(overflowing.map(|(centre, range)| {
                (
                    centre,
                    range,
                    reaches(centre, range).expect("the lights at one spot are no tie"),
                )
            }))
            .collect();

        let mut expected = vec![Vec::new(); FROXEL_COUNT as usize];
        // Lists in the GPU's order: by row, column, then slice.
        let (columns, rows, slices) = (
            FROXEL_COLUMNS as usize,
            FROXEL_ROWS as usize,
            FROXEL_SLICES as usize,
        );
        for (point, (_, _, (column_sides, row_sides, slices_reached))) in (1..).zip(&placed) {
            for row in 0..rows {
                for column in 0..columns {
                    if column_sides[column].0
                        && column_sides[column + 1].1
                        && row_sides[row].0
                        && row_sides[row + 1].1
                    {
                        for slice in (0..slices).filter(|&slice| slices_reached[slice]) {
                            expected[(row * columns + column) * slices + slice].push(point);
                        }
                    }
                }
            }
        }
        let overflowed: usize = expected
            .iter()
            .map(|lights| lights.len().saturating_sub(FROXEL_LIGHT_CAPACITY as usize))
            .sum();
        assert!(overflowed > 0, "the lights at one spot overflow no list");

        let mut renderer = Renderer::new(
            &context,
            TARGET_FORMAT,
            SIZE,
            SIZE,
            RenderSwitches::default(),
        );
        let sun = LightData {
            offset: [0.0, -1.0, 0.0],
            intensity: [1.0; 3],
            ..LightData::default()
        };
        let lights = std::iter::once(sun)
            .chain(placed.iter().map(|&(centre, range, _)| {
                let (anchor, offset) = anchor_and_offset(camera.position + centre);
                LightData {
                    anchor,
                    range: range as f32,
                    offset,
                    intensity: [1.0; 3],
                    ..LightData::default()
                }
            }))
            .collect();
        let (anchor, offset) = anchor_and_offset(camera.position);
        let frame = FrameData {
            camera: CameraUniform {
                view_proj: view_proj.to_cols_array_2d(),
                anchor,
                offset,
                exposure: 1.0,
                ..CameraUniform::default()
            },
            light: LightUniform {
                directional_light_count: 1,
                point_light_count: placed.len() as u32,
                ..LightUniform::default()
            },
            lights,
            ..frame_of(Vec::new())
        };
        let unstaged_bytes = |renderer: &Renderer| {
            let mut bytes = renderer.gpu_memory_bytes_by_kind();
            bytes[GpuMemoryKind::Staging as usize] = 0;
            bytes.iter().sum::<u64>()
        };
        let created_bytes = unstaged_bytes(&renderer);
        let ((_, _, gpu), log) =
            logged(|| render_frame(&context, &mut renderer, &frame, SIZE, SIZE));

        let stride = FROXEL_LIGHT_CAPACITY as usize + 1;
        let lists = read_storage::<u32>(
            &context,
            renderer.froxel_pass.froxel_lists(),
            FROXEL_COUNT as usize * stride,
        );
        let differing: Vec<String> = lists
            .chunks(stride)
            .zip(&expected)
            .enumerate()
            .filter_map(|(froxel, (list, lights))| {
                let held = &lights[..lights.len().min(FROXEL_LIGHT_CAPACITY as usize)];
                let listed = &list[1..][..(list[0] as usize).min(stride - 1)];
                (listed != held).then(|| format!("Froxel {froxel}: {listed:?}, not {held:?}"))
            })
            .collect();
        assert!(
            differing.is_empty(),
            "{} lists differ:\n{}",
            differing.len(),
            differing[..differing.len().min(5)].join("\n")
        );
        assert_eq!(gpu.froxel_lights_overflowed as usize, overflowed);
        assert!(log.contains("The Froxel lists are full"), "{log}");
        assert_eq!(unstaged_bytes(&renderer), created_bytes);
    }

    /// Of the lights around a camera 100 km out, more than one batch of the
    /// fill's, each cell of each Cascade lists exactly the point lights whose
    /// range reaches into it and that bounce, in light order, up to its
    /// capacity; Frame stats count those past it, with a warning.
    #[test]
    fn each_light_grid_cell_lists_the_bouncing_lights_whose_range_reaches_into_it() {
        let Some(context) = gpu_context() else {
            return;
        };
        let camera = glam::dvec3(100_000.3, 20.0, -70_000.6);
        let (anchor, offset) = anchor_and_offset(camera);
        let cell_count = LIGHT_GRID_COUNTS.map(|count| count as usize);
        let cascade_cells: usize = cell_count.iter().product();
        // Each cell's lowest corner from the camera, and its side.
        let cells: Vec<(glam::DVec3, f64)> = [1.0, 3.0, 8.0, 24.0]
            .into_iter()
            .flat_map(|spacing: f64| {
                let first_probe = (camera / spacing).round() - glam::dvec3(15.5, 7.5, 15.5);
                let corner = (first_probe - 0.5) * spacing - camera;
                (0..cascade_cells).map(move |cell| {
                    let [across, levels] = [cell_count[0], cell_count[1]];
                    let place = [
                        cell % across,
                        cell / across % levels,
                        cell / across / levels,
                    ];
                    let side = 2.0 * spacing;
                    let place = glam::DVec3::from_array(place.map(|index| index as f64));
                    (corner + place * side, side)
                })
            })
            .collect();
        // The cells a light reaches; none where f32's rounding could tell.
        let reached = |centre: glam::DVec3, range: f64| -> Option<Vec<usize>> {
            let mut reached = Vec::new();
            for (index, &(corner, side)) in cells.iter().enumerate() {
                let distance = centre.distance(centre.clamp(corner, corner + side));
                if (distance - range).abs() < 1e-3 {
                    return None;
                }
                if distance < range {
                    reached.push(index);
                }
            }
            Some(reached)
        };
        let mut seed: u64 = 0x119d;
        let mut random = move || {
            seed = seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            (seed >> 11) as f64 / (1u64 << 53) as f64
        };
        let scattered = std::iter::from_fn(|| {
            let reach = [20.0, 60.0, 160.0, 420.0][(4.0 * random()) as usize];
            let [x, y, z] = [(); 3].map(|_| reach * (2.0 * random() - 1.0));
            Some((glam::dvec3(x, y / 2.0, z), 0.2 + 0.06 * reach * random()))
        });
        let overflowing = std::iter::repeat_n(
            (glam::dvec3(3.1, -2.2, 5.3), 0.4),
            LIGHT_GRID_CELL_LIGHTS as usize + 5,
        );
        let placed: Vec<_> = scattered
            .filter_map(|(centre, range)| Some((centre, range, reached(centre, range)?)))
            .take(2_300)
            .chain(overflowing.map(|(centre, range)| {
                let cells = reached(centre, range).expect("the lights at one spot are no tie");
                (centre, range, cells)
            }))
            .collect();
        let bounces = |index: usize| !index.is_multiple_of(7);
        let mut expected = vec![Vec::new(); cells.len()];
        for (index, (_, _, reached)) in placed.iter().enumerate() {
            for &cell in reached.iter().filter(|_| bounces(index)) {
                expected[cell].push(index as u32 + 1);
            }
        }
        let capacity = LIGHT_GRID_CELL_LIGHTS as usize;
        let past_capacity = expected
            .iter()
            .map(|lights| lights.len().saturating_sub(capacity))
            .sum::<usize>();
        assert!(past_capacity > 0, "the lights at one spot overflow no cell");

        let mut frame = frame_of(Vec::new());
        (frame.camera.anchor, frame.camera.offset) = (anchor, offset);
        frame.light.directional_light_count = 1;
        frame.light.point_light_count = placed.len() as u32;
        frame.lights.push(SUN);
        let lights = placed
            .iter()
            .enumerate()
            .map(|(index, &(centre, range, _))| {
                let (anchor, offset) = anchor_and_offset(camera + centre);
                LightData {
                    anchor,
                    range: range as f32,
                    offset,
                    bounces: bounces(index).into(),
                    ..SUN
                }
            });
        frame.lights.extend(lights);
        let mut renderer = renderer_with_probes(&context);
        let ((_, _, gpu), log) = logged(|| render_frame(&context, &mut renderer, &frame, 8, 8));

        let stride = capacity + 1;
        let probe_update = renderer.probe_update.as_ref().expect("the Probes are on");
        let lists = read_storage::<u32>(&context, probe_update.light_grid(), cells.len() * stride);
        for (cell, (list, lights)) in lists.chunks(stride).zip(&expected).enumerate() {
            let held = &lights[..lights.len().min(capacity)];
            let listed = &list[1..][..(list[0] as usize).min(capacity)];
            assert_eq!(listed, held, "cell {cell}");
        }
        assert_eq!(gpu.light_grid_lights_overflowed as usize, past_capacity);
        assert!(log.contains("The Light grid is full"), "{log}");
    }

    /// The cooked bounds of every Mesh `load_triangles` loads: a box that
    /// holds its triangles, off their pivot, its three sides unequal, so a
    /// culling test reads each axis apart.
    const TRIANGLE_BOUNDS: [[f32; 3]; 2] = [[-1.0, -1.5, -0.5], [2.0, 1.0, 1.5]];

    /// Instances about a camera 100 km out, turned and scaled: inside the
    /// view frustum, beyond each of its planes alone, across them, around
    /// the camera, and freed, over blocks of the culling pass's scans. With
    /// culling on, the frame's draw holds the Meshlets of exactly those
    /// whose Mesh bounds reach into the frustum by their corners in f64, in
    /// slot order, and Frame stats count only those drawn; with it off, of
    /// every Instance in use.
    #[test]
    fn the_culling_pass_draws_the_instances_whose_bounds_reach_into_the_frustum() {
        let Some(context) = gpu_context() else {
            return;
        };
        let camera = Camera {
            position: glam::dvec3(100_000.3, 20.0, -70_000.6),
            yaw: 0.4,
            pitch: -0.2,
            ..Camera::new()
        };
        let view_proj = projection_matrix(1.0) * camera.view_matrix();
        let [forward, right] = [camera.forward(), camera.right()].map(glam::Vec3::as_dvec3);
        // Per plane of the frustum, x ≥ −w, x ≤ w, y ≥ −w, y ≤ w and the near
        // plane z ≤ w, with no far plane (ADR 0015), how far inside it in
        // clip space the box's corner farthest inside lies: the box is
        // outside where one is negative.
        let planes = [
            [1.0, 0.0, 0.0],
            [-1.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
            [0.0, -1.0, 0.0],
            [0.0, 0.0, -1.0],
        ];
        let reaches = |pivot: glam::DVec3, rotation_scale: glam::Mat3| {
            planes.map(|[x, y, z]| {
                (0..8)
                    .map(|corner: usize| {
                        let bound = |axis: usize| TRIANGLE_BOUNDS[(corner >> axis) & 1][axis];
                        let local = glam::vec3(bound(0), bound(1), bound(2)).as_dvec3();
                        let position = rotation_scale.as_dmat3() * local + pivot - camera.position;
                        glam::dvec4(x, y, z, 1.0).dot(view_proj.as_dmat4() * position.extend(1.0))
                    })
                    .fold(f64::MIN, f64::max)
            })
        };
        // Uniform in [0, 1), from a fixed-seed generator.
        let mut seed: u64 = 0x5eed;
        let mut random = move || {
            seed = seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            (seed >> 11) as f64 / (1u64 << 53) as f64
        };
        let placed: Vec<(glam::DVec3, glam::Mat3, [f64; 5])> = [
            // Within the near plane alone, 5 cm ahead.
            (camera.position + forward * 0.05, 0.01),
            // Around the camera, its centre behind it.
            (camera.position - forward, 8.0),
        ]
        .map(|(pivot, scale)| (pivot, glam::Mat3::from_diagonal(glam::Vec3::splat(scale))))
        .into_iter()
        .chain(std::iter::from_fn(|| {
            let distance = 46.0 * random() - 6.0;
            let [across, along_up] =
                [(); 2].map(|_| (0.7 * distance.abs() + 3.0) * (2.0 * random() - 1.0));
            let pivot = camera.position
                + forward * distance
                + right * across
                + right.cross(forward) * along_up;
            let [axis, scale] =
                [(); 2].map(|_| glam::Vec3::from_array([(); 3].map(|_| random() as f32)));
            let rotation = glam::Quat::from_axis_angle(
                (2.0 * axis - 1.0).try_normalize().unwrap_or(glam::Vec3::Y),
                std::f32::consts::TAU * random() as f32,
            );
            Some((
                pivot,
                glam::Mat3::from_quat(rotation) * glam::Mat3::from_diagonal(0.2 + 2.8 * scale),
            ))
        }))
        .map(|(pivot, rotation_scale)| (pivot, rotation_scale, reaches(pivot, rotation_scale)))
        // At least 1e-3 from every plane, past what f32 rounding moves, so
        // no verdict is a tie.
        .filter(|(_, _, reaches)| reaches.iter().all(|reach| reach.abs() > 1e-3))
        .take(1000)
        .collect();
        // Every 97th slot freed.
        let freed = |slot: usize| slot % 97 == 50;
        let culled_by_each_plane_alone = (0..5).map(|plane| {
            (0..placed.len())
                .filter(|&slot| {
                    !freed(slot)
                        && (0..5).all(|other| (placed[slot].2[other] < 0.0) == (other == plane))
                })
                .count()
        });
        assert!(
            culled_by_each_plane_alone.clone().all(|count| count > 0),
            "{:?}",
            culled_by_each_plane_alone.collect::<Vec<_>>()
        );

        let (anchor, offset) = anchor_and_offset(camera.position);
        for switches in [
            RenderSwitches::default(),
            RenderSwitches {
                culling: false,
                ..RenderSwitches::default()
            },
        ] {
            let mut renderer = Renderer::new(&context, TARGET_FORMAT, SIZE, SIZE, switches);
            let red = emissive_material(&mut renderer, [1.0, 0.0, 0.0]);
            let mesh = load_triangles(&mut renderer, &[[0.0, 0.0]], &[Some(red)]);
            let instances = (0..placed.len())
                .map(|slot| {
                    let (pivot, rotation_scale, _) = placed[slot];
                    let (anchor, offset) = anchor_and_offset(pivot);
                    InstanceData {
                        rotation_scale: padded_columns(rotation_scale),
                        anchor,
                        offset,
                        mesh: if freed(slot) { NO_MESH } else { mesh.index },
                        ..instance(mesh, NO_MATERIAL, [0.0, 0.0])
                    }
                })
                .collect();
            let frame = FrameData {
                camera: CameraUniform {
                    view_proj: view_proj.to_cols_array_2d(),
                    anchor,
                    offset,
                    ..CameraUniform::default()
                },
                ..frame_of(instances)
            };
            let (_, _, gpu) = render_frame(&context, &mut renderer, &frame, SIZE, SIZE);

            // The frame's draw holds a triangle per Instance drawn, each a
            // Meshlet record naming its slot.
            let records = read_storage::<[u32; 3]>(
                &context,
                renderer.culling_pass.meshlet_records(),
                gpu.triangles_drawn as usize,
            );
            let expected: Vec<u32> = (0..placed.len())
                .filter(|&slot| {
                    !freed(slot)
                        && (!switches.culling || placed[slot].2.iter().all(|&reach| reach > 0.0))
                })
                .map(|slot| slot as u32)
                .collect();
            // Frame stats count the Instances drawn, so those culled show.
            assert_eq!(gpu.instances_drawn as usize, expected.len(), "{switches:?}");
            let drawn_slots: Vec<u32> = records.iter().map(|record| record[0]).collect();
            assert_eq!(drawn_slots, expected, "{switches:?}");
        }
    }

    /// Instances of a Mesh of four Meshlets, of 124, 7, 60 and 1 triangles
    /// over two Primitives, in more slots than a block of the culling pass's
    /// scans holds, every third outside the target and one freed, half with
    /// their Material overridden. Each frame's draw holds, in slot order
    /// within each phase, a Meshlet record per Meshlet of each Instance drawn
    /// and its triangles' cooked corners, each packed with its record:
    /// culling off, every Instance in use, in phase one; culling on, those in
    /// view, in phase two the first frame, when none was visible before; and
    /// the next frame, when every fifth enters the view, those visible before
    /// in phase one, then those entering in phase two, after them.
    #[test]
    fn the_draw_holds_each_drawn_instances_meshlets_and_their_cooked_corners_in_slot_order() {
        let Some(context) = gpu_context() else {
            return;
        };
        const SLOTS: u32 = 300;
        let triangle_counts = [[124, 7], [60, 1]];
        let vertex = |corner: u32| {
            let angle = corner as f32 * std::f32::consts::TAU / 63.0;
            CookedVertex {
                position: [0.3 * angle.cos(), 0.3 * angle.sin(), 0.5],
                uv: [0.0, 0.0],
                qtangent: [0, 0, 0, i16::MAX],
            }
        };
        // Each Meshlet's triangle t takes three of 63 vertices from t on, so
        // every triangle's corners differ from its neighbours'.
        let meshlet = |triangles: u32| CookedMeshlet {
            vertices: (0..63).collect(),
            triangles: (0..triangles)
                .map(|triangle| [0, 1, 2].map(|corner| ((triangle + corner) % 63) as u8))
                .collect(),
        };
        let mut first_index = 0;
        let primitives: Vec<CookedPrimitive> = triangle_counts
            .iter()
            .map(|counts| {
                let index_count = 3 * counts.iter().sum::<u32>();
                let primitive = CookedPrimitive {
                    first_index,
                    index_count,
                    material: None,
                    texel_density: 0.0,
                    thin_radius_metres: None,
                    meshlets: counts.iter().map(|&count| meshlet(count)).collect(),
                };
                first_index += index_count;
                primitive
            })
            .collect();
        let meshlets: Vec<&CookedMeshlet> = primitives
            .iter()
            .flat_map(|primitive| &primitive.meshlets)
            .collect();
        let indices = meshlets
            .iter()
            .flat_map(|meshlet| meshlet.triangles.iter().flatten())
            .map(|&corner| u32::from(corner))
            .collect();
        let cooked = CookedMesh {
            vertices: (0..63).map(vertex).collect(),
            indices,
            primitives: primitives.clone(),
            coarser_lods: Vec::new(),
            bounds: TRIANGLE_BOUNDS,
        };
        let freed = |slot: u32| slot == 100;
        let in_view = |slot: u32| slot % 3 != 2;
        let entering = |slot: u32| slot.is_multiple_of(5) && in_view(slot);

        for (culling, frame_count) in [(false, 1), (true, 1), (true, 2)] {
            let switches = RenderSwitches {
                culling,
                ..RenderSwitches::default()
            };
            let mut renderer = Renderer::new(&context, TARGET_FORMAT, SIZE, SIZE, switches);
            let red = emissive_material(&mut renderer, [1.0, 0.0, 0.0]);
            let green = emissive_material(&mut renderer, [0.0, 1.0, 0.0]);
            let mesh = load(
                &mut renderer.mesh_pool,
                &mut renderer.load_staging,
                &cooked,
                &[Some(green); 2],
            )
            .expect("the Mesh fits");
            let material_of = |slot: u32| {
                if slot.is_multiple_of(2) {
                    red.index()
                } else {
                    NO_MATERIAL
                }
            };
            // In the first of two frames the entering Instances are outside
            // the target.
            let frame = |frame: u32| {
                frame_of(
                    (0..SLOTS)
                        .map(|slot| {
                            let shown =
                                in_view(slot) && !(frame + 1 < frame_count && entering(slot));
                            InstanceData {
                                mesh: if freed(slot) { NO_MESH } else { mesh.index },
                                ..instance(
                                    mesh,
                                    material_of(slot),
                                    if shown { [0.0, 0.0] } else { [5.0, 5.0] },
                                )
                            }
                        })
                        .collect(),
                )
            };
            for frame in (0..frame_count).map(frame) {
                render_frame(&context, &mut renderer, &frame, SIZE, SIZE);
            }

            // Phase one, then phase two, each in slot order.
            let phase = |slot: u32| match (culling, frame_count) {
                (false, _) => 1,
                (true, 1) => 2,
                _ => 1 + u32::from(entering(slot)),
            };
            let mut drawn_slots: Vec<u32> = (0..SLOTS)
                .filter(|&slot| !freed(slot) && (!culling || in_view(slot)))
                .collect();
            drawn_slots.sort_by_key(|&slot| (phase(slot), slot));
            let mut expected_records = Vec::new();
            let mut expected_indices = Vec::new();
            for slot in drawn_slots {
                for (meshlet_in_mesh, meshlet) in meshlets.iter().enumerate() {
                    let record = expected_records.len() as u32;
                    let material = material_of(slot);
                    let material = if material == NO_MATERIAL {
                        green.index()
                    } else {
                        material
                    };
                    expected_records.push((slot, meshlet_in_mesh as u32, material));
                    expected_indices.extend(meshlet.triangles.iter().flatten().map(|&corner| {
                        (record << MESHLET_MAX_VERTICES.ilog2()) | u32::from(corner)
                    }));
                }
            }
            let draw =
                read_storage::<FrameDraw>(&context, renderer.culling_pass.frame_draw(), 1)[0];
            let records = read_storage::<[u32; 3]>(
                &context,
                renderer.culling_pass.meshlet_records(),
                expected_records.len(),
            );
            let first_meshlet = records[0][1];
            let records: Vec<(u32, u32, u32)> = records
                .iter()
                .map(|&[slot, meshlet, material]| (slot, meshlet - first_meshlet, material))
                .collect();
            let indices = read_storage::<u32>(
                &context,
                renderer.culling_pass.packed_indices(),
                draw.draw.index_count as usize,
            );
            let case = (culling, frame_count);
            assert_eq!(records, expected_records, "{case:?}");
            assert_eq!(indices, expected_indices, "{case:?}");
        }
    }

    /// Four Instances half a metre ahead of the camera, of Meshes whose LODs
    /// hold three triangles, two and one. A pixel of the target, 16 rows of
    /// 32 pixels as created or once resized, spans 2 tan(π/8) / 16 of the
    /// distance, and a
    /// Mesh's bounding sphere, 0.3 √2 in radius, starts 0.0757 m away, so a
    /// LOD error under 3.92 mm draws its LOD: the first Mesh's LOD 1, of
    /// 3.5 mm, and not the second's, of 4.5 mm. The third's, of 2 cm, is
    /// drawn at half the size, where its sphere starts 0.288 m away and its
    /// error of 1 cm is under 14.9 mm; no Mesh's LOD 2, a metre off. A
    /// triangle with no coarser LOD draws itself. Phase two draws them in
    /// the first frame and phase one in the second, the same LODs; and with
    /// a LOD forced each Instance draws it, or the coarsest its Mesh has.
    #[test]
    fn each_instance_draws_the_lod_selected_for_it_in_either_phase_or_the_one_forced() {
        let Some(context) = gpu_context() else {
            return;
        };
        let corners = [
            [-0.3, -0.3],
            [0.3, -0.3],
            [0.3, 0.3],
            [-0.3, 0.3],
            [0.0, 0.0],
        ];
        let primitive = |triangles: &[[u8; 3]]| CookedPrimitive {
            first_index: 0,
            index_count: 3 * triangles.len() as u32,
            material: None,
            texel_density: 0.0,
            thin_radius_metres: None,
            meshlets: vec![CookedMeshlet {
                vertices: (0..corners.len() as u32).collect(),
                triangles: triangles.to_vec(),
            }],
        };
        let indices = |triangles: &[[u8; 3]]| {
            triangles
                .iter()
                .flatten()
                .map(|&corner| u32::from(corner))
                .collect()
        };
        let lods: [&[[u8; 3]]; 3] = [
            &[[0, 1, 4], [1, 2, 4], [2, 3, 4]],
            &[[0, 1, 2], [0, 2, 3]],
            &[[0, 1, 2]],
        ];
        let chain = |first_error_metres: f32| CookedMesh {
            vertices: corners
                .iter()
                .map(|&[x, y]| CookedVertex {
                    position: [x, y, 0.5],
                    uv: [0.0, 0.0],
                    qtangent: [0, 0, 0, i16::MAX],
                })
                .collect(),
            indices: indices(lods[0]),
            primitives: vec![primitive(lods[0])],
            coarser_lods: [(first_error_metres, lods[1]), (1.0, lods[2])]
                .into_iter()
                .map(|(error_metres, triangles)| CookedLod {
                    error_metres,
                    indices: indices(triangles),
                    primitives: vec![primitive(triangles)],
                })
                .collect(),
            bounds: [[-0.3, -0.3, 0.5], [0.3, 0.3, 0.5]],
        };
        // The triangles each slot's Instance draws, frame by frame, on a
        // target created `created_height` pixels high.
        let triangles_drawn = |forced_lod, created_height, frame_count: usize| {
            let switches = RenderSwitches {
                forced_lod,
                ..RenderSwitches::default()
            };
            let mut renderer =
                Renderer::new(&context, TARGET_FORMAT, 2 * SIZE, created_height, switches);
            if created_height != SIZE {
                renderer.resize(2 * SIZE, SIZE);
            }
            let mut load = |cooked: &CookedMesh| {
                load(
                    &mut renderer.mesh_pool,
                    &mut renderer.load_staging,
                    cooked,
                    &[None],
                )
                .expect("the Mesh fits")
            };
            let switching = load(&chain(0.0035));
            let holding = load(&chain(0.0045));
            let halved = load(&chain(0.02));
            let single = load_triangles(&mut renderer, &[[0.0, 0.0]], &[None]);
            let half = padded_columns(glam::Mat3::from_diagonal(glam::Vec3::splat(0.5)));
            let frame = frame_of(vec![
                instance(switching, NO_MATERIAL, [0.0, 0.0]),
                instance(holding, NO_MATERIAL, [0.0, 0.0]),
                InstanceData {
                    rotation_scale: half,
                    offset: [0.0, 0.0, 0.25],
                    ..instance(halved, NO_MATERIAL, [0.0, 0.0])
                },
                instance(single, NO_MATERIAL, [0.0, 0.0]),
            ]);
            (0..frame_count)
                .map(|_| {
                    render_frame(&context, &mut renderer, &frame, 2 * SIZE, SIZE);
                    let draw =
                        read_storage::<FrameDraw>(&context, renderer.culling_pass.frame_draw(), 1)
                            [0];
                    let records = read_storage::<[u32; 3]>(
                        &context,
                        renderer.culling_pass.meshlet_records(),
                        4,
                    );
                    let indices = read_storage::<u32>(
                        &context,
                        renderer.culling_pass.packed_indices(),
                        draw.draw.index_count as usize,
                    );
                    let mut corners_by_slot = [0; 4];
                    for index in indices {
                        let record = index >> MESHLET_MAX_VERTICES.ilog2();
                        corners_by_slot[records[record as usize][0] as usize] += 1;
                    }
                    (
                        corners_by_slot.map(|corners| corners / 3),
                        draw.phase_two_triangles_drawn(),
                    )
                })
                .collect::<Vec<_>>()
        };

        assert_eq!(
            triangles_drawn(None, SIZE, 2),
            [([2, 3, 2, 1], 8), ([2, 3, 2, 1], 0)]
        );
        assert_eq!(triangles_drawn(None, SIZE / 2, 1), [([2, 3, 2, 1], 8)]);
        assert_eq!(triangles_drawn(Some(0), SIZE, 1), [([3, 3, 3, 1], 10)]);
        assert_eq!(triangles_drawn(Some(2), SIZE, 1), [([1, 1, 1, 1], 4)]);
        assert_eq!(triangles_drawn(Some(7), SIZE, 1), [([1, 1, 1, 1], 4)]);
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

    /// Frame data that draws a triangle around the target's centre, black,
    /// unlit and red emissive, loaded into `renderer`'s Mesh pool after a
    /// triangle outside the target, so it is drawn only from past the first
    /// entry of each of the Mesh pool's tables.
    fn triangle_frame(renderer: &mut Renderer) -> FrameData {
        load_triangles(renderer, &[[3.0, 3.0]], &[None]);
        let mesh = load_triangles(renderer, &[[0.0, 0.0]], &[None]);
        let red = emissive_material(renderer, [1.0, 0.0, 0.0]);
        frame_of(vec![instance(mesh, red.index(), [0.0, 0.0])])
    }

    /// A tube 19.5 cm wide, in the width class that ends at 20 cm, out of
    /// view between the floor and a sun 60° off the floor's normal, whose
    /// shadow crosses the floor's middle 29 cm wide at least: three quarters
    /// of the tube's width, its narrowest view, over cos 60°. A pixel at the
    /// floor spans 2 tan(π/8) / 16 of its distance: 11.6 cm at 2.25 m, within
    /// the class, and 25.9 cm at 5 m, past it and narrower than the shadow.
    #[test]
    fn a_thin_primitive_shadows_only_a_receiver_whose_pixel_its_width_class_reaches() {
        let Some(context) = gpu_context() else {
            return;
        };
        let pixels_hidden =
            |floor_distance_metres: f32, thin_radius_metres: Option<f32>, moving: bool| {
                let mut renderer = Renderer::new(
                    &context,
                    TARGET_FORMAT,
                    SIZE,
                    SIZE,
                    RenderSwitches {
                        wait_for_static_tlas: true,
                        ..RenderSwitches::default()
                    },
                );
                let floor = load_quad(&mut renderer);
                let tube = load(
                    &mut renderer.mesh_pool,
                    &mut renderer.load_staging,
                    &tube_mesh(0.0975, thin_radius_metres, 0.0),
                    &[None],
                )
                .expect("the tube fits");
                let lift_metres = 0.5 * floor_distance_metres;
                let sun_angle_radians = 60.0_f32.to_radians();
                let mut frame = FrameData {
                    camera: CameraUniform {
                        view_proj: (projection_matrix(1.0) * Camera::new().view_matrix())
                            .to_cols_array_2d(),
                        exposure: 1.0,
                        ..CameraUniform::default()
                    },
                    light: LightUniform {
                        directional_light_count: 1,
                        ..LightUniform::default()
                    },
                    lights: vec![LightData {
                        offset: [0.0, -sun_angle_radians.sin(), -sun_angle_radians.cos()],
                        ..SUN
                    }],
                    ..frame_of(vec![
                        InstanceData {
                            rotation_scale: padded_columns(glam::Mat3::from_diagonal(glam::vec3(
                                2.0 * floor_distance_metres,
                                2.0 * floor_distance_metres,
                                1.0,
                            ))),
                            offset: [0.0, 0.0, -floor_distance_metres],
                            ..instance(floor, NO_MATERIAL, [0.0, 0.0])
                        },
                        InstanceData {
                            offset: [
                                0.0,
                                lift_metres * sun_angle_radians.tan(),
                                lift_metres - floor_distance_metres,
                            ],
                            ..instance(tube, NO_MATERIAL, [0.0, 0.0])
                        },
                    ])
                };
                if moving {
                    frame.instance_writes = [(0, false), (1, true)]
                        .map(|(slot, moving)| InstanceWrite {
                            first_slot: slot as u32,
                            instances: slot..slot + 1,
                            moving,
                        })
                        .into();
                    frame.moving_instances = vec![MovingInstance {
                        slot: 1,
                        instance: 1,
                    }];
                }
                render_traced_frame(&context, &mut renderer, &mut frame, SIZE, SIZE);
                read_back(&context, renderer.shadow_mask())
                    .expect("the shadow mask read back")
                    .as_chunks::<8>()
                    .0
                    .iter()
                    .filter(|word| word[0] & 1 == 1)
                    .count() as u32
            };
        for moving in [false, true] {
            assert!(pixels_hidden(2.25, Some(0.0975), moving) >= SIZE);
            assert_eq!(pixels_hidden(5.0, Some(0.0975), moving), 0);
            // The same tube, not declared thin, shadows a row at least.
            assert!(pixels_hidden(5.0, None, moving) >= SIZE);
        }
    }

    /// A tube of three faces, 6 m long about the X axis, of `radius_metres`,
    /// its faces turned `roll_degrees` about it.
    fn tube_mesh(
        radius_metres: f32,
        thin_radius_metres: Option<f32>,
        roll_degrees: f32,
    ) -> CookedMesh {
        // Each vertex's normal is radial: the QTangent turns +Z about X onto it.
        let ring = [90.0_f32, -30.0, -150.0].map(|degrees| {
            let angle = (degrees + roll_degrees).to_radians();
            let qtangent = [-(0.5 * angle).sin(), 0.0, 0.0, (0.5 * angle).cos()]
                .map(|part| (part * f32::from(i16::MAX)).round() as i16);
            ([angle.sin(), angle.cos()], qtangent)
        });
        let vertices = [-3.0, 3.0]
            .into_iter()
            .flat_map(|x| {
                ring.map(|([y, z], qtangent)| CookedVertex {
                    position: [x, y * radius_metres, z * radius_metres],
                    uv: [0.0, 0.0],
                    qtangent,
                })
            })
            .collect();
        let triangles = vec![
            [0, 1, 4],
            [0, 4, 3],
            [1, 2, 5],
            [1, 5, 4],
            [2, 0, 3],
            [2, 3, 5],
        ];
        CookedMesh {
            vertices,
            indices: triangles
                .iter()
                .flatten()
                .map(|&corner| u32::from(corner))
                .collect(),
            primitives: vec![CookedPrimitive {
                first_index: 0,
                index_count: 18,
                material: None,
                texel_density: 0.0,
                thin_radius_metres,
                meshlets: vec![CookedMeshlet {
                    vertices: (0..6).collect(),
                    triangles,
                }],
            }],
            coarser_lods: Vec::new(),
            bounds: [
                [-3.0, -radius_metres, -radius_metres],
                [3.0, radius_metres, radius_metres],
            ],
        }
    }

    /// A Thin Primitive a quarter of a pixel wide draws a pixel wide and
    /// keeps one sample of four along its length: in every column of pixels
    /// it crosses, depth is written at a pixel's first sample and at no
    /// other, and the lit pass shades that pixel. One 0.7 of a pixel wide
    /// keeps two, as its three faces draw a third wider than a pixel.
    #[test]
    fn a_thin_primitive_a_quarter_of_a_pixel_wide_keeps_one_sample_of_four_along_its_length() {
        let Some(context) = gpu_context() else {
            return;
        };
        for (width_pixels, kept_samples) in [(0.25, vec![(31, 0)]), (0.7, vec![(30, 3), (31, 0)])] {
            assert_eq!(
                thin_primitive_samples(&context, width_pixels, 31.292, 0.0).0,
                kept_samples
            );
        }
    }

    /// Rolled half a turn, the tube's face towards the camera draws down to
    /// two thirds of a pixel below its centre line, past its Mesh bounds.
    #[test]
    fn a_thin_primitive_above_the_target_is_drawn_where_its_widening_reaches_it() {
        let Some(context) = gpu_context() else {
            return;
        };
        assert_eq!(
            thin_primitive_samples(&context, 0.25, -0.4, 180.0).0,
            vec![(0, 0)]
        );
    }

    /// Under a sixth of a pixel wide a tube keeps no sample, and the frame's
    /// draw holds none of its six triangles.
    #[test]
    fn a_thin_primitive_that_keeps_no_sample_is_not_drawn() {
        let Some(context) = gpu_context() else {
            return;
        };
        for (width_pixels, drawn) in [(0.18, (vec![(31, 0)], 6)), (0.15, (vec![], 0))] {
            assert_eq!(
                thin_primitive_samples(&context, width_pixels, 31.292, 0.0),
                drawn,
                "{width_pixels} of a pixel wide"
            );
        }
    }

    /// The row and sample of each sample a Thin Primitive `width_pixels` wide
    /// keeps in every column of pixels it crosses, its centre line
    /// `centre_row` rows of pixels down the target and its faces turned
    /// `roll_degrees` about it; and the triangles the frame drew.
    fn thin_primitive_samples(
        context: &GpuContext,
        width_pixels: f32,
        centre_row: f32,
        roll_degrees: f32,
    ) -> (Vec<(usize, usize)>, u32) {
        const SIDE: u32 = 64;
        const DISTANCE_METRES: f32 = 10.0;
        let switches = RenderSwitches {
            // The lit pass keeps the depth this reads.
            count_point_lights: true,
            ..RenderSwitches::default()
        };
        let mut renderer = Renderer::new(context, TARGET_FORMAT, SIDE, SIDE, switches);
        let pixel_metres = pixel_size_per_metre(SIDE) * DISTANCE_METRES;
        let radius_metres = 0.5 * width_pixels * pixel_metres;
        let mesh = tube_mesh(radius_metres, Some(radius_metres), roll_degrees);
        let tube = load(
            &mut renderer.mesh_pool,
            &mut renderer.load_staging,
            &mesh,
            &[None],
        )
        .expect("the tube fits");
        let white = emissive_material(&mut renderer, [1.0; 3]);
        // Unrolled, the tube's face towards the camera draws a pixel high,
        // from two thirds of one above its centre line: a centre line 31.292
        // rows down puts row 31's first sample, an eighth of a pixel down it,
        // half way up the face.
        let height_metres = (0.5 * SIDE as f32 - centre_row) * pixel_metres;
        let frame = FrameData {
            camera: CameraUniform {
                view_proj: projection_matrix(1.0).to_cols_array_2d(),
                exposure: 1.0,
                ..CameraUniform::default()
            },
            ..frame_of(vec![InstanceData {
                offset: [0.0, height_metres, -DISTANCE_METRES],
                ..instance(tube, white.index(), [0.0, 0.0])
            }])
        };
        let (image, _, gpu) = render_frame(context, &mut renderer, &frame, SIDE, SIDE);
        let samples = read_depth_samples(context, renderer.bound_targets.render_targets.depth());
        let kept_in = |column: usize| -> Vec<(usize, usize)> {
            (0..SIDE as usize)
                .flat_map(|row| (0..4).map(move |sample| (row, sample)))
                .filter(|&(row, sample)| samples[(row * SIDE as usize + column) * 4 + sample] > 0.0)
                .collect()
        };
        let kept = kept_in(12);
        for column in 12..52 {
            assert_eq!(kept_in(column), kept, "column {column}");
            for &(row, _) in &kept {
                assert_ne!(
                    image.get_pixel(column as u32, row as u32),
                    image.get_pixel(0, 0),
                    "column {column}, row {row}"
                );
            }
        }
        (kept, gpu.triangles_drawn)
    }

    /// A square Instance facing the camera, placed so that a pixel wide it
    /// covers one pixel: a pixel wide it keeps that pixel's four samples;
    /// narrower, it still draws a pixel wide and keeps the samples nearest
    /// its true area's share of four; under an eighth of a pixel's area it
    /// is not drawn.
    #[test]
    fn an_instance_narrower_than_a_pixel_draws_a_pixel_wide_and_keeps_its_areas_share_of_samples() {
        let Some(context) = gpu_context() else {
            return;
        };
        const SIDE: u32 = 64;
        const DISTANCE_METRES: f32 = 10.0;
        let switches = RenderSwitches {
            // The lit pass keeps the depth this reads.
            count_point_lights: true,
            ..RenderSwitches::default()
        };
        let pixel_metres = pixel_size_per_metre(SIDE) * DISTANCE_METRES;
        for (width_pixels, kept_samples) in [
            (1.0, vec![0, 1, 2, 3]),
            (0.5_f32.sqrt(), vec![0, 3]),
            (0.5, vec![0]),
            (0.3, vec![]),
        ] {
            let mut renderer = Renderer::new(&context, TARGET_FORMAT, SIDE, SIDE, switches);
            let quad = load_quad(&mut renderer);
            let white = emissive_material(&mut renderer, [1.0; 3]);
            let scale = glam::Mat3::from_diagonal(glam::Vec3::splat(width_pixels * pixel_metres));
            let frame = FrameData {
                camera: CameraUniform {
                    view_proj: projection_matrix(1.0).to_cols_array_2d(),
                    exposure: 1.0,
                    ..CameraUniform::default()
                },
                ..frame_of(vec![InstanceData {
                    rotation_scale: padded_columns(scale),
                    offset: [0.5 * pixel_metres, 0.5 * pixel_metres, -DISTANCE_METRES],
                    ..instance(quad, white.index(), [0.0, 0.0])
                }])
            };
            // Twice: phase two draws it in the first frame, phase one in the next.
            render_frame(&context, &mut renderer, &frame, SIDE, SIDE);
            let (image, _, gpu) = render_frame(&context, &mut renderer, &frame, SIDE, SIDE);
            let samples =
                read_depth_samples(&context, renderer.bound_targets.render_targets.depth());
            let kept: Vec<(usize, usize)> = samples
                .iter()
                .enumerate()
                .filter(|&(_, &depth)| depth > 0.0)
                .map(|(index, _)| (index / 4, index % 4))
                .collect();
            let pixel_index = 31 * SIDE as usize + 32;
            let expected: Vec<(usize, usize)> = kept_samples
                .iter()
                .map(|&sample| (pixel_index, sample))
                .collect();
            assert_eq!(kept, expected, "{width_pixels} of a pixel wide");
            assert_eq!(gpu.instances_drawn, u32::from(!kept_samples.is_empty()));
            assert_eq!(
                image.get_pixel(32, 31) == image.get_pixel(0, 0),
                kept_samples.is_empty(),
                "{width_pixels} of a pixel wide"
            );
        }
    }

    /// A black plane whose two 500 m halves, a Primitive each, emit 100, 200
    /// and 400 cd/m² and 400, 200 and 100 cd/m², drawn under no light, and the
    /// same overridden by a Material that emits 500, 8,000 and 3,000 cd/m²:
    /// the Probe 0.5 m above the middle of either half holds from below, in
    /// each channel, π times that half's luminance, and π times the
    /// override's, within 2%.
    #[test]
    fn a_probe_facing_an_emissive_plane_holds_pi_times_its_luminance() {
        let Some(context) = gpu_context() else {
            return;
        };
        let emitted = [[100.0, 200.0, 400.0], [400.0, 200.0, 100.0]];
        let overriding = [500.0, 8_000.0, 3_000.0];
        for (overriding, across_metres, luminance) in [
            (None, 250.5, emitted[0]),
            (None, -249.5, emitted[1]),
            (Some(overriding), 0.5, overriding),
        ] {
            let mut renderer = renderer_with_probes(&context);
            let halves = emitted.map(|emissive| Some(emissive_material(&mut renderer, emissive)));
            let plane = load_halves(&mut renderer, &halves);
            let facing_up = glam::Mat3::from_rotation_x(-std::f32::consts::FRAC_PI_2);
            let wide = glam::Mat3::from_diagonal(glam::vec3(1_000.0, 1_000.0, 1.0));
            let material_id = overriding.map_or(NO_MATERIAL, |emissive| {
                emissive_material(&mut renderer, emissive).index()
            });
            let mut frame = frame_of(vec![InstanceData {
                rotation_scale: padded_columns(facing_up * wide),
                normal_matrix: padded_columns(facing_up),
                ..instance(plane, material_id, [across_metres, -0.5])
            }]);
            render_traced_frame(&context, &mut renderer, &mut frame, 8, 8);
            frame.instance_writes.clear();
            for _ in 2..9 {
                render_frame(&context, &mut renderer, &frame, 8, 8);
            }
            let irradiance = renderer.probe_irradiance().expect("the Probes are on");
            let texels = read_back(&context, irradiance).expect("read back failed");
            // The Probe half a metre past the middle along each axis, and the
            // texels either side of the middle of its map's -Y edge.
            let [across, levels, deep] = PROBE_COUNTS.map(|count| count as usize);
            let probe = (levels / 2 * deep + deep / 2) * across + across / 2;
            let from_below =
                &irradiance_by_probe(&texels, CascadePlace::about([0; 3], [0.0; 3], 1.0))[probe]
                    [3..5];
            for (channel, luminance) in luminance.into_iter().enumerate() {
                let held = (from_below[0][channel] + from_below[1][channel]) / 2.0;
                let expected = std::f32::consts::PI * luminance;
                assert!(
                    (held / expected - 1.0).abs() < 0.02,
                    "{overriding:?}: {from_below:?} lx from below, channel {channel} of {expected}"
                );
            }
        }
    }

    /// With a sky and nothing to hit, every ray of a Probe update misses and
    /// holds the sky the lit pass draws toward it, without the sun's disc:
    /// the sky-view table's four texels about that direction, weighed in f64
    /// as the sampler weighs them, times the sun's illuminance at the top of
    /// the atmosphere, within 0.1%: twice the largest difference the M4 Pro
    /// reads, 0.048%, the floor that the GPU's filtering and its table
    /// coordinates, found in f32, leave.
    #[test]
    fn a_probe_ray_that_misses_holds_the_cameras_sky_in_its_direction() {
        let Some(context) = gpu_context() else {
            return;
        };
        let mut renderer = renderer_with_probes(&context);
        let (sun_transform, _) = ReferenceScene::Town.sun();
        let toward_sun = -(sun_transform.rotation * glam::Vec3::NEG_Z);
        let mut frame = frame_of(Vec::new());
        frame.light.has_sky = 1;
        frame.sky = Some(SkyUniform {
            toward_sun: toward_sun.to_array(),
            ..SkyUniform::default()
        });
        render_frame(&context, &mut renderer, &frame, 8, 8);
        let probe_update = renderer.probe_update.as_ref().expect("the Probes are on");
        let rays: Vec<[f32; 4]> = read_storage(
            &context,
            probe_update.rays(),
            (PROBE_RAYS * PROBES_PER_FRAME) as usize,
        );
        let [width, height] = SKY_VIEW_SIZE;
        let texels = table_texels(&context, renderer.sky_pass.sky_view(), [width, height, 1]);
        let directions = probe_ray_directions();
        for (index, ray) in rays.iter().enumerate() {
            let [x, y, z, _] = directions[index % PROBE_RAYS as usize].map(f64::from);
            let direction = glam::dvec3(x, y, z);
            let expected = sky_view_sample(&texels, direction, toward_sun.as_dvec3());
            assert_eq!(ray[3], PROBE_MISS, "ray {index} toward {direction}");
            for channel in 0..3 {
                assert!(
                    (f64::from(ray[channel]) / expected[channel] - 1.0).abs() < 1e-3,
                    "ray {index} toward {direction}: {ray:?}, the sky's {expected:?}"
                );
            }
        }
    }

    /// A Probe ray's mark of a miss, `probes.wgsl`'s `PROBE_MISS`.
    const PROBE_MISS: f32 = 1e30;

    /// The sky toward `direction` from a camera on the ground under a sun
    /// toward `toward_sun`, cd/m², from the sky-view table's `texels` as
    /// `sky_view.wgsl` reads them, by the coordinates `sky_view_uv` gives and
    /// a bilinear filter clamped to the edge, in f64.
    fn sky_view_sample(
        texels: &[[f32; 4]],
        direction: glam::DVec3,
        toward_sun: glam::DVec3,
    ) -> [f64; 3] {
        let [width, height] = SKY_VIEW_SIZE.map(f64::from);
        let planet = f64::from(PLANET_RADIUS_KM);
        let radius = planet + 0.001;
        let horizon_dip = ((radius * radius - planet * planet).sqrt() / radius).acos();
        let horizon_zenith = std::f64::consts::PI - horizon_dip;
        let zenith = direction.y.clamp(-1.0, 1.0).acos();
        let unit_v = if zenith < horizon_zenith {
            0.5 * (1.0 - (1.0 - zenith / horizon_zenith).max(0.0).sqrt())
        } else {
            0.5 * ((zenith - horizon_zenith) / horizon_dip).max(0.0).sqrt() + 0.5
        };
        let flat = glam::dvec2(direction.x, direction.z);
        let sun_flat = glam::dvec2(toward_sun.x, toward_sun.z);
        let lengths = flat.length() * sun_flat.length();
        let azimuth_cosine = if lengths > 1e-8 {
            flat.dot(sun_flat) / lengths
        } else {
            1.0
        };
        let unit_u = (0.5 - 0.5 * azimuth_cosine).clamp(0.0, 1.0).sqrt();
        let texel_position = |unit: f64, size: f64| {
            let coordinate = 0.5 / size + unit * (1.0 - 1.0 / size);
            coordinate * size - 0.5
        };
        let (column, row) = (
            texel_position(unit_u, width),
            texel_position(unit_v, height),
        );
        let clamped = |index: f64, size: f64| index.clamp(0.0, size - 1.0) as usize;
        let texel = |column: f64, row: f64| {
            texels[clamped(row, height) * width as usize + clamped(column, width)]
        };
        let (left, top) = (column.floor(), row.floor());
        let (across, down) = (column - left, row - top);
        let corners = [
            (texel(left, top), (1.0 - across) * (1.0 - down)),
            (texel(left + 1.0, top), across * (1.0 - down)),
            (texel(left, top + 1.0), (1.0 - across) * down),
            (texel(left + 1.0, top + 1.0), across * down),
        ];
        std::array::from_fn(|channel| {
            corners
                .iter()
                .map(|(texel, weight)| weight * f64::from(texel[channel]))
                .sum::<f64>()
                * f64::from(TOP_OF_ATMOSPHERE_ILLUMINANCE)
        })
    }

    /// Over frames that update the Probes above an emissive plane, each texel
    /// of a map's gutter holds the bits of the texel the octahedron's fold
    /// mirrors past its edge, and one past a corner the opposite corner's, in
    /// the irradiance and depth moments alike.
    #[test]
    fn each_gutter_texel_holds_the_bits_of_the_texel_its_edge_mirrors() {
        let Some(context) = gpu_context() else {
            return;
        };
        let mut renderer = renderer_with_probes(&context);
        let emissive = Some(emissive_material(&mut renderer, [100.0, 200.0, 400.0]));
        let plane = load_triangles(&mut renderer, &[[0.0; 2]; 2], &[emissive, emissive]);
        let facing_up = glam::Mat3::from_rotation_x(-std::f32::consts::FRAC_PI_2);
        let wide = glam::Mat3::from_diagonal(glam::vec3(1_000.0, 1_000.0, 1.0));
        let mut frame = frame_of(vec![InstanceData {
            rotation_scale: padded_columns(facing_up * wide),
            normal_matrix: padded_columns(facing_up),
            ..instance(plane, NO_MATERIAL, [0.0, -0.5])
        }]);
        render_traced_frame(&context, &mut renderer, &mut frame, 8, 8);
        frame.instance_writes.clear();
        for _ in 2..9 {
            render_frame(&context, &mut renderer, &frame, 8, 8);
        }
        let textures = [
            (renderer.probe_irradiance(), IRRADIANCE_SIDE_TEXELS),
            (renderer.probe_depth_moments(), DEPTH_MOMENTS_SIDE_TEXELS),
        ];
        for (texture, side) in textures {
            let texture = texture.expect("the Probes are on");
            let texels = read_back(&context, texture).expect("read back failed");
            let texel_bytes = texels.len() / (texture.width() * texture.height()) as usize;
            let texel = |column: usize, row: usize| {
                let start = (row * texture.width() as usize + column) * texel_bytes;
                &texels[start..start + texel_bytes]
            };
            let (side, padded) = (side as usize, side as usize + 2);
            let last = side - 1;
            let mut lit_gutters = 0;
            for map_row in 0..texture.height() as usize / padded {
                for map_column in 0..texture.width() as usize / padded {
                    for gutter_row in 0..padded {
                        for gutter_column in 0..padded {
                            let inside = |index: usize| (1..=side).contains(&index);
                            if inside(gutter_column) && inside(gutter_row) {
                                continue;
                            }
                            let clamped = |index: usize| index.clamp(1, side) - 1;
                            let [column, row] = match [inside(gutter_column), inside(gutter_row)] {
                                [false, true] => [clamped(gutter_column), last - (gutter_row - 1)],
                                [true, false] => [last - (gutter_column - 1), clamped(gutter_row)],
                                _ => [last - clamped(gutter_column), last - clamped(gutter_row)],
                            };
                            let at = |column: usize, row: usize| {
                                texel(map_column * padded + column, map_row * padded + row)
                            };
                            let held = at(gutter_column, gutter_row);
                            assert_eq!(
                                held,
                                at(column + 1, row + 1),
                                "map {map_column}, {map_row} of {side}: gutter texel \
                                 {gutter_column}, {gutter_row}"
                            );
                            lit_gutters += usize::from(held.iter().any(|&byte| byte != 0));
                        }
                    }
                }
            }
            assert!(
                lit_gutters > 0,
                "no gutter of the maps {side} wide holds anything"
            );
        }
    }

    /// A frame that writes no Instance and loses its upload, on the turn of the
    /// two levels under an emissive plane, updates no Probe, and the frames
    /// after it leave the Probes what they leave them with no such frame.
    #[test]
    fn a_frame_whose_upload_is_lost_updates_no_probes() {
        let Some(context) = gpu_context() else {
            return;
        };
        let probes_after = |losing_a_frame: bool| {
            let mut renderer = renderer_with_probes(&context);
            let plane = load_quad(&mut renderer);
            let emissive = emissive_material(&mut renderer, [1_000.0; 3]);
            let mut frame = frame_of(vec![wide_plane(plane, emissive, 0.25)]);
            render_frame(&context, &mut renderer, &frame, 8, 8);
            frame.instances.clear();
            frame.instance_writes.clear();
            for frame_number in 1..8 {
                if losing_a_frame && frame_number == 3 {
                    renderer.frame_staging.fail_next_map();
                    let (_, recorder, _) = render_frame(&context, &mut renderer, &frame, 8, 8);
                    assert_eq!(recorder.counters.uploaded_bytes, 0);
                    assert_eq!(recorder.counters.probes_updated, [0; 4]);
                }
                let (_, recorder, _) = render_frame(&context, &mut renderer, &frame, 8, 8);
                assert_eq!(recorder.counters.probes_updated, [2_048, 0, 0, 0]);
            }
            probe_textures(&context, &renderer)
        };
        assert!(probes_after(true) == probes_after(false));
    }

    /// Between planes 9 m above and below the Cascade's centre that emit 1,000
    /// cd/m² each, a Probe 0.5 m below it, whose every ray hits one past the
    /// 2 m a depth is held to: no ray gives it a sample on its first update,
    /// in the frame that frees the planes' slots, so its second holds π times
    /// the luminance and the moments of 2 m, 2 and 4, as a first one would.
    /// Once the planes emit 3,000 cd/m², its third moves it nine tenths of the way.
    #[test]
    fn a_probe_no_ray_gave_a_sample_takes_its_first_sampled_update_whole() {
        let Some(context) = gpu_context() else {
            return;
        };
        let mut renderer = renderer_with_probes(&context);
        let plane = load_quad(&mut renderer);
        let [dim, bright] =
            [1_000.0, 3_000.0].map(|emissive| emissive_material(&mut renderer, [emissive; 3]));
        let planes = |material| [-9.0, 9.0].map(|height| wide_plane(plane, material, height));
        let freed = planes(dim).map(|instance| InstanceData {
            mesh: NO_MESH,
            ..instance
        });
        let mut writes = [
            (0, planes(dim)),
            (3, freed),
            (4, planes(dim)),
            (37, planes(bright)),
        ]
        .into_iter()
        .peekable();
        let [across, levels, deep] = PROBE_COUNTS.map(|count| count as usize);
        let probe = ((levels / 2 - 1) * deep + deep / 2) * across + across / 2;
        for frame_number in 0..49 {
            let write = writes.next_if(|&(frame, _)| frame == frame_number);
            let mut frame = frame_of(write.map_or(Vec::new(), |(_, planes)| planes.to_vec()));
            frame.instance_slot_count = 2;
            render_frame(&context, &mut renderer, &frame, 8, 8);
            let luminance = match frame_number {
                36 => 1_000.0,
                48 => 2_800.0,
                _ => continue,
            };
            let [irradiance, depth_moments] = probe_textures(&context, &renderer);
            let near = |held: f32, expected: f32| (held / expected - 1.0).abs() < 0.001;
            let place = CascadePlace::about([0; 3], [0.0; 3], 1.0);
            let irradiance_lux = std::f32::consts::PI * luminance;
            for texel in &irradiance_by_probe(&irradiance, place)[probe] {
                assert!(
                    texel.iter().all(|&held| near(held, irradiance_lux)),
                    "frame {frame_number}: {texel:?} lx of {irradiance_lux}"
                );
            }
            for &[mean, mean_square] in &depth_moments_by_probe(&depth_moments, place)[probe] {
                assert!(
                    near(mean, 2.0) && near(mean_square, 4.0),
                    "frame {frame_number}: {mean} m, {mean_square} m²"
                );
            }
        }
    }

    /// An 8 m cube room about the Cascade's centre, closed and under no light,
    /// whose six walls reflect a quarter of what reaches them and whose ceiling
    /// also emits 1,200 cd/m². By the cube's symmetry the ceiling fills a sixth
    /// of what all its Probes see, so with black walls they hold π × 1,200 / 6 lx
    /// on average; each bounce brings a quarter of the one before, and the series
    /// sums to that over 1 - 1/4: 628 and 838 lx. Both within 2%, as the 128 rays
    /// and the cages only sample the walls, and every value finite. On the M4 Pro
    /// they read 626 and 846.
    #[test]
    fn the_probes_of_a_closed_room_hold_its_first_bounce_over_one_minus_its_albedo() {
        let Some(context) = gpu_context() else {
            return;
        };
        let mean_irradiance_lux = |albedo: f32, frames: u32| {
            let mut renderer = renderer_with_probes(&context);
            let wall = load_quad(&mut renderer);
            let [plain, emissive] = [0.0, 1_200.0]
                .map(|emissive| flat_material(&mut renderer, [albedo; 3], [emissive; 3]).index());
            let turns = [
                (
                    glam::Mat3::from_rotation_x(std::f32::consts::FRAC_PI_2),
                    emissive,
                ),
                (
                    glam::Mat3::from_rotation_x(-std::f32::consts::FRAC_PI_2),
                    plain,
                ),
                (
                    glam::Mat3::from_rotation_y(std::f32::consts::FRAC_PI_2),
                    plain,
                ),
                (
                    glam::Mat3::from_rotation_y(-std::f32::consts::FRAC_PI_2),
                    plain,
                ),
                (glam::Mat3::from_rotation_y(std::f32::consts::PI), plain),
                (glam::Mat3::IDENTITY, plain),
            ];
            let walls = turns.map(|(turn, material_id)| InstanceData {
                rotation_scale: padded_columns(turn * 8.0),
                normal_matrix: padded_columns(turn),
                offset: (turn * glam::vec3(0.0, 0.0, -4.0)).to_array(),
                ..instance(wall, material_id, [0.0; 2])
            });
            let mut frame = frame_of(walls.to_vec());
            render_frame(&context, &mut renderer, &frame, 8, 8);
            frame.instance_writes.clear();
            for _ in 1..frames {
                render_frame(&context, &mut renderer, &frame, 8, 8);
            }
            let [irradiance, _] = probe_textures(&context, &renderer);
            let probes =
                irradiance_by_probe(&irradiance, CascadePlace::about([0; 3], [0.0; 3], 1.0));
            let [across, levels, deep] = PROBE_COUNTS.map(|count| count as usize);
            let inside =
                |index: usize, count: usize| (count / 2 - 4..count / 2 + 4).contains(&index);
            let room: Vec<f32> = (probes.iter().enumerate())
                .filter(|&(probe, _)| {
                    inside(probe % across, across)
                        && inside(probe / across % deep, deep)
                        && inside(probe / (across * deep), levels)
                })
                .flat_map(|(_, texels)| texels.iter().flatten().copied())
                .collect();
            assert_eq!(room.len(), 8 * 8 * 8 * 64 * 3);
            assert!(room.iter().all(|lux| lux.is_finite()));
            room.iter().sum::<f32>() / room.len() as f32
        };
        let first_lux = std::f32::consts::PI * 1_200.0 / 6.0;
        for (albedo, frames, expected_lux) in
            [(0.0, 16, first_lux), (0.25, 129, first_lux / (1.0 - 0.25))]
        {
            let held_lux = mean_irradiance_lux(albedo, frames);
            assert!(
                (held_lux / expected_lux - 1.0).abs() < 0.02,
                "walls of albedo {albedo}: {held_lux} lx of {expected_lux}"
            );
        }
    }

    fn renderer_with_probes(context: &GpuContext) -> Renderer {
        let switches = RenderSwitches {
            probes: true,
            wait_for_static_tlas: true,
            ..RenderSwitches::default()
        };
        Renderer::new(context, TARGET_FORMAT, 8, 8, switches)
    }

    /// The texels of the Probes' irradiance and depth moments.
    fn probe_textures(context: &GpuContext, renderer: &Renderer) -> [Vec<u8>; 2] {
        [renderer.probe_irradiance(), renderer.probe_depth_moments()].map(|texture| {
            let texture = texture.expect("the Probes are on");
            read_back(context, texture).expect("read back failed")
        })
    }

    /// A 4 km square of `quad` at `height`, facing the Cascade's centre.
    fn wide_plane(quad: MeshHandle, material: MaterialHandle, height: f32) -> InstanceData {
        let quarter_turn = std::f32::consts::FRAC_PI_2 * height.signum();
        let facing_centre = glam::Mat3::from_rotation_x(quarter_turn);
        InstanceData {
            rotation_scale: padded_columns(facing_centre * 4_000.0),
            normal_matrix: padded_columns(facing_centre),
            ..instance(quad, material.index(), [0.0, height])
        }
    }

    /// A grey cuboid of `quad`s about `centre`, `size` wide on each axis,
    /// each face facing out.
    fn cuboid(
        quad: MeshHandle,
        material: MaterialHandle,
        centre: glam::Vec3,
        size: glam::Vec3,
    ) -> Vec<InstanceData> {
        let axes = [glam::Vec3::X, glam::Vec3::Y, glam::Vec3::Z];
        let normals = axes.into_iter().flat_map(|axis| [axis, -axis]);
        normals
            .map(|normal| {
                let rotation =
                    glam::Mat3::from_quat(glam::Quat::from_rotation_arc(glam::Vec3::Z, normal));
                let across = (rotation * glam::Vec3::X).abs().dot(size);
                let up = (rotation * glam::Vec3::Y).abs().dot(size);
                let scale = glam::Mat3::from_diagonal(glam::vec3(across, up, 1.0));
                InstanceData {
                    rotation_scale: padded_columns(rotation * scale),
                    normal_matrix: padded_columns(rotation),
                    offset: (centre + normal * normal.abs().dot(size) / 2.0).to_array(),
                    ..instance(quad, material.index(), [0.0; 2])
                }
            })
            .collect()
    }

    /// Each finest Probe's place, in metres from the camera at the origin, and
    /// its word, read back.
    fn finest_probe_words(context: &GpuContext, renderer: &Renderer) -> Vec<(glam::Vec3, u32)> {
        let states = renderer.probe_states().expect("the Probes are on");
        let bytes = u64::from(PROBE_COUNT) * size_of::<u32>() as u64;
        let buffer = context.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Probe States Read-back"),
            size: bytes,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = context
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        encoder.copy_buffer_to_buffer(states, 0, &buffer, 0, bytes);
        crate::capture::submit_and_map(context, encoder, &buffer).expect("read back failed");
        let words: Vec<u32> =
            bytemuck::cast_slice(&buffer.get_mapped_range(..).expect("mapped")).to_vec();
        let counts = glam::UVec3::from(PROBE_COUNTS);
        let place = CascadePlace::about([0; 3], [0.0; 3], CASCADE_SPACINGS_METRES[0]);
        let scroll = glam::UVec3::from(place.scroll());
        let first = place.first_probe().as_vec3();
        (words.into_iter().enumerate())
            .map(|(index, word)| {
                let index = index as u32;
                let stored = glam::uvec3(
                    index % counts.x,
                    index / (counts.x * counts.z),
                    index / counts.x % counts.z,
                );
                let probe = (stored + counts - scroll) % counts;
                (first + probe.as_vec3() * CASCADE_SPACINGS_METRES[0], word)
            })
            .collect()
    }

    /// The offset a Probe's word holds, in spacings, as `probe_moved_by` reads it.
    fn moved_by(word: u32) -> glam::Vec3 {
        let field = |shift: u32| ((word >> shift) as i32) << 23 >> 23;
        glam::vec3(field(5) as f32, field(14) as f32, field(23) as f32) / 256.0
    }

    /// Under a 4 cm slab whose underside lies 0.2 m over it, table-like, the
    /// optimizer moves the finest Probe at (0.5, -0.5, 0.5) out from under the
    /// slab, over its 5 iterations. A Probe 0.4 m from a wall, and every other
    /// above the ground 0.4 m under them, past the gate's 0.3 spacings, stays
    /// on its grid point, as do those under the ground, which a crossing within
    /// half a spacing would not bring out.
    #[test]
    fn a_probe_under_a_slab_moves_out_from_under_it_and_the_others_stay() {
        let Some(context) = gpu_context() else {
            return;
        };
        let ground_height = -0.9;
        let slab_centre = glam::vec3(0.5, -0.28, 0.5);
        let slab_size = glam::vec3(0.6, 0.04, 0.6);
        let beside_wall = glam::vec3(2.5, -0.5, 0.5);
        let mut renderer = renderer_with_probes(&context);
        let quad = load_quad(&mut renderer);
        let grey = flat_material(&mut renderer, [0.5; 3], [0.0; 3]);
        let mut instances = vec![wide_plane(quad, grey, ground_height)];
        instances.extend(cuboid(quad, grey, slab_centre, slab_size));
        let facing_back = glam::Mat3::from_quat(glam::Quat::from_rotation_arc(
            glam::Vec3::Z,
            glam::Vec3::NEG_X,
        ));
        instances.push(InstanceData {
            rotation_scale: padded_columns(facing_back * 2.0),
            normal_matrix: padded_columns(facing_back),
            offset: (beside_wall + glam::vec3(0.4, 0.0, 0.0)).to_array(),
            ..instance(quad, grey.index(), [0.0; 2])
        });
        let mut frame = frame_of(instances);
        frame.light.ambient_illuminance = [10_000.0; 4];
        render_traced_frame(&context, &mut renderer, &mut frame, 8, 8);
        frame.instance_writes.clear();
        for _ in 2..256 {
            render_frame(&context, &mut renderer, &frame, 8, 8);
        }

        let words = finest_probe_words(&context, &renderer);
        let under_slab = glam::vec3(0.5, -0.5, 0.5);
        let (_, word) = (words.iter())
            .find(|(place, _)| place.distance(under_slab) < 1e-3)
            .expect("a Probe stands under the slab");
        let moved = under_slab + moved_by(*word);
        let beyond_edge = (moved - slab_centre).abs() - slab_size / 2.0;
        assert!(
            beyond_edge.x > 0.0 || beyond_edge.z > 0.0,
            "the Probe under the slab stands at {moved}"
        );
        assert_eq!(word >> 2 & 7, 5, "its iterations");
        let others_moved: Vec<_> = (words.iter())
            .filter(|(place, word)| {
                place.distance(under_slab) > 1e-3 && moved_by(*word) != glam::Vec3::ZERO
            })
            .collect();
        assert!(others_moved.is_empty(), "{others_moved:?}");
        assert!(
            words
                .iter()
                .any(|(place, _)| place.distance(beside_wall) < 1e-3)
        );
    }

    /// A black box stands in a plane under a uniform sky, over the Probe 0.3 m
    /// above the plane: that Probe is disabled beside the seven levels under
    /// the plane, and the ground 2 cm beside the box reads as with no box
    /// there, to a level of 8 bits.
    #[test]
    fn the_ground_beside_a_box_over_a_probe_reads_as_without_the_box() {
        let Some(context) = gpu_context() else {
            return;
        };
        let (ground_height, box_side) = (-0.8, 0.8);
        // The Probe at (0.5, -0.5, 0.5) stands in it.
        let box_centre = glam::vec3(0.65, ground_height, 0.5);
        let beside = box_centre - glam::vec3(box_side / 2.0 + 0.02, 0.0, 0.2);
        let ground_beside = |with_box: bool| {
            let mut renderer = renderer_with_probes(&context);
            let quad = load_quad(&mut renderer);
            let grey = flat_material(&mut renderer, [0.5; 3], [0.0; 3]);
            let black = flat_material(&mut renderer, [0.0; 3], [0.0; 3]).index();
            let mut instances = vec![wide_plane(quad, grey, ground_height)];
            let axes = [glam::Vec3::X, glam::Vec3::Y, glam::Vec3::Z];
            let normals = axes.into_iter().flat_map(|axis| [axis, -axis]);
            instances.extend(normals.filter(|_| with_box).map(|normal| {
                let rotation = glam::Quat::from_rotation_arc(glam::Vec3::Z, normal);
                let rotation = glam::Mat3::from_quat(rotation);
                InstanceData {
                    rotation_scale: padded_columns(rotation * box_side),
                    normal_matrix: padded_columns(rotation),
                    offset: (box_centre + normal * box_side / 2.0).to_array(),
                    ..instance(quad, black, [0.0; 2])
                }
            }));
            let mut frame = frame_of(instances);
            frame.light.ambient_illuminance = [10_000.0; 4];
            // Looking down, +X to the right, the 8 pixels across 4 cm about the point.
            let down =
                projection_matrix(1.0) * glam::Mat4::from_rotation_x(std::f32::consts::FRAC_PI_2);
            let point = down.project_point3(beside);
            let zoom = glam::Mat4::from_scale(glam::vec3(16.0, 16.0, 1.0))
                * glam::Mat4::from_translation(glam::vec3(-point.x, -point.y, 0.0));
            frame.camera.view_proj = (zoom * down).to_cols_array_2d();
            frame.camera.exposure = 1.0 / 8_000.0;
            render_traced_frame(&context, &mut renderer, &mut frame, 8, 8);
            frame.instance_writes.clear();
            for _ in 2..34 {
                render_frame(&context, &mut renderer, &frame, 8, 8);
            }
            let (image, _, gpu) = render_frame(&context, &mut renderer, &frame, 8, 8);
            assert_eq!(gpu.probes_disabled, 7 * 1_024 + u32::from(with_box));
            image.get_pixel(4, 4).0[0]
        };
        let [with_box, without] = [true, false].map(ground_beside);
        assert!(
            with_box.abs_diff(without) <= 1,
            "the ground reads {with_box} beside the box, {without} without it"
        );
    }

    /// A lamp at a Probe, h over a floor of albedo ρ, lights it, and the floor
    /// gives the Probe ρI / h² ∫ 2 cos⁴θ sinθ dθ = 2ρI / 5h² from straight down,
    /// within 3%, of any Cascade; its texels there face 8° off it, which takes the
    /// cosine of that. A hit takes light from the first 4 lamps that reach it and
    /// that it faces, and Frame stats count those past them. The shadow rays end at
    /// the lamp, under a black ceiling; a lamp over the ceiling gives nothing, nor
    /// does one whose range ends short of the floor, or that does not bounce.
    #[test]
    fn a_probe_holds_the_light_a_floor_reflects_of_the_lamps_that_reach_it() {
        let Some(context) = gpu_context() else {
            return;
        };
        let (albedo, candela) = (0.5, 1_000.0);
        let lamp = |place: glam::Vec3| LightData {
            range: 300.0,
            offset: place.to_array(),
            bounces: 1,
            intensity: [candela; 3],
            ..SUN
        };
        // Straight down's irradiance at the Probe at `place` of `cascade`, and the
        // lights the hits of every frame had no room for.
        let held = |cascade: usize, place: glam::Vec3, lamps: &[LightData]| {
            let mut renderer = renderer_with_probes(&context);
            let quad = load_quad(&mut renderer);
            let grey = flat_material(&mut renderer, [albedo; 3], [0.0; 3]);
            let black = flat_material(&mut renderer, [0.0; 3], [0.0; 3]);
            let mut frame = frame_of(vec![
                wide_plane(quad, grey, -1.5),
                wide_plane(quad, black, 9.0),
            ]);
            frame.lights = lamps.to_vec();
            frame.light.point_light_count = lamps.len() as u32;
            render_traced_frame(&context, &mut renderer, &mut frame, 8, 8);
            frame.instance_writes.clear();
            let overflowed = (2..8 * cascade + 12).map(|_| {
                let (_, _, gpu) = render_frame(&context, &mut renderer, &frame, 8, 8);
                gpu.probe_hit_lights_overflowed
            });
            let overflowed = overflowed.sum::<u32>();
            let irradiance = renderer.probe_irradiance().expect("the Probes are on");
            let texels = read_back_layer(&context, irradiance, cascade as u32);
            let spacing = [1.0, 3.0, 8.0, 24.0][cascade];
            let probes = irradiance_by_probe(
                &texels.expect("read back failed"),
                CascadePlace::about([0; 3], [0.0; 3], spacing),
            );
            let grid = (place / spacing + glam::vec3(15.5, 7.5, 15.5)).as_uvec3();
            let probe = (grid.y * PROBE_COUNTS[2] + grid.z) * PROBE_COUNTS[0] + grid.x;
            (probes[probe as usize][3][1], overflowed)
        };
        let near = glam::vec3(0.5, 0.5, 0.5);
        let behind = glam::vec3(0.5, -3.0, 0.5);
        let past_two_cascades = glam::vec3(60.0, 4.0, 4.0);
        for (cascade, place, lamps, lit) in [
            (0, near, vec![lamp(near)], 1.0),
            (0, near, vec![lamp(near); 4], 4.0),
            (0, near, vec![lamp(near); 5], 4.0),
            (
                0,
                near,
                [vec![lamp(behind); 4], vec![lamp(near)]].concat(),
                1.0,
            ),
            (2, past_two_cascades, vec![lamp(past_two_cascades)], 1.0),
        ] {
            let height = place.y + 1.5;
            let tilt_cosine = 0.989_95;
            let expected = lit * 0.4 * albedo * candela / (height * height) * tilt_cosine;
            let (lux, overflowed) = held(cascade, place, &lamps);
            let figures = format!(
                "{} lamps, Cascade {cascade}: {lux} lx of {expected}, {overflowed} past the cap",
                lamps.len()
            );
            assert!((lux / expected - 1.0).abs() < 0.03, "{figures}");
        }
        let past_the_cap = |lamps| held(0, near, &vec![lamp(near); lamps]).1;
        let [four, five, six] = [4, 5, 6].map(past_the_cap);
        assert!(four == 0 && five > 0 && six == 2 * five);
        let short = LightData {
            range: 1.5,
            ..lamp(near)
        };
        let unbouncing = LightData {
            bounces: 0,
            ..lamp(near)
        };
        let over_the_ceiling = lamp(glam::vec3(0.5, 10.0, 0.5));
        for dark in [short, unbouncing, over_the_ceiling] {
            assert_eq!(held(0, near, &[dark]).0, 0.0);
        }
        assert_eq!(held(0, near, &[short; 5]).1, 0);
    }

    /// The Probe half a spacing above a camera 1.2 m over a floor, of each
    /// Cascade, holds the floor at its distance in that Cascade's spacings,
    /// within 10%: a cos¹⁶ lobe reads a plane at about 17/16 of its distance.
    #[test]
    fn each_cascades_probes_hold_a_floors_distance_in_its_spacings() {
        let Some(context) = gpu_context() else {
            return;
        };
        let mut renderer = renderer_with_probes(&context);
        let quad = load_quad(&mut renderer);
        let floor = flat_material(&mut renderer, [0.5; 3], [0.0; 3]);
        let mut frame = frame_of(vec![wide_plane(quad, floor, -1.2)]);
        render_traced_frame(&context, &mut renderer, &mut frame, 8, 8);
        frame.instance_writes.clear();
        for _ in 2..33 {
            render_frame(&context, &mut renderer, &frame, 8, 8);
        }
        let [across, levels, deep] = PROBE_COUNTS.map(|count| count as usize);
        let probe = (levels / 2 * deep + deep / 2) * across + across / 2;
        let moments = renderer.probe_depth_moments().expect("the Probes are on");
        for (cascade, spacing) in (0..).zip([1.0, 3.0, 8.0, 24.0]) {
            let texels = read_back_layer(&context, moments, cascade).expect("read back failed");
            let place = CascadePlace::about([0; 3], [0.0; 3], spacing);
            // A texel beside the middle of its map's -Y edge.
            let [distance, _] = depth_moments_by_probe(&texels, place)[probe][7];
            let expected = (0.5 * spacing + 1.2) / spacing;
            assert!(
                (distance / expected - 1.0).abs() < 0.1,
                "Cascade {cascade}: {distance} of {expected} spacings"
            );
        }
    }

    /// A row of 96 columns of a floor under the camera, across the edge of each
    /// Cascade, from 8 of its spacings east of the camera to 20, evenly lit: by
    /// an open sky, or by a ceiling, which the view sees through from behind,
    /// that stands 0.8 spacings over the camera, the floor 1.2 under it. Under
    /// the sky every Cascade holds its light, and no row steps by a level. Under
    /// the ceiling none wider than the row's has Probes between it and the floor,
    /// which so goes dark past that Cascade's edge, or past the last one's takes
    /// the sky: the light changes over the 16 columns of the fade, and by no more
    /// than an eighth of the change a column.
    #[test]
    fn an_evenly_lit_floor_takes_no_step_across_a_cascades_edge() {
        const WIDTH: u32 = 96;
        /// Enough to average the target's dither out of a column.
        const HEIGHT: u32 = 16;
        let Some(context) = gpu_context() else {
            return;
        };
        let spacings = [1.0, 3.0, 8.0, 24.0];
        let lit_by = |ceiling_illuminance: Option<f32>, spacing: f32| {
            // The contact pass reads depth through a perspective projection,
            // and this view has none.
            let switches = RenderSwitches {
                probes: true,
                wait_for_static_tlas: true,
                shadow_rays: false,
                ..RenderSwitches::default()
            };
            let mut renderer = Renderer::new(&context, TARGET_FORMAT, WIDTH, HEIGHT, switches);
            let quad = load_quad(&mut renderer);
            let floor = flat_material(&mut renderer, [0.5; 3], [1_500.0; 3]);
            let mut instances = vec![wide_plane(quad, floor, -1.2 * spacing)];
            if let Some(illuminance) = ceiling_illuminance {
                let luminance = illuminance / std::f32::consts::PI;
                let ceiling = emissive_material(&mut renderer, [luminance; 3]);
                instances.push(wide_plane(quad, ceiling, 0.8 * spacing));
            }
            let mut frame = frame_of(instances);
            frame.light.ambient_illuminance = [10_000.0; 4];
            frame.camera.offset = [7.0, 0.0, 29.0];
            frame.camera.exposure = 1.0 / 8_000.0;
            render_traced_frame(&context, &mut renderer, &mut frame, WIDTH, HEIGHT);
            frame.instance_writes.clear();
            for _ in 2..34 {
                render_frame(&context, &mut renderer, &frame, WIDTH, HEIGHT);
            }
            (renderer, frame)
        };
        let row = |renderer: &mut Renderer, frame: &mut FrameData, spacing: f32| {
            // Looking down, +X to the right, with no perspective.
            let downward = glam::Mat4::from_rotation_x(std::f32::consts::FRAC_PI_2);
            let eastward = glam::Mat4::from_scale(glam::vec3(
                1.0 / (6.0 * spacing),
                1.0 / spacing,
                0.1 / spacing,
            )) * glam::Mat4::from_translation(glam::vec3(-14.0, 0.0, 5.0) * spacing);
            frame.camera.view_proj = (eastward * downward).to_cols_array_2d();
            let (image, _, _) = render_frame(&context, renderer, frame, WIDTH, HEIGHT);
            let level = |column| {
                let rows = (0..HEIGHT).map(|row| f32::from(image.get_pixel(column, row).0[1]));
                rows.sum::<f32>() / HEIGHT as f32
            };
            (0..WIDTH).map(level).collect::<Vec<_>>()
        };
        let largest_step = |row: &[f32]| {
            let steps = row.windows(2).map(|pair| (pair[0] - pair[1]).abs());
            steps.fold(0.0, f32::max)
        };
        let (mut renderer, mut frame) = lit_by(None, 1.0);
        for spacing in spacings {
            let open = row(&mut renderer, &mut frame, spacing);
            assert!(largest_step(&open) <= 1.0, "{spacing} m: {open:?}");
        }
        for spacing in spacings {
            let (mut renderer, mut frame) = lit_by(Some(30_000.0), spacing);
            let roofed = row(&mut renderer, &mut frame, spacing);
            let change = (roofed[0] - roofed[WIDTH as usize - 1]).abs();
            assert!(change >= 32.0, "{spacing} m: {roofed:?}");
            assert!(
                8.0 * largest_step(&roofed) <= change,
                "{spacing} m: {roofed:?}"
            );
        }
    }

    /// The floor's Interior volume holds no Probe of the widest Cascade.
    #[test]
    fn a_floor_the_last_cascade_has_no_usable_probe_for_fades_to_the_sky() {
        const WIDTH: u32 = 96;
        /// Enough to average the target's dither out of a column.
        const HEIGHT: u32 = 16;
        const SPACING: f32 = 24.0;
        let Some(context) = gpu_context() else {
            return;
        };
        // The contact pass reads depth through a perspective projection, and
        // this view has none.
        let switches = RenderSwitches {
            probes: true,
            wait_for_static_tlas: true,
            shadow_rays: false,
            ..RenderSwitches::default()
        };
        let mut renderer = Renderer::new(&context, TARGET_FORMAT, WIDTH, HEIGHT, switches);
        let quad = load_quad(&mut renderer);
        let floor = flat_material(&mut renderer, [0.5; 3], [1_500.0; 3]);
        let floor_height = -1.2 * SPACING;
        let mut frame = frame_of(vec![wide_plane(quad, floor, floor_height)]);
        frame.light.ambient_illuminance = [10_000.0; 4];
        frame.camera.exposure = 1.0 / 8_000.0;
        let half_extents = glam::vec3(4_000.0, 1.0, 4_000.0);
        frame.interior_boxes = vec![InteriorBox {
            to_box: padded_columns(glam::Mat3::from_diagonal(half_extents.recip())),
            identity: 1,
            from_camera: [0.0, floor_height, 0.0],
        }];
        // Looking down, +X to the right, with no perspective.
        let downward = glam::Mat4::from_rotation_x(std::f32::consts::FRAC_PI_2);
        let eastward = glam::Mat4::from_scale(glam::vec3(1.0 / 6.0, 1.0, 0.1) / SPACING)
            * glam::Mat4::from_translation(glam::vec3(-14.0, 0.0, 5.0) * SPACING);
        frame.camera.view_proj = (eastward * downward).to_cols_array_2d();
        render_traced_frame(&context, &mut renderer, &mut frame, WIDTH, HEIGHT);
        frame.instance_writes.clear();
        for _ in 2..34 {
            render_frame(&context, &mut renderer, &frame, WIDTH, HEIGHT);
        }
        let (image, _, _) = render_frame(&context, &mut renderer, &frame, WIDTH, HEIGHT);
        let level = |column| {
            let rows = (0..HEIGHT).map(|row| f32::from(image.get_pixel(column, row).0[1]));
            rows.sum::<f32>() / HEIGHT as f32
        };
        let row = (0..WIDTH).map(level).collect::<Vec<_>>();
        let steps = row.windows(2).map(|pair| (pair[0] - pair[1]).abs());
        let change = row[WIDTH as usize - 1] - row[0];
        assert!(change >= 32.0, "{row:?}");
        assert!(8.0 * steps.fold(0.0, f32::max) <= change, "{row:?}");
    }

    /// The Cascades are filled in turn, finest first, 8 frames each: from the
    /// first frame, again once a build has brought the first static Instance,
    /// which rays passed through until then, and again after a jump.
    #[test]
    fn the_cascades_fill_again_after_the_first_static_instance_and_after_a_jump() {
        let Some(context) = gpu_context() else {
            return;
        };
        let mut renderer = renderer_with_probes(&context);
        let quad = load_quad(&mut renderer);
        let grey = flat_material(&mut renderer, [0.5; 3], [0.0; 3]);
        let updated_in = |renderer: &mut Renderer, frame: &FrameData, frames: usize| {
            let updated_cascade = |_| {
                let (_, recorder, _) = render_frame(&context, renderer, frame, 8, 8);
                let updated = recorder.counters.probes_updated;
                updated.iter().position(|&probes| probes == 2_048)
            };
            (0..frames).map(updated_cascade).collect::<Vec<_>>()
        };
        let in_turn: Vec<_> = (0..32).map(|frame| Some(frame / 8)).collect();
        assert_eq!(
            updated_in(&mut renderer, &frame_of(Vec::new()), 32),
            in_turn
        );

        let mut frame = frame_of(vec![wide_plane(quad, grey, -1.0)]);
        updated_in(&mut renderer, &frame, 1);
        frame.instance_writes.clear();
        assert_eq!(updated_in(&mut renderer, &frame, 32), in_turn);

        frame.camera.anchor = [1_000, 0, 0];
        assert_eq!(updated_in(&mut renderer, &frame, 32), in_turn);
    }

    /// Frozen, the update fills the Cascades as it would running, then traces
    /// no ray and changes no Probe as the camera moves, while the box of filled
    /// Probes the lookup reads follows the camera as the running update's does.
    #[test]
    fn a_frozen_update_fills_the_cascades_then_keeps_what_the_probes_hold() {
        let Some(context) = gpu_context() else {
            return;
        };
        let run = |probe_update| {
            let switches = RenderSwitches {
                probes: true,
                wait_for_static_tlas: true,
                probe_update,
                ..RenderSwitches::default()
            };
            let mut renderer = Renderer::new(&context, TARGET_FORMAT, 8, 8, switches);
            let quad = load_quad(&mut renderer);
            let grey = flat_material(&mut renderer, [0.5; 3], [0.0; 3]);
            let mut frame = frame_of(vec![wide_plane(quad, grey, -1.0)]);
            frame.light.ambient_illuminance = [10_000.0; 4];
            render_frame(&context, &mut renderer, &frame, 8, 8);
            frame.instance_writes.clear();
            let (mut rays, mut boxes, mut held) = (Vec::new(), Vec::new(), Vec::new());
            for step in 0..48 {
                frame.camera.offset = [0.3 * step as f32, 0.0, 0.0];
                let (_, recorder, _) = render_frame(&context, &mut renderer, &frame, 8, 8);
                rays.push(recorder.counters.probe_rays_traced);
                let probe_update = renderer.probe_update.as_ref().expect("the Probes are on");
                boxes.push(bytemuck::cast_slice::<_, u8>(probe_update.cascade_uniforms()).to_vec());
                if step == 40 || step == 47 {
                    held.push(probe_textures(&context, &renderer));
                }
            }
            (rays, boxes, held)
        };
        let (running_rays, running_boxes, running_held) = run(true);
        let (frozen_rays, frozen_boxes, frozen_held) = run(false);
        let full = PROBES_PER_FRAME * PROBE_RAYS;
        assert_eq!(running_rays, [full; 48]);
        assert_eq!(frozen_rays, [[full; 32].as_slice(), &[0; 16]].concat());
        assert!(running_boxes == frozen_boxes);
        assert_ne!(running_held[0], running_held[1]);
        assert_eq!(frozen_held[0], frozen_held[1]);
    }

    /// A wall 4 cm thick stands across the Cascade's middle, black towards +X,
    /// on grey ground under no light. Once its other face emits, the Probes
    /// beside that face leak onto the ground 10 cm beyond the wall, unless the
    /// point and those Probes belong to different Interior volumes, or one of
    /// them to none: it then reads as with the face black, to a level of 8 bits.
    #[test]
    fn a_fragment_takes_no_light_from_a_probe_of_another_belonging() {
        let Some(context) = gpu_context() else {
            return;
        };
        let side_box = |identity, centre_x: f32| InteriorBox {
            to_box: padded_columns(glam::Mat3::from_diagonal(glam::Vec3::splat(1.0 / 50.0))),
            identity,
            from_camera: [centre_x, 0.0, 0.0],
        };
        let (lit_side, far_side) = (side_box(1, -50.0), |identity| side_box(identity, 50.0));
        let ground_beyond = |luminance: f32, interior_boxes: Vec<InteriorBox>| {
            let mut renderer = renderer_with_probes(&context);
            let quad = load_quad(&mut renderer);
            let grey = flat_material(&mut renderer, [0.5; 3], [0.0; 3]);
            let black = flat_material(&mut renderer, [0.0; 3], [0.0; 3]).index();
            let emitting = emissive_material(&mut renderer, [luminance; 3]).index();
            let faces = [(glam::Vec3::NEG_X, emitting), (glam::Vec3::X, black)].map(
                |(normal, material_id)| {
                    let turn =
                        glam::Mat3::from_quat(glam::Quat::from_rotation_arc(glam::Vec3::Z, normal));
                    InstanceData {
                        rotation_scale: padded_columns(turn * 4_000.0),
                        normal_matrix: padded_columns(turn),
                        offset: (normal * 0.02).to_array(),
                        ..instance(quad, material_id, [0.0; 2])
                    }
                },
            );
            let mut frame = frame_of([&[wide_plane(quad, grey, -0.8)], &faces[..]].concat());
            frame.interior_boxes = interior_boxes;
            let down =
                projection_matrix(1.0) * glam::Mat4::from_rotation_x(std::f32::consts::FRAC_PI_2);
            let point = down.project_point3(glam::vec3(0.12, -0.8, 0.4));
            let zoom = glam::Mat4::from_scale(glam::vec3(16.0, 16.0, 1.0))
                * glam::Mat4::from_translation(glam::vec3(-point.x, -point.y, 0.0));
            frame.camera.view_proj = (zoom * down).to_cols_array_2d();
            frame.camera.exposure = 1.0 / 2_000.0;
            render_traced_frame(&context, &mut renderer, &mut frame, 8, 8);
            frame.instance_writes.clear();
            for _ in 2..24 {
                render_frame(&context, &mut renderer, &frame, 8, 8);
            }
            let (image, _, _) = render_frame(&context, &mut renderer, &frame, 8, 8);
            image.get_pixel(4, 4).0[0]
        };
        let dark = ground_beyond(0.0, Vec::new());
        for (boxes, leaks) in [
            (vec![], true),
            (vec![lit_side, far_side(1)], true),
            (vec![lit_side], false),
            (vec![far_side(1)], false),
            (vec![lit_side, far_side(2)], false),
        ] {
            let sides = boxes.len();
            let ground = ground_beyond(20_000.0, boxes);
            assert!(
                ground.abs_diff(dark) > 10 && leaks || ground.abs_diff(dark) <= 1 && !leaks,
                "{sides} volumes: the ground reads {ground}, dark {dark}, leaking {leaks}"
            );
        }
    }

    /// A Material that is black and unlit, so only its `emissive` colour
    /// reaches the target.
    fn emissive_material(renderer: &mut Renderer, emissive: [f32; 3]) -> MaterialHandle {
        flat_material(renderer, [0.0; 3], emissive)
    }

    /// A rough dielectric that samples no Texture.
    fn flat_material(
        renderer: &mut Renderer,
        base_color: [f32; 3],
        emissive: [f32; 3],
    ) -> MaterialHandle {
        let opaque = |[red, green, blue]: [f32; 3]| [red, green, blue, 1.0];
        renderer
            .material_pool
            .insert(
                &mut renderer.load_staging,
                MaterialData {
                    base_color: opaque(base_color),
                    metallic_roughness: [0.0, 1.0, 0.0, 0.0],
                    emissive: opaque(emissive),
                    layers: [MaterialPool::DEFAULT_LAYER; 4],
                    extra: [MaterialPool::DEFAULT_LAYER, 0, 0, 0],
                },
            )
            .expect("a Material fits")
    }

    /// Loads a Mesh of a triangle 0.6 wide about each of `centres`, each its
    /// own Primitive drawn with its Material of `materials`, counter-clockwise
    /// towards -Z; its QTangents are the identity, so its normals are +Z.
    fn load_triangles(
        renderer: &mut Renderer,
        centres: &[[f32; 2]],
        materials: &[Option<MaterialHandle>],
    ) -> MeshHandle {
        let vertex = |x: f32, y: f32| CookedVertex {
            position: [x, y, 0.5],
            uv: [0.0, 0.0],
            qtangent: [0, 0, 0, i16::MAX],
        };
        let vertices = centres
            .iter()
            .flat_map(|&[x, y]| {
                [
                    vertex(x - 0.3, y - 0.3),
                    vertex(x + 0.3, y - 0.3),
                    vertex(x, y + 0.3),
                ]
            })
            .collect();
        let primitives = (0..centres.len() as u32)
            .map(|primitive| CookedPrimitive {
                first_index: 3 * primitive,
                index_count: 3,
                material: None,
                texel_density: 0.0,
                thin_radius_metres: None,
                meshlets: vec![CookedMeshlet {
                    vertices: (3 * primitive..3 * primitive + 3).collect(),
                    triangles: vec![[0, 1, 2]],
                }],
            })
            .collect();
        let mesh = CookedMesh {
            vertices,
            indices: (0..3 * centres.len() as u32).collect(),
            primitives,
            coarser_lods: Vec::new(),
            bounds: TRIANGLE_BOUNDS,
        };
        load(
            &mut renderer.mesh_pool,
            &mut renderer.load_staging,
            &mesh,
            materials,
        )
        .expect("the triangles fit")
    }

    /// Loads a Mesh of a 1 m square, its Material given by its Instances,
    /// facing +Z, whose bounds are its own.
    fn load_quad(renderer: &mut Renderer) -> MeshHandle {
        let vertices = [[-0.5, -0.5], [0.5, -0.5], [0.5, 0.5], [-0.5, 0.5]]
            .map(|[x, y]| CookedVertex {
                position: [x, y, 0.0],
                uv: [0.0, 0.0],
                qtangent: [0, 0, 0, i16::MAX],
            })
            .to_vec();
        let mesh = CookedMesh {
            vertices,
            indices: vec![0, 1, 2, 0, 2, 3],
            primitives: vec![CookedPrimitive {
                first_index: 0,
                index_count: 6,
                material: None,
                texel_density: 0.0,
                thin_radius_metres: None,
                meshlets: vec![CookedMeshlet {
                    vertices: vec![0, 1, 2, 3],
                    triangles: vec![[0, 1, 2], [0, 2, 3]],
                }],
            }],
            coarser_lods: Vec::new(),
            bounds: [[-0.5, -0.5, 0.0], [0.5, 0.5, 0.0]],
        };
        load(
            &mut renderer.mesh_pool,
            &mut renderer.load_staging,
            &mesh,
            &[None],
        )
        .expect("the quad fits")
    }

    /// Loads a Mesh of a 1-wide square about the origin, facing -Z at the
    /// depth of `load_triangles`' triangles, each half of it either side of X
    /// = 0 a Primitive of its own `materials`.
    fn load_halves(renderer: &mut Renderer, materials: &[Option<MaterialHandle>; 2]) -> MeshHandle {
        let vertices = [
            [-0.5, -0.5],
            [0.0, -0.5],
            [0.5, -0.5],
            [-0.5, 0.5],
            [0.0, 0.5],
            [0.5, 0.5],
        ]
        .map(|[x, y]| CookedVertex {
            position: [x, y, 0.5],
            uv: [0.0, 0.0],
            qtangent: [0, 0, 0, i16::MAX],
        })
        .to_vec();
        let primitives = (0..2)
            .map(|half| CookedPrimitive {
                first_index: 6 * half,
                index_count: 6,
                material: None,
                texel_density: 0.0,
                thin_radius_metres: None,
                meshlets: vec![CookedMeshlet {
                    vertices: vec![half, half + 1, half + 4, half + 3],
                    triangles: vec![[0, 1, 2], [0, 2, 3]],
                }],
            })
            .collect();
        let mesh = CookedMesh {
            vertices,
            indices: vec![0, 1, 4, 0, 4, 3, 1, 2, 5, 1, 5, 4],
            primitives,
            coarser_lods: Vec::new(),
            bounds: [[-0.5, -0.5, 0.5], [0.5, 0.5, 0.5]],
        };
        load(
            &mut renderer.mesh_pool,
            &mut renderer.load_staging,
            &mesh,
            materials,
        )
        .expect("the halves fit")
    }

    /// Loads a Mesh of a 1-wide square about the origin, facing -Z at the
    /// depth of `load_triangles`' triangles, whose UVs span `uv_side` from
    /// one corner to the other.
    #[cfg(feature = "cook")]
    fn load_uv_square(renderer: &mut Renderer, uv_side: f32) -> MeshHandle {
        let vertices = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]]
            .map(|[u, v]| CookedVertex {
                position: [u - 0.5, v - 0.5, 0.5],
                uv: [u * uv_side, v * uv_side],
                qtangent: [0, 0, 0, i16::MAX],
            })
            .to_vec();
        let mesh = CookedMesh {
            vertices,
            indices: vec![0, 1, 2, 0, 2, 3],
            primitives: vec![CookedPrimitive {
                first_index: 0,
                index_count: 6,
                material: None,
                texel_density: 0.0,
                thin_radius_metres: None,
                meshlets: vec![CookedMeshlet {
                    vertices: vec![0, 1, 2, 3],
                    triangles: vec![[0, 1, 2], [0, 2, 3]],
                }],
            }],
            coarser_lods: Vec::new(),
            bounds: [[-0.5, -0.5, 0.5], [0.5, 0.5, 0.5]],
        };
        load(
            &mut renderer.mesh_pool,
            &mut renderer.load_staging,
            &mesh,
            &[None],
        )
        .expect("the square fits")
    }

    /// The Material `mip_coloured_cache` holds.
    #[cfg(feature = "cook")]
    const MIP_COLOURED_MATERIAL: AssetId = AssetId(2);

    /// A cache in `directory` holding a black, unlit Material whose emissive
    /// Channel samples a 512 × 512 BC5 Texture with mip 0 red and every
    /// coarser mip green. Its Resident tail, the mips of 64 KiB and smaller,
    /// is mip 1 on.
    #[cfg(feature = "cook")]
    fn mip_coloured_cache(directory: &std::path::Path) -> CookedCache {
        let format = wgpu::TextureFormat::Bc5RgUnorm;
        // Two BC4 blocks whose every texel takes the first endpoint.
        let block =
            |[red, green]: [u8; 2]| [red, red, 0, 0, 0, 0, 0, 0, green, green, 0, 0, 0, 0, 0, 0];
        let levels = (0..10)
            .map(|level| {
                let colour = if level == 0 { [255, 0] } else { [0, 255] };
                block(colour).repeat(level_bytes(format, 512, 512, level) / 16)
            })
            .collect();
        let texture = CookedTexture {
            format,
            width: 512,
            height: 512,
            first_level: 0,
            levels,
        };
        let material = CookedMaterial {
            base_color: [0.0, 0.0, 0.0, 1.0],
            metallic: 0.0,
            roughness: 1.0,
            emissive: [1.0; 3],
            normal_scale: 1.0,
            textures: [None, None, None, None, Some(AssetId(1))],
        };
        let cache = CookedCache::new(directory);
        cache
            .write(AssetId(1), "key", &texture.to_blob(1).expect("a BC5 Blob"))
            .expect("Texture written");
        cache
            .write(MIP_COLOURED_MATERIAL, "key", &material.to_blob())
            .expect("Material written");
        cache
    }

    /// An Instance of `mesh` moved by `offset` in x and y.
    fn instance(mesh: MeshHandle, material_id: u32, offset: [f32; 2]) -> InstanceData {
        let identity = padded_columns(glam::Mat3::IDENTITY);
        let [x, y] = offset;
        InstanceData {
            rotation_scale: identity,
            normal_matrix: identity,
            anchor: [0; 3],
            material_id,
            offset: [x, y, 0.0],
            mesh: mesh.index,
        }
    }

    /// Frame data that writes `instances` into the first slots, seen with an
    /// identity view-projection and exposed to 1.
    fn frame_of(instances: Vec<InstanceData>) -> FrameData {
        let slots = instances.len();
        FrameData {
            number: 0,
            camera: CameraUniform {
                view_proj: glam::Mat4::IDENTITY.to_cols_array_2d(),
                exposure: 1.0,
                ..CameraUniform::default()
            },
            light: LightUniform::default(),
            lights: Vec::new(),
            background: wgpu::Color {
                r: 0.1,
                g: 0.2,
                b: 0.3,
                a: 1.0,
            },
            sky: None,
            instance_slot_count: slots as u32,
            instances,
            instance_writes: vec![InstanceWrite {
                first_slot: 0,
                instances: 0..slots,
                moving: false,
            }],
            moving_instances: Vec::new(),
            bends: Vec::new(),
            interior_boxes: Vec::new(),
            interior_openings: Vec::new(),
        }
    }

    /// As `render_frame`, after rendering `frame`, then `frame` again without
    /// its Instance writes, which binds the build its changes started, in a
    /// Renderer created to wait for the static TLAS's worker.
    fn render_traced_frame(
        context: &GpuContext,
        renderer: &mut Renderer,
        frame: &mut FrameData,
        width: u32,
        height: u32,
    ) -> (image::RgbaImage, FrameRecorder, GpuFrameStats) {
        render_frame(context, renderer, frame, width, height);
        let writes = std::mem::take(&mut frame.instance_writes);
        let traced = render_frame(context, renderer, frame, width, height);
        frame.instance_writes = writes;
        traced
    }

    /// Uploads and renders `frame` into a new `width` × `height` target, and
    /// reads it back, with what the frame recorded and its GPU stats.
    pub(crate) fn render_frame(
        context: &GpuContext,
        renderer: &mut Renderer,
        frame: &FrameData,
        width: u32,
        height: u32,
    ) -> (image::RgbaImage, FrameRecorder, GpuFrameStats) {
        let target = context.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("Frame Data Test Target"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: TARGET_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let mut recorder = FrameRecorder::new();
        renderer.upload(frame, &mut recorder);
        renderer.render(
            frame,
            &target.create_view(&wgpu::TextureViewDescriptor::default()),
            &mut recorder,
        );
        let pixels = read_back(context, &target).expect("read back failed");
        let image =
            image::RgbaImage::from_raw(width, height, pixels).expect("width × height pixels");
        renderer.flush_gpu_frame_stats().expect("GPU stats flushed");
        let gpu = *renderer
            .gpu_frame_stats()
            .last()
            .expect("the frame's GPU stats");
        (image, recorder, gpu)
    }
}
