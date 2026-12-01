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

use crate::interaction::InteractionState;
use crate::layout_engine::measure_height;
use crate::markdown::{DocPos, MarkdownDocument};
use crate::paint;
use crate::style::BoxStyle;
use crate::ui::RenderContext;
use crate::widget::{Color, Widget, WidgetBounds};
use glam::Vec2;
use serde::{Deserialize, Serialize};
use std::hash::{Hash, Hasher};
use std::ops::Range;
use std::sync::atomic::{AtomicU64, Ordering};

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

/// A scroll offset asked for while the tree is only borrowed (dragging
/// the scrollbar goes through `handle_pointer_event`, which gets `&Widget`),
/// taken at the next layout. An atomic, so the list state stays `Sync`.
struct Requested(AtomicU64);

impl Requested {
  const NONE: u64 = u64::MAX;

  fn get(&self) -> Option<f32> {
    match self.0.load(Ordering::Relaxed) {
      Self::NONE => None,
      bits => Some(f32::from_bits(bits as u32)),
    }
  }

  fn set(&self, y: Option<f32>) {
    let bits = y.map_or(Self::NONE, |y| u64::from(y.to_bits()));
    self.0.store(bits, Ordering::Relaxed);
  }

  fn take(&self) -> Option<f32> {
    match self.0.swap(Self::NONE, Ordering::Relaxed) {
      Self::NONE => None,
      bits => Some(f32::from_bits(bits as u32)),
    }
  }
}

impl Default for Requested {
  fn default() -> Self {
    Self(AtomicU64::new(Self::NONE))
  }
}

impl Clone for Requested {
  fn clone(&self) -> Self {
    Self(AtomicU64::new(self.0.load(Ordering::Relaxed)))
  }
}

impl PartialEq for Requested {
  fn eq(&self, other: &Self) -> bool {
    self.get() == other.get()
  }
}

impl std::fmt::Debug for Requested {
  fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
    self.get().fmt(f)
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
  /// Content fingerprint of each item when it was last measured, so a
  /// change while scrolled out of view is noticed.
  fingerprints: Vec<u64>,
  measured_width: f32,
  viewport_h: f32,
  content_h: f32,
  visible: Range<usize>,
  /// Number of items when the list was last at the bottom.
  seen: usize,
  /// `tick` has been called, so scrolling eases.
  animated: bool,
  /// The list follows its end (`stick_to_bottom`), so detaching from it
  /// offers the "jump to latest" pill.
  follows: bool,
  /// Where dragging the scrollbar put the view, for the next layout.
  requested: Requested,
}

