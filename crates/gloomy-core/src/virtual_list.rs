//! Virtualized vertical list of variable-height widgets.
//!
//! `Widget::VirtualList` holds its items as ordinary widgets but only lays
//! out and draws the ones inside the viewport. Item heights are measured
//! once at the current width and cached in [`VirtualListState`]; items in
//! view (and the last item, which is the one usually growing in a chat)
//! are re-measured every layout, so content that changes on screen is
//! always correct. When an item above the viewport changes height, the
//! scroll offset moves by the same amount, so what you are reading stays
//! put.
//!
//! With `stick_to_bottom` the list follows new content at the end until
//! the user scrolls up; it re-attaches when they scroll back to the end or
//! press the "jump to latest" pill, which appears while detached.
//!
//! Scrolling is immediate until the application starts calling
//! [`tick`] once per frame; from then on wheel scrolling is eased.
//!
//! Like `ListView`'s offset, the list's scroll state is kept in the widget
//! (`state`), because layout needs it. Keep the list widget alive between
//! frames (mutate `items` in place) or carry `state` over when you
//! rebuild the tree.

use crate::layout_engine::measure_height;
use crate::paint;
use crate::style::BoxStyle;
use crate::ui::RenderContext;
use crate::widget::{Color, Widget, WidgetBounds};
use glam::Vec2;
use serde::{Deserialize, Serialize};
use std::ops::Range;

/// Width reserved on the right for the scrollbar.
pub const LIST_SCROLLBAR_GUTTER: f32 = 10.0;

/// Look of a virtual list.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VirtualListStyle {
  /// Box behind the list.
  #[serde(default)]
  pub background: BoxStyle,
  /// Scrollbar thumb color (transparent hides it).
  #[serde(default = "default_thumb")]
  pub scrollbar_color: Color,
  /// Background of the "jump to latest" pill.
  #[serde(default = "default_pill_bg")]
  pub jump_background: Color,
  /// Text color of the pill.
  #[serde(default = "default_pill_text")]
  pub jump_text_color: Color,
  /// Border color of the pill.
  #[serde(default = "default_pill_border")]
  pub jump_border: Color,
  /// Label of the pill.
  #[serde(default = "default_pill_label")]
  pub jump_label: String,
}

fn default_thumb() -> Color {
  (0.3, 0.3, 0.35, 0.7)
}
fn default_pill_bg() -> Color {
  (0.06, 0.06, 0.07, 0.96)
}
fn default_pill_text() -> Color {
  (0.85, 0.85, 0.9, 1.0)
}
fn default_pill_border() -> Color {
  (0.2, 0.2, 0.24, 1.0)
}
fn default_pill_label() -> String {
  "Jump to latest".to_string()
}

impl Default for VirtualListStyle {
  fn default() -> Self {
    Self {
      background: BoxStyle::default(),
      scrollbar_color: default_thumb(),
      jump_background: default_pill_bg(),
      jump_text_color: default_pill_text(),
      jump_border: default_pill_border(),
      jump_label: default_pill_label(),
    }
  }
}

impl VirtualListStyle {
  /// A style from a theme's semantic colors.
  pub fn from_theme(theme: &crate::theme::Theme) -> Self {
    let c = &theme.colors;
    Self {
      background: BoxStyle::default(),
      scrollbar_color: c.border,
      jump_background: c.surface,
      jump_text_color: c.text,
      jump_border: c.border,
      jump_label: default_pill_label(),
    }
  }
}

/// Scroll position, height cache and stick-to-bottom state of a list.
#[derive(Debug, Clone, PartialEq)]
pub struct VirtualListState {
  /// Current scroll offset from the top of the content.
  pub scroll_y: f32,
  /// Where eased scrolling is heading.
  pub target_y: f32,
  /// Following the end of the list.
  pub stuck: bool,
  heights: Vec<f32>,
  dirty: Vec<bool>,
  measured_width: f32,
  viewport_h: f32,
  content_h: f32,
  visible: Range<usize>,
  /// Number of items when the list was last at the bottom.
  seen: usize,
  /// `tick` has been called, so scrolling eases.
  animated: bool,
}

impl Default for VirtualListState {
  fn default() -> Self {
    Self {
      scroll_y: 0.0,
      target_y: 0.0,
      stuck: true,
      heights: Vec::new(),
      dirty: Vec::new(),
      measured_width: -1.0,
      viewport_h: 0.0,
      content_h: 0.0,
      visible: 0..0,
      seen: 0,
      animated: false,
    }
  }
}

