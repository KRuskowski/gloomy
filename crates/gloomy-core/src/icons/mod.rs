//! Icons from Lucide (<https://lucide.dev>, ISC licence, see
//! `LICENSE-Lucide.txt`), drawn as text through the icon font.
//!
//! Gloomy embeds a subset of Lucide's icon font (`lucide.ttf`, about
//! 120 icons, 43 KB). Because icons are glyphs, they take the color of
//! the text they are drawn in, stay sharp at every size and need no
//! textures. The font sits in the font table right after the text
//! faces and first in the fallback chain, so an icon's character works
//! in every kind of text: labels, buttons, tab titles, rich text,
//! Markdown and toasts.
//!
//! ```
//! use gloomy_core::icons::{icon_label, Icon};
//! // A label of its own, 16 px, measured to the icon:
//! let send = icon_label(Icon::SendHorizontal, 16.0, (1.0, 1.0, 1.0, 1.0));
//! // An icon inside other text:
//! let title = format!("{} Saved", Icon::Check);
//! # let _ = (send, title);
//! ```
//!
//! An icon inside text is scaled to the size of the letters around it
//! and centred on the capitals. To ship another icon, add its Lucide
//! name to `icons.txt` and run `tools/icons/subset.py`, which rebuilds
//! the font and the [`Icon`] enum.

mod list;

pub use list::Icon;

use crate::fonts::{self, FontFace};
use crate::widget::{Color, Widget};

/// The icon font (the Lucide subset).
pub const FONT_DATA: &[u8] = include_bytes!("lucide.ttf");

/// The name of the icon font: the `font` of a widget that shows icons.
pub const FONT_NAME: &str = "icons";

/// The icon font's index in the font table.
pub const FONT_INDEX: usize = 6;

/// The face of the icon font.
pub fn face() -> FontFace {
  FontFace::Custom(FONT_INDEX as u16)
}

impl Icon {
  /// The icon's character as a string, to put into text.
  pub fn text(self) -> String {
    self.glyph().to_string()
  }

  /// The icon with this Lucide name (`send-horizontal`).
  pub fn from_name(name: &str) -> Option<Icon> {
    Icon::ALL.iter().copied().find(|i| i.name() == name)
  }

  /// The icon whose character is `c`.
  pub fn from_glyph(c: char) -> Option<Icon> {
    Icon::ALL.iter().copied().find(|i| i.glyph() == c)
  }
}

impl std::fmt::Display for Icon {
  fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
    write!(f, "{}", self.glyph())
  }
}

/// A label that shows `icon` in a square of `size` pixels, drawn in
/// `color`.
pub fn icon_label(icon: Icon, size: f32, color: Color) -> Widget {
  let mut w = Widget::label(icon.text());
  if let Widget::Label { size: s, color: c, width, height, font, .. } = &mut w
  {
    *s = size;
    *c = color;
    *width = size.ceil();
    *height = size.ceil();
    *font = Some(FONT_NAME.to_string());
  }
  w
}

/// The width of `icon` at `size` pixels in the icon font (all Lucide
/// icons are square).
pub fn width(icon: Icon, size: f32) -> f32 {
  fonts::measure(face(), size, &icon.text())
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn every_icon_has_a_glyph_in_the_icon_font() {
    for icon in Icon::ALL {
      assert!(
        fonts::has_glyph(face(), icon.glyph()),
        "{} has no glyph",
        icon.name()
      );
    }
  }

  #[test]
  fn names_and_glyphs_go_both_ways() {
    for icon in Icon::ALL {
      assert_eq!(Icon::from_name(icon.name()), Some(icon));
      assert_eq!(Icon::from_glyph(icon.glyph()), Some(icon));
    }
    assert_eq!(Icon::from_name("no-such-icon"), None);
  }

  #[test]
  fn the_icon_font_is_found_by_name() {
    assert_eq!(FontFace::from_name(Some(FONT_NAME)), face());
    assert_eq!(face().name(), FONT_NAME);
  }

  #[test]
  fn an_icon_in_text_is_measured_with_the_icon_font() {
    // Liberation Sans has no glyph for the icon, so text measures it
    // with the icon font through the fallback chain: about as wide as
    // the font size, not a missing glyph box.
    let c = Icon::SendHorizontal.glyph();
    assert!(!fonts::has_glyph(FontFace::Sans, c));
    let w = fonts::measure(FontFace::Sans, 20.0, &c.to_string());
    assert!(w > 15.0 && w < 22.0, "{w}");
    assert!((width(Icon::SendHorizontal, 20.0) - 20.0).abs() < 1.0);
  }
}
