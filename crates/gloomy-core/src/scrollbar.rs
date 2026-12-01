//! Scrollbars that work like a desktop application's.
//!
//! Scrollable containers (a `Container` with `scrollable` and an `id`),
//! `VirtualList`s and text areas show a scrollbar on each side their
//! content overflows. With the mouse the user can:
//!
//! - drag the thumb: the content follows the pointer in proportion,
//!   also when the pointer leaves the bar or the window, until the
//!   button is released anywhere (the bar captures the pointer);
//! - press on the track beside the thumb: the content moves a page
//!   towards the pointer, and keeps paging while the button is held
//!   until the thumb reaches the pointer;
//! - point at the bar: the thumb grows thicker and a faint track shows;
//!   while it is dragged it is drawn stronger still.
//!
//! The thumb is never shorter than [`MIN_THUMB`], so it stays easy to
//! grab in a list of thousands of rows; its length and position come
//! from the whole content (a `VirtualList`'s total height, not the
//! items on screen). All sizes are logical pixels: bars grow with the
//! window's zoom, and hit testing matches what is drawn.
//!
//! Applications need no extra wiring: [`hit_test`](crate::hit_test)
//! reports a bar under the pointer as an [`action`] (so it can be
//! hovered, and covers what lies under it), and
//! [`handle_pointer_event`](crate::handle_pointer_event) handles
//! presses, drags and releases on bars before anything else. The wheel
//! ([`scroll_at`](crate::scroll_at)) and offsets set by the program use
//! the same offsets and the same limits as dragging.
//!
//! Paging repeats on a timer: while the track is held, [`next_repeat`]
//! says when to send the pointer position again as a
//! `PointerEvent::Move`. `gloomy-app` does that by itself.

use crate::interaction::InteractionState;
use crate::ui::RenderContext;
use crate::widget::{Color, Widget};
use glam::Vec2;
use std::cell::RefCell;
use std::time::{Duration, Instant};

/// The shortest a thumb gets, in logical pixels (unless the track
/// itself is shorter).
pub const MIN_THUMB: f32 = 24.0;

/// Width of the strip along the edge of a scrollable container that
/// takes presses on its scrollbar.
pub const CONTAINER_BAR_WIDTH: f32 = 10.0;

/// Space left free at both ends of a container's or a list's track.
const TRACK_INSET: f32 = 4.0;

/// How long the track is held before paging repeats.
pub const REPEAT_DELAY: Duration = Duration::from_millis(400);

/// How often paging repeats while the track stays held.
pub const REPEAT_INTERVAL: Duration = Duration::from_millis(50);

/// How much of the visible part one page scrolls: a little less than
/// all of it, so a line of the old view stays in sight.
pub const PAGE_FRACTION: f32 = 0.9;

/// Thumb color of scrollable containers: a grey that shows on light and
/// dark backgrounds alike.
pub const CONTAINER_THUMB_COLOR: Color = (0.5, 0.5, 0.55, 0.45);

const ACTION_PREFIX: &str = "scrollbar:";

/// Which way a scrollbar scrolls.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Axis {
  /// Up and down, along the right edge.
  Vertical,
  /// Left and right, along the bottom edge.
  Horizontal,
}

impl Axis {
  fn tag(self) -> &'static str {
    match self {
      Axis::Vertical => "v",
      Axis::Horizontal => "h",
    }
  }

  /// The part of `v` along this axis.
  pub fn along(self, v: Vec2) -> f32 {
    match self {
      Axis::Vertical => v.y,
      Axis::Horizontal => v.x,
    }
  }

  /// The part of `v` across this axis.
  pub fn across(self, v: Vec2) -> f32 {
    match self {
      Axis::Vertical => v.x,
      Axis::Horizontal => v.y,
    }
  }

  /// A vector with `along` on this axis and `across` on the other.
  fn vec(self, along: f32, across: f32) -> Vec2 {
    match self {
      Axis::Vertical => Vec2::new(across, along),
      Axis::Horizontal => Vec2::new(along, across),
    }
  }
}

/// The kind of widget a scrollbar belongs to, which decides where its
/// offset is kept.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Owner {
  /// A scrollable `Container`: `InteractionState::scroll_offsets`.
  Container,
  /// A `VirtualList`: the list's `state`.
  List,
  /// A `TextArea`: `InteractionState::text_edits`.
  TextArea,
}

