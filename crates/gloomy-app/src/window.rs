//! Window wrapper managing wgpu surface and rendering.

use crate::schedule::FrameScheduler;
use gloomy_core::GloomyRenderer;
use std::sync::Arc;
use std::time::{Duration, Instant};
use winit::window::{CursorIcon, Window};

/// A gloomy window with its own rendering context.
pub struct GloomyWindow {
  pub window: Arc<Window>,
  surface: wgpu::Surface<'static>,
  pub config: wgpu::SurfaceConfiguration,
  pub renderer: GloomyRenderer,
  /// When this window draws its next frame.
  pub(crate) scheduler: FrameScheduler,
  cursor_icon: CursorIcon,
  ime_area: Option<(gloomy_core::Vec2, gloomy_core::Vec2)>,
  ime_allowed: Option<bool>,
  /// When the window opened: the start of its animation clock.
  pub(crate) started: Instant,
}

impl GloomyWindow {
  /// Creates a new gloomy window.
  pub fn new(
    window: Arc<Window>,
    instance: &wgpu::Instance,
    adapter: &wgpu::Adapter,
    device: &wgpu::Device,
  ) -> anyhow::Result<Self> {
    let size = window.inner_size();
    let surface = instance.create_surface(window.clone())?;

    let caps = surface.get_capabilities(adapter);
    let format = caps
      .formats
      .iter()
      .find(|f| f.is_srgb())
      .copied()
      .unwrap_or(caps.formats[0]);

    let config = wgpu::SurfaceConfiguration {
      usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
      format,
      width: size.width.max(1),
      height: size.height.max(1),
      present_mode: wgpu::PresentMode::AutoVsync,
      alpha_mode: caps.alpha_modes[0],
      view_formats: vec![],
      desired_maximum_frame_latency: 2,
    };
    surface.configure(device, &config);

    let renderer = GloomyRenderer::new(
      device,
      format,
      config.width,
      config.height,
      window.scale_factor() as f32,
    );

    Ok(Self {
      window,
      surface,
      config,
      renderer,
      scheduler: FrameScheduler::new(),
      cursor_icon: CursorIcon::Default,
      ime_area: None,
      ime_allowed: None,
      started: Instant::now(),
    })
  }

  /// Asks for another frame as soon as possible. Call it from the draw
  /// callback while something animates (eased scrolling, a streaming
  /// reply) and from input callbacks that change what is shown. Input
  /// events already redraw on their own.
  pub fn request_redraw(&mut self) {
    self.scheduler.request_redraw();
  }

  /// Asks for a frame at `at`, for example the next caret blink. Of
  /// several requests the earliest wins.
  pub fn redraw_at(&mut self, at: Instant) {
    self.scheduler.redraw_at(at);
  }

  /// Asks for a frame `delay` from now, for example when a toast
  /// expires.
  pub fn redraw_after(&mut self, delay: Duration) {
    self.scheduler.redraw_after(Instant::now(), delay);
  }

  /// Number of frames this window has drawn.
  pub fn frames_drawn(&self) -> u64 {
    self.scheduler.frames()
  }

  /// Sets the mouse cursor shape (an I-beam over text, a pointing hand
  /// over links and buttons). Does nothing if it is already set, so it
  /// can be called on every mouse move. See
  /// `gloomy_core::cursor::cursor_icon_at`.
  pub fn set_cursor_icon(&mut self, icon: CursorIcon) {
    if icon != self.cursor_icon {
      self.cursor_icon = icon;
      self.window.set_cursor_icon(icon);
    }
  }

  /// The cursor shape last set with [`set_cursor_icon`](Self::set_cursor_icon).
  pub fn cursor_icon(&self) -> CursorIcon {
    self.cursor_icon
  }

  /// Tells the input method where the caret is (`pos` and `size` in
  /// logical pixels), so its candidate window opens next to the text
  /// being composed. Does nothing if the area did not change.
  pub fn set_ime_cursor_area(
    &mut self,
    pos: gloomy_core::Vec2,
    size: gloomy_core::Vec2,
  ) {
    if self.ime_area == Some((pos, size)) {
      return;
    }
    self.ime_area = Some((pos, size));
    self.window.set_ime_cursor_area(
      winit::dpi::LogicalPosition::new(pos.x as f64, pos.y as f64),
      winit::dpi::LogicalSize::new(size.x as f64, size.y as f64),
    );
  }

  /// Keeps the input method in step with the UI: enables it while a
  /// text field has focus, places its candidate window at the caret,
  /// and disables it otherwise. Call after each layout, for example at
  /// the end of the draw callback.
  pub fn update_text_input(
    &mut self,
    root: &gloomy_core::Widget,
    interaction: &gloomy_core::InteractionState,
  ) {
    let area = gloomy_core::text_area::ime_cursor_area(root, interaction);
    let allowed = area.is_some();
    if self.ime_allowed != Some(allowed) {
      self.ime_allowed = Some(allowed);
      self.window.set_ime_allowed(allowed);
      self.ime_area = None;
    }
    if let Some((pos, size)) = area {
      self.set_ime_cursor_area(pos, size);
    }
  }

  /// Handles window resize.
  pub fn resize(
    &mut self,
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    width: u32,
    height: u32,
  ) {
    if width == 0 || height == 0 {
      return;
    }
    self.config.width = width;
    self.config.height = height;
    self.surface.configure(device, &self.config);
    self.renderer.resize(
      queue,
      width,
      height,
      self.window.scale_factor() as f32,
    );
  }

  /// Renders a frame.
  pub fn render(
    &mut self,
    device: &wgpu::Device,
    queue: &wgpu::Queue,
  ) -> anyhow::Result<()> {
    let output = self.surface.get_current_texture()?;
    let view =
      output.texture.create_view(&wgpu::TextureViewDescriptor::default());

    // Check for size mismatch (e.g. if window system gave us different size than configured)
    let width = output.texture.width();
    let height = output.texture.height();
    if width != self.config.width || height != self.config.height {
      log::warn!(
                "Surface size mismatch! Config: {}x{}, Texture: {}x{}. Resizing renderer.",
                self.config.width,
                self.config.height,
                width,
                height
            );
      self.config.width = width;
      self.config.height = height;
      self.renderer.resize(
        queue,
        width,
        height,
        self.window.scale_factor() as f32,
      );
    }

    self.renderer.prepare(device, queue);

    let mut encoder =
      device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("GloomyEncoder"),
      });

    self.renderer.render(&mut encoder, &view, device, queue);

    queue.submit(std::iter::once(encoder.finish()));
    output.present();

    Ok(())
  }

  /// Returns the window ID.
  pub fn id(&self) -> winit::window::WindowId {
    self.window.id()
  }
}
