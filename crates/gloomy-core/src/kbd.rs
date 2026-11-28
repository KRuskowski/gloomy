//! Keycaps: a key or shortcut drawn as a small rounded box with a thin
//! border around its name, like `<kbd>` on web pages, for hints such as
//! "press Y" or "Esc stops".
//!
//! A keycap is text with a style flag, so it works wherever rich text
//! does:
//!
//! - in rich text markup (labels, buttons, tooltips' labels):
//!   `"Answer with <kbd>Y</kbd>"`, built with [`markup`];
//! - in Markdown (messages, tooltips, toasts): `Press <kbd>Esc</kbd>`;
//! - as a label of its own: [`label`].
//!
//! The key's name is set a little smaller than the text around it and
//! sits on the same baseline; the box takes the text's color, faintly
//! filled and with a stronger border, so it fits any theme. A keycap is
//! at least as wide as it is high, so narrow letters get a square.
//!
//! ```
//! use gloomy_core::kbd;
//! let hint = format!("{} stops the turn", kbd::markup("Esc"));
//! let yes = kbd::label("Y", 13.0, (1.0, 1.0, 1.0, 1.0));
//! # let _ = (hint, yes);
//! ```

use crate::fonts::{self, FontFace};
use crate::widget::{Color, Widget};

/// Size of the key's name relative to the text around it.
pub const SCALE: f32 = 0.82;
/// Space between the box and the key's name, left and right, as a share
/// of the surrounding text size.
pub const PAD: f32 = 0.3;
/// Space outside the box, left and right, as a share of the text size.
pub const MARGIN: f32 = 0.12;
/// Top of the box above the baseline, as a share of the text size.
pub const TOP: f32 = 0.72;
/// Bottom of the box below the baseline, as a share of the text size.
pub const BOTTOM: f32 = 0.2;

/// The geometry of one keycap in text of a given size, relative to the
/// pen position where it starts and to the baseline.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Keycap {
  /// How far the pen moves past the keycap, margins included.
  pub advance: f32,
  /// The box: its left edge after the pen position, and its width.
  pub box_x: f32,
  pub box_width: f32,
  /// The box's top, as a distance above the baseline, and its height.
  pub box_top: f32,
  pub box_height: f32,
  /// Where the key's name starts after the pen position.
  pub text_x: f32,
  /// The size the key's name is set in.
  pub text_size: f32,
  /// The width of the key's name.
  pub text_width: f32,
}

impl Keycap {
  /// The keycap of `text` in `face` among text of `size` pixels.
  pub fn new(text: &str, face: FontFace, size: f32) -> Keycap {
    let text_size = size * SCALE;
    let text_width = fonts::measure(face, text_size, text);
    let box_height = (TOP + BOTTOM) * size;
    let box_width = (text_width + 2.0 * PAD * size).max(box_height);
    let box_x = MARGIN * size;
    Keycap {
      advance: box_width + 2.0 * box_x,
      box_x,
      box_width,
      box_top: TOP * size,
      box_height,
      text_x: box_x + (box_width - text_width) * 0.5,
      text_size,
      text_width,
    }
  }

  /// The extra advance on each side of the key's name (what a text
  /// layout adds around the run, see `text_layout::Run::pad`).
  pub fn side(&self) -> f32 {
    self.text_x
  }
}

/// The box's fill and border for a keycap whose name is drawn in
/// `color`: the same color, faint and strong.
pub fn colors(color: Color) -> (Color, Color) {
  let (r, g, b, a) = color;
  ((r, g, b, a * 0.035), (r, g, b, a * 0.5))
}

/// Corner radius of a keycap's box for text of `size`.
pub fn radius(size: f32) -> f32 {
  (size * 0.24).max(2.5)
}

/// Border width of a keycap's box.
pub const BORDER: f32 = 1.0;

/// `keys` as a keycap in rich text markup: `<kbd>keys</kbd>`. Angle
/// brackets in `keys` are replaced, as markup cannot hold them.
pub fn markup(keys: &str) -> String {
  let keys = keys.replace('<', "‹").replace('>', "›");
  format!("<kbd>{keys}</kbd>")
}

/// A label showing `keys` as one keycap among text of `size` pixels, in
/// `color`, measured to the keycap.
pub fn label(keys: &str, size: f32, color: Color) -> Widget {
  let cap = Keycap::new(keys, FontFace::Sans, size);
  let mut w = Widget::label(markup(keys));
  if let Widget::Label { size: s, color: c, width, height, .. } = &mut w {
    *s = size;
    *c = color;
    *width = cap.advance.ceil();
    *height = (size * 1.35).ceil();
  }
  w
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn a_single_letter_is_square_and_a_word_is_wider() {
    // A narrow letter gets a square box, a wider one a little more.
    let i = Keycap::new("I", FontFace::Sans, 14.0);
    assert!((i.box_width - i.box_height).abs() < 0.01, "{i:?}");
    let y = Keycap::new("Y", FontFace::Sans, 14.0);
    assert!(y.box_width < y.box_height * 1.25, "{y:?}");
    let esc = Keycap::new("Ctrl+Shift", FontFace::Sans, 14.0);
    assert!(esc.box_width > esc.box_height * 2.0, "{esc:?}");
    // The name sits in the middle of the box.
    let mid = esc.box_x + esc.box_width * 0.5;
    assert!((esc.text_x + esc.text_width * 0.5 - mid).abs() < 0.01);
    assert!((esc.advance - esc.box_width - 2.0 * esc.box_x).abs() < 0.01);
  }

  #[test]
  fn markup_is_a_kbd_tag_without_stray_brackets() {
    assert_eq!(markup("Y"), "<kbd>Y</kbd>");
    assert_eq!(markup("<"), "<kbd>‹</kbd>");
  }

  #[test]
  fn the_box_takes_the_text_color() {
    let (fill, border) = colors((1.0, 0.5, 0.0, 1.0));
    assert_eq!((fill.0, fill.1, fill.2), (1.0, 0.5, 0.0));
    assert!(fill.3 < border.3);
  }
}