impl Default for VirtualListState {
  fn default() -> Self {
    Self {
      scroll_y: 0.0,
      target_y: 0.0,
      stuck: true,
      heights: Vec::new(),
      dirty: Vec::new(),
      fingerprints: Vec::new(),
      measured_width: -1.0,
      viewport_h: 0.0,
      content_h: 0.0,
      visible: 0..0,
      seen: 0,
      animated: false,
      follows: true,
      requested: Requested::default(),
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

  /// Marks item `i` for re-measuring at the next layout. Rarely needed:
  /// changes to an item's text, sizes or children are noticed on their
  /// own, even while it is scrolled out of view. Use it after changing
  /// only an item's style (a different font size in a `MarkdownStyle`,
  /// say).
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
    let base = self.requested.take().unwrap_or(self.target_y);
    self.target_y = base;
    let max = self.max_scroll();
    self.target_y = (self.target_y + dy).clamp(0.0, max);
    self.stuck = self.target_y >= max - 1.0;
    if !self.animated {
      self.scroll_y = self.target_y;
    }
  }

  /// Scrolls so item `i` is at the top of the viewport.
  pub fn scroll_to_item(&mut self, i: usize, spacing: f32, padding: f32) {
    self.requested.set(None);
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
    self.requested.set(None);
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

  /// Whether the "jump to latest" pill should show: the list follows
  /// its end (`stick_to_bottom`) but is scrolled away from it. A list
  /// that never follows its end (a diff, a document) has no pill.
  pub fn shows_jump(&self) -> bool {
    self.follows && !self.stuck && self.max_scroll() - self.scroll_y > 2.0
  }

  /// Asks for offset `y` at the next layout, through a shared
  /// reference: dragging the scrollbar. The view jumps there without
  /// easing; reaching the end re-attaches, like the wheel.
  pub(crate) fn request_scroll(&self, y: f32) {
    self.requested.set(Some(y));
  }

  /// The offset the scrollbar shows: one asked for and not laid out
  /// yet, else the current one.
  pub(crate) fn shown_offset(&self) -> f32 {
    self.requested.get().unwrap_or(self.scroll_y)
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
  state.fingerprints.resize(n, 0);
  // Items whose content changed since they were measured, wherever they
  // are, so applications need not invalidate them by hand.
  for (i, item) in items.iter().enumerate() {
    let fp = fingerprint(item);
    if fp != state.fingerprints[i] {
      state.fingerprints[i] = fp;
      state.dirty[i] = true;
    }
  }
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

  // The scrollbar was dragged: straight there, no easing.
  if let Some(y) = state.requested.take() {
    let y = y.clamp(0.0, max);
    state.scroll_y = y;
    state.target_y = y;
    state.stuck = y >= max - 1.0;
  }

  if *stick_to_bottom && state.stuck {
    state.scroll_y = max;
    state.target_y = max;
  }
  state.scroll_y = state.scroll_y.clamp(0.0, max);
  state.target_y = state.target_y.clamp(0.0, max);
  if !*stick_to_bottom {
    state.stuck = false;
  }
  state.follows = *stick_to_bottom;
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

/// The scrollbar of a `VirtualList` whose top-left corner is at `pos`:
/// a strip along the right edge, as wide as the scrollbar gutter. None
/// when everything fits, or the thumb color is transparent.
pub(crate) fn list_bar(
  widget: &Widget,
  pos: Vec2,
) -> Option<crate::scrollbar::Bar> {
  let Widget::VirtualList { id, style, bounds, state, .. } = widget else {
    return None;
  };
  if state.max_scroll() <= 0.0 || style.scrollbar_color.3 <= 0.0 {
    return None;
  }
  Some(crate::scrollbar::Bar {
    id: id.clone(),
    owner: crate::scrollbar::Owner::List,
    axis: crate::scrollbar::Axis::Vertical,
    track_pos: pos + Vec2::new(bounds.width - LIST_SCROLLBAR_GUTTER, 4.0),
    track_size: Vec2::new(LIST_SCROLLBAR_GUTTER, bounds.height - 8.0),
    viewport: state.viewport_h,
    content: state.content_h,
    offset: state.shown_offset(),
  })
}

/// Asks list `id` for offset `y` at its next layout (the scrollbar was
/// dragged).
pub(crate) fn request_list_scroll(
  root: &Widget,
  interaction: &InteractionState,
  id: &str,
  y: f32,
) {
  if let Some((Widget::VirtualList { state, .. }, _)) =
    list_by_id(root, interaction, id)
  {
    state.request_scroll(y);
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
  let old_scope = ctx.selection_scope.take();
  let selection = ctx
    .interaction
    .and_then(|i| i.list_selections.get(id))
    .filter(|s| !s.is_empty())
    .map(|s| s.ordered());
  ctx.offset = pos;
  for i in state.visible_range() {
    if let Some(item) = items.get(i) {
      ctx.selection_scope = selection.map(|(start, end)| SelectionScope {
        start,
        end,
        item: i,
        next_part: 0,
      });
      crate::ui::render_widget(item, ctx);
    }
  }
  ctx.selection_scope = old_scope;
  ctx.offset = old;

  if let Some(bar) = list_bar(widget, pos) {
    let look = crate::scrollbar::Look {
      rest: 4.0,
      wide: 8.0,
      middle: LIST_SCROLLBAR_GUTTER * 0.5,
    };
    crate::scrollbar::draw(ctx, &bar, style.scrollbar_color, look);
  }

  if state.shows_jump() {
    // On the floating layer, so the items' text does not show through
    // the pill; a dialog drawn over the list still covers it.
    ctx.floating(|ctx| draw_jump_pill(ctx, id, bounds, style, pos));
  }
  ctx.pop_scissor();
}

/// Draws the "jump to latest" pill of list `id` at `pos` (the list's
/// top-left corner).
fn draw_jump_pill(
  ctx: &mut RenderContext,
  id: &str,
  bounds: &WidgetBounds,
  style: &VirtualListStyle,
  pos: Vec2,
) {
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

// ── Change detection ─────────────────────────────────────────────────

fn hash_f32(h: &mut impl Hasher, v: f32) {
  v.to_bits().hash(h);
}

fn hash_opt(h: &mut impl Hasher, v: Option<f32>) {
  v.map(f32::to_bits).hash(h);
}

/// Hashes what decides a widget's height: its text, sizes and children.
fn hash_widget(w: &Widget, h: &mut impl Hasher) {
  std::mem::discriminant(w).hash(h);
  match w {
    Widget::Container {
      width,
      height,
      padding,
      layout,
      children,
      flex,
      ..
    } => {
      hash_opt(h, *width);
      hash_opt(h, *height);
      hash_f32(h, *padding);
      hash_f32(h, *flex);
      std::mem::discriminant(&layout.direction).hash(h);
      if let crate::layout::Direction::Grid { columns } = layout.direction {
        columns.hash(h);
      }
      hash_f32(h, layout.spacing);
      std::mem::discriminant(&layout.align_items).hash(h);
      children.len().hash(h);
      for c in children {
        hash_widget(c, h);
      }
    }
    Widget::Markdown {
      source,
      style,
      width,
      fit_width,
      max_width_fraction,
      ..
    } => {
      source.hash(h);
      hash_f32(h, style.font_size);
      hash_f32(h, style.line_height);
      hash_f32(h, style.block_spacing);
      hash_opt(h, *width);
      fit_width.hash(h);
      hash_f32(h, *max_width_fraction);
    }
    Widget::Label { text, size, width, height, font, .. } => {
      text.hash(h);
      hash_f32(h, *size);
      hash_f32(h, *width);
      hash_f32(h, *height);
      font.hash(h);
    }
    Widget::Button { text, width, height, .. } => {
      text.hash(h);
      hash_opt(h, *width);
      hash_opt(h, *height);
    }
    Widget::TextArea {
      value,
      font_size,
      monospace,
      font,
      wrap,
      line_numbers,
      min_lines,
      max_lines,
      width,
      height,
      ..
    } => {
      value.hash(h);
      hash_f32(h, *font_size);
      monospace.hash(h);
      font.hash(h);
      wrap.hash(h);
      line_numbers.hash(h);
      min_lines.hash(h);
      max_lines.hash(h);
      hash_opt(h, *width);
      hash_opt(h, *height);
    }
    Widget::VirtualList { items, height, .. } => {
      items.len().hash(h);
      hash_opt(h, *height);
    }
    other => {
      let (fw, fh) = crate::layout_engine::get_fixed_size(other);
      hash_f32(h, fw);
      hash_f32(h, fh);
    }
  }
}

/// A fingerprint of everything that decides `item`'s height. Two items
/// with the same fingerprint measure the same at the same width.
pub fn fingerprint(item: &Widget) -> u64 {
  let mut h = FastHasher(0);
  hash_widget(item, &mut h);
  h.finish()
}

/// A fast, non-cryptographic hasher (the multiply-rotate scheme of
/// rustc's FxHasher) that reads eight bytes at a time. Every item of a
/// list is fingerprinted on every layout, so long transcripts need this
/// to be cheap; collisions only risk a missed re-measure.
struct FastHasher(u64);

impl FastHasher {
  const K: u64 = 0x51_7c_c1_b7_27_22_0a_95;

  fn add(&mut self, word: u64) {
    self.0 = (self.0.rotate_left(5) ^ word).wrapping_mul(Self::K);
  }
}

impl Hasher for FastHasher {
  fn write(&mut self, bytes: &[u8]) {
    self.add(bytes.len() as u64);
    let mut chunks = bytes.chunks_exact(8);
    for c in &mut chunks {
      self.add(u64::from_le_bytes(c.try_into().expect("8 bytes")));
    }
    let rest = chunks.remainder();
    if !rest.is_empty() {
      let mut buf = [0u8; 8];
      buf[..rest.len()].copy_from_slice(rest);
      self.add(u64::from_le_bytes(buf));
    }
  }

  fn write_u64(&mut self, n: u64) {
    self.add(n);
  }

  fn finish(&self) -> u64 {
    self.0
  }
}

// ── Selection across items ───────────────────────────────────────────

/// A position in the selectable text of a `VirtualList`: an item, a
/// `Markdown` widget inside it (its index among the item's Markdown
/// widgets, in tree order), and a position in that widget's text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
pub struct ListPos {
  pub item: usize,
  pub part: usize,
  pub pos: DocPos,
}

/// A text selection spanning the messages of a `VirtualList`, kept in
/// `InteractionState::list_selections` by list id.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct ListSelection {
  pub anchor: ListPos,
  pub cursor: ListPos,
  /// The pointer is held down.
  pub dragging: bool,
}

impl ListSelection {
  /// Whether nothing is selected.
  pub fn is_empty(&self) -> bool {
    self.anchor == self.cursor
  }

  /// Start and end, in reading order.
  pub fn ordered(&self) -> (ListPos, ListPos) {
    if self.anchor <= self.cursor {
      (self.anchor, self.cursor)
    } else {
      (self.cursor, self.anchor)
    }
  }
}

/// While rendering a list item: which part of a list selection falls on
/// it. Set by the list, read by the Markdown widgets inside the item.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SelectionScope {
  pub start: ListPos,
  pub end: ListPos,
  /// The item being drawn.
  pub item: usize,
  /// Index of the next Markdown widget drawn in the item.
  pub next_part: usize,
}

impl SelectionScope {
  /// The selected range of Markdown part `part` of the current item, if
  /// any of it is selected. `end_of` is the end position of that part.
  pub fn range_for(
    &self,
    part: usize,
    end_of: DocPos,
  ) -> Option<(DocPos, DocPos)> {
    let key = (self.item, part);
    let s = (self.start.item, self.start.part);
    let e = (self.end.item, self.end.part);
    if key < s || key > e {
      return None;
    }
    let a = if key == s { self.start.pos } else { DocPos::default() };
    let b = if key == e { self.end.pos } else { end_of };
    (a != b).then_some((a, b))
  }
}

/// The Markdown widgets of `item`, in tree order (not looking into
/// nested lists).
pub fn markdown_parts(item: &Widget) -> Vec<&Widget> {
  fn walk<'a>(w: &'a Widget, out: &mut Vec<&'a Widget>) {
    match w {
      Widget::Markdown { .. } => out.push(w),
      Widget::Container { children, .. } => {
        children.iter().for_each(|c| walk(c, out))
      }
      _ => {}
    }
  }
  let mut out = Vec::new();
  walk(item, &mut out);
  out
}

/// The Markdown widgets of `item` with the window position of their
/// top-left corners, in the same order as [`markdown_parts`].
/// `list_origin` is where the list's top-left corner is.
fn parts_with_origin<'a>(
  item: &'a Widget,
  list_origin: Vec2,
  interaction: &InteractionState,
) -> Vec<(&'a Widget, Vec2)> {
  let mut out = Vec::new();
  crate::text_area::walk_with_origin(
    item,
    list_origin,
    interaction,
    &mut |w, origin| match w {
      Widget::Markdown { bounds, .. } => {
        out.push((w, origin + Vec2::new(bounds.x, bounds.y)));
        false
      }
      Widget::VirtualList { .. } | Widget::Tab { .. } => false,
      _ => true,
    },
  );
  out
}

fn doc_of(w: &Widget) -> Option<std::cell::Ref<'_, MarkdownDocument>> {
  match w {
    Widget::Markdown { cache, .. } => Some(cache.0.borrow()),
    _ => None,
  }
}

/// The innermost `VirtualList` under `pos`, with the window position of
/// its top-left corner.
pub(crate) fn list_at<'a>(
  root: &'a Widget,
  interaction: &InteractionState,
  pos: Vec2,
) -> Option<(&'a Widget, Vec2)> {
  let mut out = None;
  crate::text_area::walk_with_origin(
    root,
    Vec2::ZERO,
    interaction,
    &mut |w, origin| {
      if let Widget::VirtualList { bounds, .. } = w {
        let p = origin + Vec2::new(bounds.x, bounds.y);
        if pos.x >= p.x
          && pos.y >= p.y
          && pos.x <= p.x + bounds.width
          && pos.y <= p.y + bounds.height
        {
          out = Some((w, p));
        }
      }
      true
    },
  );
  out
}

