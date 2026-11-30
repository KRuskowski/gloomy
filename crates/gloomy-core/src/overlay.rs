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

// ── Popovers ────────────────────────────────────────────────────────

/// Action reported when the pointer clicks outside an open popover;
/// close it.
pub const POPOVER_DISMISS_ACTION: &str = "popover:dismiss";

/// Action reported for clicks inside a popover that hit no control;
/// ignore it.
pub const POPOVER_CARD_ACTION: &str = "popover:card";

/// Which side of its anchor a popover opens on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Placement {
  /// Above the anchor (for anchors at the bottom of the window, such as
  /// a status line).
  #[default]
  Above,
  /// Below the anchor (for anchors at the top, such as a header).
  Below,
}

/// Look and size of a popover.
#[derive(Debug, Clone, PartialEq)]
pub struct PopoverStyle {
  pub card: BoxStyle,
  pub padding: f32,
  /// Card width (capped to the window).
  pub width: f32,
  /// Space between the anchor and the card.
  pub gap: f32,
  /// Id of the container that holds the card: put an
  /// [`Effect`](crate::animation::Effect) under it to fade or slide the
  /// popover in.
  pub id: String,
}

impl PopoverStyle {
  /// A style from a theme.
  pub fn from_theme(theme: &Theme) -> Self {
    let c = &theme.colors;
    Self {
      card: BoxStyle::fill(c.surface)
        .with_radius(10.0)
        .with_border(c.border, 1.0)
        .with_shadow((0.0, 8.0), 24.0, (0.0, 0.0, 0.0, 0.55)),
      padding: 10.0,
      width: 300.0,
      gap: 6.0,
      id: "popover".into(),
    }
  }
}

impl Default for PopoverStyle {
  fn default() -> Self {
    Self::from_theme(&Theme::dark())
  }
}

/// Where a popover of `card` size goes next to `anchor` (top-left and
/// size, in window coordinates) in a window of `size`: on the `placement`
/// side, or the other side when that one has no room; left-aligned with
/// the anchor and kept 8 px inside the window.
pub fn popover_position(
  anchor: (Vec2, Vec2),
  card: Vec2,
  placement: Placement,
  gap: f32,
  size: Vec2,
) -> Vec2 {
  let (at, extent) = anchor;
  let above = at.y - gap - card.y;
  let below = at.y + extent.y + gap;
  let y = match placement {
    Placement::Above if above >= 8.0 => above,
    Placement::Above => below,
    Placement::Below if below + card.y <= size.y - 8.0 => below,
    Placement::Below => above,
  };
  let x = at.x.min(size.x - card.x - 8.0).max(8.0);
  let y = y.min(size.y - card.y - 8.0).max(8.0);
  Vec2::new(x.round(), y.round())
}

/// A popover layer of `size`: `body` in a card next to `anchor`
/// (top-left and size, in window coordinates; see [`popover_position`]),
/// above a transparent catcher over the whole window. Unlike a modal it
/// does not dim the window. A click outside the card reports
/// [`POPOVER_DISMISS_ACTION`]; clicks on the card that hit no control
/// report [`POPOVER_CARD_ACTION`]; controls in `body` report their own
/// actions. A card taller than the window is cut to fit.
pub fn popover_layer(
  body: Widget,
  anchor: (Vec2, Vec2),
  placement: Placement,
  size: Vec2,
  style: &PopoverStyle,
) -> Widget {
  let clear = (0.0, 0.0, 0.0, 0.0);
  let mut outside = flat_button(POPOVER_DISMISS_ACTION, "", clear, clear);
  set_bounds(&mut outside, 0.0, 0.0, size.x, size.y);

  let mut card = Widget::container();
  if let Widget::Container { layout, children, padding, style: s, .. } =
    &mut card
  {
    *layout = Layout {
      direction: Direction::Column,
      align_items: Align::Stretch,
      ..Layout::default()
    };
    *padding = style.padding;
    *s = style.card.clone();
    children.push(body);
  }
  let w = style.width.min(size.x - 16.0).max(80.0);
  let h = measure_height(&card, w).min(size.y - 16.0);
  let at =
    popover_position(anchor, Vec2::new(w, h), placement, style.gap, size);
  set_bounds(&mut card, 0.0, 0.0, w, h);
  let mut inside = flat_button(POPOVER_CARD_ACTION, "", clear, clear);
  set_bounds(&mut inside, 0.0, 0.0, w, h);
  let mut holder = free_layout(vec![inside, card], Vec2::new(w, h));
  if let Widget::Container { id, .. } = &mut holder {
    *id = Some(style.id.clone());
  }
  set_bounds(&mut holder, at.x, at.y, w, h);
  free_layout(vec![outside, holder], size)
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
  /// Seconds since it was pushed.
  pub age: f32,
  /// A button in the toast: its label and the action it reports, for
  /// "Show", "Undo" and the like (see [`ToastQueue::push_with_action`]).
  pub action: Option<(String, String)>,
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
  /// Slide toasts in from the right edge when they arrive and out when
  /// they expire. On unless the environment asks for reduced motion
  /// (`GLOOMY_REDUCED_MOTION=1`, see [`crate::animation`]).
  pub animate: bool,
}

