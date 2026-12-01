//! Multi-line text area and the editing plumbing shared with `TextInput`.
//!
//! The widget (`Widget::TextArea`) holds only the value and its settings.
//! Cursor, selection, undo history and scroll position live in
//! [`InteractionState::text_edits`], keyed by widget id, the same way focus
//! and container scroll offsets do. That keeps the widget tree a plain
//! function of application state: rebuild it every frame from your model
//! and read changes back from [`InteractionState::drain_text_events`].
//!
//! Input reaches the focused field through [`handle_input_event`]
//! (keyboard and IME), [`handle_pointer_event`] (click, double-click,
//! drag) and [`scroll_at`] (mouse wheel).
//!
//! For editing files a text area can show line numbers in a gutter,
//! highlight the line with the caret, draw indent guides, keep long
//! lines unwrapped (they scroll sideways), use another font such as the
//! bundled Fira Code ([`fonts::FIRA_CODE`]) and colour its text with a
//! [`crate::text_highlight::TextHighlighter`]. Layout and highlighting
//! are kept between frames per widget id and redone only when the text
//! or the settings change; highlighting then only from the first changed
//! line on.

use crate::clipboard::Clipboard;
use crate::fonts::{self, FontFace};
use crate::input::{InputEvent, Key, Modifiers};
use crate::interaction::InteractionState;
use crate::paint::{self, RunPaint};
use crate::style::{BoxStyle, TextInputStyle};
use crate::text_edit::{line_range, word_range, EditLayout, TextEditor};
use crate::text_highlight::{HighlightCache, StyledRange, TextHighlighter};
use crate::text_layout::{layout_plain, layout_runs, ParagraphStyle};
use crate::text_layout::{Run, TextLayout};
use crate::ui::RenderContext;
use crate::widget::{Color, Widget};
use glam::Vec2;
use serde::{Deserialize, Serialize};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

/// Space kept free on the right of a text area for its scrollbar, so the
/// text does not re-wrap when the scrollbar appears.
pub const SCROLLBAR_GUTTER: f32 = 8.0;

/// Which key combination submits a text area.
#[derive(
  Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize,
)]
pub enum SubmitMode {
  /// Enter submits; Shift+Enter inserts a newline (chat style).
  #[default]
  Enter,
  /// Shift+Enter submits; Enter inserts a newline.
  ShiftEnter,
  /// Ctrl+Enter (Command+Enter on macOS) submits; Enter inserts a
  /// newline.
  CtrlEnter,
  /// Never submits; Enter always inserts a newline.
  Never,
}

impl SubmitMode {
  /// Whether `mods`+Enter submits under this mode.
  pub fn submits(&self, mods: Modifiers) -> bool {
    let plain = !mods.shift && !mods.ctrl && !mods.alt && !mods.logo;
    match self {
      SubmitMode::Enter => plain,
      SubmitMode::ShiftEnter => mods.shift && !mods.ctrl && !mods.alt,
      SubmitMode::CtrlEnter => mods.command() && !mods.alt,
      SubmitMode::Never => false,
    }
  }
}

/// Look of a text area.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TextAreaStyle {
  /// Box when not focused.
  #[serde(default = "default_idle_box")]
  pub idle: BoxStyle,
  /// Box when focused.
  #[serde(default = "default_focused_box")]
  pub focused: BoxStyle,
  #[serde(default = "default_text_color")]
  pub text_color: Color,
  #[serde(default = "default_placeholder_color")]
  pub placeholder_color: Color,
  #[serde(default = "default_cursor_color")]
  pub cursor_color: Color,
  #[serde(default = "default_selection_color")]
  pub selection_color: Color,
  #[serde(default = "default_scrollbar_color")]
  pub scrollbar_color: Color,
  /// Inner padding between box edge and text.
  #[serde(default = "default_padding")]
  pub padding: f32,
  /// Line height as a multiple of the font size.
  #[serde(default = "default_line_height")]
  pub line_height: f32,
  /// Background of the line with the caret while the field has focus
  /// (transparent: none). [`TextAreaStyle::editor`] sets one.
  #[serde(default = "transparent")]
  pub current_line_color: Color,
  /// Line numbers in the gutter (`line_numbers`).
  #[serde(default = "default_gutter_color")]
  pub gutter_color: Color,
  /// The number of the line with the caret.
  #[serde(default = "default_gutter_current_color")]
  pub gutter_current_color: Color,
  /// Gutter background (transparent: the field's own).
  #[serde(default = "transparent")]
  pub gutter_background: Color,
  /// Indent guides (`indent_guides`).
  #[serde(default = "default_indent_guide_color")]
  pub indent_guide_color: Color,
  /// Columns per indent level, for indent guides.
  #[serde(default = "default_indent_width")]
  pub indent_width: usize,
}

fn default_idle_box() -> BoxStyle {
  BoxStyle::fill((0.03, 0.03, 0.035, 1.0))
    .with_radius(8.0)
    .with_border((0.12, 0.12, 0.14, 1.0), 1.0)
}
fn default_focused_box() -> BoxStyle {
  BoxStyle::fill((0.035, 0.035, 0.04, 1.0))
    .with_radius(8.0)
    .with_border((0.25, 0.45, 0.9, 1.0), 1.0)
}
fn default_text_color() -> Color {
  (0.9, 0.9, 0.92, 1.0)
}
fn default_placeholder_color() -> Color {
  (0.35, 0.35, 0.4, 1.0)
}
fn default_cursor_color() -> Color {
  (0.4, 0.6, 1.0, 1.0)
}
fn default_selection_color() -> Color {
  (0.15, 0.25, 0.5, 0.6)
}
fn default_scrollbar_color() -> Color {
  (0.3, 0.3, 0.35, 0.8)
}
fn default_padding() -> f32 {
  10.0
}
fn default_line_height() -> f32 {
  1.4
}
fn transparent() -> Color {
  (0.0, 0.0, 0.0, 0.0)
}
fn default_gutter_color() -> Color {
  (0.35, 0.35, 0.4, 1.0)
}
fn default_gutter_current_color() -> Color {
  (0.75, 0.75, 0.8, 1.0)
}
fn default_indent_guide_color() -> Color {
  (0.3, 0.3, 0.35, 0.35)
}
fn default_indent_width() -> usize {
  4
}

impl Default for TextAreaStyle {
  fn default() -> Self {
    Self {
      idle: default_idle_box(),
      focused: default_focused_box(),
      text_color: default_text_color(),
      placeholder_color: default_placeholder_color(),
      cursor_color: default_cursor_color(),
      selection_color: default_selection_color(),
      scrollbar_color: default_scrollbar_color(),
      padding: default_padding(),
      line_height: default_line_height(),
      current_line_color: transparent(),
      gutter_color: default_gutter_color(),
      gutter_current_color: default_gutter_current_color(),
      gutter_background: transparent(),
      indent_guide_color: default_indent_guide_color(),
      indent_width: default_indent_width(),
    }
  }
}

impl TextAreaStyle {
  /// A style built from a theme's semantic colors.
  pub fn from_theme(theme: &crate::theme::Theme) -> Self {
    let c = &theme.colors;
    Self {
      idle: BoxStyle::fill(c.surface)
        .with_radius(8.0)
        .with_border(c.border, 1.0),
      focused: BoxStyle::fill(c.surface)
        .with_radius(8.0)
        .with_border(c.focus, 1.0),
      text_color: c.text,
      placeholder_color: c.text_disabled,
      cursor_color: c.primary,
      selection_color: crate::theme::mix(c.active, c.primary, 0.22),
      scrollbar_color: c.border,
      gutter_color: c.text_disabled,
      gutter_current_color: c.text_secondary,
      indent_guide_color: crate::theme::with_alpha(c.border, 0.7),
      ..Default::default()
    }
  }

  /// [`from_theme`](Self::from_theme) for editing files: the line with
  /// the caret gets a faint background and the gutter a slightly darker
  /// one.
  pub fn editor(theme: &crate::theme::Theme) -> Self {
    let c = &theme.colors;
    Self {
      current_line_color: crate::theme::with_alpha(c.hover, 0.7),
      gutter_background: crate::theme::mix(c.surface, c.background, 0.5),
      ..Self::from_theme(theme)
    }
  }
}

/// Something that happened in a text field, for the application to read.
#[derive(Debug, Clone, PartialEq)]
pub enum TextEvent {
  /// The text of field `id` changed through user input.
  Changed { id: String, text: String },
  /// Field `id` was submitted (Enter in a `TextInput`, the configured
  /// key in a `TextArea`). `text` is the value at submit time.
  Submitted { id: String, text: String },
}

/// Per-field editing state kept in [`InteractionState::text_edits`].
#[derive(Debug, Clone, PartialEq, Default)]
pub struct TextEditState {
  /// Text, cursor, selection and undo history.
  pub editor: TextEditor,
  /// Vertical scroll inside a text area.
  pub scroll_y: f32,
  /// Horizontal scroll inside a single-line input.
  pub scroll_x: f32,
  /// The pointer is held down for a drag selection.
  pub dragging: bool,
  last_click_ms: u64,
  last_click_pos: Vec2,
  click_count: u8,
}

impl TextEditState {
  /// State for `value`, multi-line or not, with the cursor at the end.
  pub fn new(value: &str, multiline: bool) -> Self {
    let mut editor =
      if multiline { TextEditor::new() } else { TextEditor::single_line() };
    editor.set_text(value);
    Self { editor, ..Default::default() }
  }

  /// Makes the editor follow `value` if the application changed it.
  pub fn sync(&mut self, value: &str) {
    if self.editor.text() != value {
      self.editor.set_text(value);
    }
  }
}

/// A pointer event for text fields.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PointerEvent {
  /// Primary button pressed at `pos` (logical window coordinates).
  /// `time_ms` is any monotonic clock in milliseconds; it is used to
  /// detect double and triple clicks.
  Down { pos: Vec2, mods: Modifiers, time_ms: u64 },
  /// Pointer moved.
  Move { pos: Vec2 },
  /// Primary button released.
  Up { pos: Vec2 },
}