impl VirtualListState {
  /// Items laid out and drawn in the last layout.
  pub fn visible_range(&self) -> Range<usize> {
    self.visible.clone()
  }

  /// Total content height from the last layout.
  pub fn content_height(&self) -> f32 {
    self.content_h
  }

  /// Viewport height from the last layout.
  pub fn viewport_height(&self) -> f32 {
    self.viewport_h
  }

  /// Largest valid scroll offset.
  pub fn max_scroll(&self) -> f32 {
    (self.content_h - self.viewport_h).max(0.0)
  }

  /// Cached height of item `i`, if measured.
  pub fn item_height(&self, i: usize) -> Option<f32> {
    self.heights.get(i).copied()
  }

  /// Whether the view is at (or within a pixel of) the end.
  pub fn at_bottom(&self) -> bool {
    self.max_scroll() - self.scroll_y <= 1.0
  }

  /// Number of items added since the list was last at the bottom.
  pub fn unseen_items(&self) -> usize {
    self.heights.len().saturating_sub(self.seen)
  }

  /// Marks item `i` for re-measuring at the next layout. Needed only
  /// when an item changes while scrolled out of view.
  pub fn invalidate(&mut self, i: usize) {
    if let Some(d) = self.dirty.get_mut(i) {
      *d = true;
    }
  }

  /// Re-measures every item at the next layout.
  pub fn invalidate_all(&mut self) {
    self.dirty.iter_mut().for_each(|d| *d = true);
  }

  /// Scrolls by `dy` pixels (positive towards the end). Scrolling up
  /// detaches from the bottom; reaching the end re-attaches.
  pub fn scroll_by(&mut self, dy: f32) {
    let max = self.max_scroll();
    self.target_y = (self.target_y + dy).clamp(0.0, max);
    self.stuck = self.target_y >= max - 1.0;
    if !self.animated {
      self.scroll_y = self.target_y;
    }
  }

  /// Scrolls so item `i` is at the top of the viewport.
  pub fn scroll_to_item(&mut self, i: usize, spacing: f32, padding: f32) {
    let top =
      padding + self.heights.iter().take(i).map(|h| h + spacing).sum::<f32>();
    let max = self.max_scroll();
    self.target_y = top.clamp(0.0, max);
    self.stuck = self.target_y >= max - 1.0;
    if !self.animated {
      self.scroll_y = self.target_y;
    }
  }

  /// Re-attaches to the bottom (what the "jump to latest" pill does).
  pub fn jump_to_latest(&mut self) {
    self.stuck = true;
    self.target_y = self.max_scroll();
    if !self.animated {
      self.scroll_y = self.target_y;
    }
  }

  /// Advances eased scrolling by `dt` seconds. Returns `true` while still
  /// moving (keep redrawing).
  pub fn animate(&mut self, dt: f32) -> bool {
    self.animated = true;
    let d = self.target_y - self.scroll_y;
    if d.abs() < 0.5 {
      self.scroll_y = self.target_y;
      return false;
    }
    let k = 1.0 - (-dt.max(0.0) * 16.0).exp();
    self.scroll_y += d * k;
    true
  }

  /// Whether the "jump to latest" pill should show.
  pub fn shows_jump(&self) -> bool {
    !self.stuck && self.max_scroll() - self.scroll_y > 2.0
  }
}

