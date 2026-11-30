//! Spinners: a ring that turns while something loads.
//!
//! A spinner is a character, like an icon: [`GLYPH`] goes into any
//! text (labels, buttons, rich text, Markdown, tab titles, toasts) and
//! takes the size and colour of the text around it. Text measures and
//! lays it out as wide as an icon; the renderer then draws an
//! anti-aliased arc in its place that turns and grows and shrinks, at
//! an angle that follows the renderer's animation clock.
//!
//! ```
//! use gloomy_core::spinner;
//! use gloomy_core::Widget;
//!
//! // On its own, 16 px square, centred in its box:
//! let alone = Widget::spinner(16.0, (0.5, 0.7, 1.0, 1.0));
//! // In front of text, as an icon would be (also in a button's text):
//! let line = format!("{} Saving", spinner::GLYPH);
//! # let _ = (alone, line);
//! ```
//!
//! The angle comes from time, not from counting frames: the renderer's
//! clock ([`GloomyRenderer::set_animation_time`]) says where the arc
//! is, so it turns at the same speed at any frame rate, and a fixed
//! time gives the same picture every run (snapshots).
//! [`GloomyRenderer::spinners_drawn`] counts the spinners the last
//! frame drew; `gloomy-app` draws the next frame a sixtieth of a second
//! later while that is not zero, and stops when no spinner is on screen
//! (or with reduced motion, where spinners stand still as three dots).
//!
//! [`GloomyRenderer::set_animation_time`]:
//!   crate::renderer::GloomyRenderer::set_animation_time
//! [`GloomyRenderer::spinners_drawn`]:
//!   crate::renderer::GloomyRenderer::spinners_drawn

use std::f32::consts::TAU;

use glam::{Vec2, Vec4};

use crate::animation::Easing;
use crate::icons::{self, Icon};
use crate::primitives::PrimitiveRenderer;
use crate::widget::{Color, Widget};

/// The spinner's character (private use area). The icon font has an
/// empty glyph for it, as wide as an icon, so text makes room for it;
/// the renderer draws the turning ring there.
pub const GLYPH: char = '\u{f8f0}';

/// Seconds the ring takes to turn once, without its growing.
pub const TURN: f32 = 1.6;

/// Seconds of one breath: the arc's front runs ahead until the arc is
/// long, then its back catches up until it is short again.
pub const BREATHE: f32 = 1.4;

/// The shortest arc, in turns (about 30 degrees).
pub const MIN_SWEEP: f32 = 0.08;

/// The longest arc, in turns (270 degrees).
pub const MAX_SWEEP: f32 = 0.75;

/// Frames per second worth drawing while a spinner turns, unless its
/// style says otherwise: smooth, and not more than most displays show.
pub const FPS: f32 = 60.0;

/// The spinner's character as a string, to put into text.
pub fn text() -> String {
  GLYPH.to_string()
}

/// How spinners look; set it for a renderer with
/// [`GloomyRenderer::set_spinner_style`].
///
/// [`GloomyRenderer::set_spinner_style`]:
///   crate::renderer::GloomyRenderer::set_spinner_style
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SpinnerStyle {
  /// How fast spinners turn: 1 is normal, 2 twice as fast.
  pub speed: f32,
  /// The ring's thickness as a share of the font size (the spinner's
  /// em). Lucide's icons draw their lines 1/12 em thick; spinners are a
  /// little bolder by default.
  pub thickness: f32,
  /// The opacity of a faint full ring for the arc to run on, 0 for
  /// none (the default: at the size of text a ring behind the arc reads
  /// as a letter O and hides the motion).
  pub track: f32,
  /// Frames a second a window draws while a spinner turns ([`FPS`] by
  /// default). Fewer cost less where a frame is expensive to build.
  pub fps: f32,
}

impl Default for SpinnerStyle {
  fn default() -> SpinnerStyle {
    SpinnerStyle { speed: 1.0, thickness: 0.1, track: 0.0, fps: FPS }
  }
}

/// Where the spinner's arc is: it starts at `start` and runs clockwise
/// for `sweep`, both in radians, measured clockwise from 12 o'clock.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Arc {
  pub start: f32,
  pub sweep: f32,
}

impl Arc {
  /// The angle of the arc's front, in radians (may exceed a turn).
  pub fn end(&self) -> f32 {
    self.start + self.sweep
  }
}

/// Seconds into a breath at which the clock's zero lies: a spinner that
/// just appeared (and one in a snapshot at time zero) shows a long arc,
/// not its shortest dash.
const OFFSET: f64 = BREATHE as f64 * 0.3;