/// The list with `id` and the window position of its top-left corner.
pub(crate) fn list_by_id<'a>(
  root: &'a Widget,
  interaction: &InteractionState,
  id: &str,
) -> Option<(&'a Widget, Vec2)> {
  let mut out = None;
  crate::text_area::walk_with_origin(
    root,
    Vec2::ZERO,
    interaction,
    &mut |w, origin| {
      if out.is_some() {
        return false;
      }
      if let Widget::VirtualList { id: wid, bounds, .. } = w {
        if wid == id {
          out = Some((w, origin + Vec2::new(bounds.x, bounds.y)));
        }
      }
      true
    },
  );
  out
}

/// Whether `pos` is over selectable text of a list (a Markdown widget in
/// a visible item).
pub(crate) fn selectable_at(
  root: &Widget,
  interaction: &InteractionState,
  pos: Vec2,
) -> bool {
  let Some((list, origin)) = list_at(root, interaction, pos) else {
    return false;
  };
  let Widget::VirtualList { items, state, .. } = list else { return false };
  state.visible_range().any(|i| {
    items.get(i).is_some_and(|item| {
      parts_with_origin(item, origin, interaction).iter().any(|(md, p)| {
        let b = md.bounds();
        pos.x >= p.x
          && pos.y >= p.y
          && pos.x <= p.x + b.width
          && pos.y <= p.y + b.height
      })
    })
  })
}

