//! The targets whose size is the frame's, and the depth and colour
//! conventions every pass follows. Depth is reverse-Z with an infinite far
//! plane (ADR 0015): it clears to 0, the far plane, nearer is greater, and a
//! Hi-Z pyramid keeps the minimum, the farthest. The main pass draws at 4x
//! MSAA (ADR 0019) and resolves into the HDR target, which holds exposed
//! colour weighted by 1/(1 + luminance), so the resolve averages it in
//! display space (`resolve_weighted`, hdr.wgsl).

use crate::render::contact_pass::CONTACT_STRIDE;
use crate::render::near_ray_pass::NEAR_RAY_TILE;
use crate::stats::{Counted, GpuMemory, GpuMemoryKind};

/// The depth target's format.
pub const DEPTH_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;

/// Samples per pixel of the depth target and the multisampled colour, which
/// every pipeline that draws into them matches.
pub const SAMPLE_COUNT: u32 = 4;

/// The depth pyramid's format: a depth per texel.
pub const DEPTH_PYRAMID_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::R32Float;

/// The HDR target's format, and the multisampled colour's.
pub const HDR_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;

/// The shadow mask's format: a word of two halves per pixel and surface, a
/// bit per light and the Froxel slice the bits follow.
pub const SHADOW_MASK_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rg32Uint;

/// The surfaces of a pixel the shadow mask holds a word for, a layer each:
/// the one its nearest sample shows, and the farthest other one where its
/// samples show more than one, as surface-based antialiasing stores a
/// small, fixed number of surfaces per pixel and shades each once
/// [ref:salvi-2012-sbaa-surfaces].
pub const SHADOW_MASK_SURFACES: u32 = 2;

/// The format of the shadow mask's samples: a bit per sample of a pixel,
/// set where the sample shows the surface of the mask's second layer, then,
/// above those, a bit per sample for each of the first directional lights,
/// set where the light is hidden from the pixel's nearest surface: at that
/// sample on a shadow edge, and at the pixel elsewhere.
pub const SHADOW_MASK_SAMPLES_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::R32Uint;

/// The surface normals' format: each sample's triangle normal, then the
/// normal interpolated over the triangle, as octahedral coordinates
/// (`octahedral_encode`, common.wgsl) of 8 bits each, mapped from [-1, 1].
pub const SURFACE_NORMALS_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

/// The contact term's depth chain: a view depth per texel.
pub const CONTACT_DEPTH_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::R32Float;

/// Levels of the contact term's depth chain, each half the one below: as many
/// as one stage writes, the Capability floor's 4 storage textures.
pub const CONTACT_DEPTH_LEVELS: u32 = 4;

/// The contact term's format before it is filtered down columns: the depth
/// of the pixel it was found at, then its visibility and normal packed
/// (`pack_term`, contact_term.wgsl). What the near rays find is held alike.
pub const CONTACT_RAW_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rg32Uint;

/// The filtered contact term's format: a visibility per pixel.
pub const CONTACT_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::R32Float;

/// The formats of the multisampled targets the main pass draws into: depth,
/// the HDR colour and the surface normals. The Capability floor checks 4x
/// MSAA on each (ADR 0021), and `RenderTargets::new` creates no
/// multisampled target of another format.
pub const MULTISAMPLED_FORMATS: [wgpu::TextureFormat; 3] =
    [DEPTH_FORMAT, HDR_FORMAT, SURFACE_NORMALS_FORMAT];

/// The luminance of a linear colour in Rec. 709's primaries, the scene's, per
/// unit of each: ITU-R BT.709-6's luma weights (item 3.2), which are the Y
/// row of its linear RGB-to-XYZ matrix as ITU-R BT.2087-0 prints it
/// [ref:bt709-6-luma] [ref:bt2087-rec709-to-xyz]; WGSL declares them as
/// `LUMINANCE_COEFFICIENTS`.
pub const LUMINANCE_COEFFICIENTS: [f32; 3] = [0.2126, 0.7152, 0.0722];

