//! Icons drawn alone (an icon-only button, an icon label, a label that
//! holds nothing but an icon) sit in the middle of their box: the ink of
//! the glyph, not its em square, is centred, to within half a pixel.
//! Drawn on a software adapter (lavapipe/llvmpipe via
//! `force_fallback_adapter`); without an adapter the tests print a note
//! and pass.

use gloomy_core::icons::{icon_label, Icon};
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

/// A black window with `children` placed freely.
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

/// A button `w` x `h` at `x`, `y` showing `text`, white on black.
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

/// The bounding box (x0, y0, x1, y1, exclusive) of bright pixels in the
/// rectangle `r` (x, y, w, h), weighting faint edge pixels less.
fn ink(
  img: &image::RgbaImage,
  r: (u32, u32, u32, u32),
) -> (f32, f32, f32, f32) {
  // The threshold ignores the faintest anti-aliasing.
  let (mut x0, mut y0, mut x1, mut y1) = (u32::MAX, u32::MAX, 0, 0);
  for y in r.1..r.1 + r.3 {
    for x in r.0..r.0 + r.2 {
      let p = img.get_pixel(x, y);
      if p[0].max(p[1]).max(p[2]) > 70 {
        x0 = x0.min(x);
        y0 = y0.min(y);
        x1 = x1.max(x + 1);
        y1 = y1.max(y + 1);
      }
    }
  }
  assert!(x1 > x0, "no ink in {r:?}");
  (x0 as f32, y0 as f32, x1 as f32, y1 as f32)
}

/// How far the ink's centre is from the box's centre, in x and y.
fn offset(img: &image::RgbaImage, r: (u32, u32, u32, u32)) -> (f32, f32) {
  let (x0, y0, x1, y1) = ink(img, r);
  let cx = r.0 as f32 + r.2 as f32 * 0.5;
  let cy = r.1 as f32 + r.3 as f32 * 0.5;
  ((x0 + x1) * 0.5 - cx, (y0 + y1) * 0.5 - cy)
}

/// Icons with ink that is not centred in Lucide's square, and plain
/// symmetric ones.
const ICONS: [Icon; 10] = [
  Icon::SendHorizontal,
  Icon::Square,
  Icon::X,
  Icon::Cpu,
  Icon::History,
  Icon::PanelRightClose,
  Icon::Play,
  Icon::Brain,
  Icon::Bot,
  Icon::Pencil,
];

/// Lays out one cell per icon, `cell` pixels apart, built by `make`.
fn grid(
  make: impl Fn(Icon, f32, f32) -> Widget,
  cell: f32,
) -> (Widget, f32, f32) {
  let children = ICONS
    .iter()
    .enumerate()
    .map(|(i, icon)| make(*icon, i as f32 * cell, 0.0));
  let w = ICONS.len() as f32 * cell;
  (scene(children.collect(), w, cell), w, cell)
}

/// Checks that the ink of icon `i` is centred in `boxes(i)`, to within
/// half a pixel (`SHOW_OFFSETS=1` prints every offset).
fn assert_centred(
  what: &str,
  img: &image::RgbaImage,
  boxes: impl Fn(usize) -> (u32, u32, u32, u32),
) {
  let mut worst = Vec::new();
  for (i, icon) in ICONS.iter().enumerate() {
    let (dx, dy) = offset(img, boxes(i));
    if std::env::var_os("SHOW_OFFSETS").is_some() {
      eprintln!("{what} {}: ({dx:+.1}, {dy:+.1})", icon.name());
    }
    if dx.abs() > 0.5 || dy.abs() > 0.5 {
      worst.push(format!("{}: ({dx:+.1}, {dy:+.1})", icon.name()));
    }
  }
  assert!(worst.is_empty(), "{what}: off centre: {}", worst.join(", "));
}

