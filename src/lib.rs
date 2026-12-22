use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use winit::{
    application::ApplicationHandler,
    event::{KeyEvent, MouseScrollDelta, WindowEvent},
    event_loop::{ActiveEventLoop, EventLoop},
    keyboard::{KeyCode, PhysicalKey},
    window::{Window, WindowId},
};

use crate::camera::Camera;
use crate::frame_monitor::{FrameMonitor, Phase};
use crate::gpu::{DeviceLoss, GpuContext};
use crate::input::Input;
use crate::state::State;
use crate::time::clamp_frame_delta;
use crate::window_title::{WindowTitle, scene_title};

mod assets;
pub mod bench;
mod camera;
mod capture;
mod components;
#[cfg(feature = "cook")]
pub mod cook;
mod environment;
mod frame_monitor;
pub mod gpu;
mod helmet;
mod input;
pub mod preflight;
mod render;
mod scenes;
mod state;
mod stats;
#[cfg_attr(not(test), allow(dead_code))]
mod streaming;
mod threading;
mod time;
mod transform;
mod window_title;

pub use assets::cooked;
pub use capture::{
    GOLDEN_DIRECTORY, GOLDEN_TOLERANCE, ImageDifference, LOOKUP_SHIFT_CAPTURE_SIZE,
    LOOKUP_SHIFT_FRAMES, LOOKUP_SHIFTS_MILLIMETRES, PixelRectangle, ProbeCapture,
    ShadowMaskDifference, WALL_REGION_CAPTURE_SIZE, WALL_REGIONS, WallRegion, WallResidual,
    capture, capture_frames, capture_probes, compare_images, difference_image, golden_captures,
    golden_key, shadow_mask_differences, share_off_by_more_than, wall_residual,
};
pub use render::{
    BufferView, CrowdForm, RenderSwitches, blas_bytes, compacted_blas_fraction, tlas_bytes,
};
pub use scenes::{DEFAULT_MODEL, MotionPath, ReferenceScene, house};
pub use stats::{FrameStats, GpuFrameStats, GpuMemoryKind};

const LOGICAL_PIXELS_PER_SCROLLED_LINE: f32 = 20.0;

impl ApplicationHandler for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        let window_attributes = Window::default_attributes()
            .with_title(scene_title(self.scene))
            .with_inner_size(winit::dpi::PhysicalSize::new(2560, 1440));

        let window = Arc::new(event_loop.create_window(window_attributes).unwrap());
        let size = window.inner_size();
        tracing::info!(width = size.width, height = size.height, "window created");
        window
            .set_cursor_grab(winit::window::CursorGrabMode::Confined)
            .ok();
        window.set_cursor_visible(false);

        match pollster::block_on(WindowShell::new(
            window,
            self.scene,
            self.frame_dumps.clone(),
        )) {
            Ok(shell) => self.shell = Some(shell),
            Err(error) => {
                self.error = Some(error);
                event_loop.exit();
            }
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        let shell = match &mut self.shell {
            Some(shell) => shell,
            None => return,
        };

        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::Resized(size) => {
                shell.follow_display();
                shell.resize(size.width, size.height);
            }
            WindowEvent::Moved(_) | WindowEvent::ScaleFactorChanged { .. } => {
                shell.follow_display();
            }
            WindowEvent::RedrawRequested => {
                if let Err(error) = shell.redraw() {
                    self.error = Some(error.context("redraw failed"));
                    event_loop.exit();
                }
            }
            WindowEvent::KeyboardInput {
                event:
                    KeyEvent {
                        physical_key: PhysicalKey::Code(code),
                        state: key_state,
                        repeat,
                        ..
                    },
                ..
            } => {
                let mut input = shell.state.simulation.world.resource_mut::<Input>();
                if key_state.is_pressed() {
                    input.pressed.insert(code);
                    if !repeat {
                        input.just_pressed.insert(code);
                    }
                } else {
                    input.pressed.remove(&code);
                }
                if code == KeyCode::Escape && key_state.is_pressed() {
                    event_loop.exit();
                }
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let scrolled_lines = match delta {
                    MouseScrollDelta::LineDelta(_, lines) => lines,
                    MouseScrollDelta::PixelDelta(position) => {
                        let logical = position.to_logical::<f32>(shell.window.scale_factor());
                        logical.y / LOGICAL_PIXELS_PER_SCROLLED_LINE
                    }
                };
                let mut camera = shell.state.simulation.world.resource_mut::<Camera>();
                camera.scale_speed_by_scrolled_lines(scrolled_lines);
            }
            _ => {}
        }
    }

    fn device_event(
        &mut self,
        _event_loop: &ActiveEventLoop,
        _device_id: winit::event::DeviceId,
        event: winit::event::DeviceEvent,
    ) {
        if let Some(shell) = &mut self.shell
            && let winit::event::DeviceEvent::MouseMotion { delta } = event
        {
            let mut camera = shell.state.simulation.world.resource_mut::<Camera>();
            camera.yaw += delta.0 as f32 * camera.sensitivity;
            camera.pitch -= delta.1 as f32 * camera.sensitivity;
            camera.pitch = camera.pitch.clamp(-1.5, 1.5); // ~86 degrees
        }
    }
}

