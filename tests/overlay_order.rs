//! Drawing order of floating UI: what lies on top covers what lies
//! underneath, text included.
//!
//! The scenes are drawn on a software adapter (lavapipe/llvmpipe via
//! `force_fallback_adapter`). Text that must stay hidden is pure red,
//! a color nothing else in the scenes uses, and the tests count red
//! pixels inside the rectangle that should cover it. Without an adapter
//! the tests print a note and pass.

use gloomy_core::layout::{Align, Direction, Layout};
use gloomy_core::overlay::{self, ModalStyle, ToastKind, ToastQueue};
use gloomy_core::style::BoxStyle;
use gloomy_core::theme::Theme;
use gloomy_core::{Vec2, VirtualListStyle, Widget, WidgetBounds};
use gloomy_driver::GloomyDriver;

const RED: gloomy_core::widget::Color = (1.0, 0.0, 0.0, 1.0);

/// Fill of the "jump to latest" pill: a green nothing else uses.
const PILL: gloomy_core::widget::Color = (0.05, 0.85, 0.05, 1.0);

/// One renderer at a time (see animation_icons.rs).
fn gpu() -> std::sync::MutexGuard<'static, ()> {
  static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
  LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

fn column(children: Vec<Widget>, padding: f32) -> Widget {
  let mut root = Widget::container();
  if let Widget::Container { children: c, layout, padding: p, style, .. } =
    &mut root
  {
    *layout = Layout {
      direction: Direction::Column,
      spacing: 4.0,
      align_items: Align::Stretch,
      ..Layout::default()
    };
    *p = padding;
    *style = BoxStyle::fill(Theme::dark().colors.background);
    *c = children;
  }
  root
}

/// A line of dense red text.
fn red_line(size: f32) -> Widget {
  let mut l = Widget::label("MWMWMWMWMWMWMWMWMWMWMWMWMWMWMWMWMWMWMWMW");
  if let Widget::Label { color, size: s, .. } = &mut l {
    *color = RED;
    *s = size;
  }
  l
}

/// A list of red lines whose pill is green.
fn red_list(id: &str, lines: usize, stick: bool) -> Widget {
  let items = (0..lines).map(|_| red_line(18.0)).collect();
  let mut list = Widget::virtual_list(id, items);
  if let Widget::VirtualList { flex, style, stick_to_bottom, .. } = &mut list {
    *flex = 1.0;
    *stick_to_bottom = stick;
    let mut s = VirtualListStyle::from_theme(&Theme::dark());
    s.jump_background = PILL;
    s.jump_border = PILL;
    *style = s;
  }
  list
}

fn driver(root: Widget, w: f32, h: f32) -> Option<GloomyDriver> {
  let mut d = GloomyDriver::new(root, w, h);
  match d.init_renderer(true) {
    Ok(()) => Some(d),
    Err(e) => {
      eprintln!("skipping: no adapter ({e})");
      None
    }
  }
}

/// Saves `img` as `name`.png into the folder named by `OVERLAY_DUMP`,
/// for looking at a scene.
fn dump(img: &image::RgbaImage, name: &str) {
  if let Ok(dir) = std::env::var("OVERLAY_DUMP") {
    img.save(format!("{dir}/{name}.png")).unwrap();
  }
}

fn is_red(p: &image::Rgba<u8>) -> bool {
  p[0] > 150 && p[1] < 90 && p[2] < 90
}

fn is_pill(p: &image::Rgba<u8>) -> bool {
  p[0] < 90 && p[1] > 150 && p[2] < 90
}

/// Pixels inside `r` (logical, at scale 1) that match `pred`.
fn count(
  img: &image::RgbaImage,
  r: (f32, f32, f32, f32),
  pred: fn(&image::Rgba<u8>) -> bool,
) -> usize {
  let (x0, y0) = (r.0.max(0.0) as u32, r.1.max(0.0) as u32);
  let x1 = ((r.0 + r.2) as u32).min(img.width());
  let y1 = ((r.1 + r.3) as u32).min(img.height());
  let mut n = 0;
  for y in y0..y1 {
    for x in x0..x1 {
      if pred(img.get_pixel(x, y)) {
        n += 1;
      }
    }
  }
  n
}

fn whole(img: &image::RgbaImage) -> (f32, f32, f32, f32) {
  (0.0, 0.0, img.width() as f32, img.height() as f32)
}

