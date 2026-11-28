//! Keycaps (`<kbd>` in rich text and Markdown) and rich text in
//! buttons, drawn on a software adapter (lavapipe/llvmpipe via
//! `force_fallback_adapter`). Without an adapter the tests print a note
//! and pass.

use gloomy_core::fonts::{self, FontFace};
use gloomy_core::kbd::{self, Keycap};
use gloomy_core::layout::{Direction, Layout};
use gloomy_core::style::{BoxStyle, ButtonStyle};
use gloomy_core::widget::Color;
use gloomy_core::Widget;
use gloomy_driver::GloomyDriver;

const WHITE: Color = (1.0, 1.0, 1.0, 1.0);
const BLACK: Color = (0.0, 0.0, 0.0, 1.0);

/// One renderer at a time (see animation_icons.rs).
fn gpu() -> std::sync::MutexGuard<'static, ()> {
  static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
  LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

fn scene(children: Vec<Widget>, w: f32, h: f32) -> Widget {
  let mut root = Widget::container();
  if let Widget::Container {
    layout, children: c, style, width, height, ..
  } = &mut root
  {
    *layout = Layout { direction: Direction::None, ..Layout::default() };
    *style = BoxStyle::fill(BLACK);
    *c = children;
    *width = Some(w);
    *height = Some(h);
  }
  root
}

fn render(root: Widget, w: f32, h: f32) -> Option<image::RgbaImage> {
  let mut d = GloomyDriver::new(root, w, h);
  if let Err(e) = d.init_renderer(true) {
    eprintln!("skipping: no adapter ({e})");
    return None;
  }
  Some(d.render_to_image(None).expect("render"))
}

fn lit(img: &image::RgbaImage, x: u32, y: u32, min: u8) -> bool {
  let p = img.get_pixel(x, y);
  p[0].max(p[1]).max(p[2]) > min
}

/// The longest vertical run of lit pixels in column `x`.
fn run_in_column(img: &image::RgbaImage, x: u32) -> u32 {
  let (mut run, mut best) = (0, 0);
  for y in 0..img.height() {
    if lit(img, x, y, 90) {
      run += 1;
      best = best.max(run);
    } else {
      run = 0;
    }
  }
  best
}

/// Whether a box side (a vertical line at least `len` long) is drawn
/// within a pixel and a half of `x`.
fn side_near(img: &image::RgbaImage, x: f32, len: u32) -> bool {
  let from = (x - 1.5).floor().max(0.0) as u32;
  let to = ((x + 1.5).ceil() as u32).min(img.width() - 1);
  (from..=to).any(|c| run_in_column(img, c) >= len)
}

/// Whether column `x` holds no ink at all.
fn empty_column(img: &image::RgbaImage, x: u32) -> bool {
  (0..img.height()).all(|y| !lit(img, x, y, 40))
}

#[test]
fn a_kbd_tag_in_a_label_draws_a_box_around_the_key() {
  let _gpu = gpu();
  let size = 20.0;
  let mut l = Widget::label("Press <kbd>Y</kbd> now");
  if let Widget::Label { x, y, size: s, color, width, height, .. } = &mut l {
    *x = 10.0;
    *y = 10.0;
    *s = size;
    *color = WHITE;
    *width = 300.0;
    *height = 30.0;
  }
  let Some(img) = render(scene(vec![l], 320.0, 50.0), 320.0, 50.0) else {
    return;
  };
  let cap = Keycap::new("Y", FontFace::Sans, size);
  let pen = 10.0 + fonts::measure(FontFace::Sans, size, "Press ");
  let left = pen + cap.box_x;
  let right = left + cap.box_width;
  // The box's straight sides are as tall as the box less its corners.
  let len = (cap.box_height - 2.0 * kbd::radius(size)).floor() as u32;
  assert!(side_near(&img, left, len), "the left side at {left}");
  assert!(side_near(&img, right - 1.0, len), "the right side at {right}");
  // Clear of the words around it, with the key's name inside.
  assert!(empty_column(&img, (left - 2.0) as u32), "a gap before the box");
  assert!(empty_column(&img, (right + 1.0) as u32), "a gap after the box");
  let inside = (left as u32 + 3..right as u32 - 2)
    .flat_map(|x| (12..38).map(move |y| (x, y)))
    .filter(|&(x, y)| lit(&img, x, y, 140))
    .count();
  assert!(inside > 10, "the Y is drawn in the box: {inside}");
}

