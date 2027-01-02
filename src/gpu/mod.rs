use std::fmt;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

#[cfg(test)]
mod test_devices;

/// The size of the device memory blocks gpu-allocator sub-allocates from on
/// Vulkan and DX12, in place of the `Performance` hint's 128 to 256 MiB
/// [ref:wgpu-hal-30-manual-memory-hints]. Metal ignores it. A resource larger
/// than a block gets a block of its own, destroyed with it
/// [ref:gpu-allocator-0.28-personal-block], as each of the main pass's
/// attachments at the reference size does, while a 2048² BC7 Texture with its
/// mips still shares one, so Textures cost few allocations. In blocks of 128
/// to 256 MiB, on the RTX 2070 SUPER under Vulkan, a State whose targets
/// landed in a block an earlier State had filled drew pbr-sweep's depth
/// pre-pass and lit pass several times slower (measured:
/// `docs/performance.md`, Measurements behind the code). wgpu-hal's Vulkan
/// backend puts
/// no texture it creates in dedicated memory
/// [ref:wgpu-hal-31-vulkan-texture-allocation], which NVIDIA says may speed
/// colour and depth attachments, most on pre-Turing GPUs
/// [ref:nvidia-vulkan-dos-donts-dedicated-memory]; a block of its own is the
/// nearest the hint comes.
const DEVICE_MEMORY_BLOCK_BYTES: u64 = 16 << 20;

/// Whether a device is lost. Clones share the answer.
#[derive(Clone, Default)]
pub(crate) struct DeviceLoss(Arc<AtomicBool>);

impl DeviceLoss {
    /// Watches `device` through its device-lost callback: wgpu drops an error
    /// that says the device is lost, so an acquire that meets one gives
    /// `Validation`, and a poll that meets one panics
    /// [ref:wgpu-core-31-device-lost-dropped] [ref:wgpu-31-device-lost-callback].
    pub(crate) fn watch(device: &wgpu::Device) -> Self {
        let device_loss = Self::default();
        device.set_device_lost_callback({
            let device_loss = device_loss.clone();
            move |reason, message| device_loss.report(reason, &message)
        });
        device_loss
    }

    fn report(&self, reason: wgpu::DeviceLostReason, message: &str) {
        self.0.store(true, Ordering::Release);
        // A device Praxis destroyed itself is no failure.
        if !matches!(reason, wgpu::DeviceLostReason::Destroyed) {
            tracing::error!(?reason, error = message, "GPU device lost");
        }
    }

    pub(crate) fn is_lost(&self) -> bool {
        self.0.load(Ordering::Acquire)
    }
}

/// The adapter, device and queue that every GPU path shares. Created for a
/// window's surface, or headless for offscreen work.
pub struct GpuContext {
    pub(crate) adapter: wgpu::Adapter,
    pub(crate) device: wgpu::Device,
    pub(crate) queue: wgpu::Queue,
    pub(crate) device_loss: DeviceLoss,
}

impl GpuContext {
    /// A context with no window or surface. In the lib's tests, on a
    /// discrete adapter, it first waits for its thread's hold on the
    /// adapter's memory (`test_devices`).
    pub async fn headless() -> anyhow::Result<Self> {
        let adapter =
            first_backend(async |wgpu_instance| request_adapter(wgpu_instance, None).await).await?;
        #[cfg(test)]
        test_devices::hold_for_this_thread(&adapter.get_info());
        Self::request_device(adapter).await
    }

    /// A context whose adapter can present to `target`, the surface for it,
    /// and the surface format the tonemapping pass renders into.
    pub(crate) async fn with_surface(
        target: impl Into<wgpu::SurfaceTarget<'static>> + Clone,
    ) -> anyhow::Result<(Self, wgpu::Surface<'static>, wgpu::TextureFormat)> {
        let (adapter, surface) = first_backend(async |wgpu_instance| {
            let surface = wgpu_instance.create_surface(target.clone())?;
            let adapter = request_adapter(wgpu_instance, Some(&surface)).await?;
            Ok((adapter, surface))
        })
        .await?;
        let surface_format = choose_surface_format(&surface.get_capabilities(&adapter))?;
        let context = Self::request_device(adapter).await?;
        Ok((context, surface, surface_format))
    }

    /// Requests a device with exactly the Capability floor, after checking
    /// the adapter against all of it.
    async fn request_device(adapter: wgpu::Adapter) -> anyhow::Result<Self> {
        let attachment_formats: Vec<_> = crate::render::MULTISAMPLED_FORMATS
            .into_iter()
            .map(|format| (format, adapter.get_texture_format_features(format).flags))
            .collect();
        check_floor(
            adapter.features(),
            adapter.get_downlevel_capabilities().flags,
            &adapter.limits(),
            &attachment_formats,
        )?;

        let (device, queue) = adapter
            .request_device(&wgpu::DeviceDescriptor {
                label: None,
                default_queue: wgpu::QueueDescriptor::default(),
                required_features: floor_features(),
                // SAFETY: ray queries are an experimental wgpu feature, and
                // enabling them accepts that a wgpu bug may cause undefined
                // behaviour from safe calls
                // [ref:wgpu-types-30-experimental-features-unsafe]. ADR 0020's ray-traced shadows
                // and probes need them, so the floor (ADR 0021) takes that
                // risk.
                experimental_features: unsafe { wgpu::ExperimentalFeatures::enabled() },
                required_limits: floor_limits(),
                memory_hints: wgpu::MemoryHints::Manual {
                    suballocated_device_memory_block_size: DEVICE_MEMORY_BLOCK_BYTES
                        ..DEVICE_MEMORY_BLOCK_BYTES,
                },
                trace: wgpu::Trace::Off,
            })
            .await?;
        let device_loss = DeviceLoss::watch(&device);

        Ok(Self {
            adapter,
            device,
            queue,
            device_loss,
        })
    }