/// Every size-dependent target, created together by `new`, which a resize
/// calls again. Bind groups are snapshots, not pointers: a pass builds the
/// bind groups that read targets in one function, `target_groups`, and the
/// Renderer holds what it returns beside the targets it read.
pub struct RenderTargets {
    depth: Counted<wgpu::TextureView>,
    /// A transient attachment, memoryless where the adapter allows: the pass
    /// that clears it resolves it into `hdr` before it ends.
    color: Counted<wgpu::TextureView>,
    /// The lit pass's colour, resolved, which the tonemapping pass reads.
    hdr: Counted<wgpu::TextureView>,
    /// The depth pyramid, every level, as phase two of the culling pass reads
    /// it.
    depth_pyramid: Counted<wgpu::TextureView>,
    /// A view of each level of the depth pyramid, the Hi-Z pyramid that
    /// holds the minimum depth over each share of the screen: level 0 half
    /// the targets' size, rounded down, and each level half the one below,
    /// to 1 × 1, the rows and columns of each level sharing the screen
    /// evenly.
    depth_pyramid_levels: Vec<wgpu::TextureView>,
    /// Which lights the shadow mask pass found hidden at each pixel, from
    /// each of its surfaces, which the lit pass reads.
    shadow_mask: Counted<wgpu::TextureView>,
    /// Which samples of each pixel show the shadow mask's second surface,
    /// and the first directional lights' verdicts at each sample of the
    /// pixel's nearest surface.
    shadow_mask_samples: Counted<wgpu::TextureView>,
    /// The shadow mask pass's list of the pixels whose samples show a second
    /// surface: a count, then an entry per pixel at most.
    second_surfaces: Counted<wgpu::Buffer>,
    /// The shadow mask pass's word per pixel of the first directional
    /// lights' verdicts at its nearest surface, which it compares with the
    /// neighbours' to find shadow edges.
    directional_verdicts: Counted<wgpu::Buffer>,
    /// The shadow mask pass's list of the pixels at a shadow edge, as
    /// `second_surfaces`.
    shadow_edges: Counted<wgpu::Buffer>,
    /// Each sample's surface normals, which the depth passes write with
    /// shadow rays on and the shadow mask and contact passes read.
    surface_normals: Counted<wgpu::TextureView>,
    /// The contact term's depth chain, every level, at least 8 × 8 so its
    /// last level holds a texel.
    contact_depths: Counted<wgpu::TextureView>,
    /// A view of each level of the contact term's depth chain, from level 0.
    contact_depth_levels: Vec<wgpu::TextureView>,
    /// The contact term found at one pixel in each `CONTACT_STRIDE` ×
    /// `CONTACT_STRIDE`, a texel per such pixel.
    contact_raw: Counted<wgpu::TextureView>,
    /// The contact term filtered across rows, at every pixel of the rows
    /// that hold one.
    contact_across: Counted<wgpu::TextureView>,
    /// The contact term filtered down columns, at every pixel, which the lit
    /// pass reads.
    contact: Counted<wgpu::TextureView>,
    near_rays: Option<NearRayTargets>,
}

/// The share of the Probes' light the near rays of each tile found, a texel
/// each, before and after its filter.
pub struct NearRayTargets {
    pub raw: Counted<wgpu::TextureView>,
    pub filtered: Counted<wgpu::TextureView>,
}

