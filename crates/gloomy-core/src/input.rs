//! Toolkit-neutral keyboard input and application shortcuts.
//!
//! winit's `KeyEvent` cannot be constructed outside winit, which makes it
//! unusable in tests. Gloomy's editing widgets therefore take
//! [`InputEvent`]s: plain values that tests and the headless driver build
//! directly and that windowed apps get from [`InputEvent::from_winit`].
//!
//! [`Shortcuts`] maps key chords such as `ctrl+k` or `shift+tab` to action
//! names, so an app can route global keys before handing the rest to the
//! focused widget.

use serde::{Deserialize, Serialize};
use std::fmt;
use winit::event::{ElementState, KeyEvent};
use winit::keyboard::{Key as WinitKey, ModifiersState, NamedKey};

/// Modifier keys held during an event.
#[derive(
  Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize,
)]
pub struct Modifiers {
  pub shift: bool,
  pub ctrl: bool,
  pub alt: bool,
  /// The Super / Windows / Command key.
  pub logo: bool,
}

impl Modifiers {
  /// No modifiers.
  pub const NONE: Modifiers =
    Modifiers { shift: false, ctrl: false, alt: false, logo: false };
  /// Shift only.
  pub const SHIFT: Modifiers =
    Modifiers { shift: true, ctrl: false, alt: false, logo: false };
  /// Ctrl only.
  pub const CTRL: Modifiers =
    Modifiers { shift: false, ctrl: true, alt: false, logo: false };
  /// Ctrl and Shift.
  pub const CTRL_SHIFT: Modifiers =
    Modifiers { shift: true, ctrl: true, alt: false, logo: false };
  /// Alt only.
  pub const ALT: Modifiers =
    Modifiers { shift: false, ctrl: false, alt: true, logo: false };

  /// The platform's shortcut modifier alone: Command on macOS, Ctrl
  /// elsewhere.
  pub const COMMAND: Modifiers = if cfg!(target_os = "macos") {
    Modifiers { shift: false, ctrl: false, alt: false, logo: true }
  } else {
    Modifiers::CTRL
  };

  /// The platform's shortcut modifier: Command on macOS, Ctrl elsewhere.
  pub fn command(&self) -> bool {
    if cfg!(target_os = "macos") {
      self.logo
    } else {
      self.ctrl
    }
  }

  /// Converts winit's modifier state.
  pub fn from_winit(state: ModifiersState) -> Self {
    Self {
      shift: state.shift_key(),
      ctrl: state.control_key(),
      alt: state.alt_key(),
      logo: state.super_key(),
    }
  }
}

/// A key, independent of the windowing toolkit.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Key {
  /// A printable key, as the lowercase character(s) it produces.
  Character(String),
  Space,
  Enter,
  Tab,
  Escape,
  Backspace,
  Delete,
  Insert,
  Left,
  Right,
  Up,
  Down,
  Home,
  End,
  PageUp,
  PageDown,
  /// Function key F1..F24.
  F(u8),
  /// Anything else (modifier keys, media keys, ...).
  Other,
}

impl Key {
  /// Shorthand for a character key.
  pub fn char(c: char) -> Self {
    Key::Character(c.to_lowercase().collect())
  }

  /// Converts a winit logical key.
  pub fn from_winit(key: &WinitKey) -> Self {
    match key {
      WinitKey::Character(s) => Key::Character(s.to_lowercase()),
      WinitKey::Named(named) => match named {
        NamedKey::Space => Key::Space,
        NamedKey::Enter => Key::Enter,
        NamedKey::Tab => Key::Tab,
        NamedKey::Escape => Key::Escape,
        NamedKey::Backspace => Key::Backspace,
        NamedKey::Delete => Key::Delete,
        NamedKey::Insert => Key::Insert,
        NamedKey::ArrowLeft => Key::Left,
        NamedKey::ArrowRight => Key::Right,
        NamedKey::ArrowUp => Key::Up,
        NamedKey::ArrowDown => Key::Down,
        NamedKey::Home => Key::Home,
        NamedKey::End => Key::End,
        NamedKey::PageUp => Key::PageUp,
        NamedKey::PageDown => Key::PageDown,
        NamedKey::F1 => Key::F(1),
        NamedKey::F2 => Key::F(2),
        NamedKey::F3 => Key::F(3),
        NamedKey::F4 => Key::F(4),
        NamedKey::F5 => Key::F(5),
        NamedKey::F6 => Key::F(6),
        NamedKey::F7 => Key::F(7),
        NamedKey::F8 => Key::F(8),
        NamedKey::F9 => Key::F(9),
        NamedKey::F10 => Key::F(10),
        NamedKey::F11 => Key::F(11),
        NamedKey::F12 => Key::F(12),
        _ => Key::Other,
      },
      _ => Key::Other,
    }
  }