/// Seconds a toast takes to slide in.
pub const TOAST_ENTER: f32 = 0.35;
/// Seconds a toast takes to slide out at its end.
pub const TOAST_EXIT: f32 = 0.25;

impl Default for ToastQueue {
  fn default() -> Self {
    Self {
      toasts: Vec::new(),
      next_id: 1,
      max_visible: 4,
      width: 340.0,
      margin: Vec2::new(20.0, 20.0),
      animate: !crate::animation::reduced_motion_from_env(),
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
      age: 0.0,
      action: None,
    });
    id
  }

  /// Adds a toast with a button labelled `label` that reports `action`
  /// when clicked: the application handles it like any other action
  /// (and may [`dismiss_action`](Self::dismiss_action) the toast).
  /// Returns its id.
  pub fn push_with_action(
    &mut self,
    text: impl Into<String>,
    kind: ToastKind,
    seconds: f32,
    label: impl Into<String>,
    action: impl Into<String>,
  ) -> u64 {
    let id = self.push(text, kind, seconds);
    if let Some(t) = self.toasts.last_mut() {
      t.action = Some((label.into(), action.into()));
    }
    id
  }

  /// Changes the text of toast `id` and shows it `seconds` from now,
  /// in its place and without sliding in again, for a value that
  /// changes while it is shown (a zoom level pressed up and down).
  /// Returns false when the toast is gone; push a new one then.
  pub fn update(
    &mut self,
    id: u64,
    text: impl Into<String>,
    seconds: f32,
  ) -> bool {
    match self.toasts.iter_mut().find(|t| t.id == id) {
      Some(t) => {
        t.text = text.into();
        t.remaining = seconds;
        true
      }
      None => false,
    }
  }

  /// Removes every toast whose button reports `action`. Returns whether
  /// there was one.
  pub fn dismiss_action(&mut self, action: &str) -> bool {
    let before = self.toasts.len();
    self.toasts.retain(|t| t.action.as_ref().is_none_or(|(_, a)| a != action));
    before != self.toasts.len()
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
      t.age += dt;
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

  /// Ends every toast's slide-in now, as for a snapshot.
  pub fn settle(&mut self) {
    for t in &mut self.toasts {
      t.age = t.age.max(TOAST_ENTER);
    }
  }

  /// Whether a toast is sliding in or out: draw the next frame.
  pub fn is_animating(&self) -> bool {
    self.animate
      && self.toasts.iter().any(|t| {
        t.age < TOAST_ENTER
          || (t.remaining.is_finite() && t.remaining < TOAST_EXIT)
      })
  }

  /// How far toast `t` is pushed to the right of its place, as a share
  /// of the distance to just past the window edge (0 in place).
  fn slide(&self, t: &Toast) -> f32 {
    if !self.animate {
      return 0.0;
    }
    let enter =
      1.0 - crate::animation::Easing::OutBack.apply(t.age / TOAST_ENTER);
    let exit = if t.remaining.is_finite() {
      let q = (1.0 - t.remaining / TOAST_EXIT).clamp(0.0, 1.0);
      q * q
    } else {
      0.0
    };
    // The overshoot of the way in is negative: keep it.
    if exit > 0.0 {
      exit.max(enter)
    } else {
      enter
    }
  }

  /// An overlay layer of `size` with the visible toasts stacked in the
  /// bottom-right corner, or `None` when there are none. With
  /// [`animate`](Self::animate) on, a new toast slides in from the right
  /// edge with a little overshoot and an expiring one slides out.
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
      let away = self.slide(t) * (w + self.margin.x + 8.0);
      set_bounds(&mut card, size.x - w - self.margin.x + away, bottom, w, h);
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
  /// The entry's shortcut, shown as a keycap on the right (`Ctrl+T`).
  pub keys: Option<String>,
}

impl MenuItem {
  /// An entry showing `label` that reports `action`.
  pub fn new(label: impl Into<String>, action: impl Into<String>) -> Self {
    Self { label: label.into(), action: action.into(), keys: None }
  }

  /// This entry with its shortcut shown as a keycap on the right.
  pub fn with_keys(mut self, keys: impl Into<String>) -> Self {
    self.keys = Some(keys.into());
    self
  }
}

