//! Clipboard access for editing widgets.
//!
//! Widgets talk to a [`Clipboard`] trait object so tests and headless runs
//! can use [`MemoryClipboard`]. With the `clipboard` cargo feature,
//! [`SystemClipboard`] uses the operating system clipboard through the
//! `arboard` crate (X11 and Wayland on Linux, plus Windows and macOS).
//!
//! Besides text, a clipboard can hold a picture (a screenshot, an image
//! copied in a browser) or files (copied in a file manager): an
//! application that takes those on paste asks with
//! [`Clipboard::get_image`] and [`Clipboard::get_files`].

use std::path::PathBuf;

/// A picture on the clipboard, as RGBA pixels (4 bytes a pixel, rows top
/// to bottom).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClipboardImage {
  pub width: usize,
  pub height: usize,
  pub rgba: Vec<u8>,
}

/// Something that can store and return text.
pub trait Clipboard {
  /// Returns the current clipboard text, if any.
  fn get_text(&mut self) -> Option<String>;
  /// Replaces the clipboard contents with `text`.
  fn set_text(&mut self, text: &str);
  /// The picture on the clipboard, if it holds one.
  fn get_image(&mut self) -> Option<ClipboardImage> {
    None
  }
  /// The files on the clipboard (copied in a file manager), if any.
  fn get_files(&mut self) -> Vec<PathBuf> {
    Vec::new()
  }
}

/// A clipboard that lives in memory only. Useful for tests, headless
/// rendering and as a fallback when the system clipboard is unavailable.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct MemoryClipboard {
  /// The stored text.
  pub text: Option<String>,
  /// A picture, for tests of pasting images.
  pub image: Option<ClipboardImage>,
  /// Files, for tests of pasting files.
  pub files: Vec<PathBuf>,
}

impl MemoryClipboard {
  /// Creates an empty clipboard.
  pub fn new() -> Self {
    Self::default()
  }
}

impl Clipboard for MemoryClipboard {
  fn get_text(&mut self) -> Option<String> {
    self.text.clone()
  }

  fn set_text(&mut self, text: &str) {
    self.text = Some(text.to_string());
  }

  fn get_image(&mut self) -> Option<ClipboardImage> {
    self.image.clone()
  }

  fn get_files(&mut self) -> Vec<PathBuf> {
    self.files.clone()
  }
}

/// A clipboard that ignores writes and never has text.
#[derive(Debug, Clone, Copy, Default)]
pub struct NoClipboard;

impl Clipboard for NoClipboard {
  fn get_text(&mut self) -> Option<String> {
    None
  }

  fn set_text(&mut self, _text: &str) {}
}

/// The operating system clipboard.
///
/// Falls back to an in-memory clipboard when the system one cannot be
/// opened (for example with no display server), so copy and paste still
/// work inside the application.
#[cfg(feature = "clipboard")]
pub struct SystemClipboard {
  inner: Option<arboard::Clipboard>,
  fallback: MemoryClipboard,
}

#[cfg(feature = "clipboard")]
impl SystemClipboard {
  /// Opens the system clipboard.
  pub fn new() -> Self {
    let inner = match arboard::Clipboard::new() {
      Ok(c) => Some(c),
      Err(e) => {
        log::warn!("system clipboard unavailable, using memory: {e}");
        None
      }
    };
    Self { inner, fallback: MemoryClipboard::new() }
  }

  /// Whether the system clipboard was opened.
  pub fn is_system(&self) -> bool {
    self.inner.is_some()
  }
}

#[cfg(feature = "clipboard")]
impl Default for SystemClipboard {
  fn default() -> Self {
    Self::new()
  }
}

#[cfg(feature = "clipboard")]
impl Clipboard for SystemClipboard {
  fn get_text(&mut self) -> Option<String> {
    match self.inner.as_mut() {
      Some(c) => c.get_text().ok(),
      None => self.fallback.get_text(),
    }
  }

  fn set_text(&mut self, text: &str) {
    match self.inner.as_mut() {
      Some(c) => {
        if let Err(e) = c.set_text(text.to_string()) {
          log::warn!("clipboard write failed: {e}");
        }
      }
      None => self.fallback.set_text(text),
    }
  }

  fn get_image(&mut self) -> Option<ClipboardImage> {
    let img = self.inner.as_mut()?.get_image().ok()?;
    Some(ClipboardImage {
      width: img.width,
      height: img.height,
      rgba: img.bytes.into_owned(),
    })
  }

  fn get_files(&mut self) -> Vec<PathBuf> {
    match self.inner.as_mut() {
      Some(c) => c.get().file_list().unwrap_or_default(),
      None => Vec::new(),
    }
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn memory_clipboard_round_trips() {
    let mut c = MemoryClipboard::new();
    assert_eq!(c.get_text(), None);
    c.set_text("hi");
    assert_eq!(c.get_text().as_deref(), Some("hi"));
    let mut n = NoClipboard;
    n.set_text("x");
    assert_eq!(n.get_text(), None);
    assert_eq!(n.get_image(), None);
    assert!(n.get_files().is_empty());
  }

  #[test]
  fn memory_clipboard_holds_pictures_and_files() {
    let mut c = MemoryClipboard {
      image: Some(ClipboardImage {
        width: 1,
        height: 1,
        rgba: vec![1, 2, 3, 255],
      }),
      files: vec![PathBuf::from("/tmp/a.png")],
      ..MemoryClipboard::default()
    };
    assert_eq!(c.get_image().unwrap().rgba, [1, 2, 3, 255]);
    assert_eq!(c.get_files(), [PathBuf::from("/tmp/a.png")]);
    assert_eq!(c.get_text(), None);
  }
}