impl RenderTargets {
    /// Targets `width` × `height`, both non-zero, counted in `memory`, the near
    /// rays' among them with `near_rays`.
    pub fn new(
        device: &wgpu::Device,
        memory: &GpuMemory,
        width: u32,
        height: u32,
        near_rays: bool,
    ) -> RenderTargets {
        // The second surfaces' list holds a pixel's row in 14 bits
        // (`shadow_mask.wgsl`).
        assert!(height <= 1 << 14, "targets {height} pixels tall");
        let layered_target = |label, format, sample_count, layers, usage| {
            assert!(
                sample_count == 1 || MULTISAMPLED_FORMATS.contains(&format),
                "{label} is multisampled in {format:?}, which the Capability floor does not check"
            );
            let texture = memory.create_texture(
                device,
                GpuMemoryKind::RenderTargets,
                &wgpu::TextureDescriptor {
                    label: Some(label),
                    size: wgpu::Extent3d {
                        width,
                        height,
                        depth_or_array_layers: layers,
                    },
                    mip_level_count: 1,
                    sample_count,
                    dimension: wgpu::TextureDimension::D2,
                    format,
                    usage,
                    view_formats: &[],
                    texture_binding_view_dimension: None,
                },
            );
            let dimension = if layers > 1 {
                wgpu::TextureViewDimension::D2Array
            } else {
                wgpu::TextureViewDimension::D2
            };
            texture.map(|texture| {
                texture.create_view(&wgpu::TextureViewDescriptor {
                    dimension: Some(dimension),
                    ..wgpu::TextureViewDescriptor::default()
                })
            })
        };
        let target = |label, format, sample_count, usage| {
            layered_target(label, format, sample_count, 1, usage)
        };
        // A count, then an entry per pixel at most.
        let buffer = |label, size, usage| {
            memory.create_buffer(
                device,
                GpuMemoryKind::RenderTargets,
                &wgpu::BufferDescriptor {
                    label: Some(label),
                    size,
                    usage,
                    mapped_at_creation: false,
                },
            )
        };
        let pixel_list = |label| {
            buffer(
                label,
                (u64::from(width) * u64::from(height) + 1) * size_of::<u32>() as u64,
                wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            )
        };
        let pyramid_size = wgpu::Extent3d {
            width: (width / 2).max(1),
            height: (height / 2).max(1),
            depth_or_array_layers: 1,
        };
        let depth_pyramid = memory.create_texture(
            device,
            GpuMemoryKind::RenderTargets,
            &wgpu::TextureDescriptor {
                label: Some("Depth Pyramid"),
                size: pyramid_size,
                mip_level_count: pyramid_size.max_mips(wgpu::TextureDimension::D2),
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: DEPTH_PYRAMID_FORMAT,
                // Each level is written as storage, then read to reduce the next.
                usage: wgpu::TextureUsages::STORAGE_BINDING | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
                texture_binding_view_dimension: None,
            },
        );
        let contact_depths = memory.create_texture(
            device,
            GpuMemoryKind::RenderTargets,
            &wgpu::TextureDescriptor {
                label: Some("Contact Depths"),
                size: wgpu::Extent3d {
                    width: width.max(8),
                    height: height.max(8),
                    depth_or_array_layers: 1,
                },
                mip_level_count: CONTACT_DEPTH_LEVELS,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: CONTACT_DEPTH_FORMAT,
                usage: wgpu::TextureUsages::STORAGE_BINDING | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
                texture_binding_view_dimension: None,
            },
        );
        let contact_target = |label, format, target_width, target_height| {
            memory
                .create_texture(
                    device,
                    GpuMemoryKind::RenderTargets,
                    &wgpu::TextureDescriptor {
                        label: Some(label),
                        size: wgpu::Extent3d {
                            width: target_width,
                            height: target_height,
                            depth_or_array_layers: 1,
                        },
                        mip_level_count: 1,
                        sample_count: 1,
                        dimension: wgpu::TextureDimension::D2,
                        format,
                        usage: wgpu::TextureUsages::STORAGE_BINDING
                            | wgpu::TextureUsages::TEXTURE_BINDING,
                        view_formats: &[],
                        texture_binding_view_dimension: None,
                    },
                )
                .map(|texture| texture.create_view(&wgpu::TextureViewDescriptor::default()))
        };
        let lattice_width = width.div_ceil(CONTACT_STRIDE);
        let lattice_height = height.div_ceil(CONTACT_STRIDE);
        let near_ray_target = |label| {
            let [columns, rows] = [width, height].map(|side| side.div_ceil(NEAR_RAY_TILE));
            contact_target(label, CONTACT_RAW_FORMAT, columns, rows)
        };
        RenderTargets {
            contact_depth_levels: (0..CONTACT_DEPTH_LEVELS)
                .map(|level| {
                    contact_depths.create_view(&wgpu::TextureViewDescriptor {
                        base_mip_level: level,
                        mip_level_count: Some(1),
                        ..wgpu::TextureViewDescriptor::default()
                    })
                })
                .collect(),
            contact_depths: contact_depths
                .map(|texture| texture.create_view(&wgpu::TextureViewDescriptor::default())),
            contact_raw: contact_target(
                "Contact Raw",
                CONTACT_RAW_FORMAT,
                lattice_width,
                lattice_height,
            ),
            contact_across: contact_target(
                "Contact Across",
                CONTACT_RAW_FORMAT,
                width,
                lattice_height,
            ),
            contact: contact_target("Contact", CONTACT_FORMAT, width, height),
            near_rays: near_rays.then(|| NearRayTargets {
                raw: near_ray_target("Near Rays Raw"),
                filtered: near_ray_target("Near Rays"),
            }),
            // Bound by the depth pyramid, shadow mask, contact, light count
            // and buffer view passes.
            depth: target(
                "Depth Texture",
                DEPTH_FORMAT,
                SAMPLE_COUNT,
                wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            ),
            color: target(
                "Multisampled Colour Texture",
                HDR_FORMAT,
                SAMPLE_COUNT,
                wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TRANSIENT_ATTACHMENT,
            ),
            hdr: target(
                "HDR Texture",
                HDR_FORMAT,
                1,
                wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            ),
            depth_pyramid_levels: (0..depth_pyramid.mip_level_count())
                .map(|level| {
                    depth_pyramid.create_view(&wgpu::TextureViewDescriptor {
                        base_mip_level: level,
                        mip_level_count: Some(1),
                        ..wgpu::TextureViewDescriptor::default()
                    })
                })
                .collect(),
            depth_pyramid: depth_pyramid
                .map(|texture| texture.create_view(&wgpu::TextureViewDescriptor::default())),
            // Written as storage, then read by the lit pass, and copied out
            // by a capture of it.
            shadow_mask: layered_target(
                "Shadow Mask",
                SHADOW_MASK_FORMAT,
                1,
                SHADOW_MASK_SURFACES,
                wgpu::TextureUsages::STORAGE_BINDING
                    | wgpu::TextureUsages::TEXTURE_BINDING
                    | wgpu::TextureUsages::COPY_SRC,
            ),
            shadow_mask_samples: target(
                "Shadow Mask Samples",
                SHADOW_MASK_SAMPLES_FORMAT,
                1,
                wgpu::TextureUsages::STORAGE_BINDING | wgpu::TextureUsages::TEXTURE_BINDING,
            ),
            second_surfaces: pixel_list("Second Surfaces Buffer"),
            directional_verdicts: buffer(
                "Directional Verdicts Buffer",
                u64::from(width) * u64::from(height) * size_of::<u32>() as u64,
                wgpu::BufferUsages::STORAGE,
            ),
            shadow_edges: pixel_list("Shadow Edges Buffer"),
            surface_normals: target(
                "Surface Normals",
                SURFACE_NORMALS_FORMAT,
                SAMPLE_COUNT,
                wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            ),
        }
    }