    /// The device every pool, pass and target is created on.
    pub fn device(&self) -> &wgpu::Device {
        &self.device
    }

    /// What the adapter reports of itself: its backend, vendor and kind.
    pub fn adapter_info(&self) -> wgpu::AdapterInfo {
        self.adapter.get_info()
    }

    /// The graphics API the adapter runs on.
    pub fn backend(&self) -> wgpu::Backend {
        self.adapter.get_info().backend
    }

    /// The adapter's vendor ID: a PCI vendor ID, or a Khronos one for a
    /// software adapter.
    pub fn vendor(&self) -> u32 {
        self.adapter.get_info().vendor
    }

    /// Whether the adapter is a discrete, integrated, or software (CPU) GPU.
    pub fn device_type(&self) -> wgpu::DeviceType {
        self.adapter.get_info().device_type
    }
}

/// The capability report of the adapter a headless context would use. It
/// requests no device, so it also runs on adapters below the Capability
/// floor, to diagnose them.
pub async fn capability_report() -> anyhow::Result<String> {
    let adapter =
        first_backend(async |wgpu_instance| request_adapter(wgpu_instance, None).await).await?;
    Ok(adapter_report(&adapter))
}

/// What the adapter a headless context would use says of itself. It
/// requests no device, as `capability_report` does.
pub async fn adapter_info() -> anyhow::Result<wgpu::AdapterInfo> {
    let adapter =
        first_backend(async |wgpu_instance| request_adapter(wgpu_instance, None).await).await?;
    Ok(adapter.get_info())
}

/// The adapter, its backend, and whether the adapter supports each
/// feature the roadmap plans on, with the related features and limits.
/// One line per entry, followed by two of the Capability floor's limits, the
/// buffer size and the acceleration structures per stage, then 4x MSAA on
/// the main pass's attachment formats, resolved on the HDR format, and
/// anisotropic filtering.
fn adapter_report(adapter: &wgpu::Adapter) -> String {
    let info = adapter.get_info();
    let features = adapter.features();
    let limits = adapter.limits();
    let yes_or_no = |feature| {
        if features.contains(feature) {
            "yes"
        } else {
            "no"
        }
    };

    // Each planned feature: its label, the wgpu feature that decides yes
    // or no, and the related features and limits.
    let planned_features = [
        (
            "binding arrays",
            wgpu::Features::TEXTURE_BINDING_ARRAY,
            format!(
                "non-uniform indexing {}, partially bound {}, max {} per stage",
                yes_or_no(
                    wgpu::Features::SAMPLED_TEXTURE_AND_STORAGE_BUFFER_ARRAY_NON_UNIFORM_INDEXING
                ),
                yes_or_no(wgpu::Features::PARTIALLY_BOUND_BINDING_ARRAY),
                limits.max_binding_array_elements_per_shader_stage,
            ),
        ),
        (
            "mesh shaders",
            wgpu::Features::EXPERIMENTAL_MESH_SHADER,
            format!(
                "max {} output vertices, {} output primitives",
                limits.max_mesh_output_vertices, limits.max_mesh_output_primitives,
            ),
        ),
        (
            "ray query",
            wgpu::Features::EXPERIMENTAL_RAY_QUERY,
            format!("max {} TLAS instances", limits.max_tlas_instance_count),
        ),
        (
            "timestamp queries",
            wgpu::Features::TIMESTAMP_QUERY,
            format!(
                "inside encoders {}, inside passes {}",
                yes_or_no(wgpu::Features::TIMESTAMP_QUERY_INSIDE_ENCODERS),
                yes_or_no(wgpu::Features::TIMESTAMP_QUERY_INSIDE_PASSES),
            ),
        ),
        (
            "BC compression",
            wgpu::Features::TEXTURE_COMPRESSION_BC,
            String::new(),
        ),
        (
            "indirect first instance",
            wgpu::Features::INDIRECT_FIRST_INSTANCE,
            String::new(),
        ),
        (
            "subgroups",
            wgpu::Features::SUBGROUP,
            format!(
                "barrier {}, size {} to {}",
                yes_or_no(wgpu::Features::SUBGROUP_BARRIER),
                info.subgroup_min_size,
                info.subgroup_max_size,
            ),
        ),
        (
            "early depth test",
            wgpu::Features::SHADER_EARLY_DEPTH_TEST,
            String::new(),
        ),
        (
            "immediates",
            wgpu::Features::IMMEDIATES,
            format!("max {} bytes", limits.max_immediate_size),
        ),
    ];

    let mut report = format!(
        "{:<24} {} ({:?})\n{:<24} {}\n",
        "adapter", info.name, info.device_type, "backend", info.backend
    );
    for (label, feature, details) in planned_features {
        let line = format!("{label:<24} {:<3}  {details}", yes_or_no(feature));
        report.push_str(line.trim_end());
        report.push('\n');
    }
    let msaa_x4: Vec<_> = crate::render::MULTISAMPLED_FORMATS
        .into_iter()
        .map(|format| {
            let flags = adapter.get_texture_format_features(format).flags;
            let missing: Vec<_> = (floor_format_features(format) - flags)
                .iter_names()
                .map(|(name, _)| name)
                .collect();
            if missing.is_empty() {
                format!("{format:?} yes")
            } else {
                format!("{format:?} no ({})", missing.join(", "))
            }
        })
        .collect();
    report.push_str(&format!(
        "{:<24} {} bytes\n{:<24} max {} per stage\n{:<24} {}\n{:<24} {}\n",
        "max buffer size",
        limits.max_buffer_size,
        "acceleration structures",
        limits.max_acceleration_structures_per_shader_stage,
        "4x MSAA",
        msaa_x4.join(", "),
        "anisotropic filtering",
        if adapter
            .get_downlevel_capabilities()
            .flags
            .contains(wgpu::DownlevelFlags::ANISOTROPIC_FILTERING)
        {
            "yes"
        } else {
            "no"
        },
    ));
    report
}

