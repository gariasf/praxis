use crate::render::bind_groups::{PROBE_VIEW_INPUTS, pipeline_layout};
use crate::render::probe_update_pass::ProbeUpdatePass;
use crate::render::probes::{CASCADE_SPACINGS_METRES, Cascades, PROBE_COUNT};
use crate::render::renderer::SharedBuffers;
use crate::render::{shaders, targets};

pub(crate) const PROBE_SPHERE_SEGMENTS: u32 = 12;

pub(crate) const PROBE_SPHERE_RINGS: u32 = 6;

pub(crate) const PROBE_SPHERE_RADIUS_METRES: f32 = CASCADE_SPACINGS_METRES[0] / 8.0;

const PROBE_SPHERE_VERTICES: u32 = 6 * PROBE_SPHERE_SEGMENTS * PROBE_SPHERE_RINGS;

/// A sphere at each Probe of the finest Cascade, which the lit pass draws.
pub struct ProbeViewPass {
    pipeline: wgpu::RenderPipeline,
    bind_group: wgpu::BindGroup,
}

impl ProbeViewPass {
    /// The spheres of `probe_update`'s finest Cascade, seen through `shared`'s camera.
    pub fn new(
        device: &wgpu::Device,
        shared: &SharedBuffers,
        probe_update: &ProbeUpdatePass,
    ) -> ProbeViewPass {
        let layout = PROBE_VIEW_INPUTS.layout(device);
        let shader = device.create_shader_module(shaders::PROBE_VIEW.descriptor());
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("Probe View Pipeline"),
            layout: Some(&pipeline_layout(
                device,
                "Probe View Pipeline Layout",
                &[(&PROBE_VIEW_INPUTS, &layout)],
            )),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_probe_sphere"),
                buffers: &[],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_probe_sphere"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: targets::HDR_FORMAT,
                    blend: Some(wgpu::BlendState::REPLACE),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            }),
            primitive: wgpu::PrimitiveState {
                cull_mode: Some(wgpu::Face::Back),
                ..wgpu::PrimitiveState::default()
            },
            depth_stencil: Some(targets::depth_stencil_state()),
            multisample: wgpu::MultisampleState {
                count: targets::SAMPLE_COUNT,
                ..wgpu::MultisampleState::default()
            },
            multiview_mask: None,
            cache: None,
        });
        let irradiance = Cascades::layers(probe_update.cascades().irradiance());
        let bind_group = PROBE_VIEW_INPUTS.bind_group(
            device,
            &layout,
            [
                ("camera", shared.camera.as_entire_binding()),
                (
                    "probe_cascades",
                    probe_update.cascades_buffer().as_entire_binding(),
                ),
                (
                    "probe_irradiance",
                    wgpu::BindingResource::TextureView(&irradiance),
                ),
                (
                    "probe_states",
                    probe_update.cascades().states().as_entire_binding(),
                ),
            ],
        );
        ProbeViewPass {
            pipeline,
            bind_group,
        }
    }

    /// Draws the spheres into `lit_pass`, after its own draws, with one call.
    pub fn record(&self, lit_pass: &mut wgpu::RenderPass<'_>) {
        lit_pass.set_pipeline(&self.pipeline);
        lit_pass.set_bind_group(PROBE_VIEW_INPUTS.index, &self.bind_group, &[]);
        lit_pass.draw(0..PROBE_SPHERE_VERTICES, 0..PROBE_COUNT);
    }
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use glam::{DVec3, Vec3Swizzles};

    use super::*;
    use crate::camera::{Camera, FIELD_OF_VIEW};
    use crate::capture::{FrameWait, ProbeHold, ReadBack, render_frames};
    use crate::gpu::GpuContext;
    use crate::render::RenderSwitches;
    use crate::scenes::ReferenceScene;

    const WIDTH: u32 = 320;
    const HEIGHT: u32 = 180;
    /// A cycle of updates of each Cascade, the first one frame longer, fills
    /// every Probe; the last frame shows the finest's filled.
    const FRAMES: u32 = 34;
    /// A frame of `house`'s camera path in the open yard.
    const YARD_FRAME: u32 = 750;

    /// From the open yard, with the Cascade centred about the camera, a camera
    /// aimed at the Probe 2.5 m above the grass finds a sphere at the
    /// middle of the frame, lit by the sky where it faces up and by the sunlit
    /// grass where it faces down: its top the bluer, and green the larger
    /// share of its bottom, as the sky, brighter than the grass sends back,
    /// can out-green it.
    #[test]
    fn a_sphere_stands_at_a_probe_bright_where_it_faces_the_sky() {
        let context = match pollster::block_on(GpuContext::headless()) {
            Ok(context) => context,
            Err(error) if error.is::<wgpu::RequestAdapterError>() => {
                writeln!(std::io::stderr(), "skipped: no GPU adapter: {error}").ok();
                return;
            }
            Err(error) => panic!("headless GPU context failed: {error:#}"),
        };
        let house = ReferenceScene::House;
        let camera = house.camera_at(YARD_FRAME, DVec3::ZERO);
        let toward_probe = DVec3::new(33.5, 2.5, 48.5) - camera.position;
        let camera_at = |_| Camera {
            yaw: toward_probe.z.atan2(toward_probe.x) as f32,
            pitch: toward_probe.y.atan2(toward_probe.xz().length()) as f32,
            ..house.camera_at(YARD_FRAME, DVec3::ZERO)
        };
        let capture = |probe_view| {
            let (mut pixels, _, _) = render_frames(
                &context,
                house,
                DVec3::ZERO,
                &camera_at,
                WIDTH,
                HEIGHT,
                0..FRAMES,
                &[FRAMES - 1],
                ReadBack::Target,
                house.frame_delta(),
                RenderSwitches {
                    probes: true,
                    probe_view,
                    wait_for_static_tlas: true,
                    ..RenderSwitches::default()
                },
                FrameWait::Block,
                ..,
                ProbeHold::Never,
            )
            .expect("capture failed");
            pixels.remove(0)
        };
        let (with_spheres, without) = (capture(true), capture(false));

        let pixel_metres = 2.0 * f64::from(FIELD_OF_VIEW / 2.0).tan() / f64::from(HEIGHT);
        let radius_pixels =
            f64::from(PROBE_SPHERE_RADIUS_METRES) / (toward_probe.length() * pixel_metres);
        let channels = |pixels: &[u8], rows_up: f64| {
            let row = (f64::from(HEIGHT) / 2.0 - rows_up) as u32;
            let start = ((row * WIDTH + WIDTH / 2) * 4) as usize;
            [0, 1, 2].map(|channel| i32::from(pixels[start + channel]))
        };
        let (centre, beyond) = (channels(&with_spheres, 0.0), channels(&without, 0.0));
        let difference = (0..3).map(|channel| (centre[channel] - beyond[channel]).abs());
        assert!(
            difference.max() > Some(8),
            "the Probe's place reads {centre:?} with the spheres, {beyond:?} without"
        );
        let (top, bottom) = (
            channels(&with_spheres, 0.8 * radius_pixels),
            channels(&with_spheres, -0.8 * radius_pixels),
        );
        let green_share =
            |pixel: [i32; 3]| f64::from(pixel[1]) / f64::from(pixel.iter().sum::<i32>());
        assert!(
            green_share(bottom) > green_share(top) + 0.05 && bottom[2] < top[2] - 4,
            "the sphere's top reads {top:?}, its bottom {bottom:?}"
        );
    }
}