/// One scrollbar: where it is and what it shows.
#[derive(Debug, Clone, PartialEq)]
pub struct Bar {
  /// Id of the widget it scrolls.
  pub id: String,
  pub owner: Owner,
  pub axis: Axis,
  /// Top-left corner of the track (the whole length of the bar, which
  /// takes presses), in the coordinates the bar was asked for in.
  pub track_pos: Vec2,
  /// Size of the track.
  pub track_size: Vec2,
  /// Length of the visible part of the content along the axis.
  pub viewport: f32,
  /// Length of the whole content along the axis.
  pub content: f32,
  /// How far the content is scrolled.
  pub offset: f32,
}

impl Bar {
  /// The largest offset: the end of the content in view.
  pub fn max_offset(&self) -> f32 {
    (self.content - self.viewport).max(0.0)
  }

  /// Where the track starts along the axis.
  pub fn track_start(&self) -> f32 {
    self.axis.along(self.track_pos)
  }

  /// Length of the track.
  pub fn track_len(&self) -> f32 {
    self.axis.along(self.track_size).max(0.0)
  }

  /// Length of the thumb: the visible share of the track, at least
  /// [`MIN_THUMB`] and at most the track.
  pub fn thumb_len(&self) -> f32 {
    let track = self.track_len();
    if self.content <= 0.0 {
      return track;
    }
    (track * self.viewport / self.content).max(MIN_THUMB).min(track)
  }

  /// Where the thumb starts along the axis.
  pub fn thumb_start(&self) -> f32 {
    let max = self.max_offset();
    let t = if max > 0.0 { (self.offset / max).clamp(0.0, 1.0) } else { 0.0 };
    self.track_start() + (self.track_len() - self.thumb_len()) * t
  }

  /// The offset that puts the thumb's start at `start` (kept within
  /// the track).
  pub fn offset_for_thumb_at(&self, start: f32) -> f32 {
    let room = self.track_len() - self.thumb_len();
    if room <= 0.0 {
      return self.offset.clamp(0.0, self.max_offset());
    }
    ((start - self.track_start()) / room).clamp(0.0, 1.0) * self.max_offset()
  }

  /// How far a press on the track scrolls.
  pub fn page(&self) -> f32 {
    (self.viewport * PAGE_FRACTION).max(1.0)
  }

  /// Whether `pos` is on the track (thumb included).
  pub fn contains(&self, pos: Vec2) -> bool {
    let p = self.track_pos;
    let s = self.track_size;
    pos.x >= p.x && pos.y >= p.y && pos.x <= p.x + s.x && pos.y <= p.y + s.y
  }

  /// Whether `pos` is on the thumb.
  pub fn thumb_contains(&self, pos: Vec2) -> bool {
    let a = self.axis.along(pos);
    let start = self.thumb_start();
    self.contains(pos) && a >= start && a <= start + self.thumb_len()
  }

  /// The action [`hit_test`](crate::hit_test) reports for this bar.
  pub fn action(&self) -> String {
    action(&self.id, self.axis)
  }
}

/// The action [`hit_test`](crate::hit_test) reports for the scrollbar
/// of widget `id` on `axis`: `scrollbar:v:<id>` or `scrollbar:h:<id>`.
pub fn action(id: &str, axis: Axis) -> String {
  format!("{ACTION_PREFIX}{}:{id}", axis.tag())
}

/// The axis and widget id of a scrollbar action, `None` for any other
/// action.
pub fn parse_action(action: &str) -> Option<(Axis, &str)> {
  let rest = action.strip_prefix(ACTION_PREFIX)?;
  if let Some(id) = rest.strip_prefix("v:") {
    Some((Axis::Vertical, id))
  } else {
    rest.strip_prefix("h:").map(|id| (Axis::Horizontal, id))
  }
}

// ── Scrollable containers ────────────────────────────────────────────

/// Size of what a container holds: from its top-left corner to the
/// right and bottom edges of its furthest children, plus its padding.
pub fn content_size(widget: &Widget) -> Vec2 {
  let Widget::Container { children, padding, .. } = widget else {
    return Vec2::ZERO;
  };
  let mut end = Vec2::ZERO;
  for c in children {
    let b = c.bounds();
    end = end.max(Vec2::new(b.x + b.width, b.y + b.height));
  }
  end + Vec2::splat(*padding)
}