  /// Parses a key name as used in shortcut strings (`k`, `enter`,
  /// `page_up`, `f5`, ...).
  pub fn parse(name: &str) -> Option<Self> {
    let lower = name.to_lowercase();
    Some(match lower.as_str() {
      "space" => Key::Space,
      "enter" | "return" => Key::Enter,
      "tab" => Key::Tab,
      "escape" | "esc" => Key::Escape,
      "backspace" => Key::Backspace,
      "delete" | "del" => Key::Delete,
      "insert" | "ins" => Key::Insert,
      "left" => Key::Left,
      "right" => Key::Right,
      "up" => Key::Up,
      "down" => Key::Down,
      "home" => Key::Home,
      "end" => Key::End,
      "page_up" | "pageup" | "pgup" => Key::PageUp,
      "page_down" | "pagedown" | "pgdn" => Key::PageDown,
      "plus" => Key::Character("+".into()),
      _ => {
        if let Some(n) = lower.strip_prefix('f') {
          if let Ok(n) = n.parse::<u8>() {
            if (1..=24).contains(&n) {
              return Some(Key::F(n));
            }
          }
        }
        if lower.chars().count() == 1 {
          Key::Character(lower)
        } else {
          return None;
        }
      }
    })
  }
}

impl fmt::Display for Key {
  fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    let s = match self {
      Key::Character(c) if c == "+" => "plus",
      Key::Character(c) => return f.write_str(c),
      Key::Space => "space",
      Key::Enter => "enter",
      Key::Tab => "tab",
      Key::Escape => "escape",
      Key::Backspace => "backspace",
      Key::Delete => "delete",
      Key::Insert => "insert",
      Key::Left => "left",
      Key::Right => "right",
      Key::Up => "up",
      Key::Down => "down",
      Key::Home => "home",
      Key::End => "end",
      Key::PageUp => "page_up",
      Key::PageDown => "page_down",
      Key::F(n) => return write!(f, "f{n}"),
      Key::Other => "other",
    };
    f.write_str(s)
  }
}

/// One input event for a focused widget.
#[derive(Debug, Clone, PartialEq)]
pub enum InputEvent {
  /// A key press. `text` is the text the key types, if any (for example
  /// `"A"` for Shift+A); editing widgets insert it when no command
  /// modifier is held.
  Key { key: Key, mods: Modifiers, text: Option<String> },
  /// Text committed by an input method or pasted by the platform.
  Text(String),
  /// The input method's in-progress composition. An empty string ends
  /// the composition. `cursor` is a byte range within `text`.
  Preedit { text: String, cursor: Option<(usize, usize)> },
}

impl InputEvent {
  /// A key press without typed text.
  pub fn key(key: Key, mods: Modifiers) -> Self {
    InputEvent::Key { key, mods, text: None }
  }

  /// A key press that types `c`, as a plain keyboard produces it.
  pub fn typed(c: char) -> Self {
    let shift = c.is_uppercase();
    let key = if c == ' ' { Key::Space } else { Key::char(c) };
    InputEvent::Key {
      key,
      mods: Modifiers { shift, ..Modifiers::NONE },
      text: Some(c.to_string()),
    }
  }

  /// Converts a winit key event. Returns `None` for releases.
  pub fn from_winit(event: &KeyEvent, mods: ModifiersState) -> Option<Self> {
    if event.state != ElementState::Pressed {
      return None;
    }
    Some(InputEvent::Key {
      key: Key::from_winit(&event.logical_key),
      mods: Modifiers::from_winit(mods),
      text: event.text.as_ref().map(|t| t.to_string()),
    })
  }

