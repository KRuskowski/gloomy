use glam::{Vec2, Vec4};
use std::collections::HashMap;
use wgpu_text::glyph_brush::ab_glyph::{Font, FontArc, ScaleFont};
use wgpu_text::{
  glyph_brush::{FontId, HorizontalAlign, Section, SectionText, Text},
  BrushBuilder,
};

/// A font family with variants (regular, bold, italic, bold-italic).
#[derive(Clone)]
pub struct FontFamily {
  pub name: String,
  pub regular_id: FontId,
  pub bold_id: Option<FontId>,
  pub italic_id: Option<FontId>,
  pub bold_italic_id: Option<FontId>,
}

impl FontFamily {
  /// Gets the appropriate font ID based on style flags.
  pub fn get_variant(&self, bold: bool, italic: bool) -> FontId {
    match (bold, italic) {
      (true, true) => self.bold_italic_id.unwrap_or(self.regular_id),
      (true, false) => self.bold_id.unwrap_or(self.regular_id),
      (false, true) => self.italic_id.unwrap_or(self.regular_id),
      (false, false) => self.regular_id,
    }
  }
}

/// Registry for managing multiple font families.
pub struct FontRegistry {
  families: HashMap<String, FontFamily>,
  default_family: String,
}

impl FontRegistry {
  /// Creates a new empty font registry.
  pub fn new(default_family: String) -> Self {
    Self { families: HashMap::new(), default_family }
  }

  /// Registers a font family.
  pub fn register_family(&mut self, family: FontFamily) {
    self.families.insert(family.name.clone(), family);
  }

  /// Gets a font family by name, or the default if not found.
  pub fn get_family(&self, name: Option<&str>) -> Option<&FontFamily> {
    let family_name = name.unwrap_or(&self.default_family);
    self
      .families
      .get(family_name)
      .or_else(|| self.families.get(&self.default_family))
  }

  /// Gets the appropriate font ID for a family and style.
  pub fn get_font_id(
    &self,
    family_name: Option<&str>,
    bold: bool,
    italic: bool,
  ) -> Option<FontId> {
    self.get_family(family_name).map(|family| family.get_variant(bold, italic))
  }
}

/// Text renderer wrapping wgpu_text for TTF rendering.
pub struct TextRenderer {
  brush: wgpu_text::TextBrush<FontArc>,
  /// Brushes for each layer and clip rectangle other than layer 0
  /// without a clip, which `brush` draws. A brush draws one batch of
  /// text per frame, so every batch needs its own.
  clip_brushes: HashMap<BrushKey, wgpu_text::TextBrush<FontArc>>,
  format: wgpu::TextureFormat,
  fonts: HashMap<String, FontId>,
  font_instances: Vec<FontArc>,
  font_registry: FontRegistry,
  /// Cache for glyph dimensions: (char, size_x10, font id) -> width
  glyph_cache: HashMap<(char, u32, usize), f32>,
  /// Brushes drawn in the current frame; clip brushes not drawn are
  /// dropped after rendering.
  used_clips: std::collections::HashSet<BrushKey>,
  width: u32,
  height: u32,
  /// Queued texts and the layer each goes to.
  pending: Vec<(PendingText, u32)>,
  /// The text batches prepared by `prepare`, in drawing order.
  groups: Vec<TextGroup>,
  current_scissor: Option<(u32, u32, u32, u32)>,
  current_layer: u32,
  /// Multiplied into the alpha of all text (container fades).
  opacity: f32,
  screen_size: Vec2,
  pub scale_factor: f32,
  /// Fonts of this renderer's own before the shared font table (see
  /// `crate::fonts`); table font `i` has brush id `own_fonts + i`.
  own_fonts: usize,
  /// Font table generation the brushes were built with.
  generation: u64,
  /// Color bitmap glyphs (emoji), created when first needed.
  color: Option<crate::color_glyphs::ColorGlyphs>,
  /// Where `prepare` found spinner glyphs, for the renderer to draw
  /// their rings (see [`crate::spinner`]).
  spinners: Vec<SpinnerMark>,
}

/// A spinner glyph laid out in a queued text: where its pen is on the
/// baseline and its em, in logical pixels, its color, and the layer
/// and clip rectangle of its text.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct SpinnerMark {
  pub pen: Vec2,
  pub em: f32,
  pub color: Vec4,
  pub layer: u32,
  pub scissor: Option<(u32, u32, u32, u32)>,
}

/// One piece of a queued text in a single font: byte range, brush font
/// id, and the size factor that matches its em to the primary font's
/// (`fonts::fallback_scale`).
type FontRun = (std::ops::Range<usize>, FontId, f32);

/// A queued text split into font runs, ready to draw.
struct Prepared {
  runs: Vec<FontRun>,
  /// How far to move the text up so its baseline stays where the
  /// primary font puts it. The glyph brush sets a line's baseline by
  /// the tallest font on it, and fallback fonts (CJK, emoji) are often
  /// taller than the primary one.
  lift: f32,
}