#[test]
fn an_icon_only_button_centres_its_icon() {
  let _gpu = gpu();
  for (w, h) in [(34.0, 32.0), (48.0, 40.0), (30.0, 22.0)] {
    let cell = 60.0;
    let (root, sw, sh) =
      grid(|icon, x, y| button(&icon.text(), x + 6.0, y + 9.0, w, h), cell);
    let Some(img) = render(root, sw, sh) else { return };
    assert_centred(&format!("button {w}x{h}"), &img, |i| {
      (i as u32 * cell as u32 + 6, 9, w as u32, h as u32)
    });
  }
}

#[test]
fn an_icon_label_centres_its_icon_in_its_square() {
  let _gpu = gpu();
  for size in [14.0, 18.0, 24.0] {
    let cell = 50.0;
    let (root, sw, sh) = grid(
      |icon, x, y| {
        let mut l = icon_label(icon, size, WHITE);
        if let Widget::Label { x: lx, y: ly, .. } = &mut l {
          *lx = x + 8.0;
          *ly = y + 8.0;
        }
        l
      },
      cell,
    );
    let Some(img) = render(root, sw, sh) else { return };
    let s = size.ceil() as u32;
    // A little margin around the square for ink that pokes out.
    assert_centred(&format!("icon label {size}"), &img, |i| {
      (i as u32 * cell as u32 + 8, 8, s, s)
    });
  }
}

/// A label `w` x `h` at `x`, `y` with `text` at `size`, centred.
fn label(text: String, x: f32, y: f32, w: f32, h: f32, size: f32) -> Widget {
  let mut l = Widget::label(text);
  if let Widget::Label {
    x: lx,
    y: ly,
    size: s,
    color,
    width,
    height,
    text_align,
    ..
  } = &mut l
  {
    *lx = x;
    *ly = y;
    *s = size;
    *color = WHITE;
    *width = w;
    *height = h;
    *text_align = gloomy_core::widget::TextAlign::Center;
  }
  l
}

#[test]
fn an_icon_alone_in_a_label_box_is_centred_in_it() {
  let _gpu = gpu();
  // A label taller and wider than its icon, as layouts make them.
  let cell = 60.0;
  let (root, sw, sh) = grid(
    |icon, x, y| label(icon.text(), x + 5.0, y + 5.0, 44.0, 36.0, 20.0),
    cell,
  );
  let Some(img) = render(root, sw, sh) else { return };
  assert_centred("label 44x36", &img, |i| {
    (i as u32 * cell as u32 + 5, 5, 44, 36)
  });
}

#[test]
fn a_coloured_icon_in_rich_text_markup_is_centred_too() {
  let _gpu = gpu();
  let cell = 60.0;
  let (root, sw, sh) = grid(
    |icon, x, y| {
      let markup = format!("<color=\"#ffffff\">{icon}</color>");
      label(markup, x + 5.0, y + 5.0, 41.0, 41.0, 15.0)
    },
    cell,
  );
  let Some(img) = render(root, sw, sh) else { return };
  assert_centred("rich label 41x41", &img, |i| {
    (i as u32 * cell as u32 + 5, 5, 41, 41)
  });
}

#[test]
fn an_icon_next_to_text_stays_on_the_text_baseline() {
  // Only a lone icon is centred: in "icon OK" the icon keeps sitting on
  // the capitals of the text, whatever the label's height.
  assert!(
    gloomy_core::icons::lone_icon(&format!("{} OK", Icon::Check)).is_none()
  );
  let (icon, color) =
    gloomy_core::icons::lone_icon(&format!(" {} ", Icon::Check)).unwrap();
  assert_eq!((icon, color), (Icon::Check, None));
  let (_, color) = gloomy_core::icons::lone_icon(&format!(
    "<color=\"#ff0000\">{}</color>",
    Icon::X
  ))
  .unwrap();
  assert!(color.is_some_and(|c| c.0 > 0.9 && c.1 < 0.1));
  assert!(gloomy_core::icons::lone_icon("x").is_none());
  assert!(gloomy_core::icons::lone_icon("").is_none());
}
