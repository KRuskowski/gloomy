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

use crate::clipboard::Clipboard;
use crate::fonts::{self, FontFace};
use crate::input::{InputEvent, Key, Modifiers};
use crate::interaction::InteractionState;
use crate::paint::{self, RunPaint};
use crate::style::{BoxStyle, TextInputStyle};
use crate::text_edit::{line_range, word_range, EditLayout, TextEditor};
use crate::text_layout::{layout_plain, Run, TextLayout};
use crate::ui::RenderContext;
use crate::widget::{Color, Widget};
use glam::Vec2;
use serde::{Deserialize, Serialize};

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
      ..Default::default()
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
}

fn field_info(w: &Widget) -> Option<FieldInfo> {
  match w {
    Widget::TextArea {
      font_size,
      monospace,
      style,
      read_only,
      submit,
      clear_on_submit,
      bounds,
      ..
    } => Some(FieldInfo {
      multiline: true,
      font_size: effective_size(*font_size),
      face: if *monospace { FontFace::Mono } else { FontFace::Sans },
      line_height: style.line_height,
      padding: style.padding,
      read_only: *read_only,
      submit: *submit,
      clear_on_submit: *clear_on_submit,
      width: bounds.width,
      height: bounds.height,
    }),
    Widget::TextInput { font_size, style, bounds, .. } => Some(FieldInfo {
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
    }),
    _ => None,
  }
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
  fn inner_width(&self) -> f32 {
    if self.multiline {
      (self.width - self.padding * 2.0 - SCROLLBAR_GUTTER).max(1.0)
    } else {
      (self.width - self.padding * 2.0).max(1.0)
    }
  }

  fn inner_height(&self) -> f32 {
    (self.height - self.padding * 2.0).max(1.0)
  }

  fn layout(&self, text: &str) -> TextLayout {
    let wrap = if self.multiline { self.inner_width() } else { 0.0 };
    layout_plain(text, self.face, self.font_size, wrap, self.line_height)
  }

  fn line_box(&self) -> f32 {
    layout_plain("", self.face, self.font_size, 0.0, self.line_height).height
  }
}