  /// Converts a winit IME event.
  pub fn from_winit_ime(ime: &winit::event::Ime) -> Option<Self> {
    match ime {
      winit::event::Ime::Preedit(text, cursor) => {
        Some(InputEvent::Preedit { text: text.clone(), cursor: *cursor })
      }
      winit::event::Ime::Commit(text) => Some(InputEvent::Text(text.clone())),
      winit::event::Ime::Disabled => {
        Some(InputEvent::Preedit { text: String::new(), cursor: None })
      }
      winit::event::Ime::Enabled => None,
    }
  }
}

/// A key plus modifiers, such as `ctrl+k`.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Chord {
  pub key: Key,
  pub mods: Modifiers,
}

impl Chord {
  /// Creates a chord.
  pub fn new(key: Key, mods: Modifiers) -> Self {
    Self { key, mods }
  }

  /// Parses `"ctrl+shift+k"`, `"shift+tab"`, `"f5"`, `"cmd+enter"`.
  ///
  /// Modifier names: `ctrl`/`control`, `shift`, `alt`/`option`,
  /// `super`/`logo`/`win`, and `cmd`/`mod`, which mean Command on macOS
  /// and Ctrl elsewhere. Use `plus` for the `+` key.
  pub fn parse(spec: &str) -> Option<Self> {
    let mut mods = Modifiers::NONE;
    let parts: Vec<&str> = spec.split('+').map(str::trim).collect();
    let (key, modifiers) = parts.split_last()?;
    for m in modifiers {
      match m.to_lowercase().as_str() {
        "ctrl" | "control" => mods.ctrl = true,
        "shift" => mods.shift = true,
        "alt" | "option" => mods.alt = true,
        "super" | "logo" | "win" | "meta" => mods.logo = true,
        "cmd" | "mod" | "command" => {
          if cfg!(target_os = "macos") {
            mods.logo = true;
          } else {
            mods.ctrl = true;
          }
        }
        _ => return None,
      }
    }
    Some(Self { key: Key::parse(key)?, mods })
  }

  /// Whether a key event matches this chord exactly (same modifiers).
  pub fn matches(&self, event: &InputEvent) -> bool {
    match event {
      InputEvent::Key { key, mods, .. } => {
        *key == self.key && *mods == self.mods
      }
      _ => false,
    }
  }
}

impl fmt::Display for Chord {
  fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    for (on, name) in [
      (self.mods.logo, "super"),
      (self.mods.ctrl, "ctrl"),
      (self.mods.alt, "alt"),
      (self.mods.shift, "shift"),
    ] {
      if on {
        write!(f, "{name}+")?;
      }
    }
    write!(f, "{}", self.key)
  }
}

/// Maps key chords to application action names.
///
/// ```
/// use gloomy_core::input::{InputEvent, Key, Modifiers, Shortcuts};
///
/// let mut keys = Shortcuts::new();
/// keys.bind("ctrl+k", "palette").unwrap();
/// keys.bind("shift+tab", "prev_agent").unwrap();
/// let ev = InputEvent::key(Key::char('k'), Modifiers::CTRL);
/// assert_eq!(keys.action_for(&ev), Some("palette"));
/// ```
#[derive(Debug, Clone, Default)]
pub struct Shortcuts {
  bindings: Vec<(Chord, String)>,
}

impl Shortcuts {
  /// Creates an empty map.
  pub fn new() -> Self {
    Self::default()
  }

  /// Binds `spec` (see [`Chord::parse`]) to `action`, replacing an
  /// earlier binding of the same chord. Fails on an unparsable spec.
  pub fn bind(
    &mut self,
    spec: &str,
    action: impl Into<String>,
  ) -> Result<&mut Self, String> {
    let chord =
      Chord::parse(spec).ok_or_else(|| format!("bad shortcut: {spec}"))?;
    self.bind_chord(chord, action);
    Ok(self)
  }

  /// Binds a chord to an action.
  pub fn bind_chord(&mut self, chord: Chord, action: impl Into<String>) {
    let action = action.into();
    if let Some(entry) = self.bindings.iter_mut().find(|(c, _)| *c == chord) {
      entry.1 = action;
    } else {
      self.bindings.push((chord, action));
    }
  }