struct App {
    /// The Reference scene the window opens on.
    scene: ReferenceScene,
    /// Where a Late frame's ring is dumped, if anywhere.
    frame_dumps: Option<PathBuf>,
    shell: Option<WindowShell>,
    /// Why the window could not start, or why a redraw failed, returned once
    /// the event loop exits.
    error: Option<anyhow::Error>,
}

/// The window, the surface it presents through, and the State that renders
/// into that surface on wall-clock time.
struct WindowShell {
    window: Arc<Window>,
    surface: wgpu::Surface<'static>,
    device: wgpu::Device,
    queue: wgpu::Queue,
    config: wgpu::SurfaceConfiguration,
    is_surface_configured: bool,
    device_loss: DeviceLoss,
    skipped_redraws: SkippedRedraws,
    last_frame: Option<Instant>,
    title: WindowTitle,
    state: State,
    frame_monitor: FrameMonitor,
}

impl WindowShell {
    async fn new(
        window: Arc<Window>,
        scene: ReferenceScene,
        frame_dumps: Option<PathBuf>,
    ) -> anyhow::Result<Self> {
        let size = window.inner_size();
        let (context, surface, surface_format) = GpuContext::with_surface(window.clone()).await?;
        let surface_caps = surface.get_capabilities(&context.adapter);

        let config = surface_configuration(surface_format, &surface_caps, size);
        tracing::debug!(
            ?surface_format,
            present_mode = ?config.present_mode,
            "surface format and present mode chosen"
        );

        let refresh_period = refresh_period(&window).unwrap_or(UNREPORTED_REFRESH_PERIOD);
        let frame_monitor = FrameMonitor::start(refresh_period, frame_dumps)?;
        let is_surface_configured = size.width > 0 && size.height > 0;
        if is_surface_configured {
            surface.configure(&context.device, &config);
        }

        // A minimised window reports a zero size; State takes the real one on resize.
        let state = State::new(
            &context,
            surface_format,
            size.width.max(1),
            size.height.max(1),
            scene,
            glam::DVec3::ZERO,
            RenderSwitches::default(),
        )?;

        Ok(Self {
            window,
            surface,
            device: context.device,
            queue: context.queue,
            config,
            is_surface_configured,
            device_loss: context.device_loss,
            skipped_redraws: SkippedRedraws::default(),
            last_frame: None,
            title: WindowTitle::new(scene),
            state,
            frame_monitor,
        })
    }

    /// Judges the frames after it by the refresh of the display the window
    /// is on, or the last one read while it reports none.
    fn follow_display(&mut self) {
        if let Some(refresh_period) = refresh_period(&self.window) {
            self.frame_monitor.set_refresh_period(refresh_period);
        }
    }

