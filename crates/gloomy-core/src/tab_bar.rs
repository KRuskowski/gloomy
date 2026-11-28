//! A tab bar for switching between documents, sessions or agents.
//!
//! `Widget::TabBar` draws a row of tabs, each with a title, an optional
//! status dot (running, needs attention, failed, done), an optional
//! badge (a count or short label) and an optional close button. It holds
//! no content; the application shows whatever belongs to the selected
//! tab.
//!
//! `hit_test` reports `"{id}:select:{i}"` and `"{id}:close:{i}"`;
//! [`parse_action`] decodes them. `handle_interactions` applies selects
//! itself; closing is left to the application, which removes the tab.

use crate::fonts::{self, FontFace};
use crate::paint;
use crate::ui::RenderContext;
use crate::widget::{Color, Widget, WidgetBounds};
use glam::{Vec2, Vec4};
use serde::{Deserialize, Serialize};

/// A status shown as a colored dot before a tab's title.
#[derive(
  Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize,
)]
pub enum TabStatus {
  /// No dot.
  #[default]
  None,
  /// Work in progress (for example an agent generating).
  Running,
  /// Waiting for the user.
  Attention,
  /// Something failed.
  Error,
  /// Finished.
  Done,
}

/// One tab.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TabBarItem {
  /// Title; shortened with an ellipsis when the tab is narrow.
  pub title: String,
  /// Short text in a pill after the title, such as an unread count.
  #[serde(default)]
  pub badge: Option<String>,
  /// Status dot.
  #[serde(default)]
  pub status: TabStatus,
  /// Show a close button.
  #[serde(default = "default_true")]
  pub closable: bool,
  /// An icon before the title, in the title's color.
  #[serde(skip)]
  pub icon: Option<crate::icons::Icon>,
  /// A halo around the status dot, from 0 (none) to 1 (brightest). Feed
  /// it an [`Animator::pulse`](crate::animation::Animator::pulse) to
  /// make a working tab breathe.
  #[serde(default)]
  pub pulse: f32,
}

fn default_true() -> bool {
  true
}

impl TabBarItem {
  /// A closable tab with a title and nothing else.
  pub fn new(title: impl Into<String>) -> Self {
    Self {
      title: title.into(),
      badge: None,
      status: TabStatus::None,
      closable: true,
      icon: None,
      pulse: 0.0,
    }
  }

  /// Sets the status dot.
  pub fn with_status(mut self, status: TabStatus) -> Self {
    self.status = status;
    self
  }

  /// Sets the badge text.
  pub fn with_badge(mut self, badge: impl Into<String>) -> Self {
    self.badge = Some(badge.into());
    self
  }

  /// Sets the icon before the title.
  pub fn with_icon(mut self, icon: crate::icons::Icon) -> Self {
    self.icon = Some(icon);
    self
  }

  /// Sets the halo of the status dot (0 to 1).
  pub fn with_pulse(mut self, pulse: f32) -> Self {
    self.pulse = pulse.clamp(0.0, 1.0);
    self
  }

  /// Turns the close button on or off.
  pub fn closable(mut self, closable: bool) -> Self {
    self.closable = closable;
    self
  }
}

/// Look of a tab bar.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TabBarStyle {
  pub background: Color,
  pub tab_background: Color,
  pub selected_background: Color,
  pub hover_background: Color,
  pub text: Color,
  pub selected_text: Color,
  /// Line under the selected tab.
  pub indicator: Color,
  pub badge_background: Color,
  pub badge_text: Color,
  pub close: Color,
  pub running: Color,
  pub attention: Color,
  pub error: Color,
  pub done: Color,
  pub divider: Color,
  pub font_size: f32,
  /// Widest a tab gets.
  pub max_tab_width: f32,
  /// Narrowest a tab gets when space is short.
  pub min_tab_width: f32,
  pub radius: f32,
}

impl Default for TabBarStyle {
  fn default() -> Self {
    Self::from_theme(&crate::theme::Theme::dark())
  }
}

impl TabBarStyle {
  /// A style from a theme's semantic colors.
  pub fn from_theme(theme: &crate::theme::Theme) -> Self {
    let c = &theme.colors;
    Self {
      background: c.background,
      tab_background: (0.0, 0.0, 0.0, 0.0),
      selected_background: c.surface,
      hover_background: c.hover,
      text: c.text_secondary,
      selected_text: c.text,
      indicator: c.primary,
      badge_background: c.active,
      badge_text: c.text,
      close: c.text_secondary,
      running: c.info,
      attention: c.warning,
      error: c.error,
      done: c.success,
      divider: c.divider,
      font_size: 13.0,
      max_tab_width: 220.0,
      min_tab_width: 72.0,
      radius: 6.0,
    }
  }
}

