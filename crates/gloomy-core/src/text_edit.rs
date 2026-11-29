//! Editing logic for text fields: cursor, selection, undo and key handling.
//!
//! [`TextEditor`] owns a string plus a cursor and a selection anchor, both
//! byte offsets on char boundaries. It knows nothing about drawing; moves
//! that depend on wrapping (up/down, Home/End, page up/down) take the
//! current [`TextLayout`]. `TextArea` and `TextInput` keep one editor per
//! widget id in `InteractionState`.

use crate::clipboard::Clipboard;
use crate::input::{InputEvent, Key, Modifiers};
use crate::text_layout::{Run, TextLayout};

/// Maximum number of undo steps kept.
const UNDO_LIMIT: usize = 200;

#[derive(Debug, Clone, PartialEq)]
struct Snapshot {
  text: String,
  cursor: usize,
  anchor: usize,
}

/// What the last edit was, for merging consecutive edits into one undo
/// step.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum EditKind {
  Insert,
  Delete,
  Other,
}

/// The input method's in-progress composition, shown at the cursor.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Preedit {
  /// Composed text, not yet part of the buffer.
  pub text: String,
  /// Cursor range within `text`, as the input method reports it.
  pub cursor: Option<(usize, usize)>,
}

/// The result of handling one input event.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct EditResult {
  /// The event was used; it should not go to anyone else.
  pub handled: bool,
  /// The text changed.
  pub changed: bool,
  /// The cursor or selection moved (text may be unchanged).
  pub moved: bool,
}

impl EditResult {
  fn changed() -> Self {
    Self { handled: true, changed: true, moved: true }
  }
  fn moved() -> Self {
    Self { handled: true, changed: false, moved: true }
  }
  fn handled() -> Self {
    Self { handled: true, changed: false, moved: false }
  }
}

/// Context for moves that depend on line wrapping.
pub struct EditLayout<'a> {
  /// The editor's text laid out at the current width.
  pub layout: &'a TextLayout,
  /// The runs the layout was made from (normally one run of the text).
  pub runs: &'a [Run<'a>],
  /// How many lines PageUp/PageDown move.
  pub page_lines: usize,
}

/// A text buffer with cursor, selection and undo history.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct TextEditor {
  text: String,
  cursor: usize,
  anchor: usize,
  /// Remembered x position for vertical moves.
  preferred_x: Option<f32>,
  undo: Vec<Snapshot>,
  redo: Vec<Snapshot>,
  last_edit: Option<EditKind>,
  /// Allow newlines. Single-line editors turn pasted newlines into
  /// spaces and ignore Enter.
  pub multiline: bool,
  /// The current input method composition, if any.
  pub preedit: Option<Preedit>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CharClass {
  Space,
  Word,
  Punct,
}

fn class(c: char) -> CharClass {
  if c.is_whitespace() {
    CharClass::Space
  } else if c.is_alphanumeric() || c == '_' {
    CharClass::Word
  } else {
    CharClass::Punct
  }
}

fn prev_boundary(text: &str, at: usize) -> usize {
  text[..at].char_indices().next_back().map(|(i, _)| i).unwrap_or(0)
}

fn next_boundary(text: &str, at: usize) -> usize {
  text[at..].chars().next().map(|c| at + c.len_utf8()).unwrap_or(text.len())
}

/// Offset of the start of the word left of `at` (Ctrl+Left).
pub fn word_left(text: &str, at: usize) -> usize {
  let mut i = at;
  // Skip whitespace, then one run of the same class.
  while i > 0 {
    let p = prev_boundary(text, i);
    if class(text[p..].chars().next().unwrap()) != CharClass::Space {
      break;
    }
    i = p;
  }
  if i == 0 {
    return 0;
  }
  let p = prev_boundary(text, i);
  let k = class(text[p..].chars().next().unwrap());
  while i > 0 {
    let p = prev_boundary(text, i);
    if class(text[p..].chars().next().unwrap()) != k {
      break;
    }
    i = p;
  }
  i
}

/// Offset of the end of the word right of `at` (Ctrl+Right).
pub fn word_right(text: &str, at: usize) -> usize {
  let mut i = at;
  while i < text.len() {
    if class(text[i..].chars().next().unwrap()) != CharClass::Space {
      break;
    }
    i = next_boundary(text, i);
  }
  if i >= text.len() {
    return text.len();
  }
  let k = class(text[i..].chars().next().unwrap());
  while i < text.len() {
    if class(text[i..].chars().next().unwrap()) != k {
      break;
    }
    i = next_boundary(text, i);
  }
  i
}