    fn resize(&mut self, width: u32, height: u32) {
        tracing::debug!(width, height, "resize requested");
        if width > 0 && height > 0 {
            self.config.width = width;
            self.config.height = height;
            self.surface.configure(&self.device, &self.config);
            self.state.resize(width, height);
            self.is_surface_configured = true;
        }
        self.frame_monitor.interrupt();
    }

    /// Draws a frame, which the frame monitor watches for a Stall.
    fn redraw(&mut self) -> anyhow::Result<()> {
        self.frame_monitor.redraw_began(Instant::now());
        let drawn = self.draw();
        self.frame_monitor.redraw_ended(Instant::now());
        drawn
    }

    /// Advances the State by the wall-clock time since the previous frame and
    /// presents its render, then retitles the window when that is due; a
    /// redraw that acquires no surface texture skips all three, and one that
    /// finds the device or the surface lost is an error.
    fn draw(&mut self) -> anyhow::Result<()> {
        self.window.request_redraw();

        // Before the acquire too, as a configure that meets the loss in its
        // wait or in wgpu-hal leaves the surface unconfigured
        // [ref:wgpu-core-31-configure-takes-presentation], and the acquire
        // would panic.
        ensure_device(self.device_loss.is_lost())?;

        // We can't render unless the surface is configured
        if !self.is_surface_configured || self.window.is_minimized() == Some(true) {
            self.frame_monitor.interrupt();
        }
        if !self.is_surface_configured {
            return Ok(());
        }

        // Measured before acquire (ADR 0022) and on every redraw, so time
        // while no frame is drawn is dropped rather than replayed at once.
        let now = Instant::now();
        let frame_delta = self.last_frame.map_or(Duration::ZERO, |last_frame| {
            clamp_frame_delta(now - last_frame)
        });
        self.last_frame = Some(now);

        let (status, output) = match self.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(surface_texture) => {
                (wgpu::SurfaceStatus::Good, Some(surface_texture))
            }
            wgpu::CurrentSurfaceTexture::Suboptimal(surface_texture) => {
                (wgpu::SurfaceStatus::Suboptimal, Some(surface_texture))
            }
            wgpu::CurrentSurfaceTexture::Timeout => (wgpu::SurfaceStatus::Timeout, None),
            wgpu::CurrentSurfaceTexture::Occluded => (wgpu::SurfaceStatus::Occluded, None),
            wgpu::CurrentSurfaceTexture::Outdated => (wgpu::SurfaceStatus::Outdated, None),
            wgpu::CurrentSurfaceTexture::Lost => (wgpu::SurfaceStatus::Lost, None),
            wgpu::CurrentSurfaceTexture::Validation => (wgpu::SurfaceStatus::Validation, None),
        };
        let acquired = Instant::now();
        let is_suboptimal = matches!(status, wgpu::SurfaceStatus::Suboptimal);
        // Not a `Timeout` or a `Validation`, which hold up the next frame.
        let is_interrupted = matches!(
            status,
            wgpu::SurfaceStatus::Occluded | wgpu::SurfaceStatus::Outdated
        );
        // Asked after the acquire, which can be what finds the device lost.
        let device_is_lost = self.device_loss.is_lost();
        let action = self.skipped_redraws.redraw_action(status, device_is_lost)?;
        let Some(output) = output else {
            if is_interrupted {
                self.frame_monitor.interrupt();
            }
            if action == RedrawAction::Reconfigure {
                self.surface.configure(&self.device, &self.config);
            }
            return Ok(());
        };

        // Only a frame that will be drawn advances and uploads.
        self.frame_monitor.redraw_entered(Phase::Update, acquired);
        self.state.update(frame_delta);
        let updated = Instant::now();
        self.frame_monitor.redraw_entered(Phase::Render, updated);