/// The Capability floor's features (ADR 0021): exactly what every device
/// requests.
pub(crate) fn floor_features() -> wgpu::Features {
    // ADR 0017: a Layer index varies per Instance.
    wgpu::Features::TEXTURE_BINDING_ARRAY
        | wgpu::Features::PARTIALLY_BOUND_BINDING_ARRAY
        | wgpu::Features::SAMPLED_TEXTURE_AND_STORAGE_BUFFER_ARRAY_NON_UNIFORM_INDEXING
        // ADR 0018 cooks BC only.
        | wgpu::Features::TEXTURE_COMPRESSION_BC
        // ADRs 0019 and 0020.
        | wgpu::Features::EXPERIMENTAL_RAY_QUERY
        // ADR 0013's Budgets are GPU milliseconds.
        | wgpu::Features::TIMESTAMP_QUERY
        // Priced on this branch alone: `PRAXIS_EARLY_DEPTH`.
        | wgpu::Features::SHADER_EARLY_DEPTH_TEST
}

/// The Capability floor's downlevel flags (ADR 0021), which an adapter has
/// or lacks with no request.
pub(crate) fn floor_downlevel_flags() -> wgpu::DownlevelFlags {
    // ADR 0017 keeps hardware anisotropic filtering, and Material Channels
    // sample at up to 16x; without the flag, wgpu silently
    // clamps every sampler's anisotropy to 1
    // [ref:wgpu-core-30-anisotropy-clamp].
    wgpu::DownlevelFlags::ANISOTROPIC_FILTERING
        // The vertex shader reads Instances and pulls vertices from the
        // vertex Arena as storage buffers (ADRs 0005, 0019).
        | wgpu::DownlevelFlags::VERTEX_STORAGE
        // A compute pass builds the frame's draw, which the main pass draws
        // with one indirect call (ADR 0019).
        | wgpu::DownlevelFlags::COMPUTE_SHADERS
        | wgpu::DownlevelFlags::INDIRECT_EXECUTION
}

/// The binding-array elements per shader stage the Capability floor
/// guarantees (ADR 0021), which the Material Channels share.
pub(crate) const FLOOR_BINDING_ARRAY_ELEMENTS_PER_STAGE: u32 = 65_536;

/// The array layers a texture may have under the Capability floor (ADR
/// 0021): wgpu's default, which a Texture class's slices stay within.
pub(crate) const FLOOR_TEXTURE_ARRAY_LAYERS: u32 =
    wgpu::Limits::defaults().max_texture_array_layers;

/// The Capability floor's limits (ADR 0021): the defaults, raised only where
/// an ADR needs it.
pub(crate) fn floor_limits() -> wgpu::Limits {
    wgpu::Limits {
        // ADR 0017's arenas.
        max_buffer_size: (1 << 31) - 1,
        max_binding_array_elements_per_shader_stage: FLOOR_BINDING_ARRAY_ELEMENTS_PER_STAGE,
        max_texture_array_layers: FLOOR_TEXTURE_ARRAY_LAYERS,
        // ADR 0020's static and dynamic TLAS.
        max_acceleration_structures_per_shader_stage: 2,
        // The shadow mask pass's compute stage reads and writes ten, the
        // dynamic TLAS's footprint among them (ADR 0020).
        max_storage_buffers_per_shader_stage: 10,
        ..wgpu::Limits::default().using_minimum_supported_acceleration_structure_values()
    }
}

/// Checks an adapter's `features`, `downlevel_flags`, `limits`, and the flags
/// of each main-pass attachment format against the Capability floor, and
/// names every gap.
fn check_floor(
    features: wgpu::Features,
    downlevel_flags: wgpu::DownlevelFlags,
    limits: &wgpu::Limits,
    attachment_formats: &[(wgpu::TextureFormat, wgpu::TextureFormatFeatureFlags)],
) -> Result<(), BelowCapabilityFloor> {
    let mut limit_gaps = Vec::new();
    floor_limits().check_limits_with_fail_fn(limits, false, |name, required, adapter| {
        limit_gaps.push(LimitGap {
            name,
            required,
            adapter,
        });
    });
    let gaps = BelowCapabilityFloor {
        missing_features: floor_features() - features,
        missing_downlevel_flags: floor_downlevel_flags() - downlevel_flags,
        missing_format_features: attachment_formats
            .iter()
            .map(|&(format, flags)| (format, floor_format_features(format) - flags))
            .filter(|(_, missing)| !missing.is_empty())
            .collect(),
        limits: limit_gaps,
    };
    if gaps.missing_features.is_empty()
        && gaps.missing_downlevel_flags.is_empty()
        && gaps.missing_format_features.is_empty()
        && gaps.limits.is_empty()
    {
        Ok(())
    } else {
        Err(gaps)
    }
}

/// The format features the floor requires of a main-pass attachment format:
/// 4x MSAA, and on the HDR format its resolve, since the lit pass resolves
/// its multisampled colour into the HDR target (ADR 0019). No other target
/// is resolved.
fn floor_format_features(format: wgpu::TextureFormat) -> wgpu::TextureFormatFeatureFlags {
    let msaa_x4 = wgpu::TextureFormatFeatureFlags::MULTISAMPLE_X4;
    if format == crate::render::HDR_FORMAT {
        msaa_x4 | wgpu::TextureFormatFeatureFlags::MULTISAMPLE_RESOLVE
    } else {
        msaa_x4
    }
}