/// The byte range of the word (or whitespace or punctuation run) at
/// `at`, for double-click selection.
pub fn word_range(text: &str, at: usize) -> (usize, usize) {
  if text.is_empty() {
    return (0, 0);
  }
  let at = at.min(text.len());
  // Prefer the char right of the offset; at the end use the one left.
  let probe = if at >= text.len() { prev_boundary(text, at) } else { at };
  let k = class(text[probe..].chars().next().unwrap());
  let mut s = probe;
  while s > 0 {
    let p = prev_boundary(text, s);
    let c = text[p..].chars().next().unwrap();
    if class(c) != k || c == '\n' {
      break;
    }
    s = p;
  }
  let mut e = probe;
  while e < text.len() {
    let c = text[e..].chars().next().unwrap();
    if class(c) != k || (c == '\n' && e != probe) {
      break;
    }
    e = next_boundary(text, e);
    if c == '\n' {
      break;
    }
  }
  (s, e)
}

/// The range of the hard line (paragraph) containing `at`, without its
/// newline, for triple-click selection.
pub fn line_range(text: &str, at: usize) -> (usize, usize) {
  let at = at.min(text.len());
  let s = text[..at].rfind('\n').map(|i| i + 1).unwrap_or(0);
  let e = text[at..].find('\n').map(|i| at + i).unwrap_or(text.len());
  (s, e)
}

impl TextEditor {
  /// Creates an empty multi-line editor.
  pub fn new() -> Self {
    Self { multiline: true, ..Default::default() }
  }

  /// Creates a single-line editor.
  pub fn single_line() -> Self {
    Self { multiline: false, ..Default::default() }
  }

  /// Creates a multi-line editor holding `text`, cursor at the end.
  pub fn with_text(text: impl Into<String>) -> Self {
    let mut e = Self::new();
    e.set_text(text);
    e
  }

  /// The text.
  pub fn text(&self) -> &str {
    &self.text
  }

  /// The cursor offset.
  pub fn cursor(&self) -> usize {
    self.cursor
  }

  /// The selection anchor (equal to the cursor when nothing is selected).
  pub fn anchor(&self) -> usize {
    self.anchor
  }

  /// The selected byte range, if any, ordered.
  pub fn selection(&self) -> Option<(usize, usize)> {
    if self.cursor == self.anchor {
      None
    } else {
      Some((self.cursor.min(self.anchor), self.cursor.max(self.anchor)))
    }
  }

  /// The selected text, if any.
  pub fn selected_text(&self) -> Option<&str> {
    self.selection().map(|(s, e)| &self.text[s..e])
  }

  /// Replaces the whole text from outside (not undoable). The cursor
  /// moves to the end and the history is cleared.
  pub fn set_text(&mut self, text: impl Into<String>) {
    self.text = self.sanitize(&text.into());
    self.cursor = self.text.len();
    self.anchor = self.cursor;
    self.undo.clear();
    self.redo.clear();
    self.last_edit = None;
    self.preferred_x = None;
    self.preedit = None;
  }

  /// Places the cursor; with `select`, keeps the anchor (extends the
  /// selection). Offsets are clamped and snapped to char boundaries.
  pub fn set_cursor(&mut self, offset: usize, select: bool) {
    let o = self.snap(offset);
    self.cursor = o;
    if !select {
      self.anchor = o;
    }
    self.preferred_x = None;
    self.last_edit = None;
  }

  /// Selects the byte range `start..end`, cursor at `end`.
  pub fn select_range(&mut self, start: usize, end: usize) {
    self.anchor = self.snap(start);
    self.cursor = self.snap(end);
    self.preferred_x = None;
    self.last_edit = None;
  }

  /// Selects everything.
  pub fn select_all(&mut self) {
    self.select_range(0, self.text.len());
  }

  /// Whether undo is possible.
  pub fn can_undo(&self) -> bool {
    !self.undo.is_empty()
  }

  /// Whether redo is possible.
  pub fn can_redo(&self) -> bool {
    !self.redo.is_empty()
  }

  fn snap(&self, offset: usize) -> usize {
    let mut o = offset.min(self.text.len());
    while !self.text.is_char_boundary(o) {
      o -= 1;
    }
    o
  }