/// The text size of menu entries.
const MENU_TEXT: f32 = 13.0;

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
    let face = crate::fonts::FontFace::Sans;
    let longest = items
      .iter()
      .map(|i| {
        let keys = i.keys.as_deref().map_or(0.0, |k| {
          crate::kbd::Keycap::new(k, face, MENU_TEXT).advance + 24.0
        });
        crate::fonts::measure(face, MENU_TEXT, &i.label) + keys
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
        *s = MENU_TEXT;
        *color = c.text;
      }
      let face = crate::fonts::FontFace::Sans;
      let m = crate::fonts::line_metrics(face, MENU_TEXT);
      let ly = top + (row_h - (m.ascent + m.descent)) * 0.5;
      set_bounds(&mut label, pad + 12.0, ly, w - pad * 2.0 - 12.0, row_h);
      children.push(b);
      children.push(label);
      if let Some(keys) = &item.keys {
        let mut k = crate::kbd::label(keys, MENU_TEXT, c.text_secondary);
        let kw = match &k {
          Widget::Label { width, .. } => *width,
          _ => 0.0,
        };
        set_bounds(&mut k, w - pad - 8.0 - kw, ly, kw, row_h);
        children.push(k);
      }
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
  let mut children = vec![bar, text];
  if let Some((label, action)) = &t.action {
    // The toast's own button, before the close button.
    // The toast's text size, not a button's.
    let text = format!("<size=\"13\">{label}</size>");
    let mut b = flat_button(action, &text, c.hover, c.text);
    let w = crate::fonts::measure(crate::fonts::FontFace::Sans, 13.0, label);
    if let Widget::Button { width, height, style, .. } = &mut b {
      *width = Some(w.ceil() + 20.0);
      *height = Some(24.0);
      style.idle = BoxStyle::fill(c.hover).with_radius(5.0);
      style.hover = BoxStyle::fill(crate::theme::mix(c.hover, c.text, 0.15))
        .with_radius(5.0);
      style.active = style.hover.clone();
    }
    children.push(b);
  }
  children.push(close);
  let mut card = Widget::container();
  if let Widget::Container {
    layout, children: ch, padding, style, id, ..
  } = &mut card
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
    *ch = children;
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
    q.tick(TOAST_ENTER);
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
  fn a_toast_button_reports_its_action_and_dismisses_by_it() {
    let theme = Theme::psychotropic();
    let mut q = ToastQueue::new();
    q.animate = false;
    q.push("plain", ToastKind::Info, 5.0);
    q.push_with_action("asks", ToastKind::Warning, 9.0, "Show", "go:2");
    let size = Vec2::new(800.0, 600.0);
    let mut w = q.layer(size, &theme).unwrap();
    crate::layout_engine::compute_layout(&mut w, 0.0, 0.0, size.x, size.y);
    // Find the button by walking the newest card.
    fn find(w: &Widget, out: &mut Vec<(String, crate::WidgetBounds)>) {
      match w {
        Widget::Button { action, bounds, .. } => {
          out.push((action.clone(), *bounds))
        }
        Widget::Container { children, .. } => {
          children.iter().for_each(|c| find(c, out))
        }
        _ => {}
      }
    }
    let mut buttons = Vec::new();
    find(&w, &mut buttons);
    let names: Vec<&str> = buttons.iter().map(|b| b.0.as_str()).collect();
    assert!(names.contains(&"go:2"), "{names:?}");
    // Only the toast that has one shows a button besides the close.
    assert_eq!(names.iter().filter(|n| n.starts_with("toast:")).count(), 2);
    let hit = crate::ui::hit_test(
      &w,
      {
        let (_, b) = buttons.iter().find(|b| b.0 == "go:2").unwrap();
        let card = match &w {
          Widget::Container { children, .. } => children[0].bounds(),
          _ => unreachable!(),
        };
        Vec2::new(card.x + b.x + b.width * 0.5, card.y + b.y + b.height * 0.5)
      },
      None,
    );
    assert_eq!(hit.map(|h| h.action).as_deref(), Some("go:2"));
    assert!(q.dismiss_action("go:2"));
    assert_eq!(q.toasts().len(), 1);
    assert!(!q.dismiss_action("go:2"));
  }

  /// The x of the newest toast's card.
  fn newest_x(q: &ToastQueue) -> f32 {
    let w = q.layer(Vec2::new(800.0, 600.0), &Theme::dark()).unwrap();
    let Widget::Container { children, .. } = &w else { panic!() };
    children[0].bounds().x
  }

  #[test]
  fn toasts_slide_in_from_the_right_and_out_at_their_end() {
    let mut q = ToastQueue::new();
    q.animate = true;
    q.push("saved", ToastKind::Success, 2.0);
    let place = 800.0 - q.width - q.margin.x;
    // Just pushed: beyond the right edge.
    assert!(newest_x(&q) >= 800.0);
    assert!(q.is_animating());
    q.tick(TOAST_ENTER * 0.25);
    let x = newest_x(&q);
    assert!(x > place && x < 800.0, "on its way: {x}");
    // It overshoots its place a little before settling.
    q.tick(TOAST_ENTER * 0.25);
    assert!(newest_x(&q) < place);
    q.tick(TOAST_ENTER * 0.5);
    assert!((newest_x(&q) - place).abs() < 0.5);
    assert!(!q.is_animating());
    // Its last moments: on the way out again.
    q.tick(2.0 - TOAST_ENTER - TOAST_EXIT * 0.5);
    assert!(q.is_animating());
    assert!(newest_x(&q) > place + 1.0);
    // Sticky toasts never slide out.
    let mut s = ToastQueue::new();
    s.animate = true;
    s.push("sticky", ToastKind::Error, f32::INFINITY);
    s.tick(100.0);
    assert!(!s.is_animating());
  }

  #[test]
  fn an_updated_toast_keeps_its_place_and_starts_its_time_again() {
    let mut q = ToastQueue::new();
    q.animate = true;
    let id = q.push("110 %", ToastKind::Info, 1.0);
    q.tick(TOAST_ENTER);
    let place = newest_x(&q);
    // Nearly gone, sliding out: an update brings it back in place with
    // the new text and its full time, without sliding in again.
    q.tick(1.0 - TOAST_ENTER - TOAST_EXIT * 0.5);
    assert!(newest_x(&q) > place + 1.0);
    assert!(q.update(id, "125 %", 1.0));
    assert_eq!(q.toasts().len(), 1);
    assert_eq!(q.toasts()[0].text, "125 %");
    assert_eq!(q.toasts()[0].id, id);
    assert!((newest_x(&q) - place).abs() < 0.5);
    assert_eq!(q.next_expiry(), Some(1.0));
    // A toast that is gone cannot be updated.
    q.tick(1.5);
    assert!(!q.update(id, "150 %", 1.0));
    assert!(q.is_empty());
  }

  #[test]
  fn toasts_without_animation_show_in_place_at_once() {
    let mut q = ToastQueue::new();
    q.animate = false;
    q.push("saved", ToastKind::Success, 2.0);
    assert_eq!(newest_x(&q), 800.0 - q.width - q.margin.x);
    assert!(!q.is_animating());
  }

  #[test]
  fn a_popover_opens_on_its_side_and_flips_when_there_is_no_room() {
    let size = Vec2::new(800.0, 600.0);
    let card = Vec2::new(200.0, 100.0);
    // A status line item at the bottom: above it.
    let at = (Vec2::new(40.0, 570.0), Vec2::new(60.0, 20.0));
    let p = popover_position(at, card, Placement::Above, 6.0, size);
    assert_eq!(p, Vec2::new(40.0, 464.0));
    // No room above: below.
    let top = (Vec2::new(40.0, 30.0), Vec2::new(60.0, 20.0));
    let p = popover_position(top, card, Placement::Above, 6.0, size);
    assert_eq!(p.y, 56.0);
    // A header button on the right: below, kept inside the window.
    let right = (Vec2::new(760.0, 10.0), Vec2::new(30.0, 30.0));
    let p = popover_position(right, card, Placement::Below, 6.0, size);
    assert_eq!(p, Vec2::new(592.0, 46.0));
  }

  #[test]
  fn a_popover_layer_catches_clicks_outside_and_on_its_card() {
    let size = Vec2::new(800.0, 600.0);
    let body =
      flat_button("pick", "Pick", (0.2, 0.2, 0.2, 1.0), (1.0, 1.0, 1.0, 1.0));
    let style = PopoverStyle { width: 200.0, ..PopoverStyle::default() };
    let anchor = (Vec2::new(100.0, 500.0), Vec2::new(50.0, 20.0));
    let mut layer =
      popover_layer(body, anchor, Placement::Above, size, &style);
    crate::compute_layout(&mut layer, 0.0, 0.0, size.x, size.y);
    let hit = |p: Vec2| crate::hit_test(&layer, p, None).map(|h| h.action);
    assert_eq!(
      hit(Vec2::new(700.0, 100.0)).as_deref(),
      Some(POPOVER_DISMISS_ACTION)
    );
    let none = crate::InteractionState::default();
    let card = crate::text_area::absolute_bounds(&layer, &none, "popover")
      .expect("the card holder has the style's id");
    assert!(card.y + card.height <= 494.0 + 0.5, "above the anchor");
    // The button in the card, then the card's empty corner.
    let inner = Vec2::new(card.x + 20.0, card.y + 20.0);
    assert_eq!(hit(inner).as_deref(), Some("pick"));
    let corner =
      Vec2::new(card.x + card.width - 3.0, card.y + card.height - 3.0);
    assert_eq!(hit(corner).as_deref(), Some(POPOVER_CARD_ACTION));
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
