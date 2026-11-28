//! Small drawing helpers shared by the text-heavy widgets.

use crate::fonts::{self, FontFace};
use crate::text_layout::{Run, TextLayout};
use crate::ui::RenderContext;
use crate::widget::Color;
use glam::{Vec2, Vec4};
use wgpu_text::glyph_brush::HorizontalAlign;

/// How a run is painted on top of its glyphs.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RunPaint {
  pub color: Color,
  pub underline: bool,
  pub strikethrough: bool,
  /// Background drawn behind the run's fragments (inline code).
  pub background: Option<Color>,
  /// The run is a keycap ([`crate::kbd`]): a box around its text, which
  /// a padded run (`Run::padded`) leaves room for.
  pub keycap: bool,
}

impl RunPaint {
  /// Plain text in `color`.
  pub fn color(color: Color) -> Self {
    Self {
      color,
      underline: false,
      strikethrough: false,
      background: None,
      keycap: false,
    }
  }
}

/// Fills a rectangle given by its top-left corner and size.
pub fn fill_rect(
  ctx: &mut RenderContext,
  x: f32,
  y: f32,
  w: f32,
  h: f32,
  color: Color,
  radius: f32,
) {
  if w <= 0.0 || h <= 0.0 || color.3 <= 0.0 {
    return;
  }
  ctx.primitives.draw_rect(
    Vec2::new(x + w * 0.5, y + h * 0.5),
    Vec2::new(w * 0.5, h * 0.5),
    Vec4::from(color),
    [radius.min(w * 0.5).min(h * 0.5); 4],
    0.0,
  );
}

/// Strokes a rectangle outline.
#[allow(clippy::too_many_arguments)]
pub fn stroke_rect(
  ctx: &mut RenderContext,
  x: f32,
  y: f32,
  w: f32,
  h: f32,
  color: Color,
  radius: f32,
  width: f32,
) {
  if w <= 0.0 || h <= 0.0 || color.3 <= 0.0 {
    return;
  }
  ctx.primitives.draw_rect(
    Vec2::new(x + w * 0.5, y + h * 0.5),
    Vec2::new(w * 0.5, h * 0.5),
    Vec4::from(color),
    [radius; 4],
    width,
  );
}

/// Converts a logical rectangle to a physical scissor rectangle.
pub fn scissor_for(
  ctx: &RenderContext,
  x: f32,
  y: f32,
  w: f32,
  h: f32,
) -> (u32, u32, u32, u32) {
  let s = ctx.scale_factor;
  let x0 = (x * s).max(0.0).floor();
  let y0 = (y * s).max(0.0).floor();
  let x1 = ((x + w) * s).max(0.0).ceil();
  let y1 = ((y + h) * s).max(0.0).ceil();
  (x0 as u32, y0 as u32, (x1 - x0).max(0.0) as u32, (y1 - y0).max(0.0) as u32)
}

/// Draws one line of text with its baseline at `baseline`.
pub fn draw_glyphs(
  ctx: &mut RenderContext,
  text: &str,
  x: f32,
  baseline: f32,
  face: FontFace,
  size: f32,
  color: Color,
) {
  if text.trim().is_empty() {
    return;
  }
  let asc = fonts::line_metrics(face, size).ascent;
  ctx.text.draw(
    ctx.device,
    ctx.queue,
    text,
    Vec2::new(x, baseline - asc),
    size,
    Vec4::from(color),
    HorizontalAlign::Left,
    Some(face.name()),
  );
}

/// Draws a laid-out text at `origin`, skipping lines outside
/// `visible_y` (in the same coordinates as `origin`). `paints[i]` styles
/// `runs[i]`.
pub fn draw_layout(
  ctx: &mut RenderContext,
  origin: Vec2,
  layout: &TextLayout,
  runs: &[Run],
  paints: &[RunPaint],
  visible_y: (f32, f32),
) {
  for line in &layout.lines {
    let top = origin.y + line.top;
    if top > visible_y.1 || top + line.height < visible_y.0 {
      continue;
    }
    let baseline = origin.y + line.baseline;
    for (fi, frag) in line.fragments.iter().enumerate() {
      let run = &runs[frag.run];
      let paint = paints
        .get(frag.run)
        .copied()
        .unwrap_or(RunPaint::color((1.0, 1.0, 1.0, 1.0)));
      let x = origin.x + frag.x;
      let m = fonts::line_metrics(run.face, run.size);
      if let Some(bg) = paint.background {
        // A space between two words of the same run keeps the
        // background continuous ("inline code" is one pill).
        let joins = frag.is_space
          && line
            .fragments
            .get(fi + 1)
            .is_some_and(|n| n.run == frag.run && !n.is_space);
        if joins {
          fill_rect(
            ctx,
            x - 0.5,
            baseline - m.ascent * 0.92,
            frag.width + 1.0,
            (m.ascent + m.descent) * 0.98,
            bg,
            0.0,
          );
        }
        if !frag.is_space {
          let pad = run.size * 0.2;
          fill_rect(
            ctx,
            x - pad,
            baseline - m.ascent * 0.92,
            frag.width + pad * 2.0,
            (m.ascent + m.descent) * 0.98,
            bg,
            3.0,
          );
        }
      }
      if paint.keycap && !frag.is_space {
        // The run is set at the keycap's text size; the box belongs to
        // the size of the text around it.
        let text = &run.text[frag.start..frag.end];
        let size = run.size / crate::kbd::SCALE;
        let cap = crate::kbd::Keycap::new(text, run.face, size);
        crate::ui::draw_keycap(ctx, &cap, x, baseline, size, paint.color);
        let tx = x + run.pad;
        draw_glyphs(ctx, text, tx, baseline, run.face, run.size, paint.color);
        continue;
      }
      if !frag.is_space {
        let text = &run.text[frag.start..frag.end];
        draw_glyphs(ctx, text, x, baseline, run.face, run.size, paint.color);
      }
      let thick = (run.size / 14.0).max(1.0);
      if paint.underline && !frag.is_space {
        fill_rect(
          ctx,
          x,
          baseline + m.descent * 0.35,
          frag.width,
          thick,
          paint.color,
          0.0,
        );
      }
      if paint.strikethrough && !frag.is_space {
        fill_rect(
          ctx,
          x,
          baseline - m.ascent * 0.3,
          frag.width,
          thick,
          paint.color,
          0.0,
        );
      }
    }
  }
}