  fn sanitize(&self, s: &str) -> String {
    let s = s.replace("\r\n", "\n").replace('\r', "\n");
    if self.multiline {
      s
    } else {
      s.replace('\n', " ")
    }
  }

  fn snapshot(&self) -> Snapshot {
    Snapshot {
      text: self.text.clone(),
      cursor: self.cursor,
      anchor: self.anchor,
    }
  }

  fn record(&mut self, kind: EditKind) {
    let merge = kind != EditKind::Other && self.last_edit == Some(kind);
    if !merge {
      self.undo.push(self.snapshot());
      if self.undo.len() > UNDO_LIMIT {
        self.undo.remove(0);
      }
    }
    self.redo.clear();
    self.last_edit = Some(kind);
  }

  /// Inserts `s` at the cursor, replacing the selection. Returns whether
  /// the text changed.
  pub fn insert(&mut self, s: &str) -> bool {
    let s = self.sanitize(s);
    if s.is_empty() && self.selection().is_none() {
      return false;
    }
    // A word boundary ends an undo group, so undo removes word by word.
    let kind = if s.chars().count() == 1 && self.selection().is_none() {
      EditKind::Insert
    } else {
      EditKind::Other
    };
    self.record(kind);
    let (start, end) = self.selection().unwrap_or((self.cursor, self.cursor));
    self.text.replace_range(start..end, &s);
    self.cursor = start + s.len();
    self.anchor = self.cursor;
    self.preferred_x = None;
    if s.chars().all(char::is_whitespace) {
      self.last_edit = Some(EditKind::Other);
    }
    true
  }

  /// Deletes the selection, if any. Returns whether something was deleted.
  pub fn delete_selection(&mut self) -> bool {
    let Some((s, e)) = self.selection() else { return false };
    self.record(EditKind::Other);
    self.text.replace_range(s..e, "");
    self.cursor = s;
    self.anchor = s;
    self.preferred_x = None;
    true
  }

  /// Backspace: deletes the selection or the char (or word) before the
  /// cursor.
  pub fn backspace(&mut self, word: bool) -> bool {
    if self.delete_selection() {
      return true;
    }
    if self.cursor == 0 {
      return false;
    }
    let start = if word {
      word_left(&self.text, self.cursor)
    } else {
      prev_boundary(&self.text, self.cursor)
    };
    self.record(if word { EditKind::Other } else { EditKind::Delete });
    self.text.replace_range(start..self.cursor, "");
    self.cursor = start;
    self.anchor = start;
    self.preferred_x = None;
    true
  }

  /// Delete: deletes the selection or the char (or word) after the
  /// cursor.
  pub fn delete_forward(&mut self, word: bool) -> bool {
    if self.delete_selection() {
      return true;
    }
    if self.cursor >= self.text.len() {
      return false;
    }
    let end = if word {
      word_right(&self.text, self.cursor)
    } else {
      next_boundary(&self.text, self.cursor)
    };
    self.record(if word { EditKind::Other } else { EditKind::Delete });
    self.text.replace_range(self.cursor..end, "");
    self.anchor = self.cursor;
    self.preferred_x = None;
    true
  }

  /// Undoes the last edit. Returns whether anything changed.
  pub fn undo(&mut self) -> bool {
    let Some(s) = self.undo.pop() else { return false };
    self.redo.push(self.snapshot());
    self.restore(s);
    true
  }

  /// Redoes the last undone edit.
  pub fn redo(&mut self) -> bool {
    let Some(s) = self.redo.pop() else { return false };
    self.undo.push(self.snapshot());
    self.restore(s);
    true
  }

  fn restore(&mut self, s: Snapshot) {
    self.text = s.text;
    self.cursor = s.cursor.min(self.text.len());
    self.anchor = s.anchor.min(self.text.len());
    self.last_edit = None;
    self.preferred_x = None;
  }

  /// Moves one char left; collapses a selection to its start.
  pub fn move_left(&mut self, select: bool, word: bool) {
    let target = if !select && !word && self.selection().is_some() {
      self.selection().unwrap().0
    } else if word {
      word_left(&self.text, self.cursor)
    } else {
      prev_boundary(&self.text, self.cursor)
    };
    self.set_cursor(target, select);
  }