/// Settings of the text field being edited, copied out of the widget.
struct FieldInfo {
  id: String,
  multiline: bool,
  font_size: f32,
  face: FontFace,
  line_height: f32,
  padding: f32,
  read_only: bool,
  submit: SubmitMode,
  clear_on_submit: bool,
  width: f32,
  height: f32,
  /// Long lines wrap (text areas); otherwise they scroll sideways.
  wrap: bool,
  line_numbers: bool,
  indent_guides: bool,
  /// Width of the line number gutter, 0 without one.
  gutter: f32,
  highlighter: TextHighlighter,
}

fn field_info(w: &Widget) -> Option<FieldInfo> {
  match w {
    Widget::TextArea {
      id,
      value,
      font_size,
      monospace,
      font,
      style,
      read_only,
      submit,
      clear_on_submit,
      wrap,
      line_numbers,
      indent_guides,
      highlighter,
      bounds,
      ..
    } => {
      let face = area_face(font.as_deref(), *monospace);
      let size = effective_size(*font_size);
      let gutter =
        if *line_numbers { gutter_width(value, face, size) } else { 0.0 };
      Some(FieldInfo {
        id: id.clone(),
        multiline: true,
        font_size: size,
        face,
        line_height: style.line_height,
        padding: style.padding,
        read_only: *read_only,
        submit: *submit,
        clear_on_submit: *clear_on_submit,
        width: bounds.width,
        height: bounds.height,
        wrap: *wrap,
        line_numbers: *line_numbers,
        indent_guides: *indent_guides,
        gutter,
        highlighter: highlighter.clone(),
      })
    }
    Widget::TextInput { id, font_size, style, bounds, .. } => {
      Some(FieldInfo {
        id: id.clone(),
        multiline: false,
        font_size: effective_size(*font_size),
        face: FontFace::from_name(style.font.as_deref()),
        line_height: 1.2,
        padding: INPUT_PADDING,
        read_only: false,
        submit: SubmitMode::Enter,
        clear_on_submit: false,
        width: bounds.width,
        height: bounds.height,
        wrap: false,
        line_numbers: false,
        indent_guides: false,
        gutter: 0.0,
        highlighter: TextHighlighter::none(),
      })
    }
    _ => None,
  }
}

/// The face of a text area: its `font` by name, else the monospace
/// family (`fonts::set_mono_family`) or Liberation Sans.
fn area_face(font: Option<&str>, monospace: bool) -> FontFace {
  match font {
    Some(name) => FontFace::from_name(Some(name)),
    None if monospace => FontFace::from_flags(true, false, false),
    None => FontFace::Sans,
  }
}

/// Space between the line numbers and the text.
const GUTTER_GAP: f32 = 12.0;

/// Width of the line number gutter for `text`: room for the largest
/// number (at least two digits) and a gap.
fn gutter_width(text: &str, face: FontFace, size: f32) -> f32 {
  let lines = text.bytes().filter(|&b| b == b'\n').count() + 1;
  let digits = lines.to_string().len().max(2);
  fonts::measure(face, size, "0") * digits as f32 + GUTTER_GAP
}

const INPUT_PADDING: f32 = 8.0;

fn effective_size(size: f32) -> f32 {
  if size > 0.0 {
    size
  } else {
    14.0
  }
}

impl FieldInfo {
  /// Width the text has, between the gutter and the scrollbar.
  fn inner_width(&self) -> f32 {
    if self.multiline {
      (self.width - self.padding * 2.0 - SCROLLBAR_GUTTER - self.gutter)
        .max(1.0)
    } else {
      (self.width - self.padding * 2.0).max(1.0)
    }
  }

  fn inner_height(&self) -> f32 {
    (self.height - self.padding * 2.0).max(1.0)
  }

  /// Width text wraps at, 0 for none.
  fn wrap_width(&self) -> f32 {
    if self.multiline && self.wrap {
      self.inner_width()
    } else {
      0.0
    }
  }

  /// Left edge of the text, relative to the field, before scrolling.
  fn text_left(&self) -> f32 {
    self.padding + self.gutter
  }

  /// `text` laid out and coloured, cached per field.
  fn prepare(&self, text: &str) -> Rc<Prepared> {
    prepare(self, text)
  }

  fn line_box(&self) -> f32 {
    layout_plain("", self.face, self.font_size, 0.0, self.line_height).height
  }

  /// How far the text can scroll: right, down.
  fn max_scroll(&self, layout: &TextLayout) -> Vec2 {
    if self.multiline {
      let x = if self.wrap {
        0.0
      } else {
        (layout.width + 2.0 - self.inner_width()).max(0.0)
      };
      Vec2::new(x, (layout.height - self.inner_height()).max(0.0))
    } else {
      Vec2::new((layout.width - self.inner_width() + 2.0).max(0.0), 0.0)
    }
  }

  /// Window position of the text's layout origin for a field at `pos`
  /// scrolled by `scroll` (clamped here).
  fn origin(&self, pos: Vec2, scroll: Vec2, layout: &TextLayout) -> Vec2 {
    let max = self.max_scroll(layout);
    let s = scroll.clamp(Vec2::ZERO, max);
    if self.multiline {
      pos + Vec2::new(self.text_left() - s.x, self.padding - s.y)
    } else {
      let top = (self.height - layout.height) * 0.5;
      pos + Vec2::new(self.padding - s.x, top)
    }
  }
}

// ── Layout and highlight cache ───────────────────────────────────────

/// What a text is laid out with; a change means laying it out again.
#[derive(Clone, PartialEq)]
struct PrepKey {
  face: FontFace,
  size: f32,
  wrap: f32,
  line_height: f32,
  /// Fonts added to the table can change how text measures.
  generation: u64,
  highlighter: TextHighlighter,
}

/// A text laid out for drawing and editing, with its colours.
pub(crate) struct Prepared {
  text: String,
  key: PrepKey,
  layout: TextLayout,
  /// Byte ranges of the text and the face each is set in, in order,
  /// covering the text (bold and italic highlights get their faces).
  faces: Vec<(usize, usize, FontFace)>,
  /// Highlight colours over the whole text, in order, not overlapping.
  colors: Vec<StyledRange>,
}

impl Prepared {
  /// The runs the layout was made from.
  fn runs<'a>(&self, text: &'a str) -> Vec<Run<'a>> {
    self
      .faces
      .iter()
      .map(|&(s, e, face)| Run::new(&text[s..e], face, self.key.size))
      .collect()
  }
}

struct CacheEntry {
  prepared: Rc<Prepared>,
  highlight: HighlightCache,
  lines: LineCache,
  used: u64,
}

/// A hard line's text (with its newline) and the faces in it, relative
/// to the line.
type LineKey = (String, Vec<(usize, usize, FontFace)>);

/// Layouts of single hard lines from the last build, so an edit lays
/// out only the lines it changed.
#[derive(Default)]
struct LineCache {
  /// Face, size, wrap width, line height and font generation the
  /// layouts were made with.
  params: Option<(FontFace, f32, f32, f32, u64)>,
  layouts: HashMap<LineKey, Rc<TextLayout>>,
}

#[derive(Default)]
struct Cache {
  entries: HashMap<String, CacheEntry>,
  clock: u64,
}

/// Fields remembered at most; the least recently used is dropped.
const CACHE_FIELDS: usize = 64;

thread_local! {
  static CACHE: RefCell<Cache> = RefCell::new(Cache::default());
}

