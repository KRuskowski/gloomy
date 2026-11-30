//! Spinners, drawn on a software adapter (lavapipe/llvmpipe via
//! `force_fallback_adapter`): they turn with the renderer's animation
//! clock, the renderer counts the ones on screen (so a window draws
//! frames only while one shows), and with reduced motion they stand
//! still. Golden images live in `tests/snapshots/`; a missing golden is
//! written on the first run. Without an adapter the tests print a note
//! and pass.

use gloomy_core::layout::{Align, Direction, Layout};
use gloomy_core::spinner::{self, SpinnerStyle, GLYPH};
use gloomy_core::style::{BoxStyle, ButtonStyle};
use gloomy_core::widget::Color;
use gloomy_core::{MarkdownStyle, Vec2, Widget};
use gloomy_driver::diff::{compare_images, DiffConfig};
use gloomy_driver::GloomyDriver;

const SNAPSHOTS: &str =
  concat!(env!("CARGO_MANIFEST_DIR"), "/tests/snapshots");
const BG: Color = (0.02, 0.02, 0.03, 1.0);
const BLUE: Color = (0.35, 0.6, 1.0, 1.0);
const GREY: Color = (0.6, 0.6, 0.65, 1.0);
const WHITE: Color = (1.0, 1.0, 1.0, 1.0);

/// One renderer at a time (see animation_icons.rs).
fn gpu() -> std::sync::MutexGuard<'static, ()> {
  static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
  LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

fn column(children: Vec<Widget>) -> Widget {
  let mut root = Widget::container();
  if let Widget::Container { children: c, layout, padding, style, .. } =
    &mut root
  {
    *layout = Layout {
      direction: Direction::Column,
      spacing: 12.0,
      align_items: Align::Start,
      ..Layout::default()
    };
    *padding = 16.0;
    *style = BoxStyle::fill(BG);
    *c = children;
  }
  root
}

fn label(text: &str, size: f32, color: Color, width: f32) -> Widget {
  let mut w = Widget::label(text);
  if let Widget::Label { size: s, color: c, width: wd, height, .. } = &mut w {
    *s = size;
    *c = color;
    *wd = width;
    *height = (size * 1.35).ceil();
  }
  w
}

fn button(text: &str, w: f32) -> Widget {
  let fill = BoxStyle::fill((0.15, 0.16, 0.2, 1.0));
  Widget::Button {
    text: text.to_string(),
    action: "save".into(),
    bounds: Default::default(),
    style: ButtonStyle {
      idle: fill.clone(),
      hover: fill.clone(),
      active: fill.clone(),
      disabled: fill,
      text_color: WHITE,
    },
    width: Some(w),
    height: Some(32.0),
    disabled: false,
    layout: Layout::default(),
    flex: 0.0,
    grid_col: None,
    grid_row: None,
    col_span: 1,
    row_span: 1,
    font: None,
  }
}

/// A spinner in each place one goes: alone, in front of a label, in
/// rich text, in a button and in Markdown.
fn every_kind() -> Widget {
  let rich = format!(
    "<color=\"#7aa2f7\">{GLYPH} </color><color=\"#a9b1d6\">counting…</color>"
  );
  let mut md = Widget::markdown(format!("**{GLYPH}** reading `main.rs`…"));
  if let Widget::Markdown { style, width, .. } = &mut md {
    *style = MarkdownStyle {
      text: GREY,
      strong: Some(BLUE),
      ..MarkdownStyle::default()
    };
    *width = Some(300.0);
  }
  column(vec![
    Widget::spinner(40.0, BLUE),
    label(&format!("{GLYPH} Loading the conversation…"), 16.0, GREY, 300.0),
    label(&rich, 13.0, GREY, 300.0),
    button(&format!("{GLYPH}  Saving"), 110.0),
    md,
  ])
}