/// How far a scrollable container can scroll: right, down. Zero for a
/// container whose content fits, and for any other widget.
pub fn max_scroll(widget: &Widget) -> Vec2 {
  match widget {
    Widget::Container { scrollable: true, bounds, .. } => {
      let content = content_size(widget);
      Vec2::new(
        (content.x - bounds.width).max(0.0),
        (content.y - bounds.height).max(0.0),
      )
    }
    _ => Vec2::ZERO,
  }
}

/// The scroll offset a scrollable container is drawn and hit tested
/// with: its entry in `scroll_offsets`, kept within
/// [`max_scroll`]. Zero for containers that do not scroll.
pub fn container_offset(
  widget: &Widget,
  interaction: Option<&InteractionState>,
) -> Vec2 {
  let Widget::Container { scrollable: true, id: Some(id), .. } = widget else {
    return Vec2::ZERO;
  };
  let Some(off) = interaction.and_then(|i| i.scroll_offsets.get(id)) else {
    return Vec2::ZERO;
  };
  off.clamp(Vec2::ZERO, max_scroll(widget))
}

fn container_bars(
  widget: &Widget,
  pos: Vec2,
  interaction: Option<&InteractionState>,
) -> Vec<Bar> {
  let Widget::Container { scrollable: true, id: Some(id), bounds, .. } =
    widget
  else {
    return Vec::new();
  };
  let content = content_size(widget);
  let offset = container_offset(widget, interaction);
  let over_y = content.y > bounds.height + 0.5;
  let over_x = content.x > bounds.width + 0.5;
  let w = CONTAINER_BAR_WIDTH;
  let mut bars = Vec::new();
  if over_y {
    let corner = if over_x { w } else { 0.0 };
    bars.push(Bar {
      id: id.clone(),
      owner: Owner::Container,
      axis: Axis::Vertical,
      track_pos: pos + Vec2::new(bounds.width - w, TRACK_INSET),
      track_size: Vec2::new(w, bounds.height - TRACK_INSET * 2.0 - corner),
      viewport: bounds.height,
      content: content.y,
      offset: offset.y,
    });
  }
  if over_x {
    let corner = if over_y { w } else { 0.0 };
    bars.push(Bar {
      id: id.clone(),
      owner: Owner::Container,
      axis: Axis::Horizontal,
      track_pos: pos + Vec2::new(TRACK_INSET, bounds.height - w),
      track_size: Vec2::new(bounds.width - TRACK_INSET * 2.0 - corner, w),
      viewport: bounds.width,
      content: content.x,
      offset: offset.x,
    });
  }
  bars
}

// ── Finding bars ─────────────────────────────────────────────────────

/// The scrollbars `widget` shows when its top-left corner is at `pos`
/// (in the same coordinates as the pointer it is compared with). Empty
/// when nothing overflows, and for widgets without scrollbars.
pub fn bars_of(
  widget: &Widget,
  pos: Vec2,
  interaction: Option<&InteractionState>,
) -> Vec<Bar> {
  match widget {
    Widget::Container { .. } => container_bars(widget, pos, interaction),
    Widget::VirtualList { .. } => {
      crate::virtual_list::list_bar(widget, pos).into_iter().collect()
    }
    Widget::TextArea { .. } => {
      crate::text_area::area_bars(widget, pos, interaction)
    }
    _ => Vec::new(),
  }
}

/// The scrollbar of widget `id` on `axis`, in window coordinates, if it
/// shows one.
pub fn find_bar(
  root: &Widget,
  interaction: &InteractionState,
  id: &str,
  axis: Axis,
) -> Option<Bar> {
  let mut out = None;
  crate::text_area::walk_with_origin(
    root,
    Vec2::ZERO,
    interaction,
    &mut |w, origin| {
      if out.is_some() {
        return false;
      }
      if w.id() == Some(id) {
        let b = w.bounds();
        let pos = origin + Vec2::new(b.x, b.y);
        out = bars_of(w, pos, Some(interaction))
          .into_iter()
          .find(|bar| bar.axis == axis);
      }
      true
    },
  );
  out
}