/// A brush's layer and clip rectangle.
type BrushKey = (u32, Option<(u32, u32, u32, u32)>);

/// Texts of one layer and clip rectangle, queued on one brush, with the
/// color glyph quads they draw.
struct TextGroup {
  key: BrushKey,
  color_range: std::ops::Range<u32>,
}

/// A queued text: string, position, size, color, clip rectangle,
/// alignment, font name and wrap width.
type PendingText = (
  String,
  Vec2,
  f32,
  Vec4,
  Option<(u32, u32, u32, u32)>,
  HorizontalAlign,
  Option<String>,
  Option<f32>,
);

/// The glyph brush section for a queued text, one `Text` per font run.
fn section_for<'a>(
  item: &'a PendingText,
  prepared: &Prepared,
  scale: f32,
) -> Section<'a> {
  let (text, pos, size, color, _, align, _, bounds_w) = item;
  let mut section = Section::default()
    .with_screen_position((pos.x * scale, (pos.y - prepared.lift) * scale))
    .with_layout(wgpu_text::glyph_brush::Layout::default().h_align(*align));
  for (range, font_id, k) in &prepared.runs {
    section = section.add_text(
      Text::new(&text[range.clone()])
        .with_scale(size * scale * k)
        .with_color([color.x, color.y, color.z, color.w])
        .with_font_id(*font_id),
    );
  }
  if let Some(w) = bounds_w {
    section = section.with_bounds((w * scale, f32::INFINITY));
  }
  section
}

impl TextRenderer {
  /// Creates a text renderer with Gloomy's embedded faces (see
  /// [`crate::fonts`]): Liberation Sans regular, bold, italic and bold
  /// italic, and Liberation Mono regular and bold. They are registered as
  /// `regular` (also `default`), `bold`, `italic`, `bold-italic`, `mono`
  /// and `mono-bold`.
  pub fn with_embedded_fonts(
    device: &wgpu::Device,
    format: wgpu::TextureFormat,
    width: u32,
    height: u32,
  ) -> Self {
    use crate::fonts::FontFace;
    crate::fonts::prefetch_system_fonts();
    // The shared table starts with the embedded faces, so a face's index
    // is its brush font id.
    let (all_fonts, generation) = crate::fonts::all_fonts();
    let brush = BrushBuilder::using_fonts(all_fonts.clone())
      .initial_cache_size((2048, 2048))
      .build(device, width, height, format);

    let mut fonts = HashMap::new();
    fonts.insert("default".to_string(), FontId(0));
    fonts.insert("monospace".to_string(), FontId(FontFace::Mono.index()));
    for face in FontFace::ALL {
      fonts.insert(face.name().to_string(), FontId(face.index()));
    }

    let mut font_registry = FontRegistry::new("default".to_string());
    font_registry.register_family(FontFamily {
      name: "default".to_string(),
      regular_id: FontId(FontFace::Sans.index()),
      bold_id: Some(FontId(FontFace::SansBold.index())),
      italic_id: Some(FontId(FontFace::SansItalic.index())),
      bold_italic_id: Some(FontId(FontFace::SansBoldItalic.index())),
    });
    let mono = FontFamily {
      name: "mono".to_string(),
      regular_id: FontId(FontFace::Mono.index()),
      bold_id: Some(FontId(FontFace::MonoBold.index())),
      italic_id: None,
      bold_italic_id: None,
    };
    font_registry.register_family(mono.clone());
    font_registry
      .register_family(FontFamily { name: "monospace".to_string(), ..mono });

    Self {
      brush,
      fonts,
      font_instances: all_fonts,
      font_registry,
      clip_brushes: HashMap::new(),
      format,
      width,
      height,
      pending: Vec::new(),
      groups: Vec::new(),
      current_scissor: None,
      current_layer: 0,
      opacity: 1.0,
      screen_size: Vec2::new(width as f32, height as f32),
      scale_factor: 1.0,
      glyph_cache: HashMap::new(),
      used_clips: std::collections::HashSet::new(),
      spinners: Vec::new(),
      own_fonts: 0,
      generation,
      color: None,
    }
  }

  /// Builds a renderer around its own `fonts` (font ids 0..n), followed
  /// by the shared font table for fallback and registered fonts.
  fn with_own_fonts(
    device: &wgpu::Device,
    format: wgpu::TextureFormat,
    width: u32,
    height: u32,
    own: Vec<FontArc>,
    fonts: HashMap<String, FontId>,
    font_registry: FontRegistry,
  ) -> Self {
    crate::fonts::prefetch_system_fonts();
    let own_fonts = own.len();
    let (shared, generation) = crate::fonts::all_fonts();
    let mut all_fonts = own;
    all_fonts.extend(shared);
    let brush = BrushBuilder::using_fonts(all_fonts.clone())
      .initial_cache_size((2048, 2048))
      .build(device, width, height, format);
    Self {
      brush,
      fonts,
      font_instances: all_fonts,
      font_registry,
      clip_brushes: HashMap::new(),
      format,
      width,
      height,
      pending: Vec::new(),
      groups: Vec::new(),
      current_scissor: None,
      current_layer: 0,
      opacity: 1.0,
      screen_size: Vec2::new(width as f32, height as f32),
      scale_factor: 1.0,
      glyph_cache: HashMap::new(),
      used_clips: std::collections::HashSet::new(),
      spinners: Vec::new(),
      own_fonts,
      generation,
      color: None,
    }
  }