#[cfg(test)]
thread_local! {
  /// Hard lines laid out (not taken from the line cache), for tests.
  static LAID_OUT: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

fn prepare(info: &FieldInfo, text: &str) -> Rc<Prepared> {
  let key = PrepKey {
    face: info.face,
    size: info.font_size,
    wrap: info.wrap_width(),
    line_height: info.line_height,
    generation: fonts::generation(),
    highlighter: info.highlighter.clone(),
  };
  CACHE.with(|cache| {
    let mut cache = cache.borrow_mut();
    cache.clock += 1;
    let now = cache.clock;
    if let Some(e) = cache.entries.get_mut(&info.id) {
      e.used = now;
      if e.prepared.key == key && e.prepared.text == text {
        return e.prepared.clone();
      }
    }
    if !cache.entries.contains_key(&info.id)
      && cache.entries.len() >= CACHE_FIELDS
    {
      let oldest = cache
        .entries
        .iter()
        .min_by_key(|(_, e)| e.used)
        .map(|(k, _)| k.clone());
      if let Some(k) = oldest {
        cache.entries.remove(&k);
      }
    }
    let (mut highlight, mut lines) = cache
      .entries
      .remove(&info.id)
      .map(|e| (e.highlight, e.lines))
      .unwrap_or_default();
    let prepared = Rc::new(build(info, text, key, &mut highlight, &mut lines));
    cache.entries.insert(
      info.id.clone(),
      CacheEntry { prepared: prepared.clone(), highlight, lines, used: now },
    );
    prepared
  })
}

/// Highlights (incrementally) and lays out `text`, reusing the layout
/// of every hard line that did not change.
fn build(
  info: &FieldInfo,
  text: &str,
  key: PrepKey,
  highlight: &mut HighlightCache,
  line_cache: &mut LineCache,
) -> Prepared {
  highlight.update(&key.highlighter, text);
  let colors =
    if key.highlighter.is_some() { highlight.flatten() } else { Vec::new() };
  // Faces by byte range: bold and italic highlights need their faces for
  // measuring. Ranges never cross a newline, so each hard line has runs
  // of its own and can be laid out on its own.
  let mut faces: Vec<(usize, usize, FontFace)> = Vec::new();
  let mut push = |s: usize, e: usize, face: FontFace| {
    let mut s = s;
    while s < e {
      let cut = text[s..e].find('\n').map_or(e, |i| s + i + 1);
      match faces.last_mut() {
        Some(last)
          if last.2 == face
            && last.1 == s
            && !text[last.0..last.1].ends_with('\n') =>
        {
          last.1 = cut
        }
        _ => faces.push((s, cut, face)),
      }
      s = cut;
    }
  };
  let mut at = 0;
  for r in &colors {
    push(at, r.start, info.face);
    let mut face = info.face;
    if r.style.bold {
      face = face.bolder();
    }
    if r.style.italic {
      face = face.italicized();
    }
    push(r.start, r.end, face);
    at = r.end;
  }
  push(at, text.len(), info.face);
  if faces.is_empty() {
    faces.push((0, text.len(), info.face));
  }
  let params = (key.face, key.size, key.wrap, key.line_height, key.generation);
  if line_cache.params != Some(params) {
    line_cache.layouts.clear();
    line_cache.params = Some(params);
  }
  let style = ParagraphStyle {
    default_size: key.size,
    line_height: key.line_height,
    ..Default::default()
  };
  let old = std::mem::take(&mut line_cache.layouts);
  let mut layout = TextLayout { len: text.len(), ..Default::default() };
  let mut y = 0.0;
  let mut fi = 0;
  let mut line_start = 0;
  while fi < faces.len() {
    // The runs of one hard line, newline included.
    let first = fi;
    while fi < faces.len() && !text[faces[fi].0..faces[fi].1].ends_with('\n') {
      fi += 1;
    }
    fi = (fi + 1).min(faces.len());
    let line_end = faces[fi - 1].1;
    let rel: Vec<(usize, usize, FontFace)> = faces[first..fi]
      .iter()
      .map(|&(s, e, f)| (s - line_start, e - line_start, f))
      .collect();
    let lkey = (text[line_start..line_end].to_string(), rel);
    let part = match old.get(&lkey) {
      Some(l) => l.clone(),
      None => {
        #[cfg(test)]
        LAID_OUT.with(|n| n.set(n.get() + 1));
        let runs: Vec<Run> = faces[first..fi]
          .iter()
          .map(|&(s, e, face)| Run::new(&text[s..e], face, key.size))
          .collect();
        Rc::new(layout_runs(&runs, key.wrap, &style))
      }
    };
    // A line laid out with its newline ends in an empty line that
    // belongs to the next one.
    let ends_in_newline = text[..line_end].ends_with('\n');
    let keep = if ends_in_newline && part.lines.len() > 1 {
      part.lines.len() - 1
    } else {
      part.lines.len()
    };
    for l in &part.lines[..keep] {
      let mut l = l.clone();
      l.top += y;
      l.baseline += y;
      l.start += line_start;
      l.end += line_start;
      for f in &mut l.fragments {
        f.run += first;
        f.global_start += line_start;
      }
      layout.width = layout.width.max(l.width);
      layout.lines.push(l);
    }
    y = layout.lines.last().map_or(y, |l| l.top + l.height);
    line_cache.layouts.insert(lkey, part);
    line_start = line_end;
  }
  // Text ending in a newline has an empty last line.
  if text.ends_with('\n') || layout.lines.is_empty() {
    let runs = [Run::new("", info.face, key.size)];
    let empty = layout_runs(&runs, key.wrap, &style);
    for mut l in empty.lines {
      l.top += y;
      l.baseline += y;
      l.start = text.len();
      l.end = text.len();
      layout.lines.push(l);
    }
  }
  layout.height = layout.lines.last().map_or(0.0, |l| l.top + l.height);
  Prepared { text: text.to_string(), key, layout, faces, colors }
}

/// Lays out a text area's text at `width` (the full widget width).
pub fn text_area_layout(
  text: &str,
  font_size: f32,
  monospace: bool,
  style: &TextAreaStyle,
  width: f32,
) -> TextLayout {
  let face = FontFace::from_flags(monospace, false, false);
  let inner = (width - style.padding * 2.0 - SCROLLBAR_GUTTER).max(1.0);
  layout_plain(text, face, effective_size(font_size), inner, style.line_height)
}

/// Height a text area wants at `width`: its wrapped line count clamped
/// to `min_lines..=max_lines`, plus padding.
pub fn text_area_height(
  text: &str,
  font_size: f32,
  monospace: bool,
  style: &TextAreaStyle,
  min_lines: usize,
  max_lines: usize,
  width: f32,
) -> f32 {
  let layout = text_area_layout(text, font_size, monospace, style, width);
  let line = layout.lines.first().map(|l| l.height).unwrap_or(0.0);
  let min = min_lines.max(1);
  let max = max_lines.max(min);
  let lines = layout.lines.len().clamp(min, max);
  style.padding * 2.0 + line * lines as f32
}

/// Height `widget` (a `Widget::TextArea`) wants at `width`, with all its
/// settings (font, gutter, wrapping): its visual line count clamped to
/// `min_lines..=max_lines`, plus padding. A text area whose `min_lines`
/// equals `max_lines` is not laid out at all.
pub fn measure_text_area(widget: &Widget, width: f32) -> f32 {
  let Widget::TextArea { value, min_lines, max_lines, .. } = widget else {
    return 0.0;
  };
  let Some(mut info) = field_info(widget) else { return 0.0 };
  info.width = width;
  let line = info.line_box();
  let min = (*min_lines).max(1);
  let max = (*max_lines).max(min);
  let lines = if min == max {
    min
  } else {
    info.prepare(value).layout.lines.len().clamp(min, max)
  };
  info.padding * 2.0 + line * lines as f32
}

// ── Tree helpers ─────────────────────────────────────────────────────

/// Calls `f` with every widget and the origin of the coordinate space its
/// bounds are relative to, mirroring how `render_widget` offsets
/// children. Returning `false` from `f` skips the widget's children.
pub(crate) fn walk_with_origin<'a>(
  widget: &'a Widget,
  origin: Vec2,
  interaction: &InteractionState,
  f: &mut dyn FnMut(&'a Widget, Vec2) -> bool,
) {
  if !f(widget, origin) {
    return;
  }
  match widget {
    Widget::Container { id, scrollable, bounds, children, .. } => {
      let mut child_origin = origin + Vec2::new(bounds.x, bounds.y);
      // A container moved by an effect moves its children too.
      if let Some(e) = id.as_deref().and_then(|i| interaction.effect(i)) {
        child_origin += e.offset;
      }
      if *scrollable {
        child_origin -=
          crate::scrollbar::container_offset(widget, Some(interaction));
      }
      for child in children {
        walk_with_origin(child, child_origin, interaction, f);
      }
    }
    Widget::Tab { tabs, selected, .. } => {
      if let Some(tab) = tabs.get(*selected) {
        walk_with_origin(&tab.content, origin, interaction, f);
      }
    }
    Widget::VirtualList { bounds, items, state, .. } => {
      let list_origin = origin + Vec2::new(bounds.x, bounds.y);
      for i in state.visible_range() {
        if let Some(item) = items.get(i) {
          walk_with_origin(item, list_origin, interaction, f);
        }
      }
    }
    _ => {}
  }
}

/// Window-space bounds of the widget with `id` (as `Widget::id`
/// reports it), taking container offsets and scrolling into account.
pub fn absolute_bounds(
  root: &Widget,
  interaction: &InteractionState,
  id: &str,
) -> Option<crate::widget::WidgetBounds> {
  let mut out = None;
  walk_with_origin(root, Vec2::ZERO, interaction, &mut |w, origin| {
    if out.is_none() && w.id() == Some(id) {
      let b = w.bounds();
      out = Some(crate::widget::WidgetBounds {
        x: origin.x + b.x,
        y: origin.y + b.y,
        width: b.width,
        height: b.height,
      });
    }
    out.is_none()
  });
  out
}

/// Absolute rectangle (top-left, size) of the editable field with `id`.
fn field_rect(
  root: &Widget,
  interaction: &InteractionState,
  id: &str,
) -> Option<(Vec2, Vec2)> {
  let mut out = None;
  walk_with_origin(root, Vec2::ZERO, interaction, &mut |w, origin| {
    if out.is_some() {
      return false;
    }
    let wid = match w {
      Widget::TextArea { id, .. } | Widget::TextInput { id, .. } => Some(id),
      _ => None,
    };
    if wid.map(String::as_str) == Some(id) {
      let b = w.bounds();
      out = Some((origin + Vec2::new(b.x, b.y), Vec2::new(b.width, b.height)));
    }
    true
  });
  out
}

/// The editable field (text area or input) under `pos`, if any.
fn field_at(
  root: &Widget,
  interaction: &InteractionState,
  pos: Vec2,
) -> Option<(String, Vec2)> {
  let mut out = None;
  walk_with_origin(root, Vec2::ZERO, interaction, &mut |w, origin| {
    if let Widget::TextArea { id, .. } | Widget::TextInput { id, .. } = w {
      let b = w.bounds();
      let p = origin + Vec2::new(b.x, b.y);
      if pos.x >= p.x
        && pos.y >= p.y
        && pos.x <= p.x + b.width
        && pos.y <= p.y + b.height
      {
        out = Some((id.clone(), p));
      }
    }
    true
  });
  out
}

fn find_field_mut<'a>(
  root: &'a mut Widget,
  id: &str,
) -> Option<&'a mut Widget> {
  let is_match = matches!(
    &*root,
    Widget::TextArea { id: w, .. } | Widget::TextInput { id: w, .. } if w == id
  );
  if is_match {
    return Some(root);
  }
  match root {
    Widget::Container { children, .. } => {
      children.iter_mut().find_map(|c| find_field_mut(c, id))
    }
    Widget::Tab { tabs, selected, .. } => {
      tabs.get_mut(*selected).and_then(|t| find_field_mut(&mut t.content, id))
    }
    Widget::VirtualList { items, .. } => {
      items.iter_mut().find_map(|c| find_field_mut(c, id))
    }
    _ => None,
  }
}

fn field_value_mut(w: &mut Widget) -> Option<&mut String> {
  match w {
    Widget::TextArea { value, .. } | Widget::TextInput { value, .. } => {
      Some(value)
    }
    _ => None,
  }
}

