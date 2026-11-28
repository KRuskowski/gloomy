//! Modal dialogs and toast notifications built from ordinary widgets.
//!
//! Both helpers build an *overlay layer*: a free-layout widget tree the
//! size of the window, drawn on top of the main UI with
//! `ui::render_overlay` (or `HeadlessRenderer::render_with_overlay`).
//! A separate layer is needed because, within one tree, the renderer
//! draws all shapes before all text; in the same tree, text underneath
//! would shine through a dialog. Layers stacked with [`stack`] are each
//! drawn above the ones before them, text included, so a toast covers a
//! dialog (see `GloomyRenderer` for the drawing order).
//!
//! - [`modal_layer`] dims the UI with a click-catching scrim and centers
//!   a dialog card. Clicks on the scrim report [`SCRIM_ACTION`]; buttons
//!   in the dialog report their own actions.
//! - [`ToastQueue`] keeps short-lived notifications in application state
//!   and [`ToastQueue::layer`] stacks them in the bottom-right corner.
//!   Each has a close button reporting `"toast:dismiss:{id}"`, which
//!   [`ToastQueue::handle_action`] understands.
//!
//! Build the layer each frame with the current window size, lay it out
//! with `compute_layout`, hit-test it before the main tree, and render
//! it after the main tree.

use crate::layout::{Align, Direction, Layout};
use crate::layout_engine::{measure_height, set_bounds};
use crate::style::{BoxStyle, ButtonStyle};
use crate::theme::Theme;
use crate::widget::{Color, Widget};
use glam::Vec2;
use std::time::{Duration, Instant};

/// Action reported when the modal scrim is clicked.
pub const SCRIM_ACTION: &str = "modal:scrim";

/// Action reported for clicks inside the dialog card that hit no
/// control; ignore it (it keeps such clicks from reaching the scrim).
pub const CARD_ACTION: &str = "modal:card";

/// Look of a modal dialog.
#[derive(Debug, Clone, PartialEq)]
pub struct ModalStyle {
  /// Color laid over the UI behind the dialog.
  pub scrim: Color,
  /// The dialog card.
  pub card: BoxStyle,
  /// Card width (capped to the window).
  pub width: f32,
  /// Padding inside the card.
  pub padding: f32,
}

impl ModalStyle {
  /// A style from a theme.
  pub fn from_theme(theme: &Theme) -> Self {
    let c = &theme.colors;
    Self {
      scrim: (0.0, 0.0, 0.0, 0.72),
      card: BoxStyle::fill(c.surface)
        .with_radius(12.0)
        .with_border(c.border, 1.0)
        .with_shadow((0.0, 10.0), 30.0, (0.0, 0.0, 0.0, 0.6)),
      width: 440.0,
      padding: 22.0,
    }
  }
}

impl Default for ModalStyle {
  fn default() -> Self {
    Self::from_theme(&Theme::dark())
  }
}

fn free_layout(children: Vec<Widget>, size: Vec2) -> Widget {
  let mut root = Widget::container();
  if let Widget::Container { layout, children: c, bounds, .. } = &mut root {
    *layout = Layout { direction: Direction::None, ..Layout::default() };
    bounds.width = size.x;
    bounds.height = size.y;
    *c = children;
  }
  root
}

fn flat_button(
  action: &str,
  text: &str,
  color: Color,
  text_color: Color,
) -> Widget {
  let fill = BoxStyle::fill(color);
  Widget::Button {
    text: text.to_string(),
    action: action.to_string(),
    bounds: Default::default(),
    style: ButtonStyle {
      idle: fill.clone(),
      hover: fill.clone(),
      active: fill.clone(),
      disabled: fill,
      text_color,
    },
    width: None,
    height: None,
    disabled: false,
    layout: Layout::default(),
    flex: 0.0,
    grid_col: None,
    grid_row: None,
    col_span: 1,
    row_span: 1,
    font: None,
  }
}