  /// Creates a new text renderer with font variants.
  pub fn new(
    device: &wgpu::Device,
    format: wgpu::TextureFormat,
    width: u32,
    height: u32,
    font_bytes: &[u8],
  ) -> Self {
    let font =
      FontArc::try_from_vec(font_bytes.to_vec()).expect("Failed to load font");

    let mut fonts = HashMap::new();
    fonts.insert("default".to_string(), FontId(0));
    fonts.insert("regular".to_string(), FontId(0));

    // Initialize font registry with single default family
    let mut font_registry = FontRegistry::new("default".to_string());
    let default_family = FontFamily {
      name: "default".to_string(),
      regular_id: FontId(0),
      bold_id: None,
      italic_id: None,
      bold_italic_id: None,
    };
    font_registry.register_family(default_family);

    Self::with_own_fonts(
      device,
      format,
      width,
      height,
      vec![font],
      fonts,
      font_registry,
    )
  }

  /// Creates a new text renderer with full font family variants.
  pub fn new_with_variants(
    device: &wgpu::Device,
    format: wgpu::TextureFormat,
    width: u32,
    height: u32,
    regular_bytes: &[u8],
    bold_bytes: Option<&[u8]>,
    italic_bytes: Option<&[u8]>,
    bold_italic_bytes: Option<&[u8]>,
  ) -> Self {
    let regular_font = FontArc::try_from_vec(regular_bytes.to_vec())
      .expect("Failed to load regular font");

    let mut all_fonts = vec![regular_font.clone()];
    let mut fonts = HashMap::new();
    fonts.insert("default".to_string(), FontId(0));
    fonts.insert("regular".to_string(), FontId(0));

    // Add bold variant
    if let Some(bold) = bold_bytes {
      let bold_font = FontArc::try_from_vec(bold.to_vec())
        .expect("Failed to load bold font");
      fonts.insert("bold".to_string(), FontId(all_fonts.len()));
      all_fonts.push(bold_font);
    }

    // Add italic variant
    if let Some(italic) = italic_bytes {
      let italic_font = FontArc::try_from_vec(italic.to_vec())
        .expect("Failed to load italic font");
      fonts.insert("italic".to_string(), FontId(all_fonts.len()));
      all_fonts.push(italic_font);
    }

    // Add bold-italic variant
    if let Some(bold_italic) = bold_italic_bytes {
      let bi_font = FontArc::try_from_vec(bold_italic.to_vec())
        .expect("Failed to load bold+italic font");
      fonts.insert("bold-italic".to_string(), FontId(all_fonts.len()));
      all_fonts.push(bi_font);
    }

    // Initialize font registry with "Roboto" family
    let mut font_registry = FontRegistry::new("Roboto".to_string());
    let roboto_family = FontFamily {
      name: "Roboto".to_string(),
      regular_id: FontId(0),
      bold_id: if bold_bytes.is_some() { Some(FontId(1)) } else { None },
      italic_id: if italic_bytes.is_some() {
        Some(FontId(if bold_bytes.is_some() { 2 } else { 1 }))
      } else {
        None
      },
      bold_italic_id: if bold_italic_bytes.is_some() {
        let idx = 1
          + (if bold_bytes.is_some() { 1 } else { 0 })
          + (if italic_bytes.is_some() { 1 } else { 0 });
        Some(FontId(idx))
      } else {
        None
      },
    };
    font_registry.register_family(roboto_family);

    Self::with_own_fonts(
      device,
      format,
      width,
      height,
      all_fonts,
      fonts,
      font_registry,
    )
  }