/// Keeps the caret inside the visible part of the field.
fn scroll_to_caret(state: &mut TextEditState, info: &FieldInfo) {
  let text = state.editor.text().to_string();
  let prep = info.prepare(&text);
  let layout = &prep.layout;
  let runs = prep.runs(&text);
  let (line, x) = layout.caret(&runs, state.editor.cursor());
  if info.multiline {
    let l = &layout.lines[line];
    let view = info.inner_height();
    if l.top < state.scroll_y {
      state.scroll_y = l.top;
    } else if l.top + l.height > state.scroll_y + view + 0.01 {
      // (The tolerance keeps rounding from scrolling a field that is
      // exactly as tall as its text.)
      state.scroll_y = l.top + l.height - view;
    }
    let max = (layout.height - view).max(0.0);
    state.scroll_y = state.scroll_y.clamp(0.0, max);
    if info.wrap {
      state.scroll_x = 0.0;
      return;
    }
  }
  let view = info.inner_width() - 2.0;
  if x < state.scroll_x {
    state.scroll_x = x;
  } else if x > state.scroll_x + view {
    state.scroll_x = x - view;
  }
  let max = info.max_scroll(layout).x;
  state.scroll_x = state.scroll_x.clamp(0.0, max);
}

// ── Input routing ────────────────────────────────────────────────────

/// Sends a keyboard or IME event to the focused text field.
///
/// Returns `true` when the event was used. Unused events (Tab, Escape,
/// shortcuts the field does not know) return `false` so the application
/// can handle them. Changes and submits are queued as [`TextEvent`]s on
/// `interaction`.
pub fn handle_input_event(
  root: &mut Widget,
  interaction: &mut InteractionState,
  event: &InputEvent,
  clipboard: &mut dyn Clipboard,
) -> bool {
  let Some(id) = interaction.focused_id.clone() else { return false };
  if interaction.text_selections.contains_key(&id) {
    return markdown_key(root, interaction, event, clipboard);
  }
  if let Some(used) =
    crate::virtual_list::list_key(root, interaction, &id, event, clipboard)
  {
    return used;
  }
  let Some(widget) = find_field_mut(root, &id) else { return false };
  let Some(info) = field_info(widget) else { return false };
  let value = field_value_mut(widget).expect("field has a value");

  let state = interaction
    .text_edits
    .entry(id.clone())
    .or_insert_with(|| TextEditState::new(value, info.multiline));
  state.editor.multiline = info.multiline;
  state.sync(value);

  // Submit keys come first.
  if let InputEvent::Key { key: Key::Enter, mods, .. } = event {
    if info.submit.submits(*mods) {
      let text = state.editor.text().to_string();
      interaction.reset_caret_blink();
      interaction
        .text_events
        .push(TextEvent::Submitted { id: id.clone(), text });
      if info.clear_on_submit && !value.is_empty() {
        let state = interaction.text_edits.get_mut(&id).expect("state");
        state.editor.set_text("");
        state.scroll_y = 0.0;
        value.clear();
        interaction
          .text_events
          .push(TextEvent::Changed { id: id.clone(), text: String::new() });
      }
      return true;
    }
  }

  let text = state.editor.text().to_string();
  let prep = info.prepare(&text);
  let runs = prep.runs(&text);
  let line_h = info.line_box().max(1.0);
  let page_lines =
    ((info.inner_height() / line_h).floor() as usize).max(2) - 1;
  let edit_layout = EditLayout {
    layout: &prep.layout,
    runs: &runs,
    page_lines: page_lines.max(1),
  };

  let before = info.read_only.then(|| state.editor.clone());
  let mut result = state.editor.handle_event(
    event,
    if info.multiline { Some(&edit_layout) } else { None },
    clipboard,
  );
  if let Some(before) = before {
    if result.changed {
      // Read-only: keep the move, drop the edit.
      state.editor = before;
      result.changed = false;
    }
  }
  if result.changed {
    *value = state.editor.text().to_string();
    interaction
      .text_events
      .push(TextEvent::Changed { id: id.clone(), text: value.clone() });
  }
  if result.changed || result.moved {
    let state = interaction.text_edits.get_mut(&id).expect("state");
    scroll_to_caret(state, &info);
  }
  if result.handled {
    interaction.reset_caret_blink();
  }
  result.handled
}

/// Handles pointer input for text fields: click to place the caret,
/// Shift+click to extend, double-click for a word, triple-click for a
/// line, and drag to select. Pressing on a field focuses it.
///
/// Scrollbars of text areas, `VirtualList`s and scrollable containers
/// come first: a press on one drags its thumb or pages, and the bar
/// keeps the pointer until the release (see [`crate::scrollbar`]).
///
/// Returns `true` when a text field used the event.
pub fn handle_pointer_event(
  root: &Widget,
  interaction: &mut InteractionState,
  event: PointerEvent,
) -> bool {
  // A scrollbar under the pointer, or one that holds it, comes first.
  let now = std::time::Instant::now();
  match event {
    PointerEvent::Down { pos, .. }
      if crate::scrollbar::pointer_down(root, interaction, pos, now) =>
    {
      return true;
    }
    PointerEvent::Move { pos } => {
      if let Some(used) =
        crate::scrollbar::pointer_move(root, interaction, pos, now)
      {
        return used;
      }
    }
    PointerEvent::Up { .. } if crate::scrollbar::pointer_up(interaction) => {
      return true;
    }
    _ => {}
  }
  match event {
    PointerEvent::Down { pos, mods, time_ms } => {
      let Some((id, origin)) = field_at(root, interaction, pos) else {
        if let Some(used) =
          crate::virtual_list::list_pointer(root, interaction, event)
        {
          return used;
        }
        interaction.list_selections.clear();
        return markdown_pointer(root, interaction, event);
      };
      interaction.text_selections.clear();
      interaction.list_selections.clear();
      let Some(widget) = find_field(root, &id) else { return false };
      let Some(info) = field_info(widget) else { return false };
      let value = field_value(widget);
      interaction.focused_id = Some(id.clone());
      let state = interaction
        .text_edits
        .entry(id.clone())
        .or_insert_with(|| TextEditState::new(value, info.multiline));
      state.sync(value);
      let offset = offset_at_point(state, &info, origin, pos);
      if info.line_numbers && pos.x < origin.x + info.text_left() {
        // A click on a line number selects the line, newline included.
        let text = state.editor.text();
        let (s, e) = line_range(text, offset);
        let e = if e < text.len() { e + 1 } else { e };
        if mods.shift {
          // Extend the selection to take in the whole line.
          let to = if s >= state.editor.cursor() { e } else { s };
          state.editor.set_cursor(to, true);
        } else {
          state.editor.select_range(s, e);
        }
        state.click_count = 0;
        state.dragging = false;
        interaction.reset_caret_blink();
        return true;
      }

      let near = (pos - state.last_click_pos).length() < 5.0;
      let quick = time_ms.saturating_sub(state.last_click_ms) < 450;
      state.click_count =
        if near && quick { (state.click_count % 3) + 1 } else { 1 };
      state.last_click_ms = time_ms;
      state.last_click_pos = pos;

      let text = state.editor.text().to_string();
      match state.click_count {
        2 => {
          let (s, e) = word_range(&text, offset);
          state.editor.select_range(s, e);
        }
        3 => {
          let (s, e) = line_range(&text, offset);
          state.editor.select_range(s, e);
        }
        _ => state.editor.set_cursor(offset, mods.shift),
      }
      state.dragging = state.click_count == 1;
      interaction.reset_caret_blink();
      true
    }
    PointerEvent::Move { pos } => {
      let Some(id) = interaction
        .text_edits
        .iter()
        .find(|(_, s)| s.dragging)
        .map(|(k, _)| k.clone())
      else {
        if let Some(used) =
          crate::virtual_list::list_pointer(root, interaction, event)
        {
          return used;
        }
        return markdown_pointer(root, interaction, event);
      };
      let Some((origin, _)) = field_rect(root, interaction, &id) else {
        return false;
      };
      let Some(info) = find_field(root, &id).and_then(field_info) else {
        return false;
      };
      let state = interaction.text_edits.get_mut(&id).expect("state");
      let offset = offset_at_point(state, &info, origin, pos);
      state.editor.set_cursor(offset, true);
      scroll_to_caret(state, &info);
      interaction.reset_caret_blink();
      true
    }
    PointerEvent::Up { .. } => {
      let mut any = markdown_pointer(root, interaction, event);
      any |= crate::virtual_list::list_pointer(root, interaction, event)
        .unwrap_or(false);
      for s in interaction.text_edits.values_mut() {
        any |= s.dragging;
        s.dragging = false;
      }
      any
    }
  }
}

fn find_field<'a>(root: &'a Widget, id: &str) -> Option<&'a Widget> {
  let mut out = None;
  walk_with_origin(
    root,
    Vec2::ZERO,
    &InteractionState::default(),
    &mut |w, _| {
      if out.is_none() {
        if let Widget::TextArea { id: wid, .. }
        | Widget::TextInput { id: wid, .. } = w
        {
          if wid == id {
            out = Some(w);
          }
        }
      }
      out.is_none()
    },
  );
  out
}

fn field_value(w: &Widget) -> &str {
  match w {
    Widget::TextArea { value, .. } | Widget::TextInput { value, .. } => value,
    _ => "",
  }
}

/// The text offset under `pos` in the field at `origin`; points over
/// the gutter map to the start of the line.
fn offset_at_point(
  state: &TextEditState,
  info: &FieldInfo,
  origin: Vec2,
  pos: Vec2,
) -> usize {
  let text = state.editor.text();
  let prep = info.prepare(text);
  let runs = prep.runs(text);
  let scroll = Vec2::new(state.scroll_x, state.scroll_y);
  let local = pos - info.origin(origin, scroll, &prep.layout);
  prep.layout.offset_at(&runs, local.x, local.y)
}

// ── Read-only rich text selection ────────────────────────────────────

