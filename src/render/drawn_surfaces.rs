//! Triangles drawn into the depth target and the surface normals without a
//! Renderer: what the depth passes (`main_pass`) leave there, for the tests of
//! a pass that reads them.

use crate::gpu::GpuContext;
use crate::render::shaders;
use crate::render::targets::{self, RenderTargets};

/// A flat triangle: its interpolated normal is its own.
#[repr(C)]
#[derive(Copy, Clone, bytemuck::Pod, bytemuck::Zeroable)]
pub(crate) struct DrawnTriangle {
    /// In clip space.
    pub corners: [[f32; 4]; 3],
    /// A unit vector toward the camera's side, then a 0.
    pub normal: [f32; 4],
}

/// The stages, after the shared parts.
const DRAWN_SURFACES: &str = "
struct DrawnTriangle {
    corners: array<vec4<f32>, 3>,
    normal: vec4<f32>,
}
struct DrawnCorner {
    @builtin(position) position: vec4<f32>,
    @location(0) @interpolate(flat) normal: vec3<f32>,
}
@group(0) @binding(0) var<storage, read> drawn_triangles: array<DrawnTriangle>;
@vertex
fn drawn_corner(@builtin(vertex_index) index: u32) -> DrawnCorner {
    return DrawnCorner(
        drawn_triangles[index / 3u].corners[index % 3u],
        drawn_triangles[index / 3u].normal.xyz
    );
}
@fragment
fn drawn_normals(corner: DrawnCorner) -> @location(0) vec4<f32> {
    return octahedral_encode(corner.normal).xyxy * 0.5 + 0.5;
}
";

/// Draws `triangles` into the depth target and the surface normals of
/// `render_targets`, as the depth pre-pass draws: both cleared to 0, keeping
/// the nearest.
pub(crate) fn draw_surfaces(
    context: &GpuContext,
    render_targets: &RenderTargets,
    triangles: &[DrawnTriangle],
) {
    let device = &context.device;
    let source = format!("{}\n{DRAWN_SURFACES}", shaders::SHARED.source());
    let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("Drawn Surfaces"),
        source: wgpu::ShaderSource::Wgsl(source.into()),
    });
    let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("Drawn Surfaces"),
        layout: None,
        vertex: wgpu::VertexState {
            module: &module,
            entry_point: Some("drawn_corner"),
            buffers: &[],
            compilation_options: wgpu::PipelineCompilationOptions::default(),
        },
        fragment: Some(wgpu::FragmentState {
            module: &module,
            entry_point: Some("drawn_normals"),
            targets: &[Some(targets::SURFACE_NORMALS_FORMAT.into())],
            compilation_options: wgpu::PipelineCompilationOptions::default(),
        }),
        primitive: wgpu::PrimitiveState::default(),
        depth_stencil: Some(targets::depth_stencil_state()),
        multisample: wgpu::MultisampleState {
            count: targets::SAMPLE_COUNT,
            ..wgpu::MultisampleState::default()
        },
        multiview_mask: None,
        cache: None,
    });
    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("Drawn Triangles"),
        size: size_of_val(triangles) as u64,
        usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    context
        .queue
        .write_buffer(&buffer, 0, bytemuck::cast_slice(triangles));
    let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("Drawn Surfaces"),
        layout: &pipeline.get_bind_group_layout(0),
        entries: &[wgpu::BindGroupEntry {
            binding: 0,
            resource: buffer.as_entire_binding(),
        }],
    });
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    let mut render_pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some("Drawn Surfaces"),
        color_attachments: &[Some(render_targets.surface_normals_attachment(true))],
        depth_stencil_attachment: Some(render_targets.depth_attachment()),
        occlusion_query_set: None,
        timestamp_writes: None,
        multiview_mask: None,
    });
    render_pass.set_pipeline(&pipeline);
    render_pass.set_bind_group(0, &bind_group, &[]);
    render_pass.draw(0..3 * triangles.len() as u32, 0..1);
    drop(render_pass);
    context.queue.submit([encoder.finish()]);
}