/// The arc `t` seconds into the animation clock. The whole ring turns
/// steadily once every [`TURN`] seconds; on top of that, during the
/// first half of each [`BREATHE`] the front runs ahead (eased) until
/// the arc is [`MAX_SWEEP`] long, and during the second half the back
/// catches up until it is [`MIN_SWEEP`] again. Neither end ever moves
/// backwards, and the motion is continuous from one breath to the next.
pub fn arc_at(t: f64) -> Arc {
  let t = t.max(0.0) + OFFSET;
  let grow = (MAX_SWEEP - MIN_SWEEP) as f64;
  let breaths = t / BREATHE as f64;
  let done = breaths.floor();
  let u = (breaths - done) as f32;
  let ease = |x: f32| Easing::InOutCubic.apply(x) as f64;
  let head = ease((u * 2.0).min(1.0)) * grow;
  let tail = ease((u * 2.0 - 1.0).max(0.0)) * grow;
  // In turns. Every finished breath has moved the back on by `grow`;
  // `fract` keeps the numbers small however long the clock runs.
  let base = (t / TURN as f64).fract() + (done * grow).fract();
  let start = (base + tail).fract();
  Arc {
    start: start as f32 * TAU,
    sweep: (MIN_SWEEP as f64 + head - tail) as f32 * TAU,
  }
}

/// A spinner on its own, `size` pixels square and drawn in `color`,
/// centred in its box. See [`Widget::spinner`].
pub fn label(size: f32, color: Color) -> Widget {
  icons::icon_label_text(text(), size, color)
}

/// The colour rich text markup gives a text that is nothing but the
/// spinner (surrounding whitespace aside), if it is one: `Some(None)`
/// for a plain spinner, `Some(Some(color))` for one in a `<color>` tag.
/// Labels and buttons draw such a text centred in their box.
pub fn lone(text: &str) -> Option<Option<Color>> {
  match icons::lone_char(text) {
    Some((GLYPH, color)) => Some(color),
    _ => None,
  }
}

/// The ring's outer radius as a share of the em: the spinner covers
/// what Lucide's ring icons (`loader-circle`) cover.
fn ring() -> f32 {
  let [l, t, r, b] = icons::ink_box(Icon::LoaderCircle);
  0.5 * (r - l).min(b - t)
}

/// Where the centre of a spinner drawn with its pen at `pen` (on the
/// baseline) is, for an em of `em` pixels: in the middle of the box an
/// icon's ink takes there.
pub fn centre(pen: Vec2, em: f32) -> Vec2 {
  let [l, t, r, b] = icons::ink_box(Icon::LoaderCircle);
  pen + Vec2::new((l + r) * 0.5, (t + b) * 0.5) * em
}

/// The outer radius of a spinner of `em` pixels.
pub fn radius(em: f32) -> f32 {
  ring() * em
}

/// Draws a spinner of `em` pixels centred on `center` in `color`: the
/// arc for time `t` (seconds), or three dots in the ring when `still`
/// (reduced motion).
pub fn paint(
  p: &mut PrimitiveRenderer,
  center: Vec2,
  em: f32,
  color: Vec4,
  t: f64,
  still: bool,
  style: &SpinnerStyle,
) {
  let outer = radius(em);
  let width = (style.thickness * em).clamp(1.2, outer);
  // Standing still, the ring is always there: it says "spinner".
  let track = if still { style.track.max(0.4) } else { style.track };
  if track > 0.0 {
    let faint = Vec4::new(color.x, color.y, color.z, color.w * track);
    p.draw_circle(center, outer, faint, width);
  }
  if still {
    // Three dots across the middle: busy, without moving.
    let r = (width * 0.75).min(outer * 0.16).max(0.8);
    for dx in [-1.0, 0.0, 1.0] {
      let at = center + Vec2::new(dx * outer * 0.52, 0.0);
      p.draw_circle(at, r, color, 0.0);
    }
    return;
  }
  let arc = arc_at(t * style.speed.max(0.0) as f64);
  p.draw_arc(center, outer - width * 0.5, width, arc.start, arc.sweep, color);
}

#[cfg(test)]
mod tests {
  use super::*;
  use crate::animation::Animator;

  /// The difference `b - a` of two angles, wrapped into -pi..pi.
  fn turned(a: f32, b: f32) -> f32 {
    let d = (b - a).rem_euclid(TAU);
    if d > TAU * 0.5 {
      d - TAU
    } else {
      d
    }
  }

  #[test]
  fn a_new_spinner_shows_a_long_arc() {
    // At time zero the arc is over half a ring, not a dash.
    let a = arc_at(0.0);
    assert!(a.sweep > 0.5 * TAU && a.sweep < MAX_SWEEP * TAU, "{a:?}");
    assert!(a.start >= 0.0 && a.start < TAU);
  }