/// The `Markdown` widget with an id under `pos`, and `pos` relative to
/// it.
fn markdown_at<'a>(
  root: &'a Widget,
  interaction: &InteractionState,
  pos: Vec2,
) -> Option<(&'a Widget, String, Vec2)> {
  let mut out = None;
  walk_with_origin(root, Vec2::ZERO, interaction, &mut |w, origin| {
    if let Widget::Markdown { id: Some(id), bounds, .. } = w {
      let p = origin + Vec2::new(bounds.x, bounds.y);
      if pos.x >= p.x
        && pos.y >= p.y
        && pos.x <= p.x + bounds.width
        && pos.y <= p.y + bounds.height
      {
        out = Some((w, id.clone(), pos - p));
      }
    }
    true
  });
  out
}

/// Whether `pos` is over text that can be selected with the mouse: a
/// `Markdown` widget with an id, or a Markdown message in a
/// `VirtualList`.
pub fn selectable_text_at(
  root: &Widget,
  interaction: &InteractionState,
  pos: Vec2,
) -> bool {
  markdown_at(root, interaction, pos).is_some()
    || crate::virtual_list::selectable_at(root, interaction, pos)
}

fn find_by_id<'a>(
  root: &'a Widget,
  interaction: &InteractionState,
  id: &str,
) -> Option<(&'a Widget, Vec2)> {
  let mut out = None;
  walk_with_origin(root, Vec2::ZERO, interaction, &mut |w, origin| {
    if out.is_none() && w.id() == Some(id) {
      let b = w.bounds();
      out = Some((w, origin + Vec2::new(b.x, b.y)));
    }
    out.is_none()
  });
  out
}

fn markdown_pointer(
  root: &Widget,
  interaction: &mut InteractionState,
  event: PointerEvent,
) -> bool {
  use crate::markdown::DocSelection;
  match event {
    PointerEvent::Down { pos, mods, time_ms } => {
      let Some((w, id, local)) = markdown_at(root, interaction, pos) else {
        interaction.text_selections.clear();
        return false;
      };
      let Widget::Markdown { cache, .. } = w else { return false };
      let doc = cache.0.borrow();
      let Some(p) = doc.position_at(local) else { return false };
      let double = interaction.check_double_click(&id, time_ms);
      interaction.text_selections.retain(|k, _| *k == id);
      interaction.focused_id = Some(id.clone());
      let sel = interaction.text_selections.entry(id).or_default();
      if double {
        let (a, b) = doc.word_at(p);
        *sel = DocSelection { anchor: a, cursor: b, dragging: false };
      } else if mods.shift {
        sel.cursor = p;
        sel.dragging = true;
      } else {
        *sel = DocSelection { anchor: p, cursor: p, dragging: true };
      }
      true
    }
    PointerEvent::Move { pos } => {
      let Some(id) = interaction
        .text_selections
        .iter()
        .find(|(_, s)| s.dragging)
        .map(|(k, _)| k.clone())
      else {
        return false;
      };
      let Some((Widget::Markdown { cache, .. }, origin)) =
        find_by_id(root, interaction, &id)
      else {
        return false;
      };
      let Some(p) = cache.0.borrow().position_at(pos - origin) else {
        return false;
      };
      if let Some(sel) = interaction.text_selections.get_mut(&id) {
        sel.cursor = p;
      }
      true
    }
    PointerEvent::Up { .. } => {
      let mut any = false;
      for s in interaction.text_selections.values_mut() {
        any |= s.dragging;
        s.dragging = false;
      }
      any
    }
  }
}

/// Copy, select-all and Escape for a focused `Markdown` widget.
fn markdown_key(
  root: &Widget,
  interaction: &mut InteractionState,
  event: &InputEvent,
  clipboard: &mut dyn Clipboard,
) -> bool {
  use crate::markdown::{DocPos, DocSelection};
  let Some(id) = interaction.focused_id.clone() else { return false };
  let Some((Widget::Markdown { cache, .. }, _)) =
    find_by_id(root, interaction, &id)
  else {
    return false;
  };
  let InputEvent::Key { key, mods, .. } = event else { return false };
  let doc = cache.0.borrow();
  match key {
    Key::Character(c) if mods.command() && c == "c" => {
      if let Some(sel) = interaction.text_selections.get(&id) {
        if !sel.is_empty() {
          clipboard.set_text(&doc.text_between(sel.anchor, sel.cursor));
        }
      }
      true
    }
    Key::Insert if mods.ctrl => {
      if let Some(sel) = interaction.text_selections.get(&id) {
        clipboard.set_text(&doc.text_between(sel.anchor, sel.cursor));
      }
      true
    }
    Key::Character(c) if mods.command() && c == "a" => {
      let end = doc.end_position();
      interaction.text_selections.insert(
        id,
        DocSelection {
          anchor: DocPos::default(),
          cursor: end,
          dragging: false,
        },
      );
      true
    }
    Key::Escape => interaction.text_selections.remove(&id).is_some(),
    _ => false,
  }
}

// ── Context menu ─────────────────────────────────────────────────────

/// Context menu action: copy the selection.
pub const COPY_ACTION: &str = "text:copy";
/// Context menu action: select all text of the widget.
pub const SELECT_ALL_ACTION: &str = "text:select_all";
/// Context menu action: copy the code block under the pointer.
pub const COPY_CODE_ACTION: &str = "text:copy_code";

/// The Markdown widget under `pos` (a message in a list, or a widget
/// with an id) and the window position of its top-left corner.
fn markdown_under<'a>(
  root: &'a Widget,
  interaction: &InteractionState,
  pos: Vec2,
) -> Option<(&'a Widget, Vec2)> {
  crate::virtual_list::markdown_in_list_at(root, interaction, pos).or_else(
    || {
      markdown_at(root, interaction, pos).map(|(w, _, local)| (w, pos - local))
    },
  )
}

/// The code of the code block under `pos`, if any.
pub fn code_block_at(
  root: &Widget,
  interaction: &InteractionState,
  pos: Vec2,
) -> Option<String> {
  let (w, origin) = markdown_under(root, interaction, pos)?;
  let Widget::Markdown { cache, .. } = w else { return None };
  let doc = cache.0.borrow();
  doc.code_block_at(pos - origin).map(str::to_string)
}

/// Prepares a right-click menu at `pos`: focuses the text field,
/// transcript or Markdown widget under the pointer (keeping its
/// selection if it already had focus) and returns the entries that
/// apply: "Copy" when something is selected, "Select all", and "Copy
/// code block" over a code block. Empty when there is no text under the
/// pointer. Show them with `overlay::ContextMenu` and run the chosen
/// one with [`handle_context_action`].
pub fn context_menu_at(
  root: &Widget,
  interaction: &mut InteractionState,
  pos: Vec2,
) -> Vec<crate::overlay::MenuItem> {
  use crate::overlay::MenuItem;
  let copy = || MenuItem::new("Copy", COPY_ACTION);
  let select_all = || MenuItem::new("Select all", SELECT_ALL_ACTION);
  let mut items = Vec::new();
  if let Some((id, _)) = field_at(root, interaction, pos) {
    if interaction.focused_id.as_deref() != Some(id.as_str()) {
      interaction.focused_id = Some(id.clone());
    }
    interaction.text_selections.clear();
    interaction.list_selections.clear();
    let selected = interaction
      .text_edits
      .get(&id)
      .and_then(|s| s.editor.selection())
      .is_some_and(|(a, b)| a != b);
    if selected {
      items.push(copy());
    }
    items.push(select_all());
    return items;
  }
  if let Some((Widget::VirtualList { id, .. }, _)) =
    crate::virtual_list::list_at(root, interaction, pos)
  {
    interaction.focused_id = Some(id.clone());
    interaction.text_selections.clear();
    interaction.list_selections.retain(|k, _| k == id);
    if interaction.list_selections.get(id).is_some_and(|s| !s.is_empty()) {
      items.push(copy());
    }
    items.push(select_all());
  } else if let Some((_, id, _)) = markdown_at(root, interaction, pos) {
    interaction.focused_id = Some(id.clone());
    interaction.list_selections.clear();
    interaction.text_selections.retain(|k, _| *k == id);
    // An entry makes key presses (Ctrl+A, Ctrl+C) reach the widget.
    let sel = interaction.text_selections.entry(id).or_default();
    if !sel.is_empty() {
      items.push(copy());
    }
    items.push(select_all());
  } else {
    return items;
  }
  if code_block_at(root, interaction, pos).is_some() {
    items.push(MenuItem::new("Copy code block", COPY_CODE_ACTION));
  }
  items
}

/// Runs a context menu entry from [`context_menu_at`]. `pos` is where
/// the menu was opened. Returns whether `action` was one of them.
pub fn handle_context_action(
  root: &mut Widget,
  interaction: &mut InteractionState,
  action: &str,
  pos: Vec2,
  clipboard: &mut dyn Clipboard,
) -> bool {
  let key = |c| InputEvent::key(Key::char(c), Modifiers::COMMAND);
  match action {
    COPY_ACTION => {
      handle_input_event(root, interaction, &key('c'), clipboard);
      true
    }
    SELECT_ALL_ACTION => {
      handle_input_event(root, interaction, &key('a'), clipboard);
      true
    }
    COPY_CODE_ACTION => {
      if let Some(code) = code_block_at(root, interaction, pos) {
        clipboard.set_text(&code);
      }
      true
    }
    _ => false,
  }
}