/// Lays out a `Widget::VirtualList` (called from `compute_layout`).
pub(crate) fn layout_list(widget: &mut Widget) {
  let Widget::VirtualList {
    items,
    spacing,
    padding,
    stick_to_bottom,
    bounds,
    state,
    ..
  } = widget
  else {
    return;
  };
  let spacing = *spacing;
  let pad = *padding;
  let inner_w = (bounds.width - pad * 2.0 - LIST_SCROLLBAR_GUTTER).max(1.0);
  state.viewport_h = bounds.height;

  if (state.measured_width - inner_w).abs() > 0.25 {
    state.dirty.iter_mut().for_each(|d| *d = true);
    state.measured_width = inner_w;
  }
  let n = items.len();
  state.heights.resize(n, 0.0);
  state.dirty.resize(n, true);
  if n > 0 {
    // The last item is usually the one still streaming in.
    state.dirty[n - 1] = true;
  }

  // Re-measure items still on screen from the previous layout, so their
  // growth is seen even when the caller did not invalidate them.
  for i in state.visible.clone() {
    if i < n {
      state.dirty[i] = true;
    }
  }

  // Measure, compensating for growth above the viewport.
  let mut top = pad;
  for (i, item) in items.iter().enumerate() {
    if state.dirty[i] {
      let old = state.heights[i];
      let new = measure_height(item, inner_w);
      if old > 0.0 && (new - old).abs() > 0.01 && top < state.scroll_y {
        state.scroll_y += new - old;
        state.target_y += new - old;
      }
      state.heights[i] = new;
      state.dirty[i] = false;
    }
    top += state.heights[i] + spacing;
  }
  let content = if n == 0 { pad * 2.0 } else { top - spacing + pad };
  state.content_h = content;
  let max = state.max_scroll();

  if *stick_to_bottom && state.stuck {
    state.scroll_y = max;
    state.target_y = max;
  }
  state.scroll_y = state.scroll_y.clamp(0.0, max);
  state.target_y = state.target_y.clamp(0.0, max);
  if !*stick_to_bottom {
    state.stuck = false;
  }
  if state.at_bottom() {
    state.seen = n;
  }

  // Find and position visible items.
  let view_top = state.scroll_y;
  let view_bottom = state.scroll_y + state.viewport_h;
  let mut first = n;
  let mut last = n;
  let mut y = pad;
  for i in 0..n {
    let h = state.heights[i];
    if first == n && y + h > view_top {
      first = i;
    }
    if y > view_bottom {
      last = i;
      break;
    }
    y += h + spacing;
  }
  state.visible = first.min(last)..last;

  let mut y = pad;
  for (i, item) in items.iter_mut().enumerate() {
    let h = state.heights[i];
    if state.visible.contains(&i) {
      let x = pad;
      let iy = y - state.scroll_y;
      crate::layout_engine::place(item, x, iy, inner_w, h);
    }
    y += h + spacing;
  }
}

/// Scrolls the list with `id` by `dy`. Returns whether it exists.
pub fn scroll_list(root: &mut Widget, id: &str, dy: f32) -> bool {
  match find_list_mut(root, id) {
    Some(Widget::VirtualList { state, .. }) => {
      let before = state.target_y;
      state.scroll_by(dy);
      state.target_y != before
    }
    _ => false,
  }
}

/// Finds a `VirtualList` by id.
pub fn find_list_mut<'a>(
  root: &'a mut Widget,
  id: &str,
) -> Option<&'a mut Widget> {
  if matches!(&*root, Widget::VirtualList { id: w, .. } if w == id) {
    return Some(root);
  }
  match root {
    Widget::Container { children, .. } => {
      children.iter_mut().find_map(|c| find_list_mut(c, id))
    }
    Widget::Tab { tabs, selected, .. } => {
      tabs.get_mut(*selected).and_then(|t| find_list_mut(&mut t.content, id))
    }
    Widget::VirtualList { items, .. } => {
      items.iter_mut().find_map(|c| find_list_mut(c, id))
    }
    _ => None,
  }
}

/// Advances eased scrolling of every list in the tree by `dt` seconds.
/// Returns `true` while any list is still moving. Calling this once per
/// frame turns on smooth scrolling.
pub fn tick(root: &mut Widget, dt: f32) -> bool {
  let mut moving = false;
  match root {
    Widget::VirtualList { state, items, .. } => {
      moving |= state.animate(dt);
      for item in items {
        moving |= tick(item, dt);
      }
    }
    Widget::Container { children, .. } => {
      for c in children {
        moving |= tick(c, dt);
      }
    }
    Widget::Tab { tabs, .. } => {
      for t in tabs {
        moving |= tick(&mut t.content, dt);
      }
    }
    _ => {}
  }
  moving
}

/// Rectangle (relative to the list) of the "jump to latest" pill.
pub fn jump_pill_rect(bounds: &WidgetBounds, label: &str) -> (Vec2, Vec2) {
  let text_w =
    crate::fonts::measure(crate::fonts::FontFace::Sans, 13.0, label);
  let w = text_w + 46.0;
  let h = 30.0;
  (
    Vec2::new((bounds.width - w) * 0.5, bounds.height - h - 14.0),
    Vec2::new(w, h),
  )
}

/// Action reported by `hit_test` for the pill of list `id`.
pub fn jump_action(id: &str) -> String {
  format!("{id}:jump_to_latest")
}