  #[test]
  fn the_angle_follows_time_not_frames() {
    // The same moment reached at 60, 144 and 24 frames a second gives
    // the same arc.
    let at = |fps: u32, secs: u32| {
      let mut anim = Animator::new();
      anim.set_reduced_motion(false);
      for _ in 0..fps * secs {
        anim.tick(1.0 / fps as f32);
      }
      arc_at(anim.now())
    };
    let (a, b, c) = (at(60, 3), at(144, 3), at(24, 3));
    assert!(turned(a.start, b.start).abs() < 1e-3, "{a:?} {b:?}");
    assert!(turned(a.start, c.start).abs() < 1e-3, "{a:?} {c:?}");
    assert!((a.sweep - b.sweep).abs() < 1e-3);
    assert!((a.sweep - c.sweep).abs() < 1e-3);
    assert_eq!(arc_at(3.0), arc_at(3.0));
  }

  #[test]
  fn the_arc_moves_between_two_moments() {
    // A tenth of a second apart (less than half a turn, so the
    // wrapped differences are the real ones): both ends moved on.
    let (a, b) = (arc_at(0.1), arc_at(0.2));
    assert!(turned(a.start, b.start) > 0.3, "{a:?} {b:?}");
    assert!(turned(a.end(), b.end()) > 0.6, "{a:?} {b:?}");
  }

  #[test]
  fn neither_end_ever_goes_back_and_nothing_jumps() {
    // A minute at 240 frames a second: every step moves both ends
    // forwards, by less than a tenth of a turn, across every breath.
    let step = 1.0 / 240.0;
    let mut prev = arc_at(0.0);
    for i in 1..240 * 60 {
      let now = arc_at(i as f64 * step);
      let back = turned(prev.start, now.start);
      let front = turned(prev.end(), now.end());
      assert!((0.0..0.1 * TAU).contains(&back), "back {back} at {i}");
      assert!((0.0..0.1 * TAU).contains(&front), "front {front} at {i}");
      prev = now;
    }
  }

  #[test]
  fn the_arc_breathes_between_its_shortest_and_longest() {
    let sweeps: Vec<f32> =
      (0..2000).map(|i| arc_at(i as f64 * 0.003).sweep).collect();
    let (lo, hi) = sweeps
      .iter()
      .fold((f32::MAX, f32::MIN), |(lo, hi), s| (lo.min(*s), hi.max(*s)));
    let (min, max) = (MIN_SWEEP * TAU, MAX_SWEEP * TAU);
    assert!((min - 1e-4..min + 0.01).contains(&lo), "{lo}");
    assert!((max - 0.01..=max + 1e-4).contains(&hi), "{hi}");
    // Longest half way through a breath, shortest at its end.
    let mid = arc_at(BREATHE as f64 * 0.5 - OFFSET).sweep;
    assert!((mid - MAX_SWEEP * TAU).abs() < 1e-4);
    let end = arc_at(BREATHE as f64 - OFFSET).sweep;
    assert!((end - MIN_SWEEP * TAU).abs() < 1e-4);
  }

  #[test]
  fn a_long_running_clock_keeps_its_precision() {
    // After a day the arc is as continuous as in the first second.
    let day = 86_400.0;
    let a = arc_at(day);
    let b = arc_at(day + 1.0 / 60.0);
    let back = turned(a.start, b.start);
    assert!((0.0..0.1 * TAU).contains(&back), "{a:?} {b:?}");
    assert!(a.start.is_finite() && a.start < TAU && a.start >= 0.0);
  }

  #[test]
  fn the_spinner_is_a_glyph_of_the_icon_font_as_wide_as_an_icon() {
    use crate::fonts::{self, FontFace};
    assert!(fonts::has_glyph(icons::face(), GLYPH));
    assert!(!fonts::has_glyph(FontFace::Sans, GLYPH));
    let spin = fonts::measure(FontFace::Sans, 20.0, &text());
    let icon = fonts::measure(FontFace::Sans, 20.0, &Icon::Check.text());
    assert!(spin > 15.0 && (spin - icon).abs() < 0.01, "{spin} {icon}");
  }

  #[test]
  fn a_lone_spinner_is_recognised_with_its_markup_colour() {
    assert_eq!(lone(&text()), Some(None));
    assert_eq!(lone(&format!("  {GLYPH} ")), Some(None));
    let red = format!("<color=\"#ff0000\">{GLYPH}</color>");
    assert!(matches!(lone(&red), Some(Some(c)) if c.0 > 0.9 && c.1 < 0.1));
    assert_eq!(lone(&format!("{GLYPH} Saving")), None);
    assert_eq!(lone(&Icon::Check.text()), None);
    assert_eq!(icons::lone_icon(&text()), None);
  }

  #[test]
  fn the_ring_fills_an_icons_box() {
    let r = radius(24.0);
    assert!(r > 9.0 && r < 12.0, "{r}");
  }
}