  /// Moves one char right; collapses a selection to its end.
  pub fn move_right(&mut self, select: bool, word: bool) {
    let target = if !select && !word && self.selection().is_some() {
      self.selection().unwrap().1
    } else if word {
      word_right(&self.text, self.cursor)
    } else {
      next_boundary(&self.text, self.cursor)
    };
    self.set_cursor(target, select);
  }

  /// Moves to the start of the visual line, or of the text without a
  /// layout.
  pub fn move_home(&mut self, select: bool, layout: Option<&EditLayout>) {
    let target = match layout {
      Some(l) => l.layout.lines[l.layout.line_of(self.cursor)].start,
      None => line_range(&self.text, self.cursor).0,
    };
    self.set_cursor(target, select);
  }

  /// Moves to the end of the visual line.
  pub fn move_end(&mut self, select: bool, layout: Option<&EditLayout>) {
    let target = match layout {
      Some(l) => {
        let line = &l.layout.lines[l.layout.line_of(self.cursor)];
        // At a soft wrap, stay before the trailing space so the cursor
        // does not jump to the next line.
        let is_last =
          l.layout.lines.last().map(|x| x.start) == Some(line.start);
        let soft =
          !is_last && self.text.as_bytes().get(line.end) != Some(&b'\n');
        if soft && line.end > line.start {
          prev_boundary(&self.text, line.end)
        } else {
          line.end
        }
      }
      None => line_range(&self.text, self.cursor).1,
    };
    self.set_cursor(target, select);
  }

  /// Moves `lines` visual lines down (negative: up), keeping the x
  /// position. Moving past the first or last line goes to the start or
  /// end of the text.
  pub fn move_lines(&mut self, lines: isize, select: bool, l: &EditLayout) {
    let (line, x) = l.layout.caret(l.runs, self.cursor);
    let x = self.preferred_x.unwrap_or(x);
    let target_line = line as isize + lines;
    let target = if target_line < 0 {
      0
    } else if target_line as usize >= l.layout.lines.len() {
      self.text.len()
    } else {
      l.layout.offset_on_line(l.runs, target_line as usize, x)
    };
    let o = self.snap(target);
    self.cursor = o;
    if !select {
      self.anchor = o;
    }
    self.preferred_x = Some(x);
    self.last_edit = None;
  }

  /// Copies the selection to the clipboard.
  pub fn copy(&self, clipboard: &mut dyn Clipboard) -> bool {
    match self.selected_text() {
      Some(t) => {
        clipboard.set_text(t);
        true
      }
      None => false,
    }
  }

  /// Cuts the selection to the clipboard.
  pub fn cut(&mut self, clipboard: &mut dyn Clipboard) -> bool {
    if self.copy(clipboard) {
      self.delete_selection()
    } else {
      false
    }
  }

  /// Pastes clipboard text at the cursor.
  pub fn paste(&mut self, clipboard: &mut dyn Clipboard) -> bool {
    match clipboard.get_text() {
      Some(t) if !t.is_empty() => self.insert(&t),
      _ => false,
    }
  }

  /// Handles a key press or text event.
  ///
  /// Covers typing, Backspace/Delete (with Ctrl: by word), arrows (with
  /// Ctrl: by word, with Shift: extending the selection), Home/End
  /// (Ctrl: whole text), PageUp/PageDown, Ctrl+A, Ctrl+C/X/V,
  /// Shift+Delete / Shift+Insert / Ctrl+Insert, Ctrl+Z, Ctrl+Y and
  /// Ctrl+Shift+Z, and Enter in multi-line editors. Submit behaviour is
  /// up to the widget; it should look at Enter before calling this.
  pub fn handle_event(
    &mut self,
    event: &InputEvent,
    layout: Option<&EditLayout>,
    clipboard: &mut dyn Clipboard,
  ) -> EditResult {
    match event {
      InputEvent::Text(t) => {
        self.preedit = None;
        if self.insert(t) {
          EditResult::changed()
        } else {
          EditResult::handled()
        }
      }
      InputEvent::Preedit { text, cursor } => {
        self.preedit = if text.is_empty() {
          None
        } else {
          Some(Preedit { text: text.clone(), cursor: *cursor })
        };
        EditResult::handled()
      }
      InputEvent::Key { key, mods, text } => {
        self.handle_key(key, *mods, text.as_deref(), layout, clipboard)
      }
    }
  }