/// Scrolls whatever is under `pos`: a text area with overflowing text, a
/// `VirtualList`, or a scrollable container (innermost first). `delta` is
/// in logical pixels, positive to scroll content down (towards the end).
///
/// Returns `true` when something scrolled.
pub fn scroll_at(
  root: &mut Widget,
  interaction: &mut InteractionState,
  pos: Vec2,
  delta: Vec2,
) -> bool {
  enum Target {
    Area(String),
    List(String),
    Container(String),
  }
  let mut target = None;
  walk_with_origin(root, Vec2::ZERO, interaction, &mut |w, origin| {
    let b = w.bounds();
    let p = origin + Vec2::new(b.x, b.y);
    let inside = pos.x >= p.x
      && pos.y >= p.y
      && pos.x <= p.x + b.width
      && pos.y <= p.y + b.height;
    if !inside {
      // Children of a clipped container cannot be under the pointer.
      return !matches!(w, Widget::Container { scrollable: true, .. });
    }
    match w {
      Widget::TextArea { id, .. } => target = Some(Target::Area(id.clone())),
      Widget::VirtualList { id, .. } => {
        target = Some(Target::List(id.clone()))
      }
      Widget::Container { id: Some(id), scrollable: true, .. } => {
        target = Some(Target::Container(id.clone()))
      }
      _ => {}
    }
    true
  });
  match target {
    Some(Target::Area(id)) => {
      let Some(widget) = find_field_mut(root, &id) else { return false };
      let Some(info) = field_info(widget) else { return false };
      let value = field_value(widget).to_string();
      let max = info.max_scroll(&info.prepare(&value).layout);
      if max.x <= 0.0 && max.y <= 0.0 {
        return false;
      }
      let state = interaction
        .text_edits
        .entry(id)
        .or_insert_with(|| TextEditState::new(&value, true));
      let old = Vec2::new(state.scroll_x, state.scroll_y);
      state.scroll_y = (state.scroll_y + delta.y).clamp(0.0, max.y);
      state.scroll_x = (state.scroll_x + delta.x).clamp(0.0, max.x);
      Vec2::new(state.scroll_x, state.scroll_y) != old
    }
    Some(Target::List(id)) => {
      crate::virtual_list::scroll_list(root, &id, delta.y)
    }
    Some(Target::Container(id)) => {
      // As far as the content goes, the same limits the scrollbar has.
      let mut max = Vec2::ZERO;
      walk_with_origin(root, Vec2::ZERO, interaction, &mut |w, _| {
        if w.id() == Some(id.as_str()) {
          max = crate::scrollbar::max_scroll(w);
        }
        true
      });
      let e = interaction.scroll_offsets.entry(id).or_insert(Vec2::ZERO);
      let old = e.clamp(Vec2::ZERO, max);
      *e = (old + delta).clamp(Vec2::ZERO, max);
      *e != old
    }
    None => false,
  }
}

// ── Rendering ────────────────────────────────────────────────────────

/// Text, cursor and selection to draw, with any IME composition spliced
/// in at the cursor.
struct Display {
  text: String,
  cursor: usize,
  selection: Option<(usize, usize)>,
  preedit: Option<(usize, usize)>,
  scroll: Vec2,
}

fn display_for(value: &str, state: Option<&TextEditState>) -> Display {
  match state {
    Some(s) if s.editor.text() == value => {
      let cursor = s.editor.cursor();
      match &s.editor.preedit {
        Some(p) => {
          let mut text = String::with_capacity(value.len() + p.text.len());
          text.push_str(&value[..cursor]);
          text.push_str(&p.text);
          text.push_str(&value[cursor..]);
          let caret = cursor + p.cursor.map(|c| c.0).unwrap_or(p.text.len());
          Display {
            text,
            cursor: caret.min(cursor + p.text.len()),
            selection: None,
            preedit: Some((cursor, cursor + p.text.len())),
            scroll: Vec2::new(s.scroll_x, s.scroll_y),
          }
        }
        None => Display {
          text: value.to_string(),
          cursor,
          selection: s.editor.selection(),
          preedit: None,
          scroll: Vec2::new(s.scroll_x, s.scroll_y),
        },
      }
    }
    Some(s) => Display {
      text: value.to_string(),
      cursor: value.len(),
      selection: None,
      preedit: None,
      scroll: Vec2::new(s.scroll_x, s.scroll_y),
    },
    None => Display {
      text: value.to_string(),
      cursor: value.len(),
      selection: None,
      preedit: None,
      scroll: Vec2::ZERO,
    },
  }
}

struct FieldColors {
  text: Color,
  placeholder: Color,
  cursor: Color,
  selection: Color,
}

/// Where a field is drawn and what of it is visible.
struct Frame {
  /// Layout origin in window coordinates (after scrolling).
  origin: Vec2,
  /// Clip rectangle of the text (top-left, size).
  clip: (Vec2, Vec2),
}

/// Draws text, selection, IME underline and caret of a field, and for
/// a text area the current line, indent guides and highlight colours.
#[allow(clippy::too_many_arguments)]
fn draw_field_text(
  ctx: &mut RenderContext,
  d: &Display,
  prep: &Prepared,
  placeholder: &str,
  info: &FieldInfo,
  colors: &FieldColors,
  frame: &Frame,
  focused: bool,
  extras: Option<&TextAreaStyle>,
) {
  let (origin, clip) = (frame.origin, frame.clip);
  let scissor =
    paint::scissor_for(ctx, clip.0.x, clip.0.y, clip.1.x, clip.1.y);
  ctx.push_scissor(Some(scissor));
  let visible = (clip.0.y, clip.0.y + clip.1.y);
  let layout = &prep.layout;
  let runs = prep.runs(&d.text);

  if let Some(style) = extras {
    if focused && style.current_line_color.3 > 0.0 {
      for line in current_lines(layout, &d.text, d.cursor) {
        paint::fill_rect(
          ctx,
          clip.0.x,
          origin.y + line.top,
          clip.1.x,
          line.height,
          style.current_line_color,
          0.0,
        );
      }
    }
    if info.indent_guides && style.indent_guide_color.3 > 0.0 {
      draw_indent_guides(ctx, &d.text, prep, info, style, origin, visible);
    }
  }
  if d.text.is_empty() && !placeholder.is_empty() {
    let ph = layout_plain(
      placeholder,
      info.face,
      info.font_size,
      info.wrap_width(),
      info.line_height,
    );
    let runs = [Run::new(placeholder, info.face, info.font_size)];
    paint::draw_layout(
      ctx,
      origin,
      &ph,
      &runs,
      &[RunPaint::color(colors.placeholder)],
      visible,
    );
  }
  if focused {
    if let Some((s, e)) = d.selection {
      for r in layout.selection_rects(&runs, s, e) {
        paint::fill_rect(
          ctx,
          origin.x + r.x,
          origin.y + r.y,
          r.width,
          r.height,
          colors.selection,
          2.0,
        );
      }
    }
  }
  if prep.colors.is_empty() {
    let paints = vec![RunPaint::color(colors.text); runs.len()];
    paint::draw_layout(ctx, origin, layout, &runs, &paints, visible);
  } else {
    draw_highlighted(ctx, &d.text, prep, &runs, colors.text, origin, visible);
  }
  let m = fonts::line_metrics(info.face, info.font_size);
  if let Some((s, e)) = d.preedit {
    for r in layout.selection_rects(&runs, s, e) {
      let line = &layout.lines[layout.line_of(s.max(e.min(s + 1)))];
      let y = origin.y + line.baseline + m.descent * 0.5;
      paint::fill_rect(ctx, origin.x + r.x, y, r.width, 1.5, colors.text, 0.0);
    }
  }
  let caret_on = ctx
    .interaction
    .map(|i| i.caret_visible_at(std::time::Instant::now()))
    .unwrap_or(true);
  if focused && caret_on {
    let (line, x) = layout.caret(&runs, d.cursor);
    let l = &layout.lines[line];
    let top = origin.y + l.baseline - m.ascent;
    paint::fill_rect(
      ctx,
      (origin.x + x - 0.75).round(),
      top,
      1.5,
      m.ascent + m.descent,
      colors.cursor,
      0.0,
    );
  }
  ctx.pop_scissor();
}

/// The visual lines of the hard line (between newlines) holding
/// `cursor`.
fn current_lines<'a>(
  layout: &'a TextLayout,
  text: &str,
  cursor: usize,
) -> impl Iterator<Item = &'a crate::text_layout::TextLine> {
  let (s, e) = line_range(text, cursor);
  layout.lines.iter().filter(move |l| l.start >= s && l.start <= e)
}

/// Whether visual line `i` starts a hard line (is not a wrapped
/// continuation).
fn starts_line(layout: &TextLayout, text: &str, i: usize) -> bool {
  let start = layout.lines[i].start;
  i == 0 || start == 0 || text.as_bytes().get(start - 1) == Some(&b'\n')
}

/// Leading whitespace of a hard line in columns (a tab is four), or
/// `None` for a blank line.
fn indent_columns(line: &str) -> Option<usize> {
  let mut cols = 0;
  for c in line.chars() {
    match c {
      ' ' => cols += 1,
      '\t' => cols += 4 - cols % 4,
      _ => return Some(cols),
    }
  }
  None
}

/// Faint vertical lines at every indent level of the visible lines. A
/// blank line continues the guides of the lines around it.
fn draw_indent_guides(
  ctx: &mut RenderContext,
  text: &str,
  prep: &Prepared,
  info: &FieldInfo,
  style: &TextAreaStyle,
  origin: Vec2,
  visible: (f32, f32),
) {
  let unit = style.indent_width.max(1);
  let space = fonts::measure(info.face, info.font_size, " ");
  // Indent of the hard line starting at byte `s`, looking past blank
  // lines (at most 50 each way) for a blank one.
  let indent_at = |s: usize| -> usize {
    let line = &text[s..text[s..].find('\n').map_or(text.len(), |i| s + i)];
    if let Some(cols) = indent_columns(line) {
      return cols;
    }
    let mut up = None;
    let mut at = s;
    for _ in 0..50 {
      if at == 0 {
        break;
      }
      let ps = text[..at - 1].rfind('\n').map_or(0, |i| i + 1);
      if let Some(c) = indent_columns(&text[ps..at - 1]) {
        up = Some(c);
        break;
      }
      at = ps;
    }
    let mut down = None;
    let mut at = s + line.len();
    for _ in 0..50 {
      if at >= text.len() {
        break;
      }
      let ns = at + 1;
      let ne = text[ns..].find('\n').map_or(text.len(), |i| ns + i);
      if let Some(c) = indent_columns(&text[ns..ne]) {
        down = Some(c);
        break;
      }
      at = ne;
    }
    up.unwrap_or(0).min(down.unwrap_or(0))
  };
  let layout = &prep.layout;
  let mut cols = 0;
  for (i, line) in layout.lines.iter().enumerate() {
    let top = origin.y + line.top;
    let starts = starts_line(layout, text, i);
    if starts {
      cols = 0;
    }
    if top > visible.1 {
      break;
    }
    if top + line.height < visible.0 {
      continue;
    }
    if starts || cols == 0 {
      let s = text[..line.start].rfind('\n').map_or(0, |i| i + 1);
      cols = indent_at(s);
    }
    let mut c = 0;
    while c < cols {
      let x = (origin.x + c as f32 * space).round() + 0.5;
      paint::fill_rect(
        ctx,
        x,
        top,
        1.0,
        line.height,
        style.indent_guide_color,
        0.0,
      );
      c += unit;
    }
  }
}