        let view = output
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());
        let _ = self.state.render(&view);
        let rendered = Instant::now();
        self.frame_monitor.redraw_entered(Phase::Present, rendered);
        self.queue.present(output);
        let marks = [now, acquired, updated, rendered, Instant::now()];

        self.frame_monitor.frame_presented(
            self.state.frames_rendered() - 1,
            marks,
            &self.state.recorder.counters,
            self.state.gpu_frame_stats(),
            |visit| self.state.recorder.visit_cpu_times(visit),
        );

        let gpu_frames = self.state.gpu_frame_stats().iter();
        let title = self.title.frame_presented(
            now,
            self.state.recorder.counters.cpu_frame_time,
            gpu_frames.map(|stats| stats.frame_time),
        );
        if let Some(title) = title {
            self.window.set_title(&title);
        }

        // Only after presenting: wgpu rejects a reconfigure while a texture
        // acquired from the surface is alive.
        if is_suboptimal {
            tracing::debug!("surface suboptimal, reconfiguring");
            self.surface.configure(&self.device, &self.config);
            self.frame_monitor.interrupt();
        }

        Ok(())
    }
}

const UNREPORTED_REFRESH_PERIOD: Duration = Duration::from_nanos(16_666_667);

/// How long the monitor that shows `window` shows each frame; `None` where
/// it reports no rate.
fn refresh_period(window: &Window) -> Option<Duration> {
    let monitor = window.current_monitor();
    let millihertz = monitor.and_then(|monitor| monitor.refresh_rate_millihertz());
    let millihertz = millihertz.filter(|&rate| rate > 0)?;
    Some(Duration::from_secs_f64(1_000.0 / f64::from(millihertz)))
}

/// The window's surface: it presents in Fifo, which wgpu supports on every
/// platform and which shows one queued frame per refresh of the display
/// [ref:wgpu-types-30-fifo-everywhere], rather than in the mode the backend
/// lists first.
fn surface_configuration(
    surface_format: wgpu::TextureFormat,
    surface_capabilities: &wgpu::SurfaceCapabilities,
    size: winit::dpi::PhysicalSize<u32>,
) -> wgpu::SurfaceConfiguration {
    wgpu::SurfaceConfiguration {
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        format: surface_format,
        width: size.width,
        height: size.height,
        present_mode: wgpu::PresentMode::Fifo,
        alpha_mode: surface_capabilities.alpha_modes[0],
        view_formats: vec![],
        desired_maximum_frame_latency: render::FRAMES_IN_FLIGHT as u32,
        color_space: wgpu::SurfaceColorSpace::Auto,
    }
}

/// An error once the device is lost.
fn ensure_device(device_is_lost: bool) -> anyhow::Result<()> {
    anyhow::ensure!(!device_is_lost, "the GPU device was lost");
    Ok(())
}

/// What a redraw does about the status its acquire gave.
#[derive(Debug, PartialEq, Eq)]
enum RedrawAction {
    /// Draws a frame into the surface texture acquired and presents it.
    Draw,
    /// Configures the surface again and draws nothing.
    Reconfigure,
    /// Draws nothing.
    Skip,
}

/// The redraws skipped since the last frame drawn, an episode, and what the
/// log has said of them. A redraw that reconfigured the surface is not one.
#[derive(Default)]
struct SkippedRedraws {
    count: u64,
    /// Whether a `Timeout` or a `Validation` of this episode was warned about.
    is_warned: bool,
    /// Whether an `Occluded` of this episode was logged.
    is_occlusion_logged: bool,
}

impl SkippedRedraws {
    /// What a redraw does, given the status its acquire gave; an error once
    /// the device or the surface is lost.
    fn redraw_action(
        &mut self,
        status: wgpu::SurfaceStatus,
        device_is_lost: bool,
    ) -> anyhow::Result<RedrawAction> {
        ensure_device(device_is_lost)?;
        match status {
            wgpu::SurfaceStatus::Good | wgpu::SurfaceStatus::Suboptimal => {
                let episode = std::mem::take(self);
                // As loud as the episode was, so a log that says redraws
                // stopped says that they resumed.
                if episode.is_warned {
                    tracing::warn!(skipped = episode.count, "redraws resumed");
                } else if episode.count > 0 {
                    tracing::debug!(skipped = episode.count, "redraws resumed");
                }
                Ok(RedrawAction::Draw)
            }
            wgpu::SurfaceStatus::Timeout | wgpu::SurfaceStatus::Validation => {
                self.count += 1;
                if !self.is_warned {
                    tracing::warn!(?status, "redraw skipped");
                    self.is_warned = true;
                }
                Ok(RedrawAction::Skip)
            }
            wgpu::SurfaceStatus::Occluded => {
                self.count += 1;
                if !self.is_occlusion_logged {
                    tracing::debug!(?status, "redraw skipped");
                    self.is_occlusion_logged = true;
                }
                Ok(RedrawAction::Skip)
            }
            wgpu::SurfaceStatus::Outdated => {
                tracing::warn!("surface outdated, reconfiguring");
                Ok(RedrawAction::Reconfigure)
            }
            wgpu::SurfaceStatus::Lost => anyhow::bail!("the surface was lost"),
        }
    }
}

