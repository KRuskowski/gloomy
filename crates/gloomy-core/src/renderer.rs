//! GPU context and rendering orchestration.

use crate::image_renderer::ImageRenderer;
use crate::primitives::PrimitiveRenderer;
use crate::text::TextRenderer;
use crate::texture::Texture;
use glam::{Vec2, Vec4};
use std::collections::HashMap;

/// Main renderer managing GPU resources and render passes.
///
/// # Drawing order
///
/// Everything is drawn in *layers*, lowest first. Each layer draws its
/// shapes, then its images, then its text, so a layer covers everything
/// below it, text included. Within a layer, text is drawn after all
/// shapes, so a shape never covers text of its own layer.
///
/// Each widget tree drawn in a frame gets two layers (a [`LayerGroup`]):
/// one for the tree, and one above it for the tree's floating parts,
/// such as an open dropdown or a list's "jump to latest" pill. Trees
/// drawn later in the frame get higher layers: the main tree
/// (`render_ui`) first, then every layer of the overlay tree
/// (`ui::render_overlay`), so a dialog covers the whole main tree and a
/// toast after it covers the dialog.
pub struct GloomyRenderer {
  primitives: PrimitiveRenderer,
  text: TextRenderer,
  images: ImageRenderer,
  textures: HashMap<String, Texture>,
  width: u32,
  height: u32,
  pub scale_factor: f32,
  clear_color: wgpu::Color,
  /// Layers handed out this frame.
  layers_used: u32,
  /// The layers of the tree being drawn.
  group: LayerGroup,
  /// Seconds on the animation clock, for spinners.
  animation_time: f64,
  /// Spinners stand still.
  reduced_motion: bool,
  spinner_style: crate::spinner::SpinnerStyle,
  /// Spinners the last frame drew.
  spinners_drawn: usize,
  /// When a held scrollbar track pages again, as seen by the trees
  /// drawn in this frame so far.
  scroll_repeat: Option<std::time::Instant>,
  /// The same for the last frame (`scroll_repeat_at`).
  scroll_repeat_last: Option<std::time::Instant>,
}

/// The two layers of a widget tree: the tree itself, and its floating
/// parts above it (see [`GloomyRenderer`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LayerGroup {
  /// The layer the tree is drawn on.
  pub base: u32,
  /// The layer above it, for the tree's floating parts.
  pub floating: u32,
}

impl LayerGroup {
  /// The group that starts at layer `base`.
  pub fn at(base: u32) -> Self {
    Self { base, floating: base + 1 }
  }
}

impl GloomyRenderer {
  /// Creates a new renderer with the given device and surface format.
  ///
  /// # Arguments
  /// * `device` - The wgpu device
  /// * `format` - The surface texture format
  /// * `width` - Initial viewport width
  /// * `height` - Initial viewport height
  pub fn new(
    device: &wgpu::Device,
    format: wgpu::TextureFormat,
    width: u32,
    height: u32,
    scale_factor: f32,
  ) -> Self {
    // All embedded faces (sans, bold, italic, mono), so rich text and
    // Markdown can switch faces anywhere.
    let text =
      TextRenderer::with_embedded_fonts(device, format, width, height);
    Self::from_parts(device, format, width, height, scale_factor, text)
  }

  /// Creates a renderer with a custom font.
  pub fn with_font(
    device: &wgpu::Device,
    format: wgpu::TextureFormat,
    width: u32,
    height: u32,
    scale_factor: f32,
    font_bytes: &[u8],
  ) -> Self {
    let text = TextRenderer::new(device, format, width, height, font_bytes);
    Self::from_parts(device, format, width, height, scale_factor, text)
  }

  fn from_parts(
    device: &wgpu::Device,
    format: wgpu::TextureFormat,
    width: u32,
    height: u32,
    scale_factor: f32,
    text: TextRenderer,
  ) -> Self {
    Self {
      primitives: PrimitiveRenderer::new(device, format, width, height),
      text,
      images: ImageRenderer::new(device, format, width, height),
      textures: HashMap::new(),
      width,
      height,
      scale_factor,
      clear_color: wgpu::Color { r: 0.1, g: 0.1, b: 0.12, a: 1.0 },
      layers_used: 0,
      group: LayerGroup::at(0),
      animation_time: 0.0,
      reduced_motion: crate::animation::reduced_motion_from_env(),
      spinner_style: Default::default(),
      spinners_drawn: 0,
      scroll_repeat: None,
      scroll_repeat_last: None,
    }
  }