/// Every way an adapter falls short of the Capability floor, so one run
/// names them all.
#[derive(Debug, PartialEq)]
pub struct BelowCapabilityFloor {
    pub missing_features: wgpu::Features,
    pub missing_downlevel_flags: wgpu::DownlevelFlags,
    /// Each main-pass attachment format with the floor's format features it
    /// lacks.
    pub missing_format_features: Vec<(wgpu::TextureFormat, wgpu::TextureFormatFeatureFlags)>,
    pub limits: Vec<LimitGap>,
}

/// A limit the adapter supports worse than the Capability floor requires.
#[derive(Debug, PartialEq)]
pub struct LimitGap {
    pub name: &'static str,
    pub required: u64,
    pub adapter: u64,
}

impl fmt::Display for BelowCapabilityFloor {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut gaps: Vec<String> = self
            .missing_features
            .iter_names()
            .map(|(name, _)| format!("missing feature {name}"))
            .collect();
        gaps.extend(
            self.missing_downlevel_flags
                .iter_names()
                .map(|(name, _)| format!("missing downlevel flag {name}")),
        );
        gaps.extend(
            self.missing_format_features
                .iter()
                .flat_map(|(format, missing)| {
                    missing.iter_names().map(move |(name, _)| {
                        format!("missing format feature {name} on {format:?}")
                    })
                }),
        );
        gaps.extend(self.limits.iter().map(|gap| {
            format!(
                "{} {} required, adapter has {}",
                gap.name, gap.required, gap.adapter
            )
        }));
        write!(
            formatter,
            "adapter below the Capability floor (ADR 0021): {}",
            gaps.join("; ")
        )
    }
}

impl std::error::Error for BelowCapabilityFloor {}

async fn request_adapter(
    wgpu_instance: &wgpu::Instance,
    compatible_surface: Option<&wgpu::Surface<'_>>,
) -> anyhow::Result<wgpu::Adapter> {
    let adapter = wgpu_instance
        .request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::default(),
            compatible_surface,
            force_fallback_adapter: false,
            apply_limit_buckets: false,
        })
        .await?;

    let adapter_info = adapter.get_info();
    tracing::info!(
        name = %adapter_info.name,
        backend = ?adapter_info.backend,
        device_type = ?adapter_info.device_type,
        driver = %adapter_info.driver,
        driver_info = %adapter_info.driver_info,
        "adapter selected"
    );
    Ok(adapter)
}

/// An 8-bit UNORM format the surface offers, `Bgra8Unorm` or `Rgba8Unorm`:
/// the tonemapping pass encodes sRGB itself and dithers in that encoding,
/// so it writes a format the GPU does not encode
/// again, which the display reads as sRGB. An sRGB surface's non-sRGB view
/// would need `DownlevelFlags::SURFACE_VIEW_FORMATS`, which Vulkan reports
/// only with `VK_KHR_swapchain_mutable_format`
/// [ref:wgpu-hal-31-vulkan-downlevel-flags].
fn choose_surface_format(
    surface_capabilities: &wgpu::SurfaceCapabilities,
) -> anyhow::Result<wgpu::TextureFormat> {
    let formats = &surface_capabilities.formats;
    let surface_format = formats
        .iter()
        .copied()
        .find(|format| {
            matches!(
                format,
                wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Rgba8Unorm
            )
        })
        .ok_or_else(|| {
            anyhow::anyhow!(
                "the surface offers no 8-bit UNORM format, which the tonemapping pass writes: {formats:?}"
            )
        })?;
    Ok(surface_format)
}

/// The backends a context tries, in order, each in an instance of its own:
/// an instance initialises every backend it names, and in debug builds
/// DX12's validation turns on the D3D12 and DXGI debug layers for the whole
/// process, under which NVIDIA's Vulkan driver raised exception 0x87D as it
/// destroyed its device (measured on drivers 617.42 and 621.01). Vulkan
/// leads, as in wgpu's own backend order [ref:wgpu-core-31-backend-order];
/// macOS builds have Metal alone.
const BACKEND_ORDER: [wgpu::Backend; 3] = [
    wgpu::Backend::Vulkan,
    wgpu::Backend::Metal,
    wgpu::Backend::Dx12,
];

/// The backends of `BACKEND_ORDER` that the build has and `WGPU_BACKEND`
/// asks for, `requested`, in its order.
fn backend_order(
    built: wgpu::Backends,
    requested: wgpu::Backends,
) -> impl Iterator<Item = wgpu::Backend> {
    BACKEND_ORDER
        .into_iter()
        .filter(move |&backend| (built & requested).contains(backend.into()))
}

/// Runs `try_backend` on an instance of each backend of `backend_order`,
/// `WGPU_BACKEND` read when set, and returns its first success.
async fn first_backend<T>(
    try_backend: impl AsyncFnMut(&wgpu::Instance) -> anyhow::Result<T>,
) -> anyhow::Result<T> {
    let built = wgpu::Instance::enabled_backend_features();
    let requested = wgpu::Backends::PRIMARY.with_env();
    let backends: Vec<_> = backend_order(built, requested).collect();
    anyhow::ensure!(
        !backends.is_empty(),
        "no backend to try: this build has {built:?}, and WGPU_BACKEND asks for {requested:?}"
    );
    first_success(&backends, try_backend).await
}