/// Opens the window on `scene`, at its camera path's first frame, and runs
/// it until it closes; with `frame_dumps`, writes the frames before a Late
/// frame into that directory.
pub fn run(scene: ReferenceScene, frame_dumps: Option<PathBuf>) -> anyhow::Result<()> {
    let event_loop = EventLoop::new()?;
    let mut app = App {
        scene,
        frame_dumps,
        shell: None,
        error: None,
    };
    event_loop.run_app(&mut app)?;

    let Some(error) = app.error else {
        return Ok(());
    };
    if let Some(shell) = &mut app.shell {
        // Its Drop never runs: the shell is forgotten below.
        shell.frame_monitor.finish();
    }
    // Left to the process's exit to free: dropping a Vulkan swapchain whose
    // last frame a lost device never presented is unverified on wgpu-hal
    // 31.0.1, which skips the semaphore that frame holds where 30 panicked
    // [ref:wgpu-hal-31-swapchain-semaphore-skipped], and a panic there
    // would replace the error.
    std::mem::forget(app.shell);
    Err(error)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::assets::pools::tests::logged_to;
    use wgpu::SurfaceStatus;

    /// The lists are the RTX 2070 SUPER's, on Vulkan and then on DX12.
    #[test]
    fn the_window_presents_in_fifo_whatever_the_backend_lists_first() {
        use wgpu::PresentMode::{Fifo, FifoRelaxed, Immediate, Mailbox};
        let present_mode = |present_modes: Vec<wgpu::PresentMode>| {
            surface_configuration(
                wgpu::TextureFormat::Bgra8Unorm,
                &wgpu::SurfaceCapabilities {
                    present_modes,
                    alpha_modes: vec![wgpu::CompositeAlphaMode::Opaque],
                    ..wgpu::SurfaceCapabilities::default()
                },
                winit::dpi::PhysicalSize::new(2560, 1440),
            )
            .present_mode
        };
        assert_eq!(
            present_mode(vec![Fifo, FifoRelaxed, Mailbox, Immediate]),
            Fifo
        );
        assert_eq!(present_mode(vec![Mailbox, Fifo, Immediate]), Fifo);
    }

    /// What a redraw does after `skipped`, and what it logs, `debug!`
    /// included.
    fn redraw(
        skipped: &mut SkippedRedraws,
        status: SurfaceStatus,
        device_is_lost: bool,
    ) -> (anyhow::Result<RedrawAction>, String) {
        logged_to(tracing::Level::DEBUG, || {
            skipped.redraw_action(status, device_is_lost)
        })
    }

    #[test]
    fn a_lost_device_is_an_error_whatever_the_acquire_gave() {
        for status in [
            SurfaceStatus::Good,
            SurfaceStatus::Suboptimal,
            SurfaceStatus::Timeout,
            SurfaceStatus::Occluded,
            SurfaceStatus::Outdated,
            SurfaceStatus::Lost,
            SurfaceStatus::Validation,
        ] {
            let name = format!("{status:?}");
            let (action, log) = redraw(&mut SkippedRedraws::default(), status, true);
            assert_eq!(
                action.unwrap_err().to_string(),
                "the GPU device was lost",
                "{name}"
            );
            assert_eq!(log, "", "{name}");
        }
    }

    #[test]
    fn each_status_that_skips_nothing_draws_reconfigures_or_is_an_error() {
        let mut skipped = SkippedRedraws::default();
        for status in [SurfaceStatus::Good, SurfaceStatus::Suboptimal] {
            let (action, log) = redraw(&mut skipped, status, false);
            assert_eq!((action.unwrap(), log.as_str()), (RedrawAction::Draw, ""));
        }

        let (action, log) = redraw(&mut skipped, SurfaceStatus::Outdated, false);
        assert_eq!(action.unwrap(), RedrawAction::Reconfigure);
        assert!(log.contains("WARN") && log.contains("outdated"), "{log}");

        let (action, log) = redraw(&mut skipped, SurfaceStatus::Lost, false);
        assert_eq!(action.unwrap_err().to_string(), "the surface was lost");
        assert_eq!(log, "");
    }

    #[test]
    fn a_redraw_skipped_by_timeout_or_validation_is_warned_about_once_per_episode() {
        let mut skipped = SkippedRedraws::default();
        for (status, name) in [
            (SurfaceStatus::Timeout, "Timeout"),
            (SurfaceStatus::Validation, "Validation"),
        ] {
            let (action, log) = redraw(&mut skipped, status, false);
            assert_eq!(action.unwrap(), RedrawAction::Skip, "{name}");
            assert!(log.contains("WARN") && log.contains(name), "{log}");

            for status in [SurfaceStatus::Timeout, SurfaceStatus::Validation] {
                let (action, log) = redraw(&mut skipped, status, false);
                assert_eq!(action.unwrap(), RedrawAction::Skip, "{name}");
                assert_eq!(log, "", "{name}");
            }

            // A frame drawn ends the episode.
            redraw(&mut skipped, SurfaceStatus::Good, false).0.unwrap();
        }
    }

    #[test]
    fn a_redraw_skipped_by_occlusion_is_a_debug_line_once_per_episode() {
        let mut skipped = SkippedRedraws::default();
        for _ in 0..2 {
            let (action, log) = redraw(&mut skipped, SurfaceStatus::Occluded, false);
            assert_eq!(action.unwrap(), RedrawAction::Skip);
            assert!(log.contains("DEBUG") && log.contains("Occluded"), "{log}");

            let (action, log) = redraw(&mut skipped, SurfaceStatus::Occluded, false);
            assert_eq!(action.unwrap(), RedrawAction::Skip);
            assert_eq!(log, "");

            redraw(&mut skipped, SurfaceStatus::Good, false).0.unwrap();
        }

        // A timeout in an episode that began occluded is still warned about.
        redraw(&mut skipped, SurfaceStatus::Occluded, false)
            .0
            .unwrap();
        let (_, log) = redraw(&mut skipped, SurfaceStatus::Timeout, false);
        assert!(log.contains("WARN") && log.contains("Timeout"), "{log}");
    }

    #[test]
    fn the_first_frame_drawn_after_an_episode_says_how_many_redraws_it_skipped() {
        use SurfaceStatus::{Good, Occluded, Outdated, Timeout, Validation};
        let episodes = [
            // Seen wherever the episode's warning was.
            (vec![Timeout, Validation, Occluded], "WARN", "skipped=3"),
            (vec![Occluded, Timeout], "WARN", "skipped=2"),
            // Occlusion alone stays at debug.
            (vec![Occluded, Occluded], "DEBUG", "skipped=2"),
            // An outdated surface was reconfigured, not skipped.
            (vec![Timeout, Outdated], "WARN", "skipped=1"),
        ];
        let mut skipped = SkippedRedraws::default();
        for (statuses, level, count) in episodes {
            for status in statuses {
                redraw(&mut skipped, status, false).0.unwrap();
            }
            let (action, log) = redraw(&mut skipped, Good, false);
            assert_eq!(action.unwrap(), RedrawAction::Draw);
            assert!(log.contains(level) && log.contains(count), "{log}");

            let (_, log) = redraw(&mut skipped, Good, false);
            assert_eq!(log, "", "only the first frame says");
        }
    }
}