    /// The surface normals.
    pub fn surface_normals(&self) -> &wgpu::TextureView {
        &self.surface_normals
    }

    /// The contact term's depth chain, every level.
    pub fn contact_depths(&self) -> &wgpu::TextureView {
        &self.contact_depths
    }

    /// A view of each level of the contact term's depth chain, from level 0.
    pub fn contact_depth_levels(&self) -> &[wgpu::TextureView] {
        &self.contact_depth_levels
    }

    /// The contact term found at one pixel in each `CONTACT_STRIDE` ×
    /// `CONTACT_STRIDE`.
    pub fn contact_raw(&self) -> &wgpu::TextureView {
        &self.contact_raw
    }

    /// The contact term filtered across rows.
    pub fn contact_across(&self) -> &wgpu::TextureView {
        &self.contact_across
    }

    /// With the near rays on.
    pub fn near_rays(&self) -> Option<&NearRayTargets> {
        self.near_rays.as_ref()
    }

    /// The filtered contact term, which the lit pass reads.
    pub fn contact(&self) -> &wgpu::TextureView {
        &self.contact
    }

    /// The surface normals as a depth pass writes them: cleared where
    /// `clear`, loaded otherwise, and stored for the shadow mask and contact
    /// passes.
    pub fn surface_normals_attachment(&self, clear: bool) -> wgpu::RenderPassColorAttachment<'_> {
        wgpu::RenderPassColorAttachment {
            view: &self.surface_normals,
            resolve_target: None,
            depth_slice: None,
            ops: wgpu::Operations {
                load: if clear {
                    wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT)
                } else {
                    wgpu::LoadOp::Load
                },
                store: wgpu::StoreOp::Store,
            },
        }
    }

    /// The depth target, as passes read it.
    pub fn depth(&self) -> &wgpu::TextureView {
        &self.depth
    }

    /// The HDR target, as the tonemapping pass reads it.
    pub fn hdr(&self) -> &wgpu::TextureView {
        &self.hdr
    }

    /// The depth pyramid, every level.
    pub fn depth_pyramid(&self) -> &wgpu::TextureView {
        &self.depth_pyramid
    }

    /// A view of each level of the depth pyramid, from level 0.
    pub fn depth_pyramid_levels(&self) -> &[wgpu::TextureView] {
        &self.depth_pyramid_levels
    }

    /// The shadow mask, every layer.
    pub fn shadow_mask(&self) -> &wgpu::TextureView {
        &self.shadow_mask
    }

    /// The samples of each pixel that show the shadow mask's second surface,
    /// and the first directional lights' verdicts at each sample of the
    /// pixel's nearest surface.
    pub fn shadow_mask_samples(&self) -> &wgpu::TextureView {
        &self.shadow_mask_samples
    }

    /// The shadow mask pass's list of second surfaces.
    pub fn second_surfaces(&self) -> &wgpu::Buffer {
        &self.second_surfaces
    }

    /// The shadow mask pass's directional verdicts.
    pub fn directional_verdicts(&self) -> &wgpu::Buffer {
        &self.directional_verdicts
    }

    /// The shadow mask pass's list of shadow edges.
    pub fn shadow_edges(&self) -> &wgpu::Buffer {
        &self.shadow_edges
    }

    /// The depth target as the attachment of the frame's first pass that
    /// draws depth: cleared to 0, the far plane, and stored.
    pub fn depth_attachment(&self) -> wgpu::RenderPassDepthStencilAttachment<'_> {
        wgpu::RenderPassDepthStencilAttachment {
            view: &self.depth,
            depth_ops: Some(wgpu::Operations {
                load: wgpu::LoadOp::Clear(0.0),
                store: wgpu::StoreOp::Store,
            }),
            stencil_ops: None,
        }
    }

    /// The depth target as the attachment of a pass that draws more depth
    /// for a later pass to read: loaded, and stored.
    pub fn loaded_depth_attachment(&self) -> wgpu::RenderPassDepthStencilAttachment<'_> {
        wgpu::RenderPassDepthStencilAttachment {
            view: &self.depth,
            depth_ops: Some(wgpu::Operations {
                load: wgpu::LoadOp::Load,
                store: wgpu::StoreOp::Store,
            }),
            stencil_ops: None,
        }
    }

    /// The depth target as the attachment of the frame's last pass that
    /// draws depth: loaded, and discarded unless `kept` for a later pass to
    /// read. A pass that writes depth and stores it writes the whole target
    /// back, a measurable cost at 1440p on the M4 Pro (measured:
    /// `docs/performance.md`, Measurements behind the code).
    pub fn final_depth_attachment(&self, kept: bool) -> wgpu::RenderPassDepthStencilAttachment<'_> {
        wgpu::RenderPassDepthStencilAttachment {
            view: &self.depth,
            depth_ops: Some(wgpu::Operations {
                load: wgpu::LoadOp::Load,
                store: if kept {
                    wgpu::StoreOp::Store
                } else {
                    wgpu::StoreOp::Discard
                },
            }),
            stencil_ops: None,
        }
    }

    /// The multisampled colour as a pass's attachment: cleared to `clear`,
    /// exposed colour, clamped and weighted as the lit pass clamps and weights
    /// what it draws (`resolve_weighted`, hdr.wgsl), and resolved at the
    /// pass's end into the HDR target; its samples are discarded, as a
    /// transient attachment's must be.
    pub fn color_attachment(&self, clear: wgpu::Color) -> wgpu::RenderPassColorAttachment<'_> {
        // fp16's largest finite value, so no backend stores infinity
        // (ADR 0023).
        let largest_half = 65504.0;
        let [red, green, blue] =
            [clear.r, clear.g, clear.b].map(|channel| channel.min(largest_half));
        let coefficients = LUMINANCE_COEFFICIENTS.map(f64::from);
        let luminance = coefficients[0] * red + coefficients[1] * green + coefficients[2] * blue;
        let weight = 1.0 / (1.0 + luminance);
        wgpu::RenderPassColorAttachment {
            view: &self.color,
            resolve_target: Some(&self.hdr),
            depth_slice: None,
            ops: wgpu::Operations {
                load: wgpu::LoadOp::Clear(wgpu::Color {
                    r: red * weight,
                    g: green * weight,
                    b: blue * weight,
                    a: clear.a,
                }),
                store: wgpu::StoreOp::Discard,
            },
        }
    }
}

/// The depth state of a pipeline that keeps the nearest depth: it passes
/// `Greater`, nearer being greater, and writes.
pub fn depth_stencil_state() -> wgpu::DepthStencilState {
    wgpu::DepthStencilState {
        format: DEPTH_FORMAT,
        depth_write_enabled: Some(true),
        depth_compare: Some(wgpu::CompareFunction::Greater),
        stencil: wgpu::StencilState::default(),
        bias: wgpu::DepthBiasState::default(),
    }
}

/// The depth state of a pipeline that draws only what a depth pre-pass kept:
/// it passes `Equal` and writes nothing.
pub fn depth_equal_state() -> wgpu::DepthStencilState {
    wgpu::DepthStencilState {
        depth_write_enabled: Some(false),
        depth_compare: Some(wgpu::CompareFunction::Equal),
        ..depth_stencil_state()
    }
}