/// A modal layer of `size`: a scrim over everything and `dialog`
/// centered in a card.
pub fn modal_layer(dialog: Widget, size: Vec2, style: &ModalStyle) -> Widget {
  let mut scrim =
    flat_button(SCRIM_ACTION, "", style.scrim, (0.0, 0.0, 0.0, 0.0));
  set_bounds(&mut scrim, 0.0, 0.0, size.x, size.y);

  let mut card = Widget::container();
  if let Widget::Container {
    layout, children, padding, style: s, id, ..
  } = &mut card
  {
    *id = Some("modal:card".into());
    *layout = Layout {
      direction: Direction::Column,
      align_items: Align::Stretch,
      ..Layout::default()
    };
    *padding = style.padding;
    *s = style.card.clone();
    children.push(dialog);
  }
  let w = style.width.min(size.x - 32.0).max(120.0);
  let h = measure_height(&card, w).min(size.y - 32.0);
  let (x, y) = (((size.x - w) * 0.5).round(), ((size.y - h) * 0.45).round());
  set_bounds(&mut card, x, y, w, h);
  let mut catcher =
    flat_button(CARD_ACTION, "", (0.0, 0.0, 0.0, 0.0), (0.0, 0.0, 0.0, 0.0));
  set_bounds(&mut catcher, x, y, w, h);
  free_layout(vec![scrim, catcher, card], size)
}

/// A ready-made dialog body: a bold title, a message (Markdown) and a
/// row of buttons on the right, each `(label, action)`. The last button
/// is drawn as the primary one.
pub fn message_dialog(
  title: &str,
  message: &str,
  buttons: &[(&str, &str)],
  theme: &Theme,
) -> Widget {
  let c = &theme.colors;
  let mut title_w = Widget::markdown(format!("**{title}**"));
  let mut body = Widget::markdown(message);
  let mut md_style = crate::markdown::MarkdownStyle::from_theme(theme);
  if let Widget::Markdown { style, .. } = &mut body {
    md_style.text = c.text_secondary;
    *style = md_style.clone();
  }
  if let Widget::Markdown { style, .. } = &mut title_w {
    let mut s = crate::markdown::MarkdownStyle::from_theme(theme);
    s.font_size = 16.0;
    *style = s;
  }
  let mut row = Widget::container();
  if let Widget::Container { layout, children, height, .. } = &mut row {
    *layout = Layout {
      direction: Direction::Row,
      spacing: 10.0,
      justify_content: crate::layout::Justify::End,
      ..Layout::default()
    };
    *height = Some(34.0);
    for (i, (label, action)) in buttons.iter().enumerate() {
      let primary = i + 1 == buttons.len();
      let (bg, fg) =
        if primary { (c.primary, c.background) } else { (c.hover, c.text) };
      let mut b = flat_button(action, label, bg, fg);
      if let Widget::Button { style, width, height, .. } = &mut b {
        let hover = crate::theme::mix(bg, c.text, 0.12);
        style.idle = BoxStyle::fill(bg).with_radius(6.0);
        style.hover = BoxStyle::fill(hover).with_radius(6.0);
        style.active = BoxStyle::fill(bg).with_radius(6.0);
        *width = Some(
          crate::fonts::measure(crate::fonts::FontFace::Sans, 16.0, label)
            + 32.0,
        );
        *height = Some(34.0);
      }
      children.push(b);
    }
  }
  let mut col = Widget::container();
  if let Widget::Container { layout, children, .. } = &mut col {
    *layout = Layout {
      direction: Direction::Column,
      spacing: 14.0,
      align_items: Align::Stretch,
      ..Layout::default()
    };
    *children = vec![title_w, body, row];
  }
  col
}

/// Kind of a toast, which sets its accent color.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToastKind {
  Info,
  Success,
  Warning,
  Error,
}

/// One notification.
#[derive(Debug, Clone, PartialEq)]
pub struct Toast {
  pub id: u64,
  /// Text, as Markdown.
  pub text: String,
  pub kind: ToastKind,
  /// Seconds until it disappears; infinite for sticky toasts.
  pub remaining: f32,
}

/// Notifications waiting to be shown, kept in application state.
#[derive(Debug, Clone, PartialEq)]
pub struct ToastQueue {
  toasts: Vec<Toast>,
  next_id: u64,
  /// At most this many are shown at once (newest at the bottom).
  pub max_visible: usize,
  /// Card width.
  pub width: f32,
  /// Distance of the stack from the right and bottom window edges.
  pub margin: Vec2,
}

impl Default for ToastQueue {
  fn default() -> Self {
    Self {
      toasts: Vec::new(),
      next_id: 1,
      max_visible: 4,
      width: 340.0,
      margin: Vec2::new(20.0, 20.0),
    }
  }
}

impl ToastQueue {
  /// An empty queue.
  pub fn new() -> Self {
    Self::default()
  }