/// The Markdown widget of a list message under `pos`, with the window
/// position of its top-left corner.
pub(crate) fn markdown_in_list_at<'a>(
  root: &'a Widget,
  interaction: &InteractionState,
  pos: Vec2,
) -> Option<(&'a Widget, Vec2)> {
  let (list, origin) = list_at(root, interaction, pos)?;
  let Widget::VirtualList { items, state, .. } = list else { return None };
  state.visible_range().find_map(|i| {
    let item = items.get(i)?;
    parts_with_origin(item, origin, interaction).into_iter().find(|(md, p)| {
      let b = md.bounds();
      pos.x >= p.x
        && pos.y >= p.y
        && pos.x <= p.x + b.width
        && pos.y <= p.y + b.height
    })
  })
}

/// The text position in `list` (top-left at `origin`) nearest to `pos`.
/// Points above or below the viewport map to the nearest visible item.
fn list_pos_at(
  list: &Widget,
  origin: Vec2,
  interaction: &InteractionState,
  pos: Vec2,
) -> Option<ListPos> {
  let Widget::VirtualList { items, state, bounds, .. } = list else {
    return None;
  };
  let y = pos.y.clamp(origin.y, origin.y + bounds.height);
  let mut best: Option<(f32, ListPos)> = None;
  for i in state.visible_range() {
    let Some(item) = items.get(i) else { continue };
    let parts = parts_with_origin(item, origin, interaction);
    for (part, (md, p)) in parts.into_iter().enumerate() {
      let b = md.bounds();
      let dy = if y < p.y {
        p.y - y
      } else if y > p.y + b.height {
        y - p.y - b.height
      } else {
        0.0
      };
      let dx = if pos.x < p.x {
        p.x - pos.x
      } else if pos.x > p.x + b.width {
        pos.x - p.x - b.width
      } else {
        0.0
      };
      let d = dy * 4.0 + dx;
      if best.is_some_and(|(bd, _)| d >= bd) {
        continue;
      }
      let Some(doc) = doc_of(md) else { continue };
      let local = Vec2::new(pos.x, y) - p;
      if let Some(dp) = doc.position_at(local) {
        best = Some((d, ListPos { item: i, part, pos: dp }));
      }
    }
  }
  best.map(|(_, p)| p)
}