  /// Sets the animation clock, in seconds: where spinners are in their
  /// turn (see [`crate::spinner`]). `gloomy-app` sets it to the seconds
  /// since the window opened before each frame; an application with an
  /// [`Animator`](crate::animation::Animator) can set it to
  /// `animator.now()` in its draw callback instead. Starts at 0, so a
  /// headless renderer draws the same picture every run.
  pub fn set_animation_time(&mut self, secs: f64) {
    self.animation_time = secs;
  }

  /// Seconds on the animation clock.
  pub fn animation_time(&self) -> f64 {
    self.animation_time
  }

  /// Makes spinners stand still (three dots in a ring) or turn again.
  /// Starts as the environment says (`GLOOMY_REDUCED_MOTION`, see
  /// [`crate::animation::reduced_motion_from_env`]).
  pub fn set_reduced_motion(&mut self, reduced: bool) {
    self.reduced_motion = reduced;
  }

  /// Whether spinners stand still.
  pub fn reduced_motion(&self) -> bool {
    self.reduced_motion
  }

  /// Sets how spinners look: speed, thickness, track.
  pub fn set_spinner_style(&mut self, style: crate::spinner::SpinnerStyle) {
    self.spinner_style = style;
  }

  /// How spinners look.
  pub fn spinner_style(&self) -> crate::spinner::SpinnerStyle {
    self.spinner_style
  }

  /// How many spinners the last frame drew on screen. Spinners outside
  /// the window or their clip rectangle (scrolled away) do not count.
  pub fn spinners_drawn(&self) -> usize {
    self.spinners_drawn
  }

  /// When the last frame wants the pointer position sent again: a
  /// scrollbar's track is held, and paging repeats then (see
  /// [`scrollbar::next_repeat`](crate::scrollbar::next_repeat)).
  /// `gloomy-app` sends it to the cursor callback at that time.
  pub fn scroll_repeat_at(&self) -> Option<std::time::Instant> {
    self.scroll_repeat_last
  }

  /// Notes a tree drawn with `interaction` for
  /// [`scroll_repeat_at`](Self::scroll_repeat_at).
  pub(crate) fn note_interaction(
    &mut self,
    interaction: Option<&crate::interaction::InteractionState>,
  ) {
    if let Some(t) = interaction.and_then(crate::scrollbar::next_repeat) {
      self.scroll_repeat = Some(self.scroll_repeat.map_or(t, |r| r.min(t)));
    }
  }

  /// Whether the last frame drew a spinner that turns, so the window
  /// should draw again in a moment (`spinner_style().fps` times a
  /// second). False when no spinner is on screen, and with reduced
  /// motion.
  pub fn spinning(&self) -> bool {
    self.spinners_drawn > 0 && !self.reduced_motion
  }

  /// Draws the rings of the spinner glyphs the text layout found, on
  /// the layers and in the clip rectangles of their texts. Returns how
  /// many were on screen.
  fn draw_spinners(&mut self) -> usize {
    let marks = self.text.take_spinners();
    if marks.is_empty() {
      return 0;
    }
    let s = self.scale_factor;
    let screen = (0.0, 0.0, self.width as f32, self.height as f32);
    let (old_layer, old_scissor) =
      (self.primitives.layer(), self.primitives.set_scissor(None));
    let old_opacity = self.primitives.set_opacity(1.0);
    let mut drawn = 0;
    for m in marks {
      let centre = crate::spinner::centre(m.pen, m.em);
      let r = crate::spinner::radius(m.em) + 1.0;
      // The spinner's box in physical pixels against the window and
      // its text's clip rectangle.
      let (x0, y0, x1, y1) = (
        (centre.x - r) * s,
        (centre.y - r) * s,
        (centre.x + r) * s,
        (centre.y + r) * s,
      );
      let clip = m.scissor.map_or(screen, |(x, y, w, h)| {
        (x as f32, y as f32, (x + w) as f32, (y + h) as f32)
      });
      let visible =
        |c: (f32, f32, f32, f32)| x1 > c.0 && y1 > c.1 && x0 < c.2 && y0 < c.3;
      if m.color.w <= 0.0 || !visible(screen) || !visible(clip) {
        continue;
      }
      self.primitives.set_layer(m.layer);
      self.primitives.set_scissor(m.scissor);
      crate::spinner::paint(
        &mut self.primitives,
        centre,
        m.em,
        m.color,
        self.animation_time,
        self.reduced_motion,
        &self.spinner_style,
      );
      drawn += 1;
    }
    self.primitives.set_layer(old_layer);
    self.primitives.set_scissor(old_scissor);
    self.primitives.set_opacity(old_opacity);
    drawn
  }