/// Renders a `Widget::VirtualList`.
pub(crate) fn render_list(widget: &Widget, ctx: &mut RenderContext) {
  let Widget::VirtualList { id, items, style, bounds, state, .. } = widget
  else {
    return;
  };
  let pos = ctx.offset + Vec2::new(bounds.x, bounds.y);
  let size = Vec2::new(bounds.width, bounds.height);
  crate::ui::draw_box(ctx, pos, size, &style.background);

  let scissor = paint::scissor_for(ctx, pos.x, pos.y, size.x, size.y);
  ctx.push_scissor(Some(scissor));
  let old = ctx.offset;
  ctx.offset = pos;
  for i in state.visible_range() {
    if let Some(item) = items.get(i) {
      crate::ui::render_widget(item, ctx);
    }
  }
  ctx.offset = old;

  let max = state.max_scroll();
  if max > 0.0 && style.scrollbar_color.3 > 0.0 {
    let track = size.y - 8.0;
    let thumb =
      (track * state.viewport_h / state.content_h).max(24.0).min(track);
    let y = pos.y + 4.0 + (track - thumb) * (state.scroll_y / max);
    let x = pos.x + size.x - LIST_SCROLLBAR_GUTTER * 0.5 - 2.0;
    paint::fill_rect(ctx, x, y, 4.0, thumb, style.scrollbar_color, 2.0);
  }

  if state.shows_jump() {
    let (p, s) = jump_pill_rect(bounds, &style.jump_label);
    let p = pos + p;
    let hovered = ctx
      .interaction
      .map(|i| i.hovered_action.as_deref() == Some(jump_action(id).as_str()))
      .unwrap_or(false);
    paint::fill_rect(
      ctx,
      p.x,
      p.y + 2.0,
      s.x,
      s.y,
      (0.0, 0.0, 0.0, 0.35),
      s.y * 0.5,
    );
    let bg = if hovered {
      crate::theme::mix(style.jump_background, style.jump_text_color, 0.08)
    } else {
      style.jump_background
    };
    paint::fill_rect(ctx, p.x, p.y, s.x, s.y, bg, s.y * 0.5);
    paint::stroke_rect(
      ctx,
      p.x,
      p.y,
      s.x,
      s.y,
      style.jump_border,
      s.y * 0.5,
      1.0,
    );
    // Down arrow, drawn as a chevron.
    let ax = p.x + 18.0;
    let ay = p.y + s.y * 0.5;
    let c = glam::Vec4::from(style.jump_text_color);
    ctx.primitives.draw_line(
      Vec2::new(ax - 4.5, ay - 2.0),
      Vec2::new(ax, ay + 2.5),
      1.6,
      c,
    );
    ctx.primitives.draw_line(
      Vec2::new(ax + 4.5, ay - 2.0),
      Vec2::new(ax, ay + 2.5),
      1.6,
      c,
    );
    let m = crate::fonts::line_metrics(crate::fonts::FontFace::Sans, 13.0);
    let baseline = ay + (m.ascent - m.descent) * 0.5;
    paint::draw_glyphs(
      ctx,
      &style.jump_label,
      p.x + 32.0,
      baseline,
      crate::fonts::FontFace::Sans,
      13.0,
      style.jump_text_color,
    );
  }
  ctx.pop_scissor();
}

#[cfg(test)]
mod tests {
  use super::*;

  fn block(h: f32) -> Widget {
    let mut c = Widget::container();
    if let Widget::Container { height, .. } = &mut c {
      *height = Some(h);
    }
    c
  }

  fn list(n: usize, h: f32) -> Widget {
    let mut w =
      Widget::virtual_list("log", (0..n).map(|_| block(h)).collect());
    if let Widget::VirtualList { bounds, spacing, .. } = &mut w {
      bounds.width = 300.0;
      bounds.height = 200.0;
      *spacing = 0.0;
    }
    w
  }

  fn state(w: &Widget) -> &VirtualListState {
    match w {
      Widget::VirtualList { state, .. } => state,
      _ => panic!(),
    }
  }

  fn state_mut(w: &mut Widget) -> &mut VirtualListState {
    match w {
      Widget::VirtualList { state, .. } => state,
      _ => panic!(),
    }
  }

  #[test]
  fn only_visible_items_are_placed() {
    let mut w = list(1000, 50.0);
    layout_list(&mut w);
    let s = state(&w);
    assert_eq!(s.content_height(), 50_000.0);
    // Stuck to the bottom: the last four or five items are visible.
    assert!(s.visible_range().len() <= 6, "{:?}", s.visible_range());
    assert_eq!(s.visible_range().end, 1000);
    assert!(s.at_bottom());
  }