/// Scrolls what `bar` belongs to to `offset` (kept within its range).
/// A `VirtualList` takes the new offset at its next layout.
fn set_offset(
  root: &Widget,
  interaction: &mut InteractionState,
  bar: &Bar,
  offset: f32,
) {
  let v = offset.clamp(0.0, bar.max_offset());
  match bar.owner {
    Owner::Container => {
      let e =
        interaction.scroll_offsets.entry(bar.id.clone()).or_insert(Vec2::ZERO);
      match bar.axis {
        Axis::Vertical => e.y = v,
        Axis::Horizontal => e.x = v,
      }
    }
    Owner::TextArea => crate::text_area::set_area_scroll(
      root,
      interaction,
      &bar.id,
      bar.axis,
      v,
    ),
    Owner::List => {
      crate::virtual_list::request_list_scroll(root, interaction, &bar.id, v)
    }
  }
}

// ── Pressing, dragging, releasing ────────────────────────────────────

/// What the held button grips.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Grip {
  /// The thumb, `grab` pixels from its start.
  Thumb { grab: f32 },
  /// The track beside the thumb: paging in direction `dir` (-1 or 1),
  /// next at `next` (none while the pointer is not beyond the thumb).
  Track { dir: f32, next: Option<Instant> },
}

/// The scrollbar the primary button is held on.
#[derive(Debug, Clone, PartialEq)]
struct Press {
  id: String,
  axis: Axis,
  grip: Grip,
  /// The application keeps `InteractionState::is_pressed` up to date,
  /// so a release it noticed ends the press even if the release event
  /// itself never came.
  tracks_button: bool,
}

thread_local! {
  // A pointer presses one thing at a time, and like the window systems'
  // pointer capture it belongs to the thread of the event loop. The
  // press is only valid while `InteractionState::active_action` names
  // its bar, so a stale one is never used.
  static PRESS: RefCell<Option<Press>> = const { RefCell::new(None) };
}

fn current(interaction: &InteractionState) -> Option<Press> {
  PRESS.with(|p| {
    let p = p.borrow();
    let press = p.as_ref()?;
    let named = interaction.active_action.as_deref()
      == Some(action(&press.id, press.axis).as_str());
    let held = !press.tracks_button || interaction.is_pressed;
    (named && held).then(|| press.clone())
  })
}

fn store(press: Option<Press>) {
  PRESS.with(|p| *p.borrow_mut() = press);
}

/// Whether a scrollbar is held (its thumb dragged or its track
/// pressed).
pub fn is_dragging(interaction: &InteractionState) -> bool {
  current(interaction).is_some()
}

/// When paging should repeat while a track is held: the time to send
/// the pointer position again (`PointerEvent::Move`). `None` when no
/// track is held, or the thumb has reached the pointer.
pub fn next_repeat(interaction: &InteractionState) -> Option<Instant> {
  match current(interaction)?.grip {
    Grip::Track { next, .. } => next,
    Grip::Thumb { .. } => None,
  }
}

/// Whether `pos` is on the track past the thumb in direction `dir`.
fn beyond_thumb(bar: &Bar, dir: f32, pos: Vec2) -> bool {
  if !bar.contains(pos) {
    return false;
  }
  let a = bar.axis.along(pos);
  if dir < 0.0 {
    a < bar.thumb_start()
  } else {
    a > bar.thumb_start() + bar.thumb_len()
  }
}

/// The primary button went down at `pos` at time `now`. Returns whether
/// it went down on a scrollbar (which then holds the pointer).
pub(crate) fn pointer_down(
  root: &Widget,
  interaction: &mut InteractionState,
  pos: Vec2,
  now: Instant,
) -> bool {
  store(None);
  let Some(hit) = crate::ui::hit_test(root, pos, Some(interaction)) else {
    return false;
  };
  let Some((axis, id)) = parse_action(&hit.action) else { return false };
  let Some(bar) = find_bar(root, interaction, id, axis) else {
    return false;
  };
  let grip = if bar.thumb_contains(pos) {
    Grip::Thumb { grab: axis.along(pos) - bar.thumb_start() }
  } else {
    let dir = if axis.along(pos) < bar.thumb_start() { -1.0 } else { 1.0 };
    set_offset(root, interaction, &bar, bar.offset + dir * bar.page());
    Grip::Track { dir, next: Some(now + REPEAT_DELAY) }
  };
  interaction.active_action = Some(bar.action());
  store(Some(Press {
    id: bar.id.clone(),
    axis,
    grip,
    tracks_button: interaction.is_pressed,
  }));
  true
}