  /// Removes the binding for `spec`. Returns whether one existed.
  pub fn unbind(&mut self, spec: &str) -> bool {
    let Some(chord) = Chord::parse(spec) else { return false };
    let before = self.bindings.len();
    self.bindings.retain(|(c, _)| *c != chord);
    self.bindings.len() != before
  }

  /// The action bound to the chord of `event`, if any.
  pub fn action_for(&self, event: &InputEvent) -> Option<&str> {
    self
      .bindings
      .iter()
      .find(|(c, _)| c.matches(event))
      .map(|(_, a)| a.as_str())
  }

  /// The chord bound to `action`, for showing in menus and tooltips.
  pub fn chord_for(&self, action: &str) -> Option<&Chord> {
    self.bindings.iter().find(|(_, a)| a == action).map(|(c, _)| c)
  }

  /// All bindings in insertion order.
  pub fn bindings(&self) -> impl Iterator<Item = (&Chord, &str)> {
    self.bindings.iter().map(|(c, a)| (c, a.as_str()))
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn chord_parses_and_prints() {
    let c = Chord::parse("Ctrl+Shift+K").unwrap();
    assert_eq!(c.key, Key::char('k'));
    assert!(c.mods.ctrl && c.mods.shift && !c.mods.alt);
    assert_eq!(c.to_string(), "ctrl+shift+k");
    assert_eq!(Chord::parse("f5").unwrap().key, Key::F(5));
    assert_eq!(Chord::parse("shift+tab").unwrap().to_string(), "shift+tab");
    assert_eq!(Chord::parse("ctrl+plus").unwrap().to_string(), "ctrl+plus");
    assert!(Chord::parse("hyper+k").is_none());
    assert!(Chord::parse("ctrl+").is_none());
  }

  #[test]
  fn shortcuts_match_exact_modifiers() {
    let mut s = Shortcuts::new();
    s.bind("ctrl+k", "palette").unwrap();
    s.bind("shift+tab", "prev").unwrap();
    s.bind("escape", "cancel").unwrap();
    let ctrl_k = InputEvent::key(Key::char('k'), Modifiers::CTRL);
    let ctrl_shift_k = InputEvent::key(Key::char('k'), Modifiers::CTRL_SHIFT);
    assert_eq!(s.action_for(&ctrl_k), Some("palette"));
    assert_eq!(s.action_for(&ctrl_shift_k), None);
    assert_eq!(
      s.action_for(&InputEvent::key(Key::Tab, Modifiers::SHIFT)),
      Some("prev")
    );
    assert_eq!(
      s.action_for(&InputEvent::key(Key::Escape, Modifiers::NONE)),
      Some("cancel")
    );
    assert_eq!(s.action_for(&InputEvent::Text("k".into())), None);
  }

  #[test]
  fn rebinding_replaces_and_unbind_removes() {
    let mut s = Shortcuts::new();
    s.bind("ctrl+k", "a").unwrap();
    s.bind("ctrl+k", "b").unwrap();
    assert_eq!(s.bindings().count(), 1);
    assert_eq!(s.chord_for("b").unwrap().to_string(), "ctrl+k");
    assert!(s.unbind("ctrl+k"));
    assert!(!s.unbind("ctrl+k"));
    assert!(s.bind("nonsense+q", "x").is_err());
  }

  #[test]
  fn typed_builds_text_events() {
    match InputEvent::typed('A') {
      InputEvent::Key { key, mods, text } => {
        assert_eq!(key, Key::char('a'));
        assert!(mods.shift);
        assert_eq!(text.as_deref(), Some("A"));
      }
      _ => panic!(),
    }
    assert!(matches!(
      InputEvent::typed(' '),
      InputEvent::Key { key: Key::Space, .. }
    ));
  }

  #[test]
  fn winit_keys_convert() {
    assert_eq!(Key::from_winit(&WinitKey::Named(NamedKey::ArrowUp)), Key::Up);
    assert_eq!(
      Key::from_winit(&WinitKey::Character("Q".into())),
      Key::char('q')
    );
    let m = Modifiers::from_winit(ModifiersState::CONTROL);
    assert!(m.ctrl && !m.shift);
  }
}