  fn handle_key(
    &mut self,
    key: &Key,
    mods: Modifiers,
    text: Option<&str>,
    layout: Option<&EditLayout>,
    clipboard: &mut dyn Clipboard,
  ) -> EditResult {
    let cmd = mods.command();
    let word = mods.ctrl || mods.alt;
    let sel = mods.shift;
    let changed = |c: bool| {
      if c {
        EditResult::changed()
      } else {
        EditResult::handled()
      }
    };
    match key {
      Key::Left => {
        self.move_left(sel, word);
        EditResult::moved()
      }
      Key::Right => {
        self.move_right(sel, word);
        EditResult::moved()
      }
      Key::Up | Key::Down | Key::PageUp | Key::PageDown => {
        let Some(l) = layout else {
          // Single line: up/down jump to the ends.
          let to = if matches!(key, Key::Up | Key::PageUp) {
            0
          } else {
            self.text.len()
          };
          self.set_cursor(to, sel);
          return EditResult::moved();
        };
        let page = l.page_lines.max(1) as isize;
        let n = match key {
          Key::Up => -1,
          Key::Down => 1,
          Key::PageUp => -page,
          _ => page,
        };
        self.move_lines(n, sel, l);
        EditResult::moved()
      }
      Key::Home => {
        if mods.ctrl {
          self.set_cursor(0, sel);
        } else {
          self.move_home(sel, layout);
        }
        EditResult::moved()
      }
      Key::End => {
        if mods.ctrl {
          self.set_cursor(self.text.len(), sel);
        } else {
          self.move_end(sel, layout);
        }
        EditResult::moved()
      }
      Key::Backspace => changed(self.backspace(word)),
      Key::Delete if mods.shift && !mods.ctrl => changed(self.cut(clipboard)),
      Key::Delete => changed(self.delete_forward(word)),
      Key::Insert if mods.shift => changed(self.paste(clipboard)),
      Key::Insert if mods.ctrl => {
        self.copy(clipboard);
        EditResult::handled()
      }
      Key::Enter => {
        if self.multiline && !cmd && !mods.alt {
          changed(self.insert("\n"))
        } else {
          EditResult::default()
        }
      }
      Key::Character(c) if cmd && !mods.alt => match c.as_str() {
        "a" => {
          self.select_all();
          EditResult::moved()
        }
        "c" => {
          self.copy(clipboard);
          EditResult::handled()
        }
        "x" => changed(self.cut(clipboard)),
        "v" => changed(self.paste(clipboard)),
        "z" if mods.shift => changed(self.redo()),
        "z" => changed(self.undo()),
        "y" => changed(self.redo()),
        _ => EditResult::default(),
      },
      Key::Tab | Key::Escape | Key::F(_) | Key::Other => EditResult::default(),
      _ => {
        // Typing. Ctrl/Alt/Super combos are shortcuts, not text, except
        // AltGr layouts, which report Ctrl+Alt with real text.
        let altgr = mods.ctrl && mods.alt;
        if (cmd || mods.alt || mods.logo) && !altgr {
          return EditResult::default();
        }
        let typed = text
          .map(str::to_string)
          .or_else(|| match key {
            Key::Space => Some(" ".to_string()),
            Key::Character(c) => Some(c.clone()),
            _ => None,
          })
          .filter(|t| !t.chars().any(char::is_control));
        match typed {
          Some(t) => changed(self.insert(&t)),
          None => EditResult::default(),
        }
      }
    }
  }
}

#[cfg(test)]
mod tests {
  use super::*;
  use crate::clipboard::MemoryClipboard;
  use crate::fonts::FontFace;
  use crate::text_layout::layout_plain;

  fn key(k: Key, m: Modifiers) -> InputEvent {
    InputEvent::key(k, m)
  }

  fn type_str(e: &mut TextEditor, s: &str) {
    let mut cb = MemoryClipboard::new();
    for c in s.chars() {
      e.handle_event(&InputEvent::typed(c), None, &mut cb);
    }
  }

  #[test]
  fn typing_inserts_at_cursor() {
    let mut e = TextEditor::new();
    type_str(&mut e, "helo");
    e.move_left(false, false);
    type_str(&mut e, "l");
    assert_eq!(e.text(), "hello");
    assert_eq!(e.cursor(), 4);
  }