  /// Adds a toast shown for `seconds` (use `f32::INFINITY` to keep it
  /// until dismissed). Returns its id.
  pub fn push(
    &mut self,
    text: impl Into<String>,
    kind: ToastKind,
    seconds: f32,
  ) -> u64 {
    let id = self.next_id;
    self.next_id += 1;
    self.toasts.push(Toast {
      id,
      text: text.into(),
      kind,
      remaining: seconds,
    });
    id
  }

  /// Removes a toast. Returns whether it existed.
  pub fn dismiss(&mut self, id: u64) -> bool {
    let before = self.toasts.len();
    self.toasts.retain(|t| t.id != id);
    before != self.toasts.len()
  }

  /// Counts time down by `dt` seconds and drops expired toasts. Returns
  /// whether any were dropped.
  pub fn tick(&mut self, dt: f32) -> bool {
    let before = self.toasts.len();
    for t in &mut self.toasts {
      t.remaining -= dt;
    }
    self.toasts.retain(|t| t.remaining > 0.0);
    before != self.toasts.len()
  }

  /// Handles a `"toast:dismiss:{id}"` action. Returns whether it was one.
  pub fn handle_action(&mut self, action: &str) -> bool {
    match action.strip_prefix("toast:dismiss:").and_then(|i| i.parse().ok()) {
      Some(id) => {
        self.dismiss(id);
        true
      }
      None => false,
    }
  }

  /// The current toasts, oldest first.
  pub fn toasts(&self) -> &[Toast] {
    &self.toasts
  }

  /// Whether there is nothing to show.
  pub fn is_empty(&self) -> bool {
    self.toasts.is_empty()
  }

  /// Seconds until the next toast expires, so the application can draw
  /// a frame then (`GloomyWindow::redraw_after`). `None` when no toast
  /// is counting down.
  pub fn next_expiry(&self) -> Option<f32> {
    self
      .toasts
      .iter()
      .map(|t| t.remaining)
      .filter(|r| r.is_finite())
      .fold(None, |m: Option<f32>, r| Some(m.map_or(r, |m| m.min(r))))
      .map(|r| r.max(0.0))
  }

  /// An overlay layer of `size` with the visible toasts stacked in the
  /// bottom-right corner, or `None` when there are none.
  pub fn layer(&self, size: Vec2, theme: &Theme) -> Option<Widget> {
    if self.toasts.is_empty() {
      return None;
    }
    let mut children = Vec::new();
    let w = self.width.min(size.x - 32.0).max(120.0);
    let mut bottom = size.y - self.margin.y;
    let start = self.toasts.len().saturating_sub(self.max_visible);
    for t in self.toasts[start..].iter().rev() {
      let mut card = toast_card(t, theme);
      let h = measure_height(&card, w);
      bottom -= h;
      set_bounds(&mut card, size.x - w - self.margin.x, bottom, w, h);
      children.push(card);
      bottom -= 10.0;
    }
    Some(free_layout(children, size))
  }
}

/// Puts several overlay layers (a dialog, toasts, a tooltip, a menu)
/// into one layer of `size`, later ones on top: `ui::render_overlay`
/// draws each above the ones before it, text included. `None` when
/// there are none.
pub fn stack(layers: Vec<Widget>, size: Vec2) -> Option<Widget> {
  match layers.len() {
    0 => None,
    1 => layers.into_iter().next(),
    _ => Some(free_layout(layers, size)),
  }
}

// ── Tooltips ─────────────────────────────────────────────────────────

/// Short help texts that appear next to the pointer after it rests on a
/// widget for a moment.
///
/// Register texts by the action `hit_test` reports for a widget (a
/// button's action, a tab's action), report every pointer move with
/// [`hover`](Self::hover), and add [`layer`](Self::layer) to the overlay.
/// While a tooltip is pending, [`next_change`](Self::next_change) says
/// when to draw the frame that shows it.
#[derive(Debug, Clone)]
pub struct Tooltips {
  texts: std::collections::HashMap<String, String>,
  /// How long the pointer rests before the tooltip shows.
  pub delay: Duration,
  /// Widest a tooltip gets before its text wraps.
  pub max_width: f32,
  /// Hovered action, since when, where the pointer was, and whether it
  /// was dismissed.
  hover: Option<(String, Instant, Vec2, bool)>,
}

impl Default for Tooltips {
  fn default() -> Self {
    Self {
      texts: Default::default(),
      delay: Duration::from_millis(600),
      max_width: 300.0,
      hover: None,
    }
  }
}

