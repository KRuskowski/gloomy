//! Pictures from memory (`gloomy_core::images`) in an `Image` widget:
//! drawn, replaced and removed. Drawn on a software adapter
//! (lavapipe/llvmpipe via `force_fallback_adapter`); without an adapter
//! the tests print a note and pass.

use gloomy_core::images;
use gloomy_core::layout::{Direction, Layout};
use gloomy_core::style::BoxStyle;
use gloomy_core::widget::WidgetBounds;
use gloomy_core::Widget;
use gloomy_driver::GloomyDriver;

/// One renderer at a time (see animation_icons.rs).
fn gpu() -> std::sync::MutexGuard<'static, ()> {
  static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
  LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

/// A black 64 x 64 window with an image `key` at 16, 16, 32 x 32.
fn scene(key: &str) -> Widget {
  let image = Widget::Image {
    id: Some("img".into()),
    path: key.into(),
    bounds: WidgetBounds::default(),
    width: 32.0,
    height: 32.0,
    flex: 0.0,
    grid_col: None,
    grid_row: None,
    col_span: 1,
    row_span: 1,
  };
  let mut holder = Widget::container();
  if let Widget::Container {
    layout,
    children,
    style,
    width,
    height,
    padding,
    ..
  } = &mut holder
  {
    *layout = Layout { direction: Direction::Column, ..Layout::default() };
    *style = BoxStyle::fill((0.0, 0.0, 0.0, 1.0));
    *children = vec![image];
    *width = Some(64.0);
    *height = Some(64.0);
    *padding = 16.0;
  }
  holder
}

fn solid(r: u8, g: u8, b: u8) -> image::RgbaImage {
  image::RgbaImage::from_pixel(8, 8, image::Rgba([r, g, b, 255]))
}

#[test]
fn a_picture_from_memory_is_drawn_replaced_and_removed() {
  let _gpu = gpu();
  let key = "test:memory-picture";
  images::insert(key, solid(255, 0, 0));
  let mut d = GloomyDriver::new(scene(key), 64.0, 64.0);
  if let Err(e) = d.init_renderer(true) {
    eprintln!("skipping: no adapter ({e})");
    images::remove(key);
    return;
  }
  let at = |img: &image::RgbaImage, x, y| img.get_pixel(x, y).0;
  let first = d.render_to_image(None).expect("render");
  let centre = at(&first, 32, 32);
  assert!(centre[0] > 200 && centre[1] < 60, "red: {centre:?}");
  assert!(at(&first, 4, 4)[0] < 30, "outside the image stays black");

  // The same key with a new picture: drawn anew.
  images::insert(key, solid(0, 0, 255));
  let second = d.render_to_image(None).expect("render");
  let centre = at(&second, 32, 32);
  assert!(centre[2] > 200 && centre[0] < 60, "blue: {centre:?}");

  // Removed: nothing is drawn.
  images::remove(key);
  let third = d.render_to_image(None).expect("render");
  let centre = at(&third, 32, 32);
  assert!(centre[0] < 30 && centre[2] < 30, "gone: {centre:?}");
}