  #[test]
  fn ctrl_combos_do_not_type() {
    let mut e = TextEditor::new();
    let mut cb = MemoryClipboard::new();
    let r = e.handle_event(
      &InputEvent::Key {
        key: Key::char('k'),
        mods: Modifiers::CTRL,
        text: Some("k".into()),
      },
      None,
      &mut cb,
    );
    assert!(!r.handled);
    assert_eq!(e.text(), "");
  }

  #[test]
  fn word_motion() {
    let t = "foo bar_baz, qux";
    assert_eq!(word_right(t, 0), 3);
    assert_eq!(word_right(t, 3), 11);
    assert_eq!(word_right(t, 11), 12);
    assert_eq!(word_left(t, t.len()), 13);
    assert_eq!(word_left(t, 13), 11);
    assert_eq!(word_left(t, 11), 4);
    assert_eq!(word_left(t, 2), 0);
  }

  #[test]
  fn word_and_line_ranges() {
    let t = "say héllo there\nnext";
    assert_eq!(&t[word_range(t, 5).0..word_range(t, 5).1], "héllo");
    // "é" is two bytes, so "next" spans 17..21.
    assert_eq!(word_range(t, t.len()), (17, 21));
    assert_eq!(line_range(t, 2), (0, 16));
    assert_eq!(line_range(t, 18), (17, 21));
  }

  #[test]
  fn shift_arrows_select_and_typing_replaces() {
    let mut e = TextEditor::with_text("hello world");
    let mut cb = MemoryClipboard::new();
    e.handle_event(&key(Key::Left, Modifiers::CTRL_SHIFT), None, &mut cb);
    assert_eq!(e.selected_text(), Some("world"));
    type_str(&mut e, "there");
    assert_eq!(e.text(), "hello there");
    assert_eq!(e.selection(), None);
  }

  #[test]
  fn arrows_collapse_selection() {
    let mut e = TextEditor::with_text("abcdef");
    e.select_range(1, 4);
    e.move_left(false, false);
    assert_eq!((e.cursor(), e.selection()), (1, None));
    e.select_range(1, 4);
    e.move_right(false, false);
    assert_eq!(e.cursor(), 4);
  }

  #[test]
  fn backspace_and_delete_by_char_and_word() {
    let mut e = TextEditor::with_text("one two three");
    e.backspace(true);
    assert_eq!(e.text(), "one two ");
    e.backspace(false);
    assert_eq!(e.text(), "one two");
    e.set_cursor(0, false);
    e.delete_forward(true);
    assert_eq!(e.text(), " two");
    e.delete_forward(false);
    assert_eq!(e.text(), "two");
  }

  #[test]
  fn multibyte_chars_are_deleted_whole() {
    let mut e = TextEditor::with_text("añ🎉");
    e.backspace(false);
    assert_eq!(e.text(), "añ");
    e.move_left(false, false);
    assert_eq!(e.cursor(), 1);
    e.delete_forward(false);
    assert_eq!(e.text(), "a");
  }

  #[test]
  fn undo_groups_typing_by_word_and_redo_restores() {
    let mut e = TextEditor::new();
    type_str(&mut e, "hello world");
    assert!(e.undo());
    assert_eq!(e.text(), "hello ");
    assert!(e.undo());
    assert_eq!(e.text(), "");
    assert!(!e.undo());
    assert!(e.redo());
    assert_eq!(e.text(), "hello ");
    assert!(e.redo());
    assert_eq!(e.text(), "hello world");
    assert!(!e.redo());
  }

  #[test]
  fn undo_keys() {
    let mut e = TextEditor::new();
    let mut cb = MemoryClipboard::new();
    type_str(&mut e, "abc");
    e.handle_event(&key(Key::char('z'), Modifiers::CTRL), None, &mut cb);
    assert_eq!(e.text(), "");
    e.handle_event(&key(Key::char('z'), Modifiers::CTRL_SHIFT), None, &mut cb);
    assert_eq!(e.text(), "abc");
    e.handle_event(&key(Key::char('z'), Modifiers::CTRL), None, &mut cb);
    e.handle_event(&key(Key::char('y'), Modifiers::CTRL), None, &mut cb);
    assert_eq!(e.text(), "abc");
  }

  #[test]
  fn new_edit_clears_redo() {
    let mut e = TextEditor::new();
    type_str(&mut e, "ab");
    e.undo();
    type_str(&mut e, "x");
    assert!(!e.can_redo());
  }

