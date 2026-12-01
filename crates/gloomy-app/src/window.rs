//! Window wrapper managing wgpu surface and rendering.

use crate::schedule::FrameScheduler;
use gloomy_core::GloomyRenderer;
use std::sync::Arc;
use std::time::{Duration, Instant};
use winit::window::{CursorIcon, Window};

/// The smallest and the largest zoom a window takes (a quarter and five
/// times the normal size).
pub const ZOOM_RANGE: (f32, f32) = (0.25, 5.0);

/// `zoom` as a window takes it: within [`ZOOM_RANGE`], and 1 (no zoom)
/// for a value that is not a number.
pub fn clamp_zoom(zoom: f32) -> f32 {
  if zoom.is_finite() {
    zoom.clamp(ZOOM_RANGE.0, ZOOM_RANGE.1)
  } else {
    1.0
  }
}

/// Where a point given in the window's physical pixels lies in the
/// logical pixels the UI is laid out in, for the system's scale factor
/// and the window's zoom. Mouse positions reach the callbacks this way,
/// so hit-testing agrees with what is drawn at every zoom.
pub fn physical_to_logical(
  x: f64,
  y: f64,
  scale_factor: f64,
  zoom: f32,
) -> gloomy_core::Vec2 {
  let scale = scale_factor * zoom as f64;
  gloomy_core::Vec2::new((x / scale) as f32, (y / scale) as f32)
}

/// A gloomy window with its own rendering context.
///
/// # Zoom
///
/// Besides the system's scale factor (a HiDPI screen) a window has a
/// zoom of its own, 1 by default, which an application sets with
/// [`set_zoom`](Self::set_zoom), for example on Ctrl+= and Ctrl+-, the
/// way a web browser zooms a page. The UI is laid out in logical pixels
/// of the zoomed size: at 150 % a window 1500 physical pixels wide is
/// 1000 logical pixels wide, so layouts adapt to the smaller room the
/// way they do in a smaller window. Text is laid out and drawn again at
/// the new size, so it stays sharp; shapes, icons and pictures scale
/// with it, and mouse positions come to the callbacks in the same
/// logical pixels.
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
  /// The application's zoom on top of the system's scale factor.
  zoom: f32,
  /// Where the pointer was last seen, in physical pixels.
  pub(crate) cursor: Option<winit::dpi::PhysicalPosition<f64>>,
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
      zoom: 1.0,
      cursor: None,
    })
  }

  /// The system's scale factor (1 on a normal screen, 2 on many HiDPI
  /// ones), without the window's zoom.
  pub fn system_scale_factor(&self) -> f32 {
    self.window.scale_factor() as f32
  }

  /// Physical pixels per logical pixel: the system's scale factor times
  /// the window's zoom. The renderer uses it.
  pub fn scale_factor(&self) -> f32 {
    self.system_scale_factor() * self.zoom
  }

  /// The window's zoom, 1 unless [`set_zoom`](Self::set_zoom) changed
  /// it.
  pub fn zoom(&self) -> f32 {
    self.zoom
  }

  /// Zooms the whole UI by `zoom` (1.5 for 150 %), on top of the
  /// system's scale factor; it is kept within [`ZOOM_RANGE`]. Takes
  /// effect at once: call it in the draw callback before reading
  /// `renderer.size()` and laying out. Returns whether the zoom changed.
  pub fn set_zoom(&mut self, queue: &wgpu::Queue, zoom: f32) -> bool {
    let zoom = clamp_zoom(zoom);
    if zoom == self.zoom {
      return false;
    }
    self.zoom = zoom;
    let scale = self.scale_factor();
    self.renderer.resize(queue, self.config.width, self.config.height, scale);
    // The caret's place in logical pixels of the old zoom is stale.
    self.ime_area = None;
    true
  }

  /// The window's size in the system's logical pixels, as if it were
  /// not zoomed: what [`set_zoom`](Self::set_zoom) divides. An
  /// application that wants to keep a smallest layout can cap its zoom
  /// with it.
  pub fn unzoomed_size(&self) -> gloomy_core::Vec2 {
    let s = self.system_scale_factor();
    gloomy_core::Vec2::new(
      self.config.width as f32 / s,
      self.config.height as f32 / s,
    )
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
    // winit's logical pixels are the system's, without the zoom.
    let z = self.zoom as f64;
    self.window.set_ime_cursor_area(
      winit::dpi::LogicalPosition::new(pos.x as f64 * z, pos.y as f64 * z),
      winit::dpi::LogicalSize::new(size.x as f64 * z, size.y as f64 * z),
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
    let scale = self.scale_factor();
    self.renderer.resize(queue, width, height, scale);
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
      let scale = self.scale_factor();
      self.renderer.resize(queue, width, height, scale);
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

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn zoom_stays_within_its_range() {
    assert_eq!(clamp_zoom(1.5), 1.5);
    assert_eq!(clamp_zoom(0.1), ZOOM_RANGE.0);
    assert_eq!(clamp_zoom(12.0), ZOOM_RANGE.1);
    assert_eq!(clamp_zoom(f32::NAN), 1.0);
    assert_eq!(clamp_zoom(f32::INFINITY), 1.0);
  }

  #[test]
  fn mouse_positions_are_divided_by_scale_and_zoom() {
    // 150 % on a normal screen: physical 300, 150 is logical 200, 100.
    let p = physical_to_logical(300.0, 150.0, 1.0, 1.5);
    assert_eq!(p, gloomy_core::Vec2::new(200.0, 100.0));
    // A HiDPI screen (2) at 80 %: 1.6 physical pixels per logical one.
    let p = physical_to_logical(160.0, 32.0, 2.0, 0.8);
    assert!((p.x - 100.0).abs() < 1e-4 && (p.y - 20.0).abs() < 1e-4);
    // No zoom: only the system's scale.
    let p = physical_to_logical(50.0, 40.0, 2.0, 1.0);
    assert_eq!(p, gloomy_core::Vec2::new(25.0, 20.0));
  }
}