  #[test]
  fn starts_at_top_without_stick() {
    let mut w = list(100, 50.0);
    if let Widget::VirtualList { stick_to_bottom, .. } = &mut w {
      *stick_to_bottom = false;
    }
    layout_list(&mut w);
    assert_eq!(state(&w).scroll_y, 0.0);
    assert_eq!(state(&w).visible_range(), 0..5);
  }

  #[test]
  fn scrolling_up_detaches_and_new_items_do_not_move_view() {
    let mut w = list(100, 50.0);
    layout_list(&mut w);
    state_mut(&mut w).scroll_by(-500.0);
    layout_list(&mut w);
    let before = state(&w).scroll_y;
    assert!(!state(&w).stuck);
    assert!(state(&w).shows_jump());
    if let Widget::VirtualList { items, .. } = &mut w {
      items.push(block(80.0));
    }
    layout_list(&mut w);
    assert_eq!(state(&w).scroll_y, before);
    assert_eq!(state(&w).unseen_items(), 1);
    state_mut(&mut w).jump_to_latest();
    layout_list(&mut w);
    assert!(state(&w).at_bottom());
    assert_eq!(state(&w).unseen_items(), 0);
  }

  #[test]
  fn stuck_list_follows_growing_last_item() {
    let mut w = list(10, 50.0);
    layout_list(&mut w);
    for grow in [100.0, 300.0, 700.0] {
      if let Widget::VirtualList { items, .. } = &mut w {
        *items.last_mut().unwrap() = block(grow);
      }
      layout_list(&mut w);
      assert!(state(&w).at_bottom());
      assert_eq!(state(&w).content_height(), 450.0 + grow);
    }
  }

  #[test]
  fn growth_above_viewport_keeps_position() {
    let mut w = list(100, 50.0);
    if let Widget::VirtualList { stick_to_bottom, .. } = &mut w {
      *stick_to_bottom = false;
    }
    layout_list(&mut w);
    state_mut(&mut w).scroll_by(1000.0); // item 20 at the top
    layout_list(&mut w);
    assert_eq!(state(&w).visible_range().start, 20);
    if let Widget::VirtualList { items, state, .. } = &mut w {
      items[3] = block(150.0);
      state.invalidate(3);
    }
    layout_list(&mut w);
    let s = state(&w);
    assert_eq!(s.scroll_y, 1100.0);
    assert_eq!(s.visible_range().start, 20);
  }

  #[test]
  fn reaching_the_end_reattaches() {
    let mut w = list(100, 50.0);
    layout_list(&mut w);
    state_mut(&mut w).scroll_by(-300.0);
    assert!(!state(&w).stuck);
    state_mut(&mut w).scroll_by(10_000.0);
    assert!(state(&w).stuck);
  }

  #[test]
  fn width_change_remeasures() {
    let mut w = list(5, 50.0);
    layout_list(&mut w);
    assert_eq!(state(&w).item_height(0), Some(50.0));
    if let Widget::VirtualList { bounds, .. } = &mut w {
      bounds.width = 500.0;
    }
    layout_list(&mut w);
    assert_eq!(state(&w).item_height(0), Some(50.0));
  }

  #[test]
  fn easing_moves_towards_target_after_tick() {
    let mut w = list(100, 50.0);
    layout_list(&mut w);
    let start = state(&w).scroll_y;
    assert!(!tick(&mut w, 0.016)); // turns easing on, nothing to do
    state_mut(&mut w).scroll_by(-400.0);
    assert_eq!(state(&w).scroll_y, start);
    assert!(tick(&mut w, 0.016));
    let mid = state(&w).scroll_y;
    assert!(mid < start && mid > start - 400.0);
    for _ in 0..200 {
      tick(&mut w, 0.016);
    }
    assert_eq!(state(&w).scroll_y, start - 400.0);
  }

  #[test]
  fn scroll_list_finds_nested_lists() {
    let mut root = Widget::container();
    if let Widget::Container { children, .. } = &mut root {
      children.push(list(100, 50.0));
    }
    if let Widget::Container { children, .. } = &mut root {
      layout_list(&mut children[0]);
    }
    assert!(scroll_list(&mut root, "log", -100.0));
    assert!(!scroll_list(&mut root, "nope", -100.0));
  }
}