  /// Starts the layers of the next widget tree of this frame, above
  /// everything drawn so far, and makes them current. `render_ui`,
  /// `render_ui_with_state` and `ui::render_overlay` call it; call it
  /// yourself only to draw something by hand on top of them.
  pub fn begin_layer_group(&mut self) -> LayerGroup {
    self.group = LayerGroup::at(self.layers_used);
    self.layers_used += 2;
    self.set_layer(self.group.base);
    self.group
  }

  /// The layers of the tree being drawn.
  pub fn layer_group(&self) -> LayerGroup {
    self.group
  }

  fn set_layer(&mut self, layer: u32) {
    self.primitives.set_layer(layer);
    self.text.set_layer(layer);
    self.images.set_layer(layer);
  }

  /// Registers a texture with a given name.
  pub fn register_texture(&mut self, name: String, texture: Texture) {
    self.textures.insert(name, texture);
  }

  /// Handles viewport resize.
  pub fn resize(
    &mut self,
    queue: &wgpu::Queue,
    width: u32,
    height: u32,
    scale_factor: f32,
  ) {
    log::info!(
      "GloomyRenderer::resize: {}x{} @ {}",
      width,
      height,
      scale_factor
    );
    self.width = width;
    self.height = height;
    self.scale_factor = scale_factor;
    self.primitives.resize(queue, width, height, scale_factor);
    self.text.resize(queue, width, height, scale_factor);
    self.images.resize(queue, width, height);
  }

  /// Returns the current viewport size (Logical).
  pub fn size(&self) -> Vec2 {
    Vec2::new(
      self.width as f32 / self.scale_factor,
      self.height as f32 / self.scale_factor,
    )
  }

  /// Access the primitive renderer for drawing shapes, on the layer of
  /// the tree being drawn.
  pub fn primitives(&mut self) -> &mut PrimitiveRenderer {
    self.set_layer(self.group.base);
    &mut self.primitives
  }

  /// Access the text renderer, on the layer of the tree being drawn.
  pub fn text(&mut self) -> &mut TextRenderer {
    self.set_layer(self.group.base);
    &mut self.text
  }

  /// Access the image renderer, on the layer of the tree being drawn.
  pub fn images(&mut self) -> &mut ImageRenderer {
    self.set_layer(self.group.base);
    &mut self.images
  }

  /// Access the texture cache.
  pub fn textures(&mut self) -> &mut HashMap<String, Texture> {
    &mut self.textures
  }

  /// Adds a font under `name` for widgets and rich text that name it.
  /// Text layout measures it with its own metrics (see
  /// `fonts::register_font`).
  pub fn add_font(&mut self, name: &str, font_bytes: &[u8]) {
    self.text.add_font(name, font_bytes);
  }

  /// Draws text at the specified position with an optional font.
  pub fn draw_text_with_font(
    &mut self,
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    text: &str,
    pos: Vec2,
    size: f32,
    color: Vec4,
    font_name: Option<&str>,
  ) {
    self.text().draw(
      device,
      queue,
      text,
      pos,
      size,
      color,
      wgpu_text::glyph_brush::HorizontalAlign::Left,
      font_name,
    );
  }

  /// Draws text at the specified position.
  pub fn draw_text(
    &mut self,
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    text: &str,
    pos: Vec2,
    size: f32,
    color: Vec4,
  ) {
    self.text().draw(
      device,
      queue,
      text,
      pos,
      size,
      color,
      wgpu_text::glyph_brush::HorizontalAlign::Left,
      None,
    );
  }