/// Lays out a text area's text at `width` (the full widget width).
pub fn text_area_layout(
  text: &str,
  font_size: f32,
  monospace: bool,
  style: &TextAreaStyle,
  width: f32,
) -> TextLayout {
  let face = if monospace { FontFace::Mono } else { FontFace::Sans };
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
        if let Some(s) =
          id.as_ref().and_then(|i| interaction.scroll_offsets.get(i))
        {
          child_origin -= *s;
        }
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
  let layout = info.layout(&text);
  let runs = [Run::new(&text, info.face, info.font_size)];
  let (line, x) = layout.caret(&runs, state.editor.cursor());
  if info.multiline {
    let l = &layout.lines[line];
    let view = info.inner_height();
    if l.top < state.scroll_y {
      state.scroll_y = l.top;
    } else if l.top + l.height > state.scroll_y + view {
      state.scroll_y = l.top + l.height - view;
    }
    let max = (layout.height - view).max(0.0);
    state.scroll_y = state.scroll_y.clamp(0.0, max);
  } else {
    let view = info.inner_width() - 2.0;
    if x < state.scroll_x {
      state.scroll_x = x;
    } else if x > state.scroll_x + view {
      state.scroll_x = x - view;
    }
    let max = (layout.width - view).max(0.0);
    state.scroll_x = state.scroll_x.clamp(0.0, max);
  }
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
  let layout = info.layout(&text);
  let runs = [Run::new(&text, info.face, info.font_size)];
  let line_h = info.line_box().max(1.0);
  let page_lines =
    ((info.inner_height() / line_h).floor() as usize).max(2) - 1;
  let edit_layout =
    EditLayout { layout: &layout, runs: &runs, page_lines: page_lines.max(1) };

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
/// Returns `true` when a text field used the event.
pub fn handle_pointer_event(
  root: &Widget,
  interaction: &mut InteractionState,
  event: PointerEvent,
) -> bool {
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

fn offset_at_point(
  state: &TextEditState,
  info: &FieldInfo,
  origin: Vec2,
  pos: Vec2,
) -> usize {
  let text = state.editor.text();
  let layout = info.layout(text);
  let runs = [Run::new(text, info.face, info.font_size)];
  let local = if info.multiline {
    pos - origin - Vec2::new(info.padding, info.padding - state.scroll_y)
  } else {
    let top = (info.height - layout.height) * 0.5;
    pos - origin - Vec2::new(info.padding - state.scroll_x, top)
  };
  layout.offset_at(&runs, local.x, local.y)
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
      let layout = info.layout(&value);
      let max = (layout.height - info.inner_height()).max(0.0);
      if max <= 0.0 {
        return false;
      }
      let state = interaction
        .text_edits
        .entry(id)
        .or_insert_with(|| TextEditState::new(&value, true));
      let old = state.scroll_y;
      state.scroll_y = (state.scroll_y + delta.y).clamp(0.0, max);
      state.scroll_y != old
    }
    Some(Target::List(id)) => {
      crate::virtual_list::scroll_list(root, &id, delta.y)
    }
    Some(Target::Container(id)) => {
      interaction.handle_scroll(&id, -delta);
      let e = interaction.scroll_offsets.entry(id).or_insert(Vec2::ZERO);
      e.x = e.x.max(0.0);
      e.y = e.y.max(0.0);
      true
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

/// Draws text, selection, IME underline and caret of a field whose
/// laid-out text starts at `origin`, clipped to `clip`.
#[allow(clippy::too_many_arguments)]
fn draw_field_text(
  ctx: &mut RenderContext,
  d: &Display,
  placeholder: &str,
  info: &FieldInfo,
  colors: &FieldColors,
  origin: Vec2,
  clip: (Vec2, Vec2),
  focused: bool,
) -> TextLayout {
  let scissor =
    paint::scissor_for(ctx, clip.0.x, clip.0.y, clip.1.x, clip.1.y);
  ctx.push_scissor(Some(scissor));
  let visible = (clip.0.y, clip.0.y + clip.1.y);

  let layout = info.layout(&d.text);
  if d.text.is_empty() && !placeholder.is_empty() {
    let ph = info.layout(placeholder);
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
  let runs = [Run::new(&d.text, info.face, info.font_size)];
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
  paint::draw_layout(
    ctx,
    origin,
    &layout,
    &runs,
    &[RunPaint::color(colors.text)],
    visible,
  );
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
  layout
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
  let layout = info.layout(&d.text);
  let view_h = info.inner_height();
  let max_scroll = (layout.height - view_h).max(0.0);
  let scroll = d.scroll.y.clamp(0.0, max_scroll);
  let origin = pos + Vec2::new(info.padding, info.padding - scroll);
  let clip = (
    Vec2::new(pos.x + 1.0, pos.y + info.padding * 0.5),
    Vec2::new(size.x - 2.0, size.y - info.padding),
  );
  let colors = FieldColors {
    text: style.text_color,
    placeholder: style.placeholder_color,
    cursor: style.cursor_color,
    selection: style.selection_color,
  };
  draw_field_text(
    ctx,
    &d,
    placeholder,
    &info,
    &colors,
    origin,
    clip,
    focused && !*read_only,
  );

  if max_scroll > 0.5 {
    let track_h = size.y - info.padding * 2.0;
    let thumb_h = (track_h * view_h / layout.height).max(16.0).min(track_h);
    let t = scroll / max_scroll;
    let x = pos.x + size.x - SCROLLBAR_GUTTER * 0.5 - 3.0;
    let y = pos.y + info.padding + (track_h - thumb_h) * t;
    paint::fill_rect(ctx, x, y, 3.0, thumb_h, style.scrollbar_color, 1.5);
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
  let layout = info.layout(&d.text);
  let top = (size.y - layout.height) * 0.5;
  let origin = pos + Vec2::new(info.padding - d.scroll.x, top);
  let clip = (
    Vec2::new(pos.x + info.padding * 0.5, pos.y + 1.0),
    Vec2::new(size.x - info.padding, size.y - 2.0),
  );
  let colors = input_colors(style);
  draw_field_text(ctx, &d, placeholder, &info, &colors, origin, clip, focused);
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
  let (pos, size) = field_rect(root, interaction, id)?;
  let value = field_value(widget);
  let d = display_for(value, interaction.text_edits.get(id));
  let layout = info.layout(&d.text);
  let origin = if info.multiline {
    let max_scroll = (layout.height - info.inner_height()).max(0.0);
    let scroll = d.scroll.y.clamp(0.0, max_scroll);
    pos + Vec2::new(info.padding, info.padding - scroll)
  } else {
    let top = (size.y - layout.height) * 0.5;
    pos + Vec2::new(info.padding - d.scroll.x, top)
  };
  let runs = [Run::new(&d.text, info.face, info.font_size)];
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

  #[test]
  fn long_line_wraps_into_more_height() {
    let s = TextAreaStyle::default();
    let text = "word ".repeat(40);
    let narrow = text_area_height(&text, 14.0, false, &s, 1, 20, 200.0);
    let wide = text_area_height(&text, 14.0, false, &s, 1, 20, 2000.0);
    assert!(narrow > wide);
  }
}