  /// Creates a new text renderer with all available font families.
  /// Loads: Inter (2), Roboto (4), RobotoCondensed (4),
  /// FiraMono (2) = 12 fonts total.
  pub fn new_with_all_families(
    device: &wgpu::Device,
    format: wgpu::TextureFormat,
    width: u32,
    height: u32,
    inter_regular: &[u8],
    inter_italic: &[u8],
    roboto_regular: &[u8],
    roboto_bold: &[u8],
    roboto_italic: &[u8],
    roboto_bold_italic: &[u8],
    roboto_condensed_regular: &[u8],
    roboto_condensed_bold: &[u8],
    roboto_condensed_italic: &[u8],
    roboto_condensed_bold_italic: &[u8],
    fira_mono_regular: &[u8],
    fira_mono_bold: &[u8],
  ) -> Self {
    let mut all_fonts = Vec::new();
    let mut font_registry = FontRegistry::new("Roboto".to_string());

    // Inter family (FontId 0-1)
    all_fonts.push(
      FontArc::try_from_vec(inter_regular.to_vec())
        .expect("Failed to load Inter Regular"),
    );
    all_fonts.push(
      FontArc::try_from_vec(inter_italic.to_vec())
        .expect("Failed to load Inter Italic"),
    );
    font_registry.register_family(FontFamily {
      name: "Inter".to_string(),
      regular_id: FontId(0),
      bold_id: None,
      italic_id: Some(FontId(1)),
      bold_italic_id: None,
    });

    // Roboto family (FontId 2-5)
    all_fonts.push(
      FontArc::try_from_vec(roboto_regular.to_vec())
        .expect("Failed to load Roboto Regular"),
    );
    all_fonts.push(
      FontArc::try_from_vec(roboto_bold.to_vec())
        .expect("Failed to load Roboto Bold"),
    );
    all_fonts.push(
      FontArc::try_from_vec(roboto_italic.to_vec())
        .expect("Failed to load Roboto Italic"),
    );
    all_fonts.push(
      FontArc::try_from_vec(roboto_bold_italic.to_vec())
        .expect("Failed to load Roboto BoldItalic"),
    );
    font_registry.register_family(FontFamily {
      name: "Roboto".to_string(),
      regular_id: FontId(2),
      bold_id: Some(FontId(3)),
      italic_id: Some(FontId(4)),
      bold_italic_id: Some(FontId(5)),
    });

    // RobotoCondensed family (FontId 6-9)
    all_fonts.push(
      FontArc::try_from_vec(roboto_condensed_regular.to_vec())
        .expect("Failed to load RobotoCondensed Regular"),
    );
    all_fonts.push(
      FontArc::try_from_vec(roboto_condensed_bold.to_vec())
        .expect("Failed to load RobotoCondensed Bold"),
    );
    all_fonts.push(
      FontArc::try_from_vec(roboto_condensed_italic.to_vec())
        .expect("Failed to load RobotoCondensed Italic"),
    );
    all_fonts.push(
      FontArc::try_from_vec(roboto_condensed_bold_italic.to_vec())
        .expect("Failed to load RobotoCondensed BoldItalic"),
    );
    font_registry.register_family(FontFamily {
      name: "RobotoCondensed".to_string(),
      regular_id: FontId(6),
      bold_id: Some(FontId(7)),
      italic_id: Some(FontId(8)),
      bold_italic_id: Some(FontId(9)),
    });

    // FiraMono family (FontId 10-11)
    all_fonts.push(
      FontArc::try_from_vec(fira_mono_regular.to_vec())
        .expect("Failed to load FiraMono Regular"),
    );
    all_fonts.push(
      FontArc::try_from_vec(fira_mono_bold.to_vec())
        .expect("Failed to load FiraMono Bold"),
    );
    font_registry.register_family(FontFamily {
      name: "FiraMono".to_string(),
      regular_id: FontId(10),
      bold_id: Some(FontId(11)),
      italic_id: None,
      bold_italic_id: None,
    });

    // Populate legacy font name → FontId map so render()
    // lookups work for all registered families.
    let mut fonts = HashMap::new();
    let family_names = ["Inter", "Roboto", "RobotoCondensed", "FiraMono"];
    for name in &family_names {
      if let Some(id) = font_registry.get_font_id(Some(name), false, false) {
        fonts.insert(name.to_string(), id);
      }
    }

    Self::with_own_fonts(
      device,
      format,
      width,
      height,
      all_fonts,
      fonts,
      font_registry,
    )
  }

  /// Adds a font under `name`, for widgets and rich text that name it.
  ///
  /// The font goes into the shared font table (`fonts::register_font`),
  /// so text layout measures it with its own metrics and wraps it
  /// correctly, and every renderer can draw it. The glyph brush is
  /// rebuilt with it at the next render, which resets the glyph cache
  /// once. Invalid font data is logged and ignored.
  pub fn add_font(&mut self, name: &str, font_bytes: &[u8]) {
    match crate::fonts::register_font(name, font_bytes) {
      Ok(face) => {
        self
          .fonts
          .insert(name.to_string(), FontId(self.own_fonts + face.index()));
      }
      Err(e) => log::error!("add_font({name}): {e}"),
    }
  }

  /// The brush font for a font name: this renderer's own names first,
  /// then fonts registered in the shared table (`fonts::register_font`),
  /// then the default font.
  fn font_id_for(&self, name: Option<&str>) -> FontId {
    let Some(name) = name else { return FontId(0) };
    if let Some(id) = self.fonts.get(name) {
      return *id;
    }
    match crate::fonts::FontFace::from_name(Some(name)) {
      face @ crate::fonts::FontFace::Custom(_) => {
        FontId(self.own_fonts + face.index())
      }
      _ => FontId(0),
    }
  }