/// A driver with a renderer, or None (and a note) without an adapter.
fn driver(root: Widget, w: f32, h: f32) -> Option<GloomyDriver> {
  let mut d = GloomyDriver::new(root, w, h);
  if let Err(e) = d.init_renderer(true) {
    eprintln!("skipping: no adapter ({e})");
    return None;
  }
  // The tests choose; the environment does not.
  d.renderer_mut().unwrap().set_reduced_motion(false);
  Some(d)
}

/// Renders the driver's tree at `t` seconds on the animation clock.
fn at(d: &mut GloomyDriver, t: f64) -> image::RgbaImage {
  d.renderer_mut().unwrap().set_animation_time(t);
  d.render_to_image(None).expect("render")
}

/// Pixels that differ by more than a little between `a` and `b` in the
/// rectangle `r` (x, y, w, h).
fn changed(
  a: &image::RgbaImage,
  b: &image::RgbaImage,
  r: (u32, u32, u32, u32),
) -> usize {
  let mut n = 0;
  for y in r.1..r.1 + r.3 {
    for x in r.0..r.0 + r.2 {
      let (p, q) = (a.get_pixel(x, y), b.get_pixel(x, y));
      if (0..3).any(|i| p[i].abs_diff(q[i]) > 40) {
        n += 1;
      }
    }
  }
  n
}

/// Bright pixels in the rectangle `r`, with the box they span.
fn ink(
  img: &image::RgbaImage,
  r: (u32, u32, u32, u32),
) -> (usize, (u32, u32, u32, u32)) {
  let (mut n, mut x0, mut y0, mut x1, mut y1) = (0, u32::MAX, u32::MAX, 0, 0);
  for y in r.1..r.1 + r.3 {
    for x in r.0..r.0 + r.2 {
      let p = img.get_pixel(x, y);
      if p[0].max(p[1]).max(p[2]) > 90 {
        n += 1;
        x0 = x0.min(x);
        y0 = y0.min(y);
        x1 = x1.max(x + 1);
        y1 = y1.max(y + 1);
      }
    }
  }
  (n, (x0, y0, x1, y1))
}

/// Compares `actual` with the golden `name`, writing it if missing.
fn check_image(name: &str, actual: &image::RgbaImage) {
  let dir = std::path::Path::new(SNAPSHOTS);
  let golden_path = dir.join(format!("{name}.png"));
  if !golden_path.exists() {
    std::fs::create_dir_all(dir).expect("snapshot dir");
    actual.save(&golden_path).expect("save golden");
    eprintln!("wrote new golden {}", golden_path.display());
    return;
  }
  let golden = image::open(&golden_path).expect("read golden").to_rgba8();
  let config = DiffConfig { threshold: 24, ..Default::default() };
  let report = compare_images(&golden, actual, &config, None);
  let size_ok = golden.dimensions() == actual.dimensions();
  if !size_ok || report.diff_ratio > 0.004 {
    let actual_path = dir.join(format!("{name}_actual.png"));
    actual.save(&actual_path).expect("save actual");
    panic!(
      "snapshot {name}: {} of {} pixels differ, size ok: {size_ok}; see {}",
      report.diff_pixels,
      report.total_pixels,
      actual_path.display()
    );
  }
}

#[test]
fn spinners_turn_with_the_clock_in_every_kind_of_text() {
  let _g = gpu();
  let Some(mut d) = driver(every_kind(), 340.0, 260.0) else { return };
  let early = at(&mut d, 0.35);
  let r = d.renderer_mut().unwrap();
  assert_eq!(r.spinners_drawn(), 5, "alone, label, rich, button, markdown");
  assert!(r.spinning());
  let late = at(&mut d, 0.7);
  check_image("spinner_early", &early);
  check_image("spinner_late", &late);
  // The same moment gives the same picture.
  let again = at(&mut d, 0.35);
  assert_eq!(changed(&early, &again, (0, 0, 340, 260)), 0);
  // The lone spinner (40 px at the top left) has turned: many of its
  // pixels changed.
  let lone = changed(&early, &late, (16, 16, 40, 40));
  assert!(lone > 60, "{lone} pixels of the lone spinner changed");
  // So have the small ones further down, and nothing else: the text
  // next to them stays where it was.
  let rest = changed(&early, &late, (0, 60, 340, 200));
  assert!(rest > 20, "{rest} pixels of the small spinners changed");
  let text = changed(&early, &late, (60, 60, 280, 200));
  assert_eq!(text, 0, "text changed between the two moments");
}

