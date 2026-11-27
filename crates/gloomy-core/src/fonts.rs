//! Embedded font faces shared by the renderer and CPU-side text layout.
//!
//! Gloomy embeds the Liberation Sans and Liberation Mono families (SIL Open
//! Font License 1.1, see `fonts/LICENSE-Liberation.txt`). The renderer loads
//! every face in [`FontFace::ALL`] into its glyph brush in this order, so a
//! face's index is also its `wgpu_text` font id. Text layout code measures
//! with the same faces, which is what lets widgets such as `TextArea` and
//! `Markdown` wrap text during layout without a GPU.

use std::sync::OnceLock;
use wgpu_text::glyph_brush::ab_glyph::{Font, FontArc, PxScale, ScaleFont};

const SANS_REGULAR: &[u8] = include_bytes!("fonts/LiberationSans-Regular.ttf");
const SANS_BOLD: &[u8] = include_bytes!("fonts/LiberationSans-Bold.ttf");
const SANS_ITALIC: &[u8] = include_bytes!("fonts/LiberationSans-Italic.ttf");
const SANS_BOLD_ITALIC: &[u8] =
  include_bytes!("fonts/LiberationSans-BoldItalic.ttf");
const MONO_REGULAR: &[u8] = include_bytes!("fonts/LiberationMono-Regular.ttf");
const MONO_BOLD: &[u8] = include_bytes!("fonts/LiberationMono-Bold.ttf");

/// One of the embedded font faces.
#[derive(
  Debug,
  Clone,
  Copy,
  PartialEq,
  Eq,
  Hash,
  Default,
  serde::Serialize,
  serde::Deserialize,
)]
pub enum FontFace {
  /// Liberation Sans Regular, the default UI face.
  #[default]
  Sans,
  /// Liberation Sans Bold.
  SansBold,
  /// Liberation Sans Italic.
  SansItalic,
  /// Liberation Sans Bold Italic.
  SansBoldItalic,
  /// Liberation Mono Regular, for code.
  Mono,
  /// Liberation Mono Bold.
  MonoBold,
}

impl FontFace {
  /// Every face, in renderer font-id order.
  pub const ALL: [FontFace; 6] = [
    FontFace::Sans,
    FontFace::SansBold,
    FontFace::SansItalic,
    FontFace::SansBoldItalic,
    FontFace::Mono,
    FontFace::MonoBold,
  ];

  /// Picks a face from style flags. Mono has no italic face, so italic
  /// monospace text uses the upright face.
  pub fn from_flags(mono: bool, bold: bool, italic: bool) -> Self {
    match (mono, bold, italic) {
      (true, true, _) => FontFace::MonoBold,
      (true, false, _) => FontFace::Mono,
      (false, true, true) => FontFace::SansBoldItalic,
      (false, true, false) => FontFace::SansBold,
      (false, false, true) => FontFace::SansItalic,
      (false, false, false) => FontFace::Sans,
    }
  }

  /// The name the renderer registers this face under; pass it as the
  /// `font` of a widget or to `TextRenderer::draw`.
  pub fn name(self) -> &'static str {
    match self {
      FontFace::Sans => "regular",
      FontFace::SansBold => "bold",
      FontFace::SansItalic => "italic",
      FontFace::SansBoldItalic => "bold-italic",
      FontFace::Mono => "mono",
      FontFace::MonoBold => "mono-bold",
    }
  }

  /// Looks a face up by renderer name. `None` and unknown names map to
  /// [`FontFace::Sans`], matching how the renderer falls back.
  pub fn from_name(name: Option<&str>) -> Self {
    match name {
      Some("bold") => FontFace::SansBold,
      Some("italic") => FontFace::SansItalic,
      Some("bold-italic") => FontFace::SansBoldItalic,
      Some("mono") | Some("monospace") => FontFace::Mono,
      Some("mono-bold") => FontFace::MonoBold,
      _ => FontFace::Sans,
    }
  }

  /// Index of this face in [`FontFace::ALL`] (and the renderer).
  pub fn index(self) -> usize {
    self as usize
  }

  /// Whether this is a monospace face.
  pub fn is_mono(self) -> bool {
    matches!(self, FontFace::Mono | FontFace::MonoBold)
  }

  /// The same face with bold switched on.
  pub fn bolder(self) -> Self {
    match self {
      FontFace::Sans => FontFace::SansBold,
      FontFace::SansItalic => FontFace::SansBoldItalic,
      FontFace::Mono => FontFace::MonoBold,
      other => other,
    }
  }

  /// The same face with italic switched on (monospace stays upright).
  pub fn italicized(self) -> Self {
    match self {
      FontFace::Sans => FontFace::SansItalic,
      FontFace::SansBold => FontFace::SansBoldItalic,
      other => other,
    }
  }

  /// The loaded font for this face.
  pub fn font(self) -> &'static FontArc {
    &faces()[self.index()]
  }

  fn bytes(self) -> &'static [u8] {
    match self {
      FontFace::Sans => SANS_REGULAR,
      FontFace::SansBold => SANS_BOLD,
      FontFace::SansItalic => SANS_ITALIC,
      FontFace::SansBoldItalic => SANS_BOLD_ITALIC,
      FontFace::Mono => MONO_REGULAR,
      FontFace::MonoBold => MONO_BOLD,
    }
  }
}