/// The end position of the last selectable text in `items`.
fn list_end(items: &[Widget]) -> Option<ListPos> {
  items.iter().enumerate().rev().find_map(|(i, item)| {
    let parts = markdown_parts(item);
    let part = parts.len().checked_sub(1)?;
    let pos = doc_of(parts[part])?.end_position();
    Some(ListPos { item: i, part, pos })
  })
}

/// The plain text of `sel` in `items`: parts of one message are joined
/// with a blank line, and so are messages.
pub fn selection_text(items: &[Widget], sel: &ListSelection) -> String {
  let (start, end) = sel.ordered();
  let mut out: Vec<String> = Vec::new();
  let span = items.iter().enumerate().skip(start.item);
  for (i, item) in span.take(end.item + 1 - start.item) {
    for (part, md) in markdown_parts(item).into_iter().enumerate() {
      let key = (i, part);
      if key < (start.item, start.part) || key > (end.item, end.part) {
        continue;
      }
      let Some(doc) = doc_of(md) else { continue };
      let a = if key == (start.item, start.part) {
        start.pos
      } else {
        DocPos::default()
      };
      let b =
        if key == (end.item, end.part) { end.pos } else { doc.end_position() };
      let text = doc.text_between(a, b);
      if !text.is_empty() {
        out.push(text);
      }
    }
  }
  out.join("\n\n")
}