  /// Rebuilds the glyph brushes if fonts were added to the shared table
  /// (registered fonts, newly loaded fallbacks) since they were built.
  fn sync_fonts(&mut self, device: &wgpu::Device) {
    let generation = crate::fonts::generation();
    if generation == self.generation {
      return;
    }
    let (shared, generation) = crate::fonts::all_fonts();
    self.font_instances.truncate(self.own_fonts);
    self.font_instances.extend(shared);
    self.brush = BrushBuilder::using_fonts(self.font_instances.clone())
      .initial_cache_size((2048, 2048))
      .build(device, self.width, self.height, self.format);
    self.clip_brushes.clear();
    self.generation = generation;
  }

  /// Splits `text` into runs by the font that draws each character:
  /// `primary` where it has the glyph, a fallback font otherwise.
  fn font_runs(&self, text: &str, primary: FontId) -> Vec<FontRun> {
    let font = &self.font_instances[primary.0];
    let mut runs: Vec<FontRun> = Vec::new();
    for (i, c) in text.char_indices() {
      let fallback = if c.is_control() || font.glyph_id(c).0 != 0 {
        None
      } else {
        crate::fonts::fallback_for(c)
      };
      let (id, k) = match fallback {
        Some(g) => (
          FontId(self.own_fonts + g),
          crate::fonts::fallback_scale(font, crate::fonts::font_at(g)),
        ),
        None => (primary, 1.0),
      };
      match runs.last_mut() {
        Some((range, last, _)) if *last == id => range.end = i + c.len_utf8(),
        _ => runs.push((i..i + c.len_utf8(), id, k)),
      }
    }
    runs
  }

  /// How far text with `runs` must move up to keep the primary font's
  /// baseline (see [`Prepared::lift`]), in logical pixels.
  fn lift_for(&self, primary: FontId, runs: &[FontRun], size: f32) -> f32 {
    use wgpu_text::glyph_brush::ab_glyph::Font as _;
    let ascent = |id: FontId, s: f32| {
      let f = &self.font_instances[id.0];
      f.as_scaled(s).ascent()
    };
    let base = ascent(primary, size);
    // The line's ascent is the largest of the fonts on it.
    let tallest = runs
      .iter()
      .map(|(_, id, k)| ascent(*id, size * k))
      .fold(f32::NEG_INFINITY, f32::max);
    if tallest.is_finite() {
      tallest - base
    } else {
      0.0
    }
  }

  /// Whether brush font `id` is a color bitmap font.
  fn is_color(&self, id: FontId) -> bool {
    id.0 >= self.own_fonts
      && crate::fonts::is_color_font(id.0 - self.own_fonts)
  }