#[test]
fn a_tree_without_spinners_asks_for_no_frames() {
  let _g = gpu();
  let tree = column(vec![label("Nothing loads here.", 16.0, GREY, 300.0)]);
  let Some(mut d) = driver(tree, 340.0, 80.0) else { return };
  at(&mut d, 0.5);
  let r = d.renderer_mut().unwrap();
  assert_eq!(r.spinners_drawn(), 0);
  assert!(!r.spinning());
}

#[test]
fn a_spinner_scrolled_out_of_view_is_not_counted() {
  let _g = gpu();
  let mut tall = Widget::container();
  if let Widget::Container { height, .. } = &mut tall {
    *height = Some(200.0);
  }
  let mut list = Widget::container();
  if let Widget::Container {
    id,
    scrollable,
    height,
    width,
    children,
    layout,
    ..
  } = &mut list
  {
    *id = Some("list".into());
    *scrollable = true;
    *height = Some(60.0);
    *width = Some(200.0);
    *layout = Layout { direction: Direction::Column, ..Layout::default() };
    *children = vec![tall, Widget::spinner(24.0, BLUE)];
  }
  let Some(mut d) = driver(column(vec![list]), 240.0, 120.0) else {
    return;
  };
  at(&mut d, 0.5);
  assert_eq!(d.renderer_mut().unwrap().spinners_drawn(), 0);
  assert!(!d.renderer_mut().unwrap().spinning());
  d.interaction.scroll_offsets.insert("list".into(), Vec2::new(0.0, 190.0));
  at(&mut d, 0.5);
  assert_eq!(d.renderer_mut().unwrap().spinners_drawn(), 1);
  assert!(d.renderer_mut().unwrap().spinning());
}

#[test]
fn with_reduced_motion_spinners_stand_still_and_ask_for_no_frames() {
  let _g = gpu();
  let Some(mut d) = driver(every_kind(), 340.0, 260.0) else { return };
  d.renderer_mut().unwrap().set_reduced_motion(true);
  let a = at(&mut d, 0.35);
  let b = at(&mut d, 1.0);
  assert_eq!(changed(&a, &b, (0, 0, 340, 260)), 0);
  let r = d.renderer_mut().unwrap();
  assert_eq!(r.spinners_drawn(), 5);
  assert!(!r.spinning());
  // Still visible: three dots in the lone spinner.
  let (n, _) = ink(&a, (16, 16, 40, 40));
  assert!(n > 20, "{n} bright pixels");
  check_image("spinner_still", &a);
}

#[test]
fn a_lone_spinner_is_centred_in_its_box() {
  let _g = gpu();
  // A bright track: the whole ring is ink, so its box is the ring's.
  let tree = column(vec![Widget::spinner(48.0, WHITE)]);
  let Some(mut d) = driver(tree, 100.0, 100.0) else { return };
  d.renderer_mut()
    .unwrap()
    .set_spinner_style(SpinnerStyle { track: 1.0, ..SpinnerStyle::default() });
  let img = at(&mut d, 0.0);
  let (n, (x0, y0, x1, y1)) = ink(&img, (0, 0, 100, 100));
  assert!(n > 100);
  // The label's box is 48 px square at (16, 16): centre 40, 40.
  let cx = (x0 + x1) as f32 * 0.5;
  let cy = (y0 + y1) as f32 * 0.5;
  assert!((cx - 40.0).abs() <= 0.5 && (cy - 40.0).abs() <= 0.5, "{cx} {cy}");
  // As big as an icon's ring: about 20/24 of the em.
  let w = (x1 - x0) as f32;
  assert!(w > 36.0 && w < 44.0, "{w}");
  assert!((spinner::radius(48.0) * 2.0 - w).abs() < 2.5);
}