  /// Sets the clear color for the background.
  pub fn set_clear_color(&mut self, r: f64, g: f64, b: f64, a: f64) {
    self.clear_color = wgpu::Color { r, g, b, a };
  }

  /// Prepares all draw commands for submission.
  pub fn prepare(&mut self, device: &wgpu::Device, queue: &wgpu::Queue) {
    self.primitives.prepare(device, queue);
    self.images.prepare(device, queue);
  }

  /// Renders a frame to the given texture view: layer by layer, each
  /// one's shapes, images and text (see [`GloomyRenderer`]). Starts the
  /// next frame afterwards.
  pub fn render(
    &mut self,
    encoder: &mut wgpu::CommandEncoder,
    view: &wgpu::TextureView,
    device: &wgpu::Device,
    queue: &wgpu::Queue,
  ) {
    let top = [
      self.primitives.top_layer(),
      self.images.top_layer(),
      self.text.top_layer(),
    ]
    .into_iter()
    .flatten()
    .max();
    // Text is laid out here rather than in `prepare`, as it always was,
    // so text queued between the two calls is still drawn.
    self.text.prepare(device, queue);
    // The rings of the spinners in that text, with the other shapes of
    // their layers.
    self.spinners_drawn = self.draw_spinners();
    self.scroll_repeat_last = self.scroll_repeat.take();
    if self.spinners_drawn > 0 {
      self.primitives.prepare(device, queue);
    }

    // Clear.
    {
      encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some("GloomyClearPass"),
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
          view,
          resolve_target: None,
          ops: wgpu::Operations {
            load: wgpu::LoadOp::Clear(self.clear_color),
            store: wgpu::StoreOp::Store,
          },
        })],
        depth_stencil_attachment: None,
        timestamp_writes: None,
        occlusion_query_set: None,
      });
    }

    for layer in 0..=top.unwrap_or(0) {
      if self.primitives.has_layer(layer) || self.images.has_layer(layer) {
        let mut rp = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
          label: Some("GloomyLayerPass"),
          color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view,
            resolve_target: None,
            ops: wgpu::Operations {
              load: wgpu::LoadOp::Load,
              store: wgpu::StoreOp::Store,
            },
          })],
          depth_stencil_attachment: None,
          timestamp_writes: None,
          occlusion_query_set: None,
        });
        self.primitives.render_layer(&mut rp, layer);
        self.images.render_layer(&mut rp, layer);
      }
      self.text.render_layer(encoder, view, layer);
    }

    self.primitives.end_frame();
    self.images.clear();
    self.text.end_frame();
    self.layers_used = 0;
    self.group = LayerGroup::at(0);
  }

  /// Splits renderer to access the layer of the tree being drawn
  /// mutably.
  pub fn split_mut(
    &mut self,
  ) -> (
    &mut PrimitiveRenderer,
    &mut TextRenderer,
    &mut ImageRenderer,
    &mut HashMap<String, Texture>,
  ) {
    self.set_layer(self.group.base);
    (
      &mut self.primitives,
      &mut self.text,
      &mut self.images,
      &mut self.textures,
    )
  }

  /// Splits renderer to access the floating layer of the tree being
  /// drawn (above all of the tree, text included) together with the
  /// image renderer and textures, as a `RenderContext` needs them.
  pub fn split_overlay_layers_mut(
    &mut self,
  ) -> (
    &mut PrimitiveRenderer,
    &mut TextRenderer,
    &mut ImageRenderer,
    &mut HashMap<String, Texture>,
  ) {
    self.set_layer(self.group.floating);
    (
      &mut self.primitives,
      &mut self.text,
      &mut self.images,
      &mut self.textures,
    )
  }

  /// Splits renderer to access the floating layer of the tree being
  /// drawn: above all of the tree, text included, and below the next
  /// tree (an overlay drawn after it). Dropdowns and date pickers that
  /// open over other widgets draw here.
  pub fn split_overlay_mut(
    &mut self,
  ) -> (&mut PrimitiveRenderer, &mut TextRenderer) {
    self.set_layer(self.group.floating);
    (&mut self.primitives, &mut self.text)
  }
}