/// The pointer moved to `pos` at time `now`. `None` when no scrollbar
/// is held; otherwise the bar used the move, wherever the pointer is.
pub(crate) fn pointer_move(
  root: &Widget,
  interaction: &mut InteractionState,
  pos: Vec2,
  now: Instant,
) -> Option<bool> {
  let Some(mut press) = current(interaction) else {
    store(None);
    return None;
  };
  let Some(bar) = find_bar(root, interaction, &press.id, press.axis) else {
    // The widget is gone, or no longer overflows.
    end_press(interaction);
    return Some(false);
  };
  match press.grip {
    Grip::Thumb { grab } => {
      let offset = bar.offset_for_thumb_at(bar.axis.along(pos) - grab);
      set_offset(root, interaction, &bar, offset);
    }
    Grip::Track { dir, next } => {
      let next = if !beyond_thumb(&bar, dir, pos) {
        // Paused while the pointer is off the track or on the thumb.
        None
      } else {
        match next {
          // Back past the thumb: paging goes on.
          None => Some(now + REPEAT_INTERVAL),
          Some(t) if now < t => Some(t),
          Some(_) => {
            set_offset(root, interaction, &bar, bar.offset + dir * bar.page());
            let after = find_bar(root, interaction, &press.id, press.axis);
            after
              .filter(|b| beyond_thumb(b, dir, pos))
              .map(|_| now + REPEAT_INTERVAL)
          }
        }
      };
      press.grip = Grip::Track { dir, next };
      store(Some(press));
    }
  }
  Some(true)
}

fn end_press(interaction: &mut InteractionState) {
  if let Some(p) = PRESS.with(|p| p.borrow_mut().take()) {
    let name = action(&p.id, p.axis);
    if interaction.active_action.as_deref() == Some(name.as_str()) {
      interaction.active_action = None;
    }
  }
}

/// The primary button was released. Returns whether it ended a press
/// on a scrollbar.
pub(crate) fn pointer_up(interaction: &mut InteractionState) -> bool {
  let held = PRESS.with(|p| p.borrow().is_some());
  end_press(interaction);
  held
}

// ── Drawing ──────────────────────────────────────────────────────────

/// How a kind of scrollbar is drawn across its track.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Look {
  /// Thickness of the thumb at rest.
  pub rest: f32,
  /// Thickness of the thumb and track while pointed at or held.
  pub wide: f32,
  /// Distance of the thumb's middle from the start of the track,
  /// across it.
  pub middle: f32,
}

/// How a bar shows: at rest, pointed at, held.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Shade {
  Rest,
  Hover,
  Active,
}

pub(crate) fn shade(
  bar: &Bar,
  interaction: Option<&InteractionState>,
) -> Shade {
  let Some(i) = interaction else { return Shade::Rest };
  let name = bar.action();
  if i.is_active(&name) {
    Shade::Active
  } else if i.is_hovered(&name) {
    Shade::Hover
  } else {
    Shade::Rest
  }
}

/// `color` moved towards more contrast by `k`, and more opaque: lighter
/// for a dark or middle grey (on a dark background), darker for a light
/// one (on a light background).
fn stronger(color: Color, k: f32) -> Color {
  let lum = 0.2126 * color.0 + 0.7152 * color.1 + 0.0722 * color.2;
  let to =
    if lum < 0.55 { (1.0, 1.0, 1.0, 1.0) } else { (0.0, 0.0, 0.0, 1.0) };
  crate::theme::mix(color, to, k)
}

/// Thickness and colors of thumb and track (none at rest).
pub(crate) fn paint_for(
  look: Look,
  color: Color,
  shade: Shade,
) -> (f32, Color, Option<Color>) {
  let track = crate::theme::with_alpha(color, color.3 * 0.3);
  match shade {
    Shade::Rest => (look.rest, color, None),
    Shade::Hover => (look.wide, stronger(color, 0.2), Some(track)),
    Shade::Active => (look.wide, stronger(color, 0.5), Some(track)),
  }
}

/// Draws `bar` (in window coordinates) in `color`.
pub(crate) fn draw(
  ctx: &mut RenderContext,
  bar: &Bar,
  color: Color,
  look: Look,
) {
  if color.3 <= 0.0 {
    return;
  }
  let (thick, thumb_color, track_color) =
    paint_for(look, color, shade(bar, ctx.interaction));
  let axis = bar.axis;
  let across = axis.across(bar.track_pos) + look.middle - thick * 0.5;
  if let Some(c) = track_color {
    let p = axis.vec(bar.track_start(), across);
    let s = axis.vec(bar.track_len(), thick);
    crate::paint::fill_rect(ctx, p.x, p.y, s.x, s.y, c, thick * 0.5);
  }
  let p = axis.vec(bar.thumb_start(), across);
  let s = axis.vec(bar.thumb_len(), thick);
  crate::paint::fill_rect(ctx, p.x, p.y, s.x, s.y, thumb_color, thick * 0.5);
}