  #[test]
  fn clipboard_copy_cut_paste() {
    let mut e = TextEditor::with_text("copy me");
    let mut cb = MemoryClipboard::new();
    e.handle_event(&key(Key::char('a'), Modifiers::CTRL), None, &mut cb);
    e.handle_event(&key(Key::char('c'), Modifiers::CTRL), None, &mut cb);
    assert_eq!(cb.text.as_deref(), Some("copy me"));
    e.handle_event(&key(Key::char('x'), Modifiers::CTRL), None, &mut cb);
    assert_eq!(e.text(), "");
    e.handle_event(&key(Key::char('v'), Modifiers::CTRL), None, &mut cb);
    e.handle_event(&key(Key::Insert, Modifiers::SHIFT), None, &mut cb);
    assert_eq!(e.text(), "copy mecopy me");
  }

  #[test]
  fn single_line_flattens_newlines_and_ignores_enter() {
    let mut e = TextEditor::single_line();
    let mut cb = MemoryClipboard {
      text: Some("a\r\nb".into()),
      ..MemoryClipboard::default()
    };
    e.paste(&mut cb);
    assert_eq!(e.text(), "a b");
    let r = e.handle_event(&key(Key::Enter, Modifiers::NONE), None, &mut cb);
    assert!(!r.handled);
    let mut m = TextEditor::new();
    m.handle_event(&key(Key::Enter, Modifiers::NONE), None, &mut cb);
    assert_eq!(m.text(), "\n");
  }

  #[test]
  fn vertical_moves_follow_layout_and_keep_column() {
    // Monospace, so x positions map to columns.
    let text = "first line\nx\nthird line";
    let runs = [Run::new(text, FontFace::Mono, 14.0)];
    let layout = layout_plain(text, FontFace::Mono, 14.0, 1000.0, 1.4);
    let l = EditLayout { layout: &layout, runs: &runs, page_lines: 2 };
    let mut e = TextEditor::with_text(text);
    e.set_cursor(8, false); // "first li|ne"
    let mut cb = MemoryClipboard::new();
    e.handle_event(&key(Key::Down, Modifiers::NONE), Some(&l), &mut cb);
    assert_eq!(e.cursor(), 12); // end of "x"
    e.handle_event(&key(Key::Down, Modifiers::NONE), Some(&l), &mut cb);
    assert_eq!(e.cursor(), 14 + 7); // column remembered
    e.handle_event(&key(Key::PageUp, Modifiers::NONE), Some(&l), &mut cb);
    assert_eq!(e.cursor(), 8);
    e.handle_event(&key(Key::Up, Modifiers::NONE), Some(&l), &mut cb);
    assert_eq!(e.cursor(), 0);
    e.handle_event(&key(Key::End, Modifiers::SHIFT), Some(&l), &mut cb);
    assert_eq!(e.selected_text(), Some("first line"));
    e.handle_event(&key(Key::End, Modifiers::CTRL), Some(&l), &mut cb);
    assert_eq!(e.cursor(), text.len());
    e.handle_event(&key(Key::Home, Modifiers::NONE), Some(&l), &mut cb);
    assert_eq!(e.cursor(), 13);
  }

  #[test]
  fn end_stops_before_soft_wrap() {
    let text = "aaaa bbbb cccc";
    let runs = [Run::new(text, FontFace::Sans, 14.0)];
    let w = crate::fonts::measure(FontFace::Sans, 14.0, "aaaa bbbb ");
    let layout = layout_plain(text, FontFace::Sans, 14.0, w + 1.0, 1.4);
    assert_eq!(layout.lines.len(), 2);
    let l = EditLayout { layout: &layout, runs: &runs, page_lines: 1 };
    let mut e = TextEditor::with_text(text);
    e.set_cursor(0, false);
    e.move_end(false, Some(&l));
    assert_eq!(e.cursor(), 9);
    assert_eq!(layout.line_of(e.cursor()), 0);
  }

  #[test]
  fn preedit_and_commit() {
    let mut e = TextEditor::new();
    let mut cb = MemoryClipboard::new();
    e.handle_event(
      &InputEvent::Preedit { text: "にほ".into(), cursor: Some((6, 6)) },
      None,
      &mut cb,
    );
    assert_eq!(e.preedit.as_ref().unwrap().text, "にほ");
    assert_eq!(e.text(), "");
    e.handle_event(&InputEvent::Text("日本".into()), None, &mut cb);
    assert_eq!(e.text(), "日本");
    assert!(e.preedit.is_none());
  }
}