/// Geometry of one tab, relative to the bar.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TabGeometry {
  pub x: f32,
  pub width: f32,
  /// Close button square, if the tab has one.
  pub close: Option<(Vec2, f32)>,
}

const PAD: f32 = 12.0;
const DOT: f32 = 7.0;
const CLOSE: f32 = 16.0;
const GAP: f32 = 2.0;
/// An icon is this many times the font size.
const ICON_SCALE: f32 = 1.15;

fn badge_width(badge: &str, size: f32) -> f32 {
  fonts::measure(FontFace::SansBold, size * 0.85, badge) + 12.0
}

/// The natural width of a tab (before shrinking to fit).
pub fn natural_width(tab: &TabBarItem, style: &TabBarStyle) -> f32 {
  // Measured in bold, as the selected tab is drawn, plus a little air.
  let title = fonts::measure(FontFace::SansBold, style.font_size, &tab.title);
  let mut w = PAD * 2.0 + title + 4.0;
  if tab.status != TabStatus::None {
    w += DOT + 7.0;
  }
  if tab.icon.is_some() {
    w += style.font_size * ICON_SCALE + 6.0;
  }
  if let Some(b) = &tab.badge {
    w += badge_width(b, style.font_size) + 6.0;
  }
  if tab.closable {
    w += CLOSE + 4.0;
  }
  w.clamp(style.min_tab_width, style.max_tab_width)
}

/// Lays the tabs out in a bar `bounds.width` wide. Tabs shrink evenly
/// to `min_tab_width` when they do not fit; past that they overflow.
pub fn tab_geometry(
  bounds: &WidgetBounds,
  tabs: &[TabBarItem],
  style: &TabBarStyle,
) -> Vec<TabGeometry> {
  let widths: Vec<f32> =
    tabs.iter().map(|t| natural_width(t, style)).collect();
  let total: f32 = widths.iter().sum::<f32>() + GAP * tabs.len() as f32;
  let avail = bounds.width - GAP;
  let scale = if total > avail && total > 0.0 { avail / total } else { 1.0 };
  let mut x = GAP;
  tabs
    .iter()
    .zip(widths)
    .map(|(t, w)| {
      let w = (w * scale).max(style.min_tab_width);
      let close = t.closable.then(|| {
        let cx = x + w - PAD * 0.5 - CLOSE;
        (Vec2::new(cx, (bounds.height - CLOSE) * 0.5), CLOSE)
      });
      let g = TabGeometry { x, width: w, close };
      x += w + GAP;
      g
    })
    .collect()
}

/// What a tab bar action means.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TabBarAction {
  Select(usize),
  Close(usize),
}

/// Decodes a `hit_test` action of a tab bar into its id and action.
pub fn parse_action(action: &str) -> Option<(&str, TabBarAction)> {
  if let Some((id, i)) = action.rsplit_once(":select:") {
    return i.parse().ok().map(|i| (id, TabBarAction::Select(i)));
  }
  if let Some((id, i)) = action.rsplit_once(":close:") {
    return i.parse().ok().map(|i| (id, TabBarAction::Close(i)));
  }
  None
}

/// The action under `local` (relative to the bar), if any.
pub fn action_at(
  id: &str,
  bounds: &WidgetBounds,
  tabs: &[TabBarItem],
  style: &TabBarStyle,
  local: Vec2,
) -> Option<String> {
  if local.y < 0.0 || local.y > bounds.height {
    return None;
  }
  for (i, g) in tab_geometry(bounds, tabs, style).iter().enumerate() {
    if local.x >= g.x && local.x <= g.x + g.width {
      if let Some((p, s)) = g.close {
        if local.x >= p.x
          && local.x <= p.x + s
          && local.y >= p.y
          && local.y <= p.y + s
        {
          return Some(format!("{id}:close:{i}"));
        }
      }
      return Some(format!("{id}:select:{i}"));
    }
  }
  None
}

/// Shortens `text` with an ellipsis to fit `max` pixels.
pub fn ellipsize(text: &str, face: FontFace, size: f32, max: f32) -> String {
  if fonts::measure(face, size, text) <= max {
    return text.to_string();
  }
  let mut out: String = text.to_string();
  while !out.is_empty() {
    out.pop();
    let candidate = format!("{}…", out.trim_end());
    if fonts::measure(face, size, &candidate) <= max {
      return candidate;
    }
  }
  String::new()
}