impl Tooltips {
  /// No tooltips yet.
  pub fn new() -> Self {
    Self::default()
  }

  /// Shows `text` (Markdown) for the widget whose action is `action`.
  pub fn set(&mut self, action: impl Into<String>, text: impl Into<String>) {
    self.texts.insert(action.into(), text.into());
  }

  /// Removes the tooltip of `action`.
  pub fn remove(&mut self, action: &str) {
    self.texts.remove(action);
  }

  /// The tooltip text of `action`, if it has one.
  pub fn text_for(&self, action: &str) -> Option<&str> {
    self.texts.get(action).map(String::as_str)
  }

  /// Reports the pointer: what it hovers (the action `hit_test`
  /// returned, if any) and where, at time `now`. Moving to another
  /// widget restarts the delay.
  pub fn hover(&mut self, action: Option<&str>, pos: Vec2, now: Instant) {
    let action = action.filter(|a| self.texts.contains_key(*a));
    match (action, &mut self.hover) {
      (Some(a), Some((h, since, at, dismissed))) if h == a => {
        // Same widget: the tooltip follows the pointer until it shows.
        if !*dismissed && now.saturating_duration_since(*since) < self.delay {
          *at = pos;
        }
      }
      (Some(a), _) => self.hover = Some((a.to_string(), now, pos, false)),
      (None, _) => self.hover = None,
    }
  }

  /// Hides the tooltip until the pointer moves to another widget. Call
  /// it on clicks and key presses.
  pub fn dismiss(&mut self) {
    if let Some(h) = &mut self.hover {
      h.3 = true;
    }
  }

  /// The tooltip showing at `now` and the pointer position it belongs
  /// to.
  pub fn visible(&self, now: Instant) -> Option<(&str, Vec2)> {
    let (action, since, pos, dismissed) = self.hover.as_ref()?;
    if *dismissed || now.saturating_duration_since(*since) < self.delay {
      return None;
    }
    Some((self.texts.get(action)?.as_str(), *pos))
  }

  /// When a pending tooltip appears; `None` when none is pending.
  pub fn next_change(&self, now: Instant) -> Option<Instant> {
    let (_, since, _, dismissed) = self.hover.as_ref()?;
    let at = *since + self.delay;
    (!*dismissed && at > now).then_some(at)
  }

  /// An overlay layer of `size` with the tooltip showing at `now`, or
  /// `None`. The card sits below and to the right of the pointer and
  /// stays inside the window. It takes no clicks.
  pub fn layer(
    &self,
    now: Instant,
    size: Vec2,
    theme: &Theme,
  ) -> Option<Widget> {
    let (text, pos) = self.visible(now)?;
    let c = &theme.colors;
    let mut md = Widget::markdown(text);
    if let Widget::Markdown { style, fit_width, .. } = &mut md {
      let mut s = crate::markdown::MarkdownStyle::from_theme(theme);
      s.font_size = 12.5;
      s.line_height = 1.35;
      s.text = c.text;
      *style = s;
      *fit_width = true;
    }
    let mut card = Widget::container();
    if let Widget::Container { layout, children, padding, style, .. } =
      &mut card
    {
      *layout = Layout {
        direction: Direction::Column,
        align_items: Align::Stretch,
        ..Layout::default()
      };
      *padding = 7.0;
      *style = BoxStyle::fill(c.surface)
        .with_radius(6.0)
        .with_border(c.border, 1.0)
        .with_shadow((0.0, 4.0), 12.0, (0.0, 0.0, 0.0, 0.45));
      *children = vec![md];
    }
    let max = self.max_width.min(size.x - 8.0).max(40.0);
    let w = crate::layout_engine::intrinsic_width(&card, max);
    let h = measure_height(&card, w);
    let mut x = pos.x + 12.0;
    let mut y = pos.y + 22.0;
    if x + w > size.x - 4.0 {
      x = (size.x - 4.0 - w).max(4.0);
    }
    if y + h > size.y - 4.0 {
      y = (pos.y - h - 8.0).max(4.0);
    }
    set_bounds(&mut card, x.round(), y.round(), w, h);
    Some(free_layout(vec![card], size))
  }
}

// ── Context menu ─────────────────────────────────────────────────────

/// Action reported for a click outside an open context menu: close it.
pub const MENU_DISMISS_ACTION: &str = "menu:dismiss";