/// The rectangle of the list's pill without its rounded ends and
/// anti-aliased edges.
fn pill_rect(d: &GloomyDriver, id: &str) -> (f32, f32, f32, f32) {
  let b = d.absolute_bounds(id).expect("list");
  let label = VirtualListStyle::default().jump_label;
  let local = WidgetBounds { x: 0.0, y: 0.0, ..b };
  let (p, s) = gloomy_core::virtual_list::jump_pill_rect(&local, &label);
  let (ix, iy) = (s.y * 0.5 + 2.0, 3.0);
  (b.x + p.x + ix, b.y + p.y + iy, s.x - 2.0 * ix, s.y - 2.0 * iy)
}

/// A dialog card full of red text.
fn red_dialog(size: Vec2) -> Widget {
  let body = column((0..9).map(|_| red_line(22.0)).collect(), 0.0);
  let mut style = ModalStyle::from_theme(&Theme::dark());
  style.width = size.x;
  overlay::modal_layer(body, size, &style)
}

/// Bounds of the first toast in a stacked overlay `[dialog, toasts]`,
/// inset by 3 px: its rounded corners leave what is behind visible.
fn toast_rect(layer: &Widget) -> (f32, f32, f32, f32) {
  let Widget::Container { children, .. } = layer else { panic!("stack") };
  let Widget::Container { children: toasts, .. } = &children[1] else {
    panic!("toast layer")
  };
  let b = toasts[0].bounds();
  (b.x + 3.0, b.y + 3.0, b.width - 6.0, b.height - 6.0)
}

#[test]
fn toast_covers_dialog_text() {
  let _gpu = gpu();
  let (w, h) = (480.0, 320.0);
  let size = Vec2::new(w, h);
  let Some(mut d) = driver(column(vec![], 0.0), w, h) else { return };
  let mut toasts = ToastQueue::new();
  toasts.push("Saved", ToastKind::Info, 5.0);
  toasts.tick(overlay::TOAST_ENTER);
  let toast_layer = toasts.layer(size, &Theme::dark()).unwrap();
  let mut layer =
    overlay::stack(vec![red_dialog(size), toast_layer], size).unwrap();
  let img = d.render_with_overlay(&mut layer).expect("render");
  let toast = toast_rect(&layer);
  dump(&img, "toast");

  // The dialog's red text runs where the toast is...
  let mut alone = red_dialog(size);
  let under = d.render_with_overlay(&mut alone).expect("render");
  assert!(count(&under, toast, is_red) > 200, "no dialog text under toast");
  // ...and the toast hides all of it.
  assert_eq!(count(&img, toast, is_red), 0, "dialog text shows in the toast");
  assert!(count(&img, whole(&img), is_red) > 1000, "dialog text is gone");
}

#[test]
fn pill_covers_list_text() {
  let _gpu = gpu();
  let Some(mut d) =
    driver(column(vec![red_list("log", 80, true)], 0.0), 600.0, 400.0)
  else {
    return;
  };
  let b = d.absolute_bounds("log").unwrap();
  assert!(d.scroll_at(Vec2::new(b.x + 50.0, b.y + 50.0), -600.0));
  assert!(d.list_state("log").unwrap().shows_jump());
  let img = d.render_to_image(None).expect("render");
  let pill = pill_rect(&d, "log");
  assert!(count(&img, pill, is_pill) > 100, "the pill is not drawn");
  dump(&img, "pill_text");
  assert_eq!(count(&img, pill, is_red), 0, "list text shows in the pill");
}

#[test]
fn list_without_stick_to_bottom_has_no_pill() {
  let _gpu = gpu();
  // A diff in a dialog: shown from the top, never following its end.
  let (w, h) = (600.0, 400.0);
  let size = Vec2::new(w, h);
  let Some(mut d) = driver(column(vec![], 0.0), w, h) else { return };
  let mut list = red_list("diff", 80, false);
  if let Widget::VirtualList { height, flex, .. } = &mut list {
    *height = Some(240.0);
    *flex = 0.0;
  }
  let mut layer =
    overlay::modal_layer(list, size, &ModalStyle::from_theme(&Theme::dark()));
  let img = d.render_with_overlay(&mut layer).expect("render");
  assert!(count(&img, whole(&img), is_red) > 1000, "the list is not drawn");
  assert_eq!(count(&img, whole(&img), is_pill), 0, "a pill is drawn");
}