/// Renders a `Widget::TabBar`.
pub(crate) fn render_tab_bar(widget: &Widget, ctx: &mut RenderContext) {
  let Widget::TabBar { id, tabs, selected, style, bounds, .. } = widget else {
    return;
  };
  let pos = ctx.offset + Vec2::new(bounds.x, bounds.y);
  paint::fill_rect(
    ctx,
    pos.x,
    pos.y,
    bounds.width,
    bounds.height,
    style.background,
    0.0,
  );
  paint::fill_rect(
    ctx,
    pos.x,
    pos.y + bounds.height - 1.0,
    bounds.width,
    1.0,
    style.divider,
    0.0,
  );
  let hovered = ctx.interaction.and_then(|i| i.hovered_action.clone());
  let scissor =
    paint::scissor_for(ctx, pos.x, pos.y, bounds.width, bounds.height);
  ctx.push_scissor(Some(scissor));
  let m = fonts::line_metrics(FontFace::Sans, style.font_size);
  let baseline = pos.y + bounds.height * 0.5 + (m.ascent - m.descent) * 0.5;
  for (i, (tab, g)) in
    tabs.iter().zip(tab_geometry(bounds, tabs, style)).enumerate()
  {
    let is_sel = i == *selected;
    let select_action = format!("{id}:select:{i}");
    let close_action = format!("{id}:close:{i}");
    let is_hover = hovered.as_deref() == Some(&select_action)
      || hovered.as_deref() == Some(&close_action);
    let x = pos.x + g.x;
    let top = pos.y + 4.0;
    let h = bounds.height - 4.0;
    let bg = if is_sel {
      style.selected_background
    } else if is_hover {
      style.hover_background
    } else {
      style.tab_background
    };
    if bg.3 > 0.0 {
      ctx.primitives.draw_rect(
        Vec2::new(x + g.width * 0.5, top + h * 0.5),
        Vec2::new(g.width * 0.5, h * 0.5),
        Vec4::from(bg),
        [style.radius, style.radius, 0.0, 0.0],
        0.0,
      );
    }
    if is_sel {
      paint::fill_rect(
        ctx,
        x,
        pos.y + bounds.height - 2.0,
        g.width,
        2.0,
        style.indicator,
        0.0,
      );
    }

    let mut tx = x + PAD;
    if tab.status != TabStatus::None {
      let color = match tab.status {
        TabStatus::Running => style.running,
        TabStatus::Attention => style.attention,
        TabStatus::Error => style.error,
        TabStatus::Done => style.done,
        TabStatus::None => style.text,
      };
      let cy = pos.y + bounds.height * 0.5 + 1.0;
      if tab.pulse > 0.0 {
        // The halo: a soft disc that grows and brightens with the pulse.
        let r = DOT * 0.5 + 1.5 + 3.0 * tab.pulse;
        let mut halo = color;
        halo.3 *= 0.18 + 0.32 * tab.pulse;
        paint::fill_rect(
          ctx,
          tx + DOT * 0.5 - r,
          cy - r,
          r * 2.0,
          r * 2.0,
          halo,
          r,
        );
      }
      if tab.status == TabStatus::Running {
        // A ring reads as "busy" without animation.
        paint::stroke_rect(
          ctx,
          tx,
          cy - DOT * 0.5,
          DOT,
          DOT,
          color,
          DOT * 0.5,
          1.6,
        );
      } else {
        paint::fill_rect(ctx, tx, cy - DOT * 0.5, DOT, DOT, color, DOT * 0.5);
      }
      tx += DOT + 7.0;
    }

    if let Some(icon) = tab.icon {
      let size = style.font_size * ICON_SCALE;
      let color = if is_sel { style.selected_text } else { style.text };
      let face = crate::icons::face();
      let im = fonts::line_metrics(face, size);
      paint::draw_glyphs(
        ctx,
        &icon.text(),
        tx,
        pos.y + bounds.height * 0.5 + (im.ascent - im.descent) * 0.5 + 1.0,
        face,
        size,
        color,
      );
      tx += size + 6.0;
    }

    // Space left for the title after badge and close button.
    let mut right = x + g.width - PAD;
    if g.close.is_some() {
      right -= CLOSE + 4.0;
    }
    let badge_w =
      tab.badge.as_deref().map(|b| badge_width(b, style.font_size));
    if let Some(bw) = badge_w {
      right -= bw + 6.0;
    }
    let title = ellipsize(
      &tab.title,
      FontFace::Sans,
      style.font_size,
      (right - tx).max(0.0),
    );
    let face = if is_sel { FontFace::SansBold } else { FontFace::Sans };
    let color = if is_sel { style.selected_text } else { style.text };
    paint::draw_glyphs(
      ctx,
      &title,
      tx,
      baseline,
      face,
      style.font_size,
      color,
    );
    let title_w = fonts::measure(face, style.font_size, &title);

    if let (Some(badge), Some(bw)) = (tab.badge.as_deref(), badge_w) {
      let bx = tx + title_w + 6.0;
      let bh = style.font_size + 4.0;
      let by = pos.y + bounds.height * 0.5 - bh * 0.5 + 1.0;
      paint::fill_rect(ctx, bx, by, bw, bh, style.badge_background, bh * 0.5);
      let bs = style.font_size * 0.85;
      let bm = fonts::line_metrics(FontFace::SansBold, bs);
      paint::draw_glyphs(
        ctx,
        badge,
        bx + 6.0,
        by + bh * 0.5 + (bm.ascent - bm.descent) * 0.5,
        FontFace::SansBold,
        bs,
        style.badge_text,
      );
    }

    if let Some((p, s)) = g.close {
      let p = pos + p + Vec2::new(0.0, 1.0);
      let hover_close = hovered.as_deref() == Some(&close_action);
      if hover_close {
        paint::fill_rect(ctx, p.x, p.y, s, s, style.hover_background, 4.0);
      }
      if is_sel || is_hover {
        let c = Vec4::from(if hover_close {
          style.selected_text
        } else {
          style.close
        });
        let k = s * 0.3;
        let center = p + Vec2::splat(s * 0.5);
        ctx.primitives.draw_line(
          center - Vec2::splat(k),
          center + Vec2::splat(k),
          1.4,
          c,
        );
        ctx.primitives.draw_line(
          center + Vec2::new(-k, k),
          center + Vec2::new(k, -k),
          1.4,
          c,
        );
      }
    }
  }
  ctx.pop_scissor();
}