/// Pointer input over lists: pressing on a message focuses the list and
/// starts a selection that can be dragged into other messages;
/// double-click selects a word, Shift+click extends. Returns `None` for
/// events that are not about a list.
pub(crate) fn list_pointer(
  root: &Widget,
  interaction: &mut InteractionState,
  event: crate::text_area::PointerEvent,
) -> Option<bool> {
  use crate::text_area::PointerEvent;
  match event {
    PointerEvent::Down { pos, mods, time_ms } => {
      let (list, origin) = list_at(root, interaction, pos)?;
      let Widget::VirtualList { id, items, .. } = list else { return None };
      let id = id.clone();
      interaction.text_selections.clear();
      interaction.list_selections.retain(|k, _| *k == id);
      interaction.focused_id = Some(id.clone());
      let double = interaction.check_double_click(&id, time_ms);
      let Some(p) = list_pos_at(list, origin, interaction, pos) else {
        interaction.list_selections.remove(&id);
        return Some(true);
      };
      let sel = interaction.list_selections.entry(id).or_default();
      if double {
        let md = markdown_parts(&items[p.item])[p.part];
        if let Some(doc) = doc_of(md) {
          let (a, b) = doc.word_at(p.pos);
          *sel = ListSelection {
            anchor: ListPos { pos: a, ..p },
            cursor: ListPos { pos: b, ..p },
            dragging: false,
          };
        }
      } else if mods.shift {
        sel.cursor = p;
        sel.dragging = true;
      } else {
        *sel = ListSelection { anchor: p, cursor: p, dragging: true };
      }
      Some(true)
    }
    PointerEvent::Move { pos } => {
      let id = interaction
        .list_selections
        .iter()
        .find(|(_, s)| s.dragging)
        .map(|(k, _)| k.clone())?;
      let (list, origin) = list_by_id(root, interaction, &id)?;
      let p = list_pos_at(list, origin, interaction, pos)?;
      if let Some(sel) = interaction.list_selections.get_mut(&id) {
        sel.cursor = p;
      }
      Some(true)
    }
    PointerEvent::Up { .. } => {
      let mut any = false;
      for s in interaction.list_selections.values_mut() {
        any |= s.dragging;
        s.dragging = false;
      }
      any.then_some(true)
    }
  }
}