#[test]
fn dialog_covers_pill_of_list_behind_it() {
  let _gpu = gpu();
  let (w, h) = (600.0, 400.0);
  let size = Vec2::new(w, h);
  let root = column(vec![red_list("log", 80, true)], 24.0);
  let Some(mut d) = driver(root, w, h) else { return };
  let b = d.absolute_bounds("log").unwrap();
  assert!(d.scroll_at(Vec2::new(b.x + 50.0, b.y + 50.0), -600.0));
  let pill = pill_rect(&d, "log");
  let img = d.render_to_image(None).expect("render");
  assert!(count(&img, pill, is_pill) > 100, "the pill is not drawn");
  // A dialog over the whole window, with a clear scrim so only the card
  // can hide the pill.
  let mut style = ModalStyle::from_theme(&Theme::dark());
  style.scrim = (0.0, 0.0, 0.0, 0.0);
  style.width = w;
  let body = column((0..24).map(|_| Widget::label("dialog")).collect(), 0.0);
  let mut layer = overlay::modal_layer(body, size, &style);
  let img = d.render_with_overlay(&mut layer).expect("render");
  dump(&img, "dialog_pill");
  assert_eq!(count(&img, pill, is_pill), 0, "the pill shows over the dialog");
  assert_eq!(count(&img, pill, is_red), 0, "list text shows over the dialog");
}

#[test]
fn frames_start_empty() {
  let _gpu = gpu();
  // Shapes of one frame must not be drawn (or uploaded) again in the
  // next.
  let Some(mut d) = driver(column(vec![red_line(18.0)], 10.0), 200.0, 100.0)
  else {
    return;
  };
  let first = d.render_to_image(None).expect("render");
  let second = d.render_to_image(None).expect("render");
  assert_eq!(first, second);
  let mut r =
    gloomy_core::HeadlessRenderer::new(gloomy_core::HeadlessConfig {
      width: 200,
      height: 100,
      force_fallback_adapter: true,
      scale_factor: 1.0,
    })
    .expect("adapter");
  let mut root = column(vec![red_line(18.0)], 10.0);
  r.render_to_image(&mut root, None, None).expect("render");
  let after_one = r.renderer_mut().primitives().get_counts();
  r.render_to_image(&mut root, None, None).expect("render");
  assert_eq!(r.renderer_mut().primitives().get_counts(), after_one);
  assert_eq!(after_one, (0, 0), "shapes left over after a frame");
}

#[test]
fn images_and_dropdowns_show_in_dialogs() {
  let _gpu = gpu();
  let (w, h) = (480.0, 320.0);
  let size = Vec2::new(w, h);
  let Some(mut d) = driver(column(vec![], 0.0), w, h) else { return };
  let png = std::path::Path::new(env!("CARGO_TARGET_TMPDIR"))
    .join("overlay_order_red.png");
  image::RgbaImage::from_pixel(8, 8, image::Rgba([255, 0, 0, 255]))
    .save(&png)
    .expect("png");
  let dialog = |expanded: bool| {
    let src = format!(
      r#"Container(
        layout: (direction: Column, spacing: 8.0),
        children: [
          Image(path: "{}", width: 120.0, height: 60.0),
          Dropdown(id: "pick", options: ["Alpha", "Beta", "Gamma"],
                   expanded: {expanded}, width: Some(200.0),
                   height: Some(30.0)),
          Spacer(size: 110.0),
        ],
      )"#,
      png.display()
    );
    let body = gloomy_core::parse_ui(&src).expect("ron");
    overlay::modal_layer(body, size, &ModalStyle::from_theme(&Theme::dark()))
  };
  let closed = d.render_with_overlay(&mut dialog(false)).expect("render");
  let open = d.render_with_overlay(&mut dialog(true)).expect("render");
  dump(&open, "dialog_image_dropdown");
  // The image, about 120 by 60 red pixels.
  assert!(count(&closed, whole(&closed), is_red) > 6000, "no image");
  // The open dropdown's list changes the dialog below the dropdown.
  let changed =
    closed.pixels().zip(open.pixels()).filter(|(a, b)| a != b).count();
  assert!(changed > 1000, "the dropdown list is not drawn ({changed})");
}