  /// Gets the registered font name for a family and style flags.
  ///
  /// Returns the name of the bold/italic variant when the family has one
  /// (for the embedded faces: `bold`, `italic`, `bold-italic`,
  /// `mono-bold`), otherwise the family name itself.
  pub fn get_font_for_style<'a>(
    &'a self,
    family_name: Option<&'a str>,
    bold: bool,
    italic: bool,
  ) -> Option<&'a str> {
    if let Some(id) = self.font_registry.get_font_id(family_name, bold, italic)
    {
      if let Some((name, _)) = self
        .fonts
        .iter()
        .filter(|(_, v)| **v == id)
        .min_by_key(|(k, _)| k.len())
      {
        return Some(name.as_str());
      }
    }
    match (bold, italic) {
      (true, true) => Some("bold-italic"),
      (true, false) => Some("bold"),
      (false, true) => Some("italic"),
      (false, false) => family_name.or(Some("regular")),
    }
  }

  /// Gets the font ID directly from the registry.
  pub fn get_font_id_from_registry(
    &self,
    family_name: Option<&str>,
    bold: bool,
    italic: bool,
  ) -> Option<FontId> {
    self.font_registry.get_font_id(family_name, bold, italic)
  }

  /// Handles viewport resize.
  pub fn resize(
    &mut self,
    queue: &wgpu::Queue,
    width: u32,
    height: u32,
    scale_factor: f32,
  ) {
    self.width = width;
    self.height = height;
    self.scale_factor = scale_factor;
    // Note: brush view must be PHYSICAL size
    self.screen_size =
      Vec2::new(width as f32 / scale_factor, height as f32 / scale_factor);
    self.brush.resize_view(width as f32, height as f32, queue);
    self.clip_brushes.clear();
  }

  /// Sets the current scissor rect.
  pub fn set_scissor(
    &mut self,
    rect: Option<(u32, u32, u32, u32)>,
  ) -> Option<(u32, u32, u32, u32)> {
    let old = self.current_scissor;
    self.current_scissor = rect;
    old
  }

  /// Sets the layer the next texts go to and returns the previous one.
  /// Layers are drawn in ascending order, each one's shapes, images and
  /// text before the next layer (see `GloomyRenderer`).
  pub fn set_layer(&mut self, layer: u32) -> u32 {
    std::mem::replace(&mut self.current_layer, layer)
  }

  /// The layer the next texts go to.
  pub fn layer(&self) -> u32 {
    self.current_layer
  }

  /// The highest layer with text queued this frame.
  pub fn top_layer(&self) -> Option<u32> {
    self.pending.iter().map(|p| p.1).max()
  }

  /// Sets the opacity the next texts are drawn with (multiplied into
  /// their alpha) and returns the previous one.
  pub fn set_opacity(&mut self, opacity: f32) -> f32 {
    std::mem::replace(&mut self.opacity, opacity.clamp(0.0, 1.0))
  }

  /// Queues text for rendering.
  pub fn draw(
    &mut self,
    _device: &wgpu::Device,
    _queue: &wgpu::Queue,
    text: &str,
    pos: Vec2,
    size: f32,
    color: Vec4,
    align: HorizontalAlign,
    font_name: Option<&str>,
  ) {
    let mut color = color;
    color.w *= self.opacity;
    self.pending.push((
      (
        text.to_string(),
        pos,
        size,
        color,
        self.current_scissor,
        align,
        font_name.map(|s| s.to_string()),
        None,
      ),
      self.current_layer,
    ));
  }

  /// Queues text for rendering with a max width bound.
  /// Glyphs beyond the bound are not rendered.
  pub fn draw_bounded(
    &mut self,
    _device: &wgpu::Device,
    _queue: &wgpu::Queue,
    text: &str,
    pos: Vec2,
    size: f32,
    color: Vec4,
    align: HorizontalAlign,
    font_name: Option<&str>,
    max_width: f32,
  ) {
    let mut color = color;
    color.w *= self.opacity;
    self.pending.push((
      (
        text.to_string(),
        pos,
        size,
        color,
        self.current_scissor,
        align,
        font_name.map(|s| s.to_string()),
        Some(max_width),
      ),
      self.current_layer,
    ));
  }

  /// Renders all queued text, layer by layer, each clip region in a
  /// pass of its own. `GloomyRenderer` uses `prepare`, `render_layer`
  /// and `end_frame` instead, so shapes can go between the layers.
  pub fn render(
    &mut self,
    encoder: &mut wgpu::CommandEncoder,
    view: &wgpu::TextureView,
    device: &wgpu::Device,
    queue: &wgpu::Queue,
  ) {
    let top = self.top_layer();
    self.prepare(device, queue);
    if let Some(top) = top {
      for layer in 0..=top {
        self.render_layer(encoder, view, layer);
      }
    }
    self.end_frame();
  }

  /// Lays out the queued text of all layers and uploads it, one brush
  /// per layer and clip rectangle. Draw it with `render_layer`.
  pub fn prepare(&mut self, device: &wgpu::Device, queue: &wgpu::Queue) {
    self.groups.clear();
    if self.pending.is_empty() {
      return;
    }

    let scale = self.scale_factor;
    let width = self.width;
    let height = self.height;

    // By layer, then by clip rectangle; the stable sort keeps the order
    // texts were queued in within a batch.
    self.pending.sort_by(|a, b| a.1.cmp(&b.1).then(b.0 .4.cmp(&a.0 .4)));
    let pending = std::mem::take(&mut self.pending);
    // Pick each character's font first: finding a fallback can add fonts
    // to the shared table, and the brushes must have them before drawing.
    // Fonts registered since the last frame are needed as primary fonts.
    self.sync_fonts(device);
    let primaries: Vec<FontId> =
      pending.iter().map(|p| self.font_id_for(p.0 .6.as_deref())).collect();
    let runs: Vec<Vec<FontRun>> = pending
      .iter()
      .zip(&primaries)
      .map(|(p, primary)| self.font_runs(&p.0 .0, *primary))
      .collect();
    self.sync_fonts(device);
    let runs: Vec<Prepared> = runs
      .into_iter()
      .zip(pending.iter().zip(&primaries))
      .map(|(runs, (p, primary))| {
        let lift = self.lift_for(*primary, &runs, p.0 .2);
        Prepared { runs, lift }
      })
      .collect();
    let any_color = runs
      .iter()
      .flat_map(|p| p.runs.iter())
      .any(|(_, id, _)| self.is_color(*id));
    if any_color && self.color.is_none() {
      self.color =
        Some(crate::color_glyphs::ColorGlyphs::new(device, self.format));
    }
    if let Some(c) = self.color.as_mut() {
      c.begin_frame();
    }
    self.spinners.clear();
    for (i, (item, layer)) in pending.iter().enumerate() {
      if item.0.contains(crate::spinner::GLYPH) {
        self.find_spinners(item, *layer, &runs[i]);
      }
    }
    // Batches of one layer and clip rectangle, with the color glyphs
    // each one draws.
    let mut spans = Vec::new();
    let mut start = 0;
    while start < pending.len() {
      let key: BrushKey = (pending[start].1, pending[start].0 .4);
      let mut end = start + 1;
      while end < pending.len() && (pending[end].1, pending[end].0 .4) == key {
        end += 1;
      }
      let first = self.color.as_ref().map_or(0, |c| c.len());
      if any_color {
        for i in start..end {
          self.queue_color_glyphs(queue, &pending[i].0, &runs[i]);
        }
      }
      let last = self.color.as_ref().map_or(0, |c| c.len());
      spans.push((start, end));
      self.groups.push(TextGroup { key, color_range: first..last });
      start = end;
    }
    if let Some(c) = self.color.as_mut() {
      c.prepare(device, queue, width, height);
    }
    for (group, (start, end)) in self.groups.iter().zip(spans) {
      let sections = (start..end)
        .map(|i| section_for(&pending[i].0, &runs[i], scale))
        .collect::<Vec<_>>();
      let key = group.key;
      let brush = if key == (0, None) {
        &mut self.brush
      } else {
        self.used_clips.insert(key);
        let fonts = &self.font_instances;
        let format = self.format;
        self.clip_brushes.entry(key).or_insert_with(|| {
          BrushBuilder::using_fonts(fonts.clone())
            .initial_cache_size((2048, 2048))
            .build(device, width, height, format)
        })
      };
      brush.queue(device, queue, sections).unwrap();
    }
  }

  /// Draws the text of `layer` prepared by `prepare`, one render pass
  /// per clip rectangle.
  pub fn render_layer(
    &self,
    encoder: &mut wgpu::CommandEncoder,
    view: &wgpu::TextureView,
    layer: u32,
  ) {
    let width = self.width;
    let height = self.height;
    for group in self.groups.iter().filter(|g| g.key.0 == layer) {
      let brush = match group.key {
        (0, None) => &self.brush,
        key => match self.clip_brushes.get(&key) {
          Some(b) => b,
          None => continue,
        },
      };
      let mut rpass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some("GloomyTextPass"),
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
      if let Some((x, y, w, h)) = group.key.1 {
        let sx = x.min(width);
        let sy = y.min(height);
        rpass.set_scissor_rect(sx, sy, w.min(width - sx), h.min(height - sy));
      } else {
        rpass.set_scissor_rect(0, 0, width, height);
      }
      brush.draw(&mut rpass);
      if let Some(c) = &self.color {
        c.draw(&mut rpass, group.color_range.clone());
      }
    }
  }

  /// Ends the frame once every layer is drawn.
  pub fn end_frame(&mut self) {
    self.groups.clear();
    // Each clip brush owns a large glyph atlas. Drop the ones this frame
    // did not use, so a clip rectangle that changes size every frame (a
    // growing text box) does not pile up atlases. Unclipped brushes of
    // other layers are kept: there are only as many as layers in use.
    let used = std::mem::take(&mut self.used_clips);
    self.clip_brushes.retain(|key, _| key.1.is_none() || used.contains(key));
    self.current_scissor = None;
    self.current_layer = 0;
  }

  /// Lays out a queued text the way the glyph brush will and notes
  /// where its spinner glyphs are (see [`SpinnerMark`]).
  fn find_spinners(
    &mut self,
    item: &PendingText,
    layer: u32,
    prepared: &Prepared,
  ) {
    use wgpu_text::glyph_brush::ab_glyph::PxScale;
    use wgpu_text::glyph_brush::{GlyphPositioner, SectionGeometry};
    let (text, pos, size, color, scissor, align, _, bounds_w) = item;
    let scale = self.scale_factor;
    let texts: Vec<SectionText> = prepared
      .runs
      .iter()
      .map(|(r, id, k)| SectionText {
        text: &text[r.clone()],
        scale: PxScale::from(size * scale * k),
        font_id: *id,
      })
      .collect();
    let geometry = SectionGeometry {
      screen_position: (pos.x * scale, (pos.y - prepared.lift) * scale),
      bounds: (bounds_w.map_or(f32::INFINITY, |w| w * scale), f32::INFINITY),
    };
    let glyphs = wgpu_text::glyph_brush::Layout::default()
      .h_align(*align)
      .calculate_glyphs(&self.font_instances, &geometry, &texts);
    for g in glyphs {
      let Some((range, _, _)) = prepared.runs.get(g.section_index) else {
        continue;
      };
      let at = range.start + g.byte_index;
      if !text.get(at..).is_some_and(|t| t.starts_with(crate::spinner::GLYPH))
      {
        continue;
      }
      let p = g.glyph.position;
      self.spinners.push(SpinnerMark {
        pen: Vec2::new(p.x, p.y) / scale,
        em: g.glyph.scale.y / scale,
        color: *color,
        layer,
        scissor: *scissor,
      });
    }
  }

  /// The spinner glyphs found by the last `prepare`, taken out.
  pub(crate) fn take_spinners(&mut self) -> Vec<SpinnerMark> {
    std::mem::take(&mut self.spinners)
  }

  /// Lays out a queued text the way the glyph brush will and queues the
  /// glyphs that come from color bitmap fonts (emoji) for drawing.
  fn queue_color_glyphs(
    &mut self,
    queue: &wgpu::Queue,
    item: &PendingText,
    prepared: &Prepared,
  ) {
    use wgpu_text::glyph_brush::ab_glyph::PxScale;
    use wgpu_text::glyph_brush::{GlyphPositioner, SectionGeometry};
    let color_ids: Vec<FontId> = prepared
      .runs
      .iter()
      .map(|(_, id, _)| *id)
      .filter(|id| self.is_color(*id))
      .collect();
    if color_ids.is_empty() {
      return;
    }
    let (text, pos, size, color, _, align, _, bounds_w) = item;
    let scale = self.scale_factor;
    let texts: Vec<SectionText> = prepared
      .runs
      .iter()
      .map(|(r, id, k)| SectionText {
        text: &text[r.clone()],
        scale: PxScale::from(size * scale * k),
        font_id: *id,
      })
      .collect();
    let geometry = SectionGeometry {
      screen_position: (pos.x * scale, (pos.y - prepared.lift) * scale),
      bounds: (bounds_w.map_or(f32::INFINITY, |w| w * scale), f32::INFINITY),
    };
    let glyphs = wgpu_text::glyph_brush::Layout::default()
      .h_align(*align)
      .calculate_glyphs(&self.font_instances, &geometry, &texts);
    let Some(painter) = self.color.as_mut() else { return };
    for g in glyphs {
      if color_ids.contains(&g.font_id) {
        let font = &self.font_instances[g.font_id.0];
        painter.push(queue, g.font_id.0, font, &g.glyph, color.w);
      }
    }
  }

  /// Measures the bounds of the given text.
  pub fn measure(
    &self,
    text: &str,
    size: f32,
    font_name: Option<&str>,
  ) -> Vec2 {
    if text.is_empty() {
      return Vec2::new(0.0, size);
    }

    let font_id = font_name
      .and_then(|name| self.fonts.get(name))
      .copied()
      .unwrap_or(FontId(0));

    let font = &self.font_instances[font_id.0];
    let scaled_font = font.as_scaled(size);
    let mut width = 0.0;

    for c in text.chars() {
      let glyph_id = scaled_font.glyph_id(c);
      let advance = scaled_font.h_advance(glyph_id);
      width += advance;
    }

    Vec2::new(width, size)
  }

  /// Measures a single character with caching for performance.
  /// Uses cache key of (char, size*10) to avoid float key issues.
  pub fn measure_char_cached(
    &mut self,
    c: char,
    size: f32,
    font_name: Option<&str>,
  ) -> f32 {
    let font_id = font_name
      .and_then(|name| self.fonts.get(name))
      .copied()
      .unwrap_or(FontId(0));

    // Convert size to integer key (multiply by 10 for precision)
    let size_key = (size * 10.0) as u32;
    let cache_key = (c, size_key, font_id.0);

    // Check cache first
    if let Some(&width) = self.glyph_cache.get(&cache_key) {
      return width;
    }

    let font = &self.font_instances[font_id.0];
    let glyph_id = font.glyph_id(c);
    // A character the font lacks is drawn with a fallback font (an
    // emoji, an icon, CJK), scaled to the font's em: advance by that
    // font's width, or the next character overlaps it.
    let fallback = (glyph_id.0 == 0 && !c.is_control())
      .then(|| crate::fonts::fallback_for(c))
      .flatten()
      .map(crate::fonts::font_at);
    let width = match fallback {
      Some(fb) => {
        let k = crate::fonts::fallback_scale(font, fb);
        fb.as_scaled(size * k).h_advance(fb.glyph_id(c))
      }
      None => font.as_scaled(size).h_advance(glyph_id),
    };

    // Cache result
    self.glyph_cache.insert(cache_key, width);

    width
  }

  // --- CAPTURE / REPLAY ---

  pub fn get_count(&self) -> usize {
    self.pending.len()
  }

  pub fn capture(&self, start_index: usize) -> TextSnapshot {
    let mut pending = Vec::new();
    if start_index < self.pending.len() {
      pending.extend(self.pending[start_index..].iter().map(|p| p.0.clone()));
    }
    TextSnapshot { pending }
  }

  /// Queues the texts of `snapshot` again, moved by `offset`, on the
  /// current layer.
  pub fn replay(&mut self, snapshot: &TextSnapshot, offset: Vec2) {
    for item in &snapshot.pending {
      let mut new_item = item.clone();
      new_item.1 += offset;
      self.pending.push((new_item, self.current_layer));
    }
  }
}

#[derive(Clone, Debug)]
pub struct TextSnapshot {
  pub pending: Vec<(
    String,
    Vec2,
    f32,
    Vec4,
    Option<(u32, u32, u32, u32)>,
    HorizontalAlign,
    Option<String>,
    Option<f32>,
  )>,
}