/// All embedded faces as loaded fonts, in [`FontFace::ALL`] order.
pub fn faces() -> &'static [FontArc] {
  static FACES: OnceLock<Vec<FontArc>> = OnceLock::new();
  FACES.get_or_init(|| {
    FontFace::ALL
      .iter()
      .map(|f| {
        FontArc::try_from_slice(f.bytes()).expect("embedded font is valid")
      })
      .collect()
  })
}

/// Vertical metrics of a face at a pixel size.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LineMetrics {
  /// Distance from the line top to the baseline.
  pub ascent: f32,
  /// Distance from the baseline down to the lowest descender (positive).
  pub descent: f32,
  /// The font's recommended extra gap between lines.
  pub line_gap: f32,
}

impl LineMetrics {
  /// Natural line height: ascent + descent + line gap.
  pub fn height(&self) -> f32 {
    self.ascent + self.descent + self.line_gap
  }
}

/// Returns the vertical metrics of `face` at `size` pixels.
pub fn line_metrics(face: FontFace, size: f32) -> LineMetrics {
  let scaled = face.font().as_scaled(PxScale::from(size));
  LineMetrics {
    ascent: scaled.ascent(),
    descent: -scaled.descent(),
    line_gap: scaled.line_gap(),
  }
}

/// Measures the advance width of `text` set in `face` at `size` pixels.
///
/// Matches how the glyph brush positions glyphs: advances plus kerning,
/// with no wrapping. Newlines are measured like any other character.
pub fn measure(face: FontFace, size: f32, text: &str) -> f32 {
  let scaled = face.font().as_scaled(PxScale::from(size));
  let mut width = 0.0;
  let mut last = None;
  for c in text.chars() {
    let id = scaled.glyph_id(c);
    if let Some(prev) = last {
      width += scaled.kern(prev, id);
    }
    width += scaled.h_advance(id);
    last = Some(id);
  }
  width
}

/// Returns the x position of every char boundary in `text`: entry `i` is
/// the pen position before the `i`-th char, and the last entry is the
/// total width. The result has `text.chars().count() + 1` entries.
pub fn caret_positions(face: FontFace, size: f32, text: &str) -> Vec<f32> {
  let scaled = face.font().as_scaled(PxScale::from(size));
  let mut out = Vec::with_capacity(text.len() + 1);
  let mut x = 0.0;
  let mut last = None;
  out.push(0.0);
  for c in text.chars() {
    let id = scaled.glyph_id(c);
    if let Some(prev) = last {
      x += scaled.kern(prev, id);
    }
    x += scaled.h_advance(id);
    last = Some(id);
    out.push(x);
  }
  out
}

/// Whether `face` has a real glyph for `c` (not the missing-glyph box).
pub fn has_glyph(face: FontFace, c: char) -> bool {
  face.font().glyph_id(c).0 != 0
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn all_faces_load_in_index_order() {
    assert_eq!(faces().len(), FontFace::ALL.len());
    for (i, face) in FontFace::ALL.iter().enumerate() {
      assert_eq!(face.index(), i);
      assert_eq!(FontFace::from_name(Some(face.name())), *face);
    }
  }

  #[test]
  fn measure_grows_with_text_and_bold_is_wider() {
    let a = measure(FontFace::Sans, 16.0, "hello");
    let b = measure(FontFace::Sans, 16.0, "hello world");
    assert!(a > 0.0 && b > a);
    assert!(measure(FontFace::SansBold, 16.0, "hello") > a);
  }

  #[test]
  fn mono_chars_have_equal_advance() {
    let i = measure(FontFace::Mono, 14.0, "iiii");
    let w = measure(FontFace::Mono, 14.0, "WWWW");
    assert!((i - w).abs() < 0.01);
  }

  #[test]
  fn caret_positions_end_at_measured_width() {
    let text = "Wörld ok";
    let xs = caret_positions(FontFace::Sans, 15.0, text);
    assert_eq!(xs.len(), text.chars().count() + 1);
    assert!(
      (xs.last().unwrap() - measure(FontFace::Sans, 15.0, text)).abs() < 0.001
    );
    assert!(xs.windows(2).all(|w| w[1] >= w[0]));
  }

  #[test]
  fn metrics_are_positive() {
    let m = line_metrics(FontFace::Sans, 16.0);
    assert!(m.ascent > 10.0 && m.descent > 2.0);
    assert!(m.height() >= 16.0);
  }

  #[test]
  fn from_flags_picks_faces() {
    assert_eq!(
      FontFace::from_flags(false, true, true),
      FontFace::SansBoldItalic
    );
    assert_eq!(FontFace::from_flags(true, false, true), FontFace::Mono);
    assert_eq!(FontFace::Sans.bolder().italicized(), FontFace::SansBoldItalic);
  }
}