#[test]
fn a_kbd_tag_in_markdown_draws_a_box_and_takes_room() {
  let _gpu = gpu();
  let md = |source: &str| {
    let mut m = Widget::markdown(source);
    if let Widget::Markdown { style, width, .. } = &mut m {
      style.font_size = 20.0;
      style.text = WHITE;
      *width = Some(380.0);
    }
    let mut holder = Widget::container();
    if let Widget::Container { children, padding, width, .. } = &mut holder {
      *children = vec![m];
      *padding = 10.0;
      *width = Some(400.0);
    }
    holder
  };
  let wrap = |w: Widget| {
    let mut root = Widget::container();
    if let Widget::Container { children, style, width, height, .. } = &mut root
    {
      *children = vec![w];
      *style = BoxStyle::fill(BLACK);
      *width = Some(400.0);
      *height = Some(60.0);
    }
    root
  };
  let Some(img) =
    render(wrap(md("Press <kbd>Esc</kbd> to stop")), 400.0, 60.0)
  else {
    return;
  };
  // The paragraph starts at the holder's padding.
  let cap = Keycap::new("Esc", FontFace::Sans, 20.0);
  let left = 10.0 + fonts::measure(FontFace::Sans, 20.0, "Press ") + cap.box_x;
  let right = left + cap.box_width;
  let len = (cap.box_height - 2.0 * kbd::radius(20.0)).floor() as u32;
  assert!(side_near(&img, left, len), "the left side at {left}");
  assert!(side_near(&img, right - 1.0, len), "the right side at {right}");
  // The text after the keycap starts after its box, not inside it.
  assert!(empty_column(&img, (right + 1.0) as u32), "a gap after the box");
}

#[test]
fn a_kbd_label_is_measured_to_its_box() {
  let l = kbd::label("Ctrl+T", 14.0, WHITE);
  let Widget::Label { width, text, .. } = &l else { panic!() };
  let cap = Keycap::new("Ctrl+T", FontFace::Sans, 14.0);
  assert_eq!(*width, cap.advance.ceil());
  assert_eq!(text, "<kbd>Ctrl+T</kbd>");
  let rich = gloomy_core::rich_text::RichText::parse(
    &format!("Yes {}", kbd::markup("Y")),
    Default::default(),
  );
  assert!(rich.spans[1].style.kbd);
  let w = rich.width(14.0);
  let expect = fonts::measure(FontFace::Sans, 14.0, "Yes ")
    + Keycap::new("Y", FontFace::Sans, 14.0).advance;
  assert!((w - expect).abs() < 0.01, "{w} vs {expect}");
}

fn button(text: &str, x: f32, y: f32, w: f32, h: f32) -> Widget {
  let fill = BoxStyle::fill(BLACK);
  let mut b = Widget::Button {
    text: text.to_string(),
    action: "b".into(),
    bounds: Default::default(),
    style: ButtonStyle {
      idle: fill.clone(),
      hover: fill.clone(),
      active: fill.clone(),
      disabled: fill,
      text_color: WHITE,
    },
    width: Some(w),
    height: Some(h),
    disabled: false,
    layout: Layout::default(),
    flex: 0.0,
    grid_col: None,
    grid_row: None,
    col_span: 1,
    row_span: 1,
    font: None,
  };
  gloomy_core::layout_engine::set_bounds(&mut b, x, y, w, h);
  b
}

fn ink(img: &image::RgbaImage, r: (u32, u32, u32, u32)) -> (f32, f32) {
  let (mut x0, mut y0, mut x1, mut y1) = (u32::MAX, u32::MAX, 0, 0);
  for y in r.1..r.1 + r.3 {
    for x in r.0..r.0 + r.2 {
      if lit(img, x, y, 70) {
        x0 = x0.min(x);
        y0 = y0.min(y);
        x1 = x1.max(x + 1);
        y1 = y1.max(y + 1);
      }
    }
  }
  assert!(x1 > x0, "no ink");
  let cx = (x0 + x1) as f32 * 0.5 - (r.0 as f32 + r.2 as f32 * 0.5);
  let cy = (y0 + y1) as f32 * 0.5 - (r.1 as f32 + r.3 as f32 * 0.5);
  (cx, cy)
}

#[test]
fn rich_text_in_a_button_is_centred_by_its_real_width_and_size() {
  let _gpu = gpu();
  // Wide bold letters: an estimate of the width puts them off centre.
  let wide = button("<b>WWWW</b>", 10.0, 10.0, 200.0, 40.0);
  // Small text set with <size>: centred for its size, not for 16 px.
  let small = button("<size=11>HHHH HHHH</size>", 10.0, 60.0, 200.0, 40.0);
  let Some(img) = render(scene(vec![wide, small], 220.0, 110.0), 220.0, 110.0)
  else {
    return;
  };
  let (dx, _) = ink(&img, (10, 10, 200, 40));
  assert!(dx.abs() <= 1.0, "bold text off centre by {dx}");
  let (dx, dy) = ink(&img, (10, 60, 200, 40));
  assert!(dx.abs() <= 1.0 && dy.abs() <= 1.0, "small text off by {dx},{dy}");
}