/// Keys for a focused list: Ctrl+C copies the selection, Ctrl+A selects
/// every message, Escape clears the selection, and PageUp, PageDown,
/// Home, End and the arrow keys scroll. Returns `None` when `id` is not
/// a list.
pub(crate) fn list_key(
  root: &mut Widget,
  interaction: &mut InteractionState,
  id: &str,
  event: &crate::input::InputEvent,
  clipboard: &mut dyn crate::clipboard::Clipboard,
) -> Option<bool> {
  use crate::input::{InputEvent, Key};
  let Widget::VirtualList { items, state, .. } = find_list_mut(root, id)?
  else {
    return None;
  };
  let InputEvent::Key { key, mods, .. } = event else { return Some(false) };
  let line = 40.0;
  let page = (state.viewport_h - line).max(line);
  let used = match key {
    Key::Character(c) if mods.command() && c == "c" => {
      copy_selection(items, interaction, id, clipboard);
      true
    }
    Key::Insert if mods.ctrl => {
      copy_selection(items, interaction, id, clipboard);
      true
    }
    Key::Character(c) if mods.command() && c == "a" => {
      if let Some(end) = list_end(items) {
        interaction.list_selections.insert(
          id.to_string(),
          ListSelection {
            anchor: ListPos::default(),
            cursor: end,
            dragging: false,
          },
        );
      }
      true
    }
    Key::Escape => interaction.list_selections.remove(id).is_some(),
    Key::PageUp => {
      state.scroll_by(-page);
      true
    }
    Key::PageDown => {
      state.scroll_by(page);
      true
    }
    Key::Up if !mods.command() => {
      state.scroll_by(-line);
      true
    }
    Key::Down if !mods.command() => {
      state.scroll_by(line);
      true
    }
    Key::Home => {
      state.scroll_by(-state.content_h);
      true
    }
    Key::End => {
      state.jump_to_latest();
      true
    }
    _ => false,
  };
  Some(used)
}

fn copy_selection(
  items: &[Widget],
  interaction: &InteractionState,
  id: &str,
  clipboard: &mut dyn crate::clipboard::Clipboard,
) {
  if let Some(sel) = interaction.list_selections.get(id) {
    if !sel.is_empty() {
      clipboard.set_text(&selection_text(items, sel));
    }
  }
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
    // Away from the end, but a list that does not follow its end offers
    // no "jump to latest".
    assert!(!state(&w).shows_jump());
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

  #[test]
  fn fingerprint_follows_content() {
    let a = Widget::markdown("hello world, a longer text than eight bytes");
    let b = Widget::markdown("hello world, a longer text than eight bytes");
    let c = Widget::markdown("hello world, a longer text than eight bytes!");
    let d = Widget::markdown("hello world, a longer text than eight byteS");
    assert_eq!(fingerprint(&a), fingerprint(&b));
    assert_ne!(fingerprint(&a), fingerprint(&c));
    assert_ne!(fingerprint(&a), fingerprint(&d));
    assert_ne!(fingerprint(&block(10.0)), fingerprint(&block(11.0)));
  }
}