/// Runs `try_backend` on an instance of each of `backends` in turn, and
/// returns its first success. A backend that fails is warned about, so a
/// fallback to the next is never silent; when all fail, the error gives each
/// one's cause, the last as its source.
async fn first_success<T>(
    backends: &[wgpu::Backend],
    mut try_backend: impl AsyncFnMut(&wgpu::Instance) -> anyhow::Result<T>,
) -> anyhow::Result<T> {
    let mut failures = Vec::new();
    for &backend in backends {
        let wgpu_instance = wgpu::Instance::new(instance_descriptor(backend));
        match try_backend(&wgpu_instance).await {
            Ok(value) => return Ok(value),
            Err(error) => {
                tracing::warn!(?backend, error = %format_args!("{error:#}"), "backend unusable");
                failures.push((backend, error));
            }
        }
    }
    let Some((last_backend, last_error)) = failures.pop() else {
        anyhow::bail!("no backend to try");
    };
    let backends_and_causes: Vec<_> = failures
        .iter()
        .map(|(backend, error)| format!("{backend:?}: {error:#}"))
        .chain([format!("{last_backend:?}")])
        .collect();
    Err(last_error.context(format!(
        "no usable backend; {}",
        backends_and_causes.join("; ")
    )))
}

/// An instance of `backend` alone, with wgpu's flags and backend options for
/// this build, validation in debug builds, as wgpu's variables override
/// them: `WGPU_VALIDATION`, `WGPU_DEBUG`, `WGPU_DX12_COMPILER` and the rest.
/// On D3D12, wgpu refuses a buffer, texture, query set or acceleration
/// structure that would take the process past the memory the driver reports
/// it may use [ref:wgpu-types-30-memory-budget-thresholds]. Vulkan goes
/// without: wgpu judges a buffer the CPU writes by the device-local,
/// host-visible heap alone, a window of a few hundred MiB on a card without
/// Resizable BAR (214 MiB on the RTX 2070 SUPER), though its allocator falls
/// back to host memory when that heap is full (gfx-rs/wgpu#9745
/// [ref:wgpu-issue-9745]), so it would refuse allocations that succeed.
fn instance_descriptor(backend: wgpu::Backend) -> wgpu::InstanceDescriptor {
    let memory_budget_thresholds = match backend {
        wgpu::Backend::Dx12 => wgpu::MemoryBudgetThresholds {
            for_resource_creation: Some(100),
            // Unset: past it wgpu loses the device after a poll or submit [ref:wgpu-core-30-lose-if-oom].
            for_device_loss: None,
        },
        _ => wgpu::MemoryBudgetThresholds::default(),
    };
    wgpu::InstanceDescriptor {
        backends: backend.into(),
        flags: wgpu::InstanceFlags::from_env_or_default(),
        memory_budget_thresholds,
        backend_options: wgpu::BackendOptions::from_env_or_default(),
        display: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::assets::pools::tests::{gpu_context, logged};
    use std::io::Write;

    const MSAA_X4: wgpu::TextureFormatFeatureFlags =
        wgpu::TextureFormatFeatureFlags::MULTISAMPLE_X2
            .union(wgpu::TextureFormatFeatureFlags::MULTISAMPLE_X4)
            .union(wgpu::TextureFormatFeatureFlags::MULTISAMPLE_RESOLVE);

    /// The Apple M4 Pro's features on wgpu 31.0.1: the floor's, plus the
    /// optional ones the capability report prints.
    fn m4_pro_features() -> wgpu::Features {
        floor_features()
            | wgpu::Features::EXPERIMENTAL_MESH_SHADER
            | wgpu::Features::SUBGROUP
            | wgpu::Features::SUBGROUP_BARRIER
            | wgpu::Features::IMMEDIATES
    }

    /// Metal reports anisotropic filtering, vertex-stage storage buffers and
    /// compute shaders on every adapter, as it leaves them at the default
    /// [ref:wgpu-types-30-downlevel-default-all], and indirect execution on
    /// the M4 Pro's GPU family (wgpu-hal 31.0.1
    /// [ref:wgpu-hal-31-metal-downlevel-flags]).
    const M4_PRO_DOWNLEVEL_FLAGS: wgpu::DownlevelFlags =
        wgpu::DownlevelFlags::ANISOTROPIC_FILTERING
            .union(wgpu::DownlevelFlags::VERTEX_STORAGE)
            .union(wgpu::DownlevelFlags::COMPUTE_SHADERS)
            .union(wgpu::DownlevelFlags::INDIRECT_EXECUTION);

    /// The Apple M4 Pro's limits on wgpu 31.0.1.
    fn m4_pro_limits() -> wgpu::Limits {
        wgpu::Limits {
            max_texture_dimension_1d: 16384,
            max_texture_dimension_2d: 16384,
            max_texture_dimension_3d: 2048,
            max_texture_array_layers: 2048,
            max_bind_groups: 8,
            max_bind_groups_plus_vertex_buffers: 24,
            max_bindings_per_bind_group: 4294967295,
            max_dynamic_uniform_buffers_per_pipeline_layout: 29,
            max_dynamic_storage_buffers_per_pipeline_layout: 29,
            max_sampled_textures_per_shader_stage: 96,
            max_samplers_per_shader_stage: 16,
            max_storage_buffers_per_shader_stage: 29,
            max_storage_buffers_in_vertex_stage: 29,
            max_storage_buffers_in_fragment_stage: 29,
            max_storage_textures_per_shader_stage: 32,
            max_storage_textures_in_vertex_stage: 32,
            max_storage_textures_in_fragment_stage: 32,
            max_uniform_buffers_per_shader_stage: 29,
            max_binding_array_elements_per_shader_stage: 1000000,
            max_binding_array_acceleration_structure_elements_per_shader_stage: 0,
            max_binding_array_sampler_elements_per_shader_stage: 500000,
            max_uniform_buffer_binding_size: 4294967295,
            max_storage_buffer_binding_size: 4294967292,
            max_vertex_buffers: 16,
            max_buffer_size: 4294967295,
            max_vertex_attributes: 31,
            max_vertex_buffer_array_stride: 2048,
            max_inter_stage_shader_variables: 31,
            min_uniform_buffer_offset_alignment: 256,
            min_storage_buffer_offset_alignment: 32,
            max_color_attachments: 8,
            max_color_attachment_bytes_per_sample: 64,
            max_compute_workgroup_storage_size: 32768,
            max_compute_invocations_per_workgroup: 1024,
            max_compute_workgroup_size_x: 1024,
            max_compute_workgroup_size_y: 1024,
            max_compute_workgroup_size_z: 1024,
            max_compute_workgroups_per_dimension: 65535,
            max_immediate_size: 256,
            max_non_sampler_bindings: 4294967295,
            max_task_workgroup_total_count: 4294967295,
            max_task_workgroups_per_dimension: 4294967295,
            max_mesh_workgroup_total_count: 1048576,
            max_mesh_workgroups_per_dimension: 1048576,
            max_task_invocations_per_workgroup: 1024,
            max_task_invocations_per_dimension: 1024,
            max_mesh_invocations_per_workgroup: 1024,
            max_mesh_invocations_per_dimension: 1024,
            max_task_payload_size: 16352,
            max_mesh_output_vertices: 256,
            max_mesh_output_primitives: 256,
            max_mesh_output_layers: 2048,
            max_mesh_multiview_view_count: 0,
            max_blas_primitive_count: 268435456,
            max_blas_geometry_count: 16777216,
            max_tlas_instance_count: 16777216,
            max_acceleration_structures_per_shader_stage: 29,
            max_buffers_and_acceleration_structures_per_shader_stage: 29,
            max_multiview_view_count: 8,
            max_ray_dispatch_count: 0,
            max_ray_recursion_depth: 0,
        }
    }

    /// The main pass's formats on the M4 Pro, each with 4x MSAA.
    fn m4_pro_attachment_formats() -> Vec<(wgpu::TextureFormat, wgpu::TextureFormatFeatureFlags)> {
        crate::render::MULTISAMPLED_FORMATS
            .into_iter()
            .map(|format| (format, MSAA_X4))
            .collect()
    }

    /// The surface takes the 8-bit UNORM format it offers, wherever it is
    /// listed, and a surface without one is refused, so no sRGB format
    /// encodes again what the tonemapping pass encoded.
    #[test]
    fn the_surface_format_is_an_8_bit_unorm_one() {
        use wgpu::TextureFormat::{Bgra8Unorm, Bgra8UnormSrgb, Rgba8Unorm, Rgba16Float};
        let chosen = |formats: Vec<wgpu::TextureFormat>| {
            choose_surface_format(&wgpu::SurfaceCapabilities {
                formats,
                ..wgpu::SurfaceCapabilities::default()
            })
            .ok()
        };
        assert_eq!(
            chosen(vec![Bgra8UnormSrgb, Bgra8Unorm, Rgba16Float]),
            Some(Bgra8Unorm)
        );
        assert_eq!(chosen(vec![Rgba16Float, Rgba8Unorm]), Some(Rgba8Unorm));
        assert_eq!(chosen(vec![Bgra8UnormSrgb, Rgba16Float]), None);
    }

    #[test]
    fn the_m4_pro_meets_the_floor() {
        assert_eq!(
            check_floor(
                m4_pro_features(),
                M4_PRO_DOWNLEVEL_FLAGS,
                &m4_pro_limits(),
                &m4_pro_attachment_formats()
            ),
            Ok(())
        );
    }

    /// The surface normals are multisampled but never resolved, so the floor
    /// asks no resolve of their format.
    #[test]
    fn the_surface_normals_format_needs_no_resolve() {
        let formats: Vec<_> = m4_pro_attachment_formats()
            .into_iter()
            .map(|(format, flags)| {
                if format == crate::render::targets::SURFACE_NORMALS_FORMAT {
                    (
                        format,
                        flags - wgpu::TextureFormatFeatureFlags::MULTISAMPLE_RESOLVE,
                    )
                } else {
                    (format, flags)
                }
            })
            .collect();
        assert_eq!(
            check_floor(
                m4_pro_features(),
                M4_PRO_DOWNLEVEL_FLAGS,
                &m4_pro_limits(),
                &formats
            ),
            Ok(())
        );
    }

    #[test]
    fn every_gap_is_named_in_one_error() {
        let limits = wgpu::Limits {
            max_buffer_size: 1 << 28,
            ..m4_pro_limits()
        };
        let mut formats = m4_pro_attachment_formats();
        formats[0].1 = wgpu::TextureFormatFeatureFlags::MULTISAMPLE_X2;
        formats[1].1 = MSAA_X4 - wgpu::TextureFormatFeatureFlags::MULTISAMPLE_RESOLVE;
        formats[2].1 = MSAA_X4 - wgpu::TextureFormatFeatureFlags::MULTISAMPLE_X4;

        let error = check_floor(
            m4_pro_features() - wgpu::Features::TIMESTAMP_QUERY,
            wgpu::DownlevelFlags::empty(),
            &limits,
            &formats,
        )
        .unwrap_err();

        assert_eq!(
            error,
            BelowCapabilityFloor {
                missing_features: wgpu::Features::TIMESTAMP_QUERY,
                missing_downlevel_flags: wgpu::DownlevelFlags::COMPUTE_SHADERS
                    | wgpu::DownlevelFlags::INDIRECT_EXECUTION
                    | wgpu::DownlevelFlags::VERTEX_STORAGE
                    | wgpu::DownlevelFlags::ANISOTROPIC_FILTERING,
                missing_format_features: vec![
                    (
                        wgpu::TextureFormat::Depth32Float,
                        wgpu::TextureFormatFeatureFlags::MULTISAMPLE_X4
                    ),
                    (
                        wgpu::TextureFormat::Rgba16Float,
                        wgpu::TextureFormatFeatureFlags::MULTISAMPLE_RESOLVE
                    ),
                    (
                        wgpu::TextureFormat::Rgba8Unorm,
                        wgpu::TextureFormatFeatureFlags::MULTISAMPLE_X4
                    ),
                ],
                limits: vec![LimitGap {
                    name: "max_buffer_size",
                    required: 2_147_483_647,
                    adapter: 268_435_456,
                }],
            }
        );
        assert_eq!(
            error.to_string(),
            "adapter below the Capability floor (ADR 0021): \
             missing feature TIMESTAMP_QUERY; missing downlevel flag COMPUTE_SHADERS; \
             missing downlevel flag INDIRECT_EXECUTION; missing downlevel flag VERTEX_STORAGE; \
             missing downlevel flag ANISOTROPIC_FILTERING; \
             missing format feature MULTISAMPLE_X4 on Depth32Float; \
             missing format feature MULTISAMPLE_RESOLVE on Rgba16Float; \
             missing format feature MULTISAMPLE_X4 on Rgba8Unorm; \
             max_buffer_size 2147483647 required, adapter has 268435456"
        );
    }

    /// Every Texture a Blob holds is one the floor's devices can create.
    #[test]
    fn the_largest_cooked_texture_fits_the_floor() {
        assert!(crate::cooked::MAX_TEXTURE_SIDE <= floor_limits().max_texture_dimension_2d);
    }

    /// The floor's devices can create both of a Cascade's Probe textures.
    #[test]
    fn the_probe_textures_fit_the_floor() {
        use crate::render::probes::{
            DEPTH_MOMENTS_SIDE_TEXELS, IRRADIANCE_SIDE_TEXELS, MAP_GRID, padded_side_texels,
        };
        let limit = floor_limits().max_texture_dimension_2d;
        for side_texels in [IRRADIANCE_SIDE_TEXELS, DEPTH_MOMENTS_SIDE_TEXELS] {
            let side = padded_side_texels(side_texels);
            assert!(
                MAP_GRID.iter().all(|&maps| maps * side <= limit),
                "{side_texels}"
            );
        }
    }

    /// The vertex shader reads the whole vertex Arena through one storage
    /// binding (ADR 0019), which the floor holds to the default 128 MiB:
    /// Vulkan's minimum [ref:vulkan-max-storage-buffer-range] and lavapipe's
    /// `maxStorageBufferRange` [ref:mesa-25.2.8-gallivm-max-shader-buffer-size].
    #[test]
    fn the_vertex_arena_fits_one_storage_binding_of_the_floor() {
        let capacities = crate::assets::PoolCapacities::checked_in();
        assert!(capacities.vertex_arena_bytes <= floor_limits().max_storage_buffer_binding_size);
    }

    /// The Probe update fetches a hit's triangle through one storage binding
    /// of the whole index Arena.
    #[test]
    fn the_index_arena_fits_one_storage_binding_of_the_floor() {
        let capacities = crate::assets::PoolCapacities::checked_in();
        assert!(capacities.index_arena_bytes <= floor_limits().max_storage_buffer_binding_size);
    }

    /// The culling and main passes read the whole Instance buffer, and the
    /// Froxel and lit passes the whole light buffer, each through one storage
    /// binding, which the floor holds to 128 MiB as it does the vertex Arena's.
    #[test]
    fn the_instance_and_light_buffers_fit_one_storage_binding_of_the_floor() {
        use crate::render::{InstanceData, LightData, RenderCapacities};
        let capacities = RenderCapacities::checked_in();
        let binding_bytes = floor_limits().max_storage_buffer_binding_size;
        let instance_bytes = u64::from(capacities.instances) * size_of::<InstanceData>() as u64;
        let light_bytes = u64::from(capacities.lights) * size_of::<LightData>() as u64;
        assert!(
            instance_bytes <= binding_bytes,
            "{instance_bytes} > {binding_bytes}"
        );
        assert!(
            light_bytes <= binding_bytes,
            "{light_bytes} > {binding_bytes}"
        );
    }

    #[test]
    fn limits_exactly_at_the_floor_pass() {
        let limits = wgpu::Limits {
            max_buffer_size: 2_147_483_647,
            max_binding_array_elements_per_shader_stage: 65_536,
            max_acceleration_structures_per_shader_stage: 2,
            max_storage_buffers_per_shader_stage: 10,
            ..wgpu::Limits::default().using_minimum_supported_acceleration_structure_values()
        };
        assert_eq!(
            check_floor(
                floor_features(),
                floor_downlevel_flags(),
                &limits,
                &m4_pro_attachment_formats()
            ),
            Ok(())
        );
    }

    /// No instance starts a backend beside the one it tries, so DX12's debug
    /// layers never load under Vulkan.
    #[test]
    fn each_instance_names_one_backend() {
        for backend in BACKEND_ORDER {
            assert_eq!(
                instance_descriptor(backend).backends,
                wgpu::Backends::from(backend)
            );
        }
    }

    #[test]
    fn dx12_alone_refuses_creation_past_the_reported_memory_and_none_loses_the_device() {
        use wgpu::Backend::{Dx12, Metal, Vulkan};
        let thresholds = |backend| instance_descriptor(backend).memory_budget_thresholds;
        assert_eq!(thresholds(Dx12).for_resource_creation, Some(100));
        assert_eq!(thresholds(Vulkan).for_resource_creation, None);
        assert_eq!(thresholds(Metal).for_resource_creation, None);
        for backend in BACKEND_ORDER {
            assert_eq!(thresholds(backend).for_device_loss, None, "{backend:?}");
        }
    }

    #[test]
    fn backends_are_tried_vulkan_metal_then_dx12_among_those_built_and_requested() {
        use wgpu::Backend::{Dx12, Metal, Vulkan};
        use wgpu::Backends;
        let order = |built, requested| backend_order(built, requested).collect::<Vec<_>>();
        assert_eq!(
            order(Backends::PRIMARY, Backends::PRIMARY),
            [Vulkan, Metal, Dx12]
        );
        // Windows' build, as is and with `WGPU_BACKEND=dx12`.
        let windows = Backends::VULKAN | Backends::DX12;
        assert_eq!(order(windows, Backends::PRIMARY), [Vulkan, Dx12]);
        assert_eq!(order(windows, Backends::DX12), [Dx12]);
        // macOS's build, with `WGPU_BACKEND` naming a backend it lacks.
        assert_eq!(order(Backends::METAL, Backends::VULKAN), []);
    }

    /// A backend that fails falls through to the next, and when all fail the
    /// error names each one's cause, keeping the last as its source. `Noop`
    /// and `Gl`, which this build lacks, make instances that start nothing.
    #[test]
    fn a_failing_backend_falls_through_to_the_next() {
        use wgpu::Backend::{Gl, Noop};
        let mut tries = 0;
        let first_success_on_second_try =
            pollster::block_on(first_success(&[Noop, Gl], async |_| {
                tries += 1;
                match tries {
                    1 => anyhow::bail!("no driver"),
                    _ => Ok(tries),
                }
            }));
        assert_eq!(first_success_on_second_try.unwrap(), 2);

        let error = pollster::block_on(first_success(
            &[Noop, Gl],
            async |_| -> anyhow::Result<()> {
                Err(anyhow::Error::from(std::fmt::Error).context("no adapter"))
            },
        ))
        .unwrap_err();
        assert_eq!(
            format!("{error:#}"),
            "no usable backend; Noop: no adapter: an error occurred when formatting an argument; \
             Gl: no adapter: an error occurred when formatting an argument"
        );
        assert!(error.is::<std::fmt::Error>());
    }

    #[test]
    fn a_lost_device_is_logged_with_its_reason_and_message() {
        let device_loss = DeviceLoss::default();
        assert!(!device_loss.is_lost());
        let ((), log) = logged(|| {
            device_loss.report(wgpu::DeviceLostReason::Unknown, "Device is lost");
        });
        assert!(device_loss.is_lost());
        for expected in ["ERROR", "Unknown", "Device is lost"] {
            assert!(log.contains(expected), "no {expected} in {log}");
        }
    }

    #[test]
    fn dropping_or_destroying_a_device_logs_no_error() {
        let Some(dropped) = gpu_context() else { return };
        let ((), log) = logged(|| drop(dropped));
        assert!(!log.contains("ERROR"), "{log}");

        let Some(destroyed) = gpu_context() else {
            return;
        };
        let (polled, log) = logged(|| {
            destroyed.device.destroy();
            destroyed.device.poll(wgpu::PollType::wait_indefinitely())
        });
        polled.expect("a destroyed device polls");
        assert!(destroyed.device_loss.is_lost(), "the poll reports the loss");
        assert!(!log.contains("ERROR"), "{log}");
    }

    /// Each render target at the reference size sits alone in its device
    /// memory, though a buffer was allocated before it. Metal reports no
    /// allocator, and gives every texture its own memory.
    #[test]
    fn render_targets_at_the_reference_size_get_memory_of_their_own() {
        let context = match pollster::block_on(GpuContext::headless()) {
            Ok(context) => context,
            Err(error) if error.is::<wgpu::RequestAdapterError>() => {
                // Not `eprintln!`, which libtest captures from passing tests.
                writeln!(std::io::stderr(), "skipped: no GPU adapter: {error}").ok();
                return;
            }
            Err(error) => panic!("headless GPU context failed: {error:#}"),
        };
        let _buffer = context.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Memory Test Buffer"),
            size: 1 << 20,
            usage: wgpu::BufferUsages::STORAGE,
            mapped_at_creation: false,
        });
        let reference = crate::bench::Configuration::REFERENCE;
        let _targets = crate::render::targets::RenderTargets::new(
            &context.device,
            &crate::stats::gpu_memory::tests::gpu_memory(&context),
            reference.width,
            reference.height,
            false,
        );
        let Some(report) = context.device.generate_allocator_report() else {
            writeln!(
                std::io::stderr(),
                "skipped: the backend reports no allocator"
            )
            .ok();
            return;
        };
        let mut alone = Vec::new();
        for block in &report.blocks {
            let allocations = &report.allocations[block.allocations.clone()];
            let names: Vec<_> = allocations.iter().map(|other| &other.name).collect();
            for allocation in allocations {
                if allocation.size > DEVICE_MEMORY_BLOCK_BYTES {
                    assert_eq!(
                        names,
                        [&allocation.name],
                        "{} shares its block",
                        allocation.name
                    );
                    alone.push(allocation.name.as_str());
                }
            }
        }
        for target in [
            "Depth Texture",
            "Multisampled Colour Texture",
            "HDR Texture",
            "Surface Normals",
        ] {
            assert!(alone.contains(&target), "{target} not among {alone:?}");
        }
    }
}