/// One entry of a [`ContextMenu`].
#[derive(Debug, Clone, PartialEq)]
pub struct MenuItem {
  pub label: String,
  /// Reported by `hit_test` when the entry is clicked.
  pub action: String,
}

impl MenuItem {
  /// An entry showing `label` that reports `action`.
  pub fn new(label: impl Into<String>, action: impl Into<String>) -> Self {
    Self { label: label.into(), action: action.into() }
  }
}

/// A small menu at the pointer, such as the right-click menu of a chat
/// message (`text_area::context_menu_at` builds its entries).
///
/// Keep it in application state while open and add
/// [`layer`](Self::layer) to the overlay. A click on an entry reports
/// the entry's action; a click anywhere else reports
/// [`MENU_DISMISS_ACTION`]. Either way, close the menu.
#[derive(Debug, Clone, PartialEq)]
pub struct ContextMenu {
  /// Where the menu was opened (its top-left corner, if it fits).
  pub pos: Vec2,
  pub items: Vec<MenuItem>,
  /// Menu width.
  pub width: f32,
}

impl ContextMenu {
  /// A menu with `items` opened at `pos`.
  pub fn new(pos: Vec2, items: Vec<MenuItem>) -> Self {
    let longest = items
      .iter()
      .map(|i| {
        crate::fonts::measure(crate::fonts::FontFace::Sans, 13.0, &i.label)
      })
      .fold(0.0, f32::max);
    Self { pos, items, width: (longest + 36.0).max(150.0) }
  }

  /// Whether `action` is one of the entries.
  pub fn contains(&self, action: &str) -> bool {
    self.items.iter().any(|i| i.action == action)
  }

  /// The overlay layer of `size` with the menu: a click catcher over
  /// the window and the menu card on top, kept inside the window.
  pub fn layer(&self, size: Vec2, theme: &Theme) -> Widget {
    let c = &theme.colors;
    let row_h = 28.0;
    let pad = 4.0;
    let w = self.width.min(size.x - 8.0);
    let h = self.items.len() as f32 * row_h + pad * 2.0;
    let x = self.pos.x.min(size.x - w - 4.0).max(4.0);
    let y = if self.pos.y + h > size.y - 4.0 {
      (self.pos.y - h).max(4.0)
    } else {
      self.pos.y
    };
    let none = (0.0, 0.0, 0.0, 0.0);
    let mut catcher = flat_button(MENU_DISMISS_ACTION, "", none, none);
    set_bounds(&mut catcher, 0.0, 0.0, size.x, size.y);

    let mut children = Vec::new();
    for (i, item) in self.items.iter().enumerate() {
      let top = pad + i as f32 * row_h;
      let mut b = flat_button(&item.action, "", none, none);
      if let Widget::Button { style, .. } = &mut b {
        style.hover = BoxStyle::fill(c.hover).with_radius(4.0);
        style.active = BoxStyle::fill(c.active).with_radius(4.0);
      }
      set_bounds(&mut b, pad, top, w - pad * 2.0, row_h);
      let mut label = Widget::label(&item.label);
      if let Widget::Label { size: s, color, .. } = &mut label {
        *s = 13.0;
        *color = c.text;
      }
      let m = crate::fonts::line_metrics(crate::fonts::FontFace::Sans, 13.0);
      let ly = top + (row_h - (m.ascent + m.descent)) * 0.5;
      set_bounds(&mut label, pad + 12.0, ly, w - pad * 2.0 - 12.0, row_h);
      children.push(b);
      children.push(label);
    }
    let mut card = Widget::container();
    if let Widget::Container { layout, children: ch, style, id, .. } =
      &mut card
    {
      *id = Some("menu:card".into());
      *layout = Layout { direction: Direction::None, ..Layout::default() };
      *style = BoxStyle::fill(c.surface)
        .with_radius(8.0)
        .with_border(c.border, 1.0)
        .with_shadow((0.0, 6.0), 16.0, (0.0, 0.0, 0.0, 0.5));
      *ch = children;
    }
    set_bounds(&mut card, x.round(), y.round(), w, h);
    free_layout(vec![catcher, card], size)
  }
}

