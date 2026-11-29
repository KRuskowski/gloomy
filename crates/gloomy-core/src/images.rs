//! Pictures from memory for the [`Image`](crate::widget::Widget::Image)
//! widget.
//!
//! An `Image` widget names its picture with `path`. Usually that is a
//! file; a program that has the picture in memory (a thumbnail it made,
//! an image that arrived over the network, a paste from the clipboard)
//! puts it here under a key instead and gives the widget that key as its
//! `path`:
//!
//! ```
//! use gloomy_core::images;
//!
//! let pixels = image::RgbaImage::from_pixel(2, 2, image::Rgba([255, 0, 0, 255]));
//! images::insert("chat:photo-1", pixels);
//! assert_eq!(images::size("chat:photo-1"), Some((2, 2)));
//! // ... Widget::Image { path: "chat:photo-1".into(), .. } shows it.
//! images::remove("chat:photo-1");
//! ```
//!
//! Every renderer (the window's, a headless one) uploads a picture to the
//! GPU the first time a widget shows it and keeps the texture. A key
//! names one picture: [`insert`] under a key already in use replaces the
//! picture, and renderers upload it again; [`remove`] frees it.
//!
//! The pictures are kept for the whole process (in a global table), so
//! that the code that builds widget trees needs no access to the
//! renderer.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

/// The pictures, and the version of each key, which goes up when its
/// picture is replaced or removed.
#[derive(Default)]
struct Store {
  pictures: HashMap<String, Arc<image::RgbaImage>>,
  versions: HashMap<String, u64>,
}

fn store() -> &'static Mutex<Store> {
  static STORE: OnceLock<Mutex<Store>> = OnceLock::new();
  STORE.get_or_init(Default::default)
}

fn locked() -> std::sync::MutexGuard<'static, Store> {
  store().lock().unwrap_or_else(|e| e.into_inner())
}

/// Puts `pixels` under `key`, replacing the picture there, if any.
pub fn insert(key: &str, pixels: image::RgbaImage) {
  let mut s = locked();
  s.pictures.insert(key.to_string(), Arc::new(pixels));
  *s.versions.entry(key.to_string()).or_insert(0) += 1;
}

/// Decodes an encoded picture (PNG, JPEG, WebP, GIF, anything the
/// `image` crate reads with the formats enabled) and puts it under
/// `key`. Returns its size.
pub fn insert_encoded(key: &str, bytes: &[u8]) -> anyhow::Result<(u32, u32)> {
  let pixels = image::load_from_memory(bytes)?.to_rgba8();
  let size = pixels.dimensions();
  insert(key, pixels);
  Ok(size)
}

/// Removes the picture under `key`; widgets naming it show nothing.
pub fn remove(key: &str) {
  let mut s = locked();
  if s.pictures.remove(key).is_some() {
    *s.versions.entry(key.to_string()).or_insert(0) += 1;
  }
}

/// Whether a picture is kept under `key`.
pub fn contains(key: &str) -> bool {
  locked().pictures.contains_key(key)
}

/// The size of the picture under `key`, in pixels.
pub fn size(key: &str) -> Option<(u32, u32)> {
  locked().pictures.get(key).map(|p| p.dimensions())
}

/// The picture under `key` and its version, for a renderer to upload.
pub(crate) fn get(key: &str) -> Option<(Arc<image::RgbaImage>, u64)> {
  let s = locked();
  let pixels = s.pictures.get(key)?.clone();
  Some((pixels, s.versions.get(key).copied().unwrap_or(0)))
}

/// The version of `key`: 0 for a key never used.
pub(crate) fn version(key: &str) -> u64 {
  locked().versions.get(key).copied().unwrap_or(0)
}

/// A picture's size scaled to fit a `max_w` x `max_h` box, keeping its
/// shape; never larger than the picture itself.
pub fn fit(size: (u32, u32), max_w: f32, max_h: f32) -> (f32, f32) {
  let (w, h) = (size.0.max(1) as f32, size.1.max(1) as f32);
  let scale = (max_w / w).min(max_h / h).min(1.0);
  ((w * scale).max(1.0), (h * scale).max(1.0))
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn pictures_come_and_go_and_count_their_versions() {
    let key = "test:pictures_come_and_go";
    assert_eq!(version(key), 0);
    assert!(!contains(key));
    insert(key, image::RgbaImage::new(3, 2));
    assert_eq!(size(key), Some((3, 2)));
    assert_eq!(version(key), 1);
    insert(key, image::RgbaImage::new(5, 5));
    assert_eq!(get(key).unwrap().1, 2, "replaced: a new version");
    remove(key);
    assert!(!contains(key));
    assert_eq!(version(key), 3);
    remove(key);
    assert_eq!(version(key), 3, "removing nothing changes nothing");
  }

  #[test]
  fn encoded_pictures_are_decoded() {
    let mut png = std::io::Cursor::new(Vec::new());
    image::DynamicImage::ImageRgb8(image::RgbImage::new(7, 4))
      .write_to(&mut png, image::ImageFormat::Png)
      .unwrap();
    let key = "test:encoded";
    assert_eq!(insert_encoded(key, &png.into_inner()).unwrap(), (7, 4));
    assert!(insert_encoded("test:broken", b"not a picture").is_err());
    assert!(!contains("test:broken"));
    remove(key);
  }

  #[test]
  fn fitting_keeps_the_shape() {
    assert_eq!(fit((400, 200), 100.0, 100.0), (100.0, 50.0));
    assert_eq!(fit((100, 400), 100.0, 100.0), (25.0, 100.0));
    assert_eq!(fit((40, 20), 100.0, 100.0), (40.0, 20.0));
  }
}