/// Draws a laid-out text with highlight colours: each fragment is cut
/// where the colour changes.
fn draw_highlighted(
  ctx: &mut RenderContext,
  text: &str,
  prep: &Prepared,
  runs: &[Run],
  base: Color,
  origin: Vec2,
  visible: (f32, f32),
) {
  let colors = &prep.colors;
  for line in &prep.layout.lines {
    let top = origin.y + line.top;
    if top > visible.1 || top + line.height < visible.0 {
      continue;
    }
    let baseline = origin.y + line.baseline;
    for frag in &line.fragments {
      if frag.is_space {
        continue;
      }
      let run = &runs[frag.run];
      let g0 = frag.global_start;
      let g1 = g0 + (frag.end - frag.start);
      // The first colour range that ends after the fragment starts.
      let mut k = colors.partition_point(|r| r.end <= g0);
      let mut at = g0;
      while at < g1 {
        let (end, style) = match colors.get(k) {
          Some(r) if r.start <= at => (r.end.min(g1), Some(r.style)),
          Some(r) => (r.start.min(g1), None),
          None => (g1, None),
        };
        let piece = &text[at..end];
        let x = origin.x
          + frag.x
          + if at > g0 {
            fonts::measure(run.face, run.size, &text[g0..at])
          } else {
            0.0
          };
        let color = style.map_or(base, |s| s.color);
        paint::draw_glyphs(ctx, piece, x, baseline, run.face, run.size, color);
        if let Some(s) = style.filter(|s| s.underline || s.strikethrough) {
          let w = fonts::measure(run.face, run.size, piece);
          let m = fonts::line_metrics(run.face, run.size);
          let thick = (run.size / 14.0).max(1.0);
          if s.underline {
            let y = baseline + m.descent * 0.35;
            paint::fill_rect(ctx, x, y, w, thick, color, 0.0);
          }
          if s.strikethrough {
            let y = baseline - m.ascent * 0.3;
            paint::fill_rect(ctx, x, y, w, thick, color, 0.0);
          }
        }
        if style.is_some() && end >= colors[k].end {
          k += 1;
        }
        at = end;
      }
    }
  }
}

/// Line numbers of the visible lines, right-aligned in the gutter; the
/// caret's line in its own color, wrapped continuations without one.
#[allow(clippy::too_many_arguments)]
fn draw_gutter(
  ctx: &mut RenderContext,
  d: &Display,
  prep: &Prepared,
  info: &FieldInfo,
  style: &TextAreaStyle,
  pos: Vec2,
  origin_y: f32,
  clip: (Vec2, Vec2),
  focused: bool,
) {
  // The gutter ends halfway into the gap before the text.
  let edge = pos.x + info.text_left() - GUTTER_GAP * 0.5;
  let inset = 3.0;
  paint::fill_rect(
    ctx,
    pos.x + inset,
    pos.y + inset,
    edge - pos.x - inset,
    info.height - inset * 2.0,
    style.gutter_background,
    (style.idle.corner_radii[0] - inset).max(0.0),
  );
  let scissor =
    paint::scissor_for(ctx, pos.x, clip.0.y, edge - pos.x, clip.1.y);
  ctx.push_scissor(Some(scissor));
  let layout = &prep.layout;
  let text = &d.text;
  let right = pos.x + info.text_left() - GUTTER_GAP;
  let (cur_s, cur_e) = line_range(text, d.cursor);
  // Newlines before the line being numbered, counted as we go.
  let mut newlines = 0;
  let mut counted = 0;
  for (i, line) in layout.lines.iter().enumerate() {
    let top = origin_y + line.top;
    if top > clip.0.y + clip.1.y {
      break;
    }
    if !starts_line(layout, text, i) || top + line.height < clip.0.y {
      continue;
    }
    newlines += text.as_bytes()[counted..line.start]
      .iter()
      .filter(|&&b| b == b'\n')
      .count();
    counted = line.start;
    let label = (newlines + 1).to_string();
    let w = fonts::measure(info.face, info.font_size, &label);
    let current = focused && line.start >= cur_s && line.start <= cur_e;
    let color =
      if current { style.gutter_current_color } else { style.gutter_color };
    paint::draw_glyphs(
      ctx,
      &label,
      right - w,
      origin_y + line.baseline,
      info.face,
      info.font_size,
      color,
    );
  }
  ctx.pop_scissor();
}

/// Renders a `Widget::TextArea`.
pub(crate) fn render_text_area(widget: &Widget, ctx: &mut RenderContext) {
  let Widget::TextArea {
    id,
    value,
    placeholder,
    style,
    bounds,
    read_only,
    ..
  } = widget
  else {
    return;
  };
  let Some(info) = field_info(widget) else { return };
  let pos = ctx.offset + Vec2::new(bounds.x, bounds.y);
  let size = Vec2::new(bounds.width, bounds.height);
  let focused = ctx
    .interaction
    .map(|i| i.focused_id.as_deref() == Some(id.as_str()))
    .unwrap_or(false);
  crate::ui::draw_box(
    ctx,
    pos,
    size,
    if focused { &style.focused } else { &style.idle },
  );

  let state = ctx.interaction.and_then(|i| i.text_edits.get(id));
  let d = display_for(value, state);
  let prep = info.prepare(&d.text);
  let layout = &prep.layout;
  let view_h = info.inner_height();
  let max = info.max_scroll(layout);
  let scroll = d.scroll.clamp(Vec2::ZERO, max);
  let origin = info.origin(pos, scroll, layout);
  // The caret at the very start of a line sits a little left of the
  // text, so the clip starts a little before it.
  let clip_x = if info.gutter > 0.0 {
    pos.x + info.text_left() - 2.0
  } else {
    pos.x + 1.0
  };
  let clip = (
    Vec2::new(clip_x, pos.y + info.padding * 0.5),
    Vec2::new(pos.x + size.x - 1.0 - clip_x, size.y - info.padding),
  );
  let colors = FieldColors {
    text: style.text_color,
    placeholder: style.placeholder_color,
    cursor: style.cursor_color,
    selection: style.selection_color,
  };
  let active = focused && !*read_only;
  if info.line_numbers {
    draw_gutter(ctx, &d, &prep, &info, style, pos, origin.y, clip, focused);
  }
  draw_field_text(
    ctx,
    &d,
    &prep,
    placeholder,
    &info,
    &colors,
    &Frame { origin, clip },
    active,
    Some(style),
  );

  for (bar, look) in bars_with_looks(&info, layout, view_h, scroll, pos) {
    crate::scrollbar::draw(ctx, &bar, style.scrollbar_color, look);
  }
}

/// Width of the strip along the right edge of a text area that takes
/// presses on its vertical scrollbar (wider than the thumb, which sits
/// in the scrollbar gutter).
const AREA_BAR_WIDTH: f32 = 12.0;

/// The scrollbars of a text area at `pos` showing `layout` scrolled by
/// `scroll`, with how each is drawn.
fn bars_with_looks(
  info: &FieldInfo,
  layout: &TextLayout,
  view_h: f32,
  scroll: Vec2,
  pos: Vec2,
) -> Vec<(crate::scrollbar::Bar, crate::scrollbar::Look)> {
  use crate::scrollbar::{Axis, Bar, Look, Owner};
  let max = info.max_scroll(layout);
  let mut out = Vec::new();
  if max.y > 0.5 {
    // The thumb at rest: 3 wide, its right edge 4 from the field's.
    let middle = AREA_BAR_WIDTH - SCROLLBAR_GUTTER * 0.5 - 1.5;
    out.push((
      Bar {
        id: info.id.clone(),
        owner: Owner::TextArea,
        axis: Axis::Vertical,
        track_pos: pos + Vec2::new(info.width - AREA_BAR_WIDTH, info.padding),
        track_size: Vec2::new(
          AREA_BAR_WIDTH,
          (info.height - info.padding * 2.0).max(0.0),
        ),
        viewport: view_h,
        content: layout.height,
        offset: scroll.y,
      },
      Look { rest: 3.0, wide: 6.0, middle },
    ));
  }
  if max.x > 0.5 {
    // The thumb at rest: 3 high, half the padding above the bottom.
    let band = (info.padding * 0.5 + 4.0).max(10.0);
    let middle = band - info.padding * 0.5 - 0.5;
    let track_w = info.inner_width();
    out.push((
      Bar {
        id: info.id.clone(),
        owner: Owner::TextArea,
        axis: Axis::Horizontal,
        track_pos: pos + Vec2::new(info.text_left(), info.height - band),
        track_size: Vec2::new(track_w, band),
        viewport: track_w,
        content: track_w + max.x,
        offset: scroll.x,
      },
      Look { rest: 3.0, wide: 6.0, middle },
    ));
  }
  out
}