fn toast_card(t: &Toast, theme: &Theme) -> Widget {
  let c = &theme.colors;
  let accent = match t.kind {
    ToastKind::Info => c.info,
    ToastKind::Success => c.success,
    ToastKind::Warning => c.warning,
    ToastKind::Error => c.error,
  };
  let mut bar = Widget::container();
  if let Widget::Container { width, style, .. } = &mut bar {
    *width = Some(3.0);
    *style = BoxStyle::fill(accent).with_radius(1.5);
  }
  let mut text = Widget::markdown(&t.text);
  if let Widget::Markdown { style, flex, .. } = &mut text {
    let mut s = crate::markdown::MarkdownStyle::from_theme(theme);
    s.font_size = 13.0;
    s.line_height = 1.4;
    *style = s;
    *flex = 1.0;
  }
  let mut close = flat_button(
    &format!("toast:dismiss:{}", t.id),
    "×",
    (0.0, 0.0, 0.0, 0.0),
    c.text_secondary,
  );
  if let Widget::Button { width, height, style, .. } = &mut close {
    *width = Some(22.0);
    *height = Some(22.0);
    style.hover = BoxStyle::fill(c.hover).with_radius(4.0);
  }
  let mut card = Widget::container();
  if let Widget::Container { layout, children, padding, style, id, .. } =
    &mut card
  {
    *id = Some(format!("toast:{}", t.id));
    *layout = Layout {
      direction: Direction::Row,
      spacing: 12.0,
      align_items: Align::Stretch,
      ..Layout::default()
    };
    *padding = 12.0;
    *style = BoxStyle::fill(c.surface)
      .with_radius(8.0)
      .with_border(c.border, 1.0)
      .with_shadow((0.0, 6.0), 18.0, (0.0, 0.0, 0.0, 0.5));
    *children = vec![bar, text, close];
  }
  card
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn toasts_expire_and_dismiss() {
    let mut q = ToastQueue::new();
    let a = q.push("saved", ToastKind::Success, 2.0);
    let b = q.push("sticky", ToastKind::Error, f32::INFINITY);
    assert!(!q.tick(1.0));
    assert!(q.tick(1.5));
    assert_eq!(q.toasts().len(), 1);
    assert_eq!(q.toasts()[0].id, b);
    assert!(!q.dismiss(a));
    assert!(q.handle_action(&format!("toast:dismiss:{b}")));
    assert!(q.is_empty());
    assert!(!q.handle_action("other"));
  }

  #[test]
  fn next_expiry_is_the_soonest_finite_toast() {
    let mut q = ToastQueue::new();
    assert_eq!(q.next_expiry(), None);
    q.push("sticky", ToastKind::Info, f32::INFINITY);
    assert_eq!(q.next_expiry(), None);
    q.push("a", ToastKind::Info, 5.0);
    q.push("b", ToastKind::Info, 2.0);
    assert_eq!(q.next_expiry(), Some(2.0));
    q.tick(1.5);
    assert_eq!(q.next_expiry(), Some(0.5));
  }

  #[test]
  fn overlay_stacks_cards_bottom_right() {
    let theme = Theme::psychotropic();
    let mut q = ToastQueue::new();
    q.push("first", ToastKind::Info, 5.0);
    q.push("second, a bit longer so it wraps maybe", ToastKind::Warning, 5.0);
    let w = q.layer(Vec2::new(800.0, 600.0), &theme).unwrap();
    let Widget::Container { children, .. } = &w else { panic!() };
    assert_eq!(children.len(), 2);
    let newest = children[0].bounds();
    let older = children[1].bounds();
    assert!(newest.y > older.y, "newest at the bottom");
    assert!(newest.x + newest.width <= 800.0 - 19.0);
    assert!(newest.y + newest.height <= 600.0 - 19.0);
    assert!(ToastQueue::new().layer(Vec2::ONE, &theme).is_none());
  }

  #[test]
  fn modal_centers_card_over_scrim() {
    let theme = Theme::dark();
    let dialog = message_dialog(
      "Delete?",
      "This cannot be undone.",
      &[("Cancel", "no"), ("Delete", "yes")],
      &theme,
    );
    let style = ModalStyle::from_theme(&theme);
    let w = modal_layer(dialog, Vec2::new(800.0, 600.0), &style);
    let Widget::Container { children, .. } = &w else { panic!() };
    assert_eq!(children.len(), 3);
    assert_eq!(children[0].bounds().width, 800.0);
    let card = children[2].bounds();
    assert!((card.x + card.width * 0.5 - 400.0).abs() < 1.0);
    assert!(card.height > 80.0 && card.height < 400.0);
  }
}