/// Draws the scrollbars of a scrollable container whose top-left corner
/// is at `pos` (window coordinates).
pub(crate) fn draw_container_bars(
  ctx: &mut RenderContext,
  widget: &Widget,
  pos: Vec2,
) {
  let look = Look { rest: 4.0, wide: 8.0, middle: CONTAINER_BAR_WIDTH * 0.5 };
  for bar in container_bars(widget, pos, ctx.interaction) {
    draw(ctx, &bar, CONTAINER_THUMB_COLOR, look);
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  fn bar(content: f32, offset: f32) -> Bar {
    Bar {
      id: "b".into(),
      owner: Owner::Container,
      axis: Axis::Vertical,
      track_pos: Vec2::new(90.0, 10.0),
      track_size: Vec2::new(10.0, 200.0),
      viewport: 200.0,
      content,
      offset,
    }
  }

  #[test]
  fn actions_name_the_widget_and_the_axis() {
    let a = action("log", Axis::Vertical);
    assert_eq!(a, "scrollbar:v:log");
    assert_eq!(parse_action(&a), Some((Axis::Vertical, "log")));
    let h = action("a:b", Axis::Horizontal);
    assert_eq!(parse_action(&h), Some((Axis::Horizontal, "a:b")));
    assert_eq!(parse_action("send"), None);
    assert_eq!(parse_action("scrollbar:x:log"), None);
  }

  #[test]
  fn the_thumb_shows_the_visible_share_of_the_content() {
    // A quarter of the content in view: a quarter of the track.
    let b = bar(800.0, 0.0);
    assert_eq!(b.thumb_len(), 50.0);
    assert_eq!(b.thumb_start(), 10.0);
    let end = bar(800.0, 600.0);
    assert_eq!(end.thumb_start() + end.thumb_len(), 210.0);
    // Half way: the thumb in the middle of the room it moves in.
    let mid = bar(800.0, 300.0);
    assert_eq!(mid.thumb_start(), 10.0 + 75.0);
  }

  #[test]
  fn a_thumb_is_never_shorter_than_the_minimum() {
    let b = bar(1_000_000.0, 0.0);
    assert_eq!(b.thumb_len(), MIN_THUMB);
    // Unless the track is shorter still.
    let mut tiny = bar(1_000_000.0, 0.0);
    tiny.track_size.y = 10.0;
    assert_eq!(tiny.thumb_len(), 10.0);
    assert_eq!(tiny.offset_for_thumb_at(100.0), 0.0);
  }

  #[test]
  fn thumb_positions_map_back_to_offsets() {
    let b = bar(800.0, 0.0);
    for offset in [0.0, 150.0, 300.0, 600.0] {
      let at = bar(800.0, offset);
      assert!((b.offset_for_thumb_at(at.thumb_start()) - offset).abs() < 1e-3);
    }
    // Past either end of the track: the ends of the content.
    assert_eq!(b.offset_for_thumb_at(-500.0), 0.0);
    assert_eq!(b.offset_for_thumb_at(5000.0), 600.0);
  }

  /// A 300 x 200 scrollable column of 20 rows of 50 (800 to scroll),
  /// laid out.
  fn column() -> Widget {
    let rows = (0..20)
      .map(|_| {
        let mut r = Widget::container();
        if let Widget::Container { height, .. } = &mut r {
          *height = Some(50.0);
        }
        r
      })
      .collect();
    let mut w = Widget::container();
    if let Widget::Container {
      id,
      scrollable,
      width,
      height,
      layout,
      children,
      bounds,
      ..
    } = &mut w
    {
      // A root container takes the window's size (as `GloomyDriver`
      // gives it).
      bounds.width = 300.0;
      bounds.height = 200.0;
      *id = Some("col".into());
      *scrollable = true;
      *width = Some(300.0);
      *height = Some(200.0);
      layout.direction = crate::layout::Direction::Column;
      layout.spacing = 0.0;
      *children = rows;
    }
    crate::compute_layout(&mut w, 0.0, 0.0, 300.0, 200.0);
    w
  }

  fn y(i: &InteractionState) -> f32 {
    i.scroll_offsets.get("col").map_or(0.0, |o| o.y)
  }

  #[test]
  fn holding_the_track_pages_again_until_the_thumb_reaches_the_pointer() {
    let ui = column();
    let mut i = InteractionState::new();
    let t0 = Instant::now();
    let ms = |m: u64| t0 + Duration::from_millis(m);
    let at = Vec2::new(295.0, 190.0);
    assert!(pointer_down(&ui, &mut i, at, t0));
    assert_eq!(y(&i), 180.0, "one page at once");
    assert_eq!(next_repeat(&i), Some(t0 + REPEAT_DELAY));
    // Nothing more before the delay.
    pointer_move(&ui, &mut i, at, ms(100));
    assert_eq!(y(&i), 180.0);
    pointer_move(&ui, &mut i, at, ms(400));
    assert_eq!(y(&i), 360.0);
    assert_eq!(next_repeat(&i), Some(ms(450)));
    // Off the track the paging pauses, and goes on when back.
    pointer_move(&ui, &mut i, Vec2::new(100.0, 190.0), ms(450));
    assert_eq!((y(&i), next_repeat(&i)), (360.0, None));
    pointer_move(&ui, &mut i, at, ms(500));
    assert_eq!(next_repeat(&i), Some(ms(550)));
    // Until the thumb is under the pointer: here, the end.
    let mut now = ms(550);
    while let Some(t) = next_repeat(&i) {
      now = now.max(t);
      pointer_move(&ui, &mut i, at, now);
      assert!(now < ms(2000), "paging does not stop");
    }
    assert_eq!(y(&i), 800.0);
    assert!(pointer_up(&mut i));
    assert_eq!(i.active_action, None);
    assert!(!is_dragging(&i));
  }

  #[test]
  fn a_release_the_application_saw_ends_the_press() {
    let ui = column();
    let mut i = InteractionState::new();
    let t0 = Instant::now();
    // The application keeps `is_pressed` (chook-gui does).
    i.set_pressed(true);
    assert!(pointer_down(&ui, &mut i, Vec2::new(295.0, 15.0), t0));
    assert!(is_dragging(&i));
    assert_eq!(i.active_action.as_deref(), Some("scrollbar:v:col"));
    // The release event got lost, but the application saw it (here
    // without `set_pressed`, which also clears `active_action`).
    i.is_pressed = false;
    assert!(!is_dragging(&i));
    assert_eq!(pointer_move(&ui, &mut i, Vec2::new(295.0, 150.0), t0), None);
    assert_eq!(y(&i), 0.0);
  }

  #[test]
  fn hovered_and_held_bars_show_it() {
    let ui = column();
    let mut i = InteractionState::new();
    let bar = find_bar(&ui, &i, "col", Axis::Vertical).expect("bar");
    assert_eq!(shade(&bar, Some(&i)), Shade::Rest);
    i.hovered_action = Some(bar.action());
    assert_eq!(shade(&bar, Some(&i)), Shade::Hover);
    pointer_down(&ui, &mut i, Vec2::new(295.0, 15.0), Instant::now());
    assert_eq!(shade(&bar, Some(&i)), Shade::Active);
    pointer_up(&mut i);
    assert_eq!(shade(&bar, Some(&i)), Shade::Hover);
  }

  #[test]
  fn pointing_and_holding_widen_and_strengthen_the_thumb() {
    let look = Look { rest: 4.0, wide: 8.0, middle: 5.0 };
    let dark = (0.3, 0.3, 0.35, 0.7);
    let (w, c, track) = paint_for(look, dark, Shade::Rest);
    assert_eq!((w, c, track), (4.0, dark, None));
    let (w, hover, track) = paint_for(look, dark, Shade::Hover);
    assert_eq!(w, 8.0);
    assert!(hover.0 > dark.0, "a dark thumb gets lighter");
    assert!(track.is_some());
    let (_, active, _) = paint_for(look, dark, Shade::Active);
    assert!(active.0 > hover.0, "held is stronger than pointed at");
    let light = (0.8, 0.8, 0.82, 1.0);
    let (_, hover, _) = paint_for(look, light, Shade::Hover);
    assert!(hover.0 < light.0, "a light thumb gets darker");
  }
}