/// The scrollbars of text area `widget` with its top-left corner at
/// `pos`.
pub(crate) fn area_bars(
  widget: &Widget,
  pos: Vec2,
  interaction: Option<&InteractionState>,
) -> Vec<crate::scrollbar::Bar> {
  let Widget::TextArea { id, value, style, .. } = widget else {
    return Vec::new();
  };
  // A transparent thumb hides the bar and turns it off, as in lists.
  if style.scrollbar_color.3 <= 0.0 {
    return Vec::new();
  }
  let Some(info) = field_info(widget) else { return Vec::new() };
  let state = interaction.and_then(|i| i.text_edits.get(id));
  let d = display_for(value, state);
  let prep = info.prepare(&d.text);
  let layout = &prep.layout;
  let scroll = d.scroll.clamp(Vec2::ZERO, info.max_scroll(layout));
  bars_with_looks(&info, layout, info.inner_height(), scroll, pos)
    .into_iter()
    .map(|(bar, _)| bar)
    .collect()
}

/// Scrolls text area `id` to `offset` on `axis` (the scrollbar was
/// dragged or its track pressed).
pub(crate) fn set_area_scroll(
  root: &Widget,
  interaction: &mut InteractionState,
  id: &str,
  axis: crate::scrollbar::Axis,
  offset: f32,
) {
  let Some(widget) = find_field(root, id) else { return };
  let value = field_value(widget);
  let state = interaction
    .text_edits
    .entry(id.to_string())
    .or_insert_with(|| TextEditState::new(value, true));
  match axis {
    crate::scrollbar::Axis::Vertical => state.scroll_y = offset,
    crate::scrollbar::Axis::Horizontal => state.scroll_x = offset,
  }
}

/// Renders a `Widget::TextInput` (single line, with caret, selection and
/// horizontal scrolling).
pub(crate) fn render_text_input(widget: &Widget, ctx: &mut RenderContext) {
  let Widget::TextInput { id, value, placeholder, style, bounds, .. } = widget
  else {
    return;
  };
  let Some(info) = field_info(widget) else { return };
  let pos = ctx.offset + Vec2::new(bounds.x, bounds.y);
  let size = Vec2::new(bounds.width, bounds.height);
  let focused = ctx
    .interaction
    .map(|i| i.focused_id.as_deref() == Some(id.as_str()))
    .unwrap_or(false);
  crate::ui::draw_box(
    ctx,
    pos,
    size,
    if focused { &style.focused } else { &style.idle },
  );
  let has_error = ctx
    .interaction
    .and_then(|i| i.validation_errors.get(id))
    .map(|e| !e.is_empty())
    .unwrap_or(false);
  if has_error {
    paint::stroke_rect(
      ctx,
      pos.x,
      pos.y,
      size.x,
      size.y,
      (1.0, 0.2, 0.2, 1.0),
      style.idle.corner_radii[0],
      1.5,
    );
  }
  let state = ctx.interaction.and_then(|i| i.text_edits.get(id));
  let d = display_for(value, state);
  let prep = info.prepare(&d.text);
  let top = (size.y - prep.layout.height) * 0.5;
  let origin = pos + Vec2::new(info.padding - d.scroll.x, top);
  let clip = (
    Vec2::new(pos.x + info.padding * 0.5, pos.y + 1.0),
    Vec2::new(size.x - info.padding, size.y - 2.0),
  );
  let colors = input_colors(style);
  draw_field_text(
    ctx,
    &d,
    &prep,
    placeholder,
    &info,
    &colors,
    &Frame { origin, clip },
    focused,
    None,
  );
}

/// Where the caret of the focused text field is, in window coordinates
/// (top-left and size, logical pixels), or `None` when no text field
/// has focus. Pass it to the window's input method so the candidate
/// window of CJK input opens at the caret
/// (`GloomyWindow::update_text_input` does this).
pub fn ime_cursor_area(
  root: &Widget,
  interaction: &InteractionState,
) -> Option<(Vec2, Vec2)> {
  let id = interaction.focused_id.as_deref()?;
  let widget = find_field(root, id)?;
  let info = field_info(widget)?;
  let (pos, _) = field_rect(root, interaction, id)?;
  let value = field_value(widget);
  let d = display_for(value, interaction.text_edits.get(id));
  let prep = info.prepare(&d.text);
  let layout = &prep.layout;
  let origin = if info.multiline {
    info.origin(pos, d.scroll, layout)
  } else {
    // Single-line inputs draw with their scroll as it is.
    let top = (info.height - layout.height) * 0.5;
    pos + Vec2::new(info.padding - d.scroll.x, top)
  };
  let runs = prep.runs(&d.text);
  let (line, x) = layout.caret(&runs, d.cursor);
  let m = fonts::line_metrics(info.face, info.font_size);
  let l = &layout.lines[line];
  let top = origin.y + l.baseline - m.ascent;
  Some((Vec2::new(origin.x + x, top), Vec2::new(1.0, m.ascent + m.descent)))
}

fn input_colors(style: &TextInputStyle) -> FieldColors {
  let c = style.cursor_color;
  FieldColors {
    text: style.text_color,
    placeholder: style.placeholder_color,
    cursor: c,
    selection: (c.0, c.1, c.2, 0.35),
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn submit_modes() {
    let none = Modifiers::NONE;
    let shift = Modifiers::SHIFT;
    let ctrl = Modifiers::CTRL;
    assert!(SubmitMode::Enter.submits(none));
    assert!(!SubmitMode::Enter.submits(shift));
    assert!(SubmitMode::ShiftEnter.submits(shift));
    assert!(!SubmitMode::ShiftEnter.submits(none));
    assert!(!SubmitMode::Never.submits(none));
    if !cfg!(target_os = "macos") {
      assert!(SubmitMode::CtrlEnter.submits(ctrl));
      assert!(!SubmitMode::CtrlEnter.submits(none));
    }
  }

  #[test]
  fn height_grows_with_lines_and_caps_at_max() {
    let s = TextAreaStyle::default();
    let one = text_area_height("", 14.0, false, &s, 1, 4, 300.0);
    let two = text_area_height("a\nb", 14.0, false, &s, 1, 4, 300.0);
    let many =
      text_area_height("a\nb\nc\nd\ne\nf", 14.0, false, &s, 1, 4, 300.0);
    let line = two - one;
    assert!(line > 14.0);
    assert!((many - (one + 3.0 * line)).abs() < 0.01);
    let min3 = text_area_height("", 14.0, false, &s, 3, 6, 300.0);
    assert!((min3 - (one + 2.0 * line)).abs() < 0.01);
  }

  fn info(text: &str, wrap: bool) -> FieldInfo {
    let mut w = Widget::text_area("t");
    if let Widget::TextArea { value, font, highlighter, bounds, .. } = &mut w {
      *value = text.to_string();
      *font = Some(fonts::FIRA_CODE.into());
      *highlighter = TextHighlighter::new(
        crate::text_highlight::MarkdownHighlighter::new(Default::default()),
      );
      bounds.width = if wrap { 260.0 } else { 2000.0 };
    }
    field_info(&w).unwrap()
  }

  /// The layout put together from single lines is the layout of the
  /// whole text.
  fn assert_same_as_whole(text: &str) {
    let info = info(text, true);
    let prep = info.prepare(text);
    let runs = prep.runs(text);
    let style = ParagraphStyle {
      default_size: info.font_size,
      line_height: info.line_height,
      ..Default::default()
    };
    let whole = layout_runs(&runs, info.wrap_width(), &style);
    let got = &prep.layout;
    assert_eq!(got.lines.len(), whole.lines.len(), "{text:?}");
    assert!((got.height - whole.height).abs() < 0.01);
    assert!((got.width - whole.width).abs() < 0.01);
    for (a, b) in got.lines.iter().zip(&whole.lines) {
      assert_eq!((a.start, a.end), (b.start, b.end), "{text:?}");
      assert!(
        (a.top - b.top).abs() < 0.01 && (a.baseline - b.baseline).abs() < 0.01
      );
      assert_eq!(a.fragments.len(), b.fragments.len());
      for (f, g) in a.fragments.iter().zip(&b.fragments) {
        assert_eq!(
          (f.run, f.start, f.end, f.global_start),
          (g.run, g.start, g.end, g.global_start)
        );
        assert!((f.x - g.x).abs() < 0.01);
      }
    }
  }

  #[test]
  fn lines_laid_out_one_by_one_match_the_whole_text() {
    assert_same_as_whole("");
    assert_same_as_whole("\n");
    assert_same_as_whole("one");
    assert_same_as_whole("a\n\nb\n");
    assert_same_as_whole(
      "# Title\n\nSome **bold** words that wrap around the edge of the \
       field more than once, with `code` too.\n- item\n\n```\nx\n```\n",
    );
  }

  #[test]
  fn an_edit_lays_out_only_its_line_again() {
    let mut text: String = (0..200).map(|i| format!("line {i}\n")).collect();
    let info = info(&text, true);
    let laid_out = || LAID_OUT.with(|n| n.get());
    let at_start = laid_out();
    let before = info.prepare(&text);
    assert_eq!(laid_out() - at_start, 200);
    text.insert_str(text.find("line 100").unwrap(), "**new** ");
    let at_edit = laid_out();
    let after = info.prepare(&text);
    assert_eq!(laid_out() - at_edit, 1);
    assert_eq!(after.layout.lines.len(), before.layout.lines.len());
    let line = after
      .layout
      .lines
      .iter()
      .find(|l| l.start > 0 && text[l.start..].starts_with("**new**"))
      .unwrap();
    assert!(line.fragments.len() > 1);
    let again = info.prepare(&text);
    assert!(
      Rc::ptr_eq(&after, &again),
      "an unchanged text is not laid out again"
    );
    assert_same_as_whole(&text);
  }

  #[test]
  fn long_line_wraps_into_more_height() {
    let s = TextAreaStyle::default();
    let text = "word ".repeat(40);
    let narrow = text_area_height(&text, 14.0, false, &s, 1, 20, 200.0);
    let wide = text_area_height(&text, 14.0, false, &s, 1, 20, 2000.0);
    assert!(narrow > wide);
  }
}