#[cfg(test)]
mod tests {
  use super::*;

  fn tabs() -> Vec<TabBarItem> {
    vec![
      TabBarItem::new("planner").with_status(TabStatus::Running),
      TabBarItem::new("reviewer").with_badge("3"),
      TabBarItem::new("shell").closable(false),
    ]
  }

  fn bounds(w: f32) -> WidgetBounds {
    WidgetBounds { x: 0.0, y: 0.0, width: w, height: 36.0 }
  }

  #[test]
  fn tabs_are_laid_out_left_to_right_without_overlap() {
    let style = TabBarStyle::default();
    let g = tab_geometry(&bounds(800.0), &tabs(), &style);
    assert_eq!(g.len(), 3);
    for w in g.windows(2) {
      assert!(w[1].x >= w[0].x + w[0].width);
    }
    assert!(g[0].close.is_some() && g[2].close.is_none());
  }

  #[test]
  fn tabs_shrink_to_fit_but_not_below_minimum() {
    let style = TabBarStyle::default();
    let many: Vec<_> =
      (0..20).map(|i| TabBarItem::new(format!("agent {i}"))).collect();
    let g = tab_geometry(&bounds(600.0), &many, &style);
    assert!(g.iter().all(|t| t.width >= style.min_tab_width - 0.01));
    let few = tab_geometry(&bounds(2000.0), &many[..3], &style);
    let narrow = tab_geometry(&bounds(250.0), &many[..3], &style);
    assert!(narrow[0].width < few[0].width);
    let end = narrow.last().map(|t| t.x + t.width).unwrap();
    assert!(
      end <= 250.0 + 0.5 || narrow[0].width <= style.min_tab_width + 0.01
    );
  }

  #[test]
  fn actions_round_trip() {
    let style = TabBarStyle::default();
    let b = bounds(800.0);
    let t = tabs();
    let g = tab_geometry(&b, &t, &style);
    let mid = Vec2::new(g[1].x + 10.0, 18.0);
    let a = action_at("bar", &b, &t, &style, mid).unwrap();
    assert_eq!(parse_action(&a), Some(("bar", TabBarAction::Select(1))));
    let (p, s) = g[0].close.unwrap();
    let a =
      action_at("bar", &b, &t, &style, p + Vec2::splat(s * 0.5)).unwrap();
    assert_eq!(parse_action(&a), Some(("bar", TabBarAction::Close(0))));
    assert_eq!(action_at("bar", &b, &t, &style, Vec2::new(790.0, 18.0)), None);
    assert_eq!(parse_action("bar:open:1"), None);
  }

  #[test]
  fn ellipsize_shortens_to_fit() {
    let s = ellipsize("a very long agent name", FontFace::Sans, 13.0, 60.0);
    assert!(s.ends_with('…'));
    assert!(fonts::measure(FontFace::Sans, 13.0, &s) <= 60.0);
    assert_eq!(ellipsize("ok", FontFace::Sans, 13.0, 60.0), "ok");
  }
}
