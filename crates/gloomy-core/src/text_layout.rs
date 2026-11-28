//! CPU-side text layout: word wrapping, caret mapping and selection boxes.
//!
//! Layout works on a sequence of [`Run`]s, each a piece of text in one font
//! face and size. Runs are measured with the embedded fonts from
//! [`crate::fonts`], the same faces the renderer draws with, so the result
//! matches what ends up on screen. Nothing here needs a GPU, which makes it
//! usable from `compute_layout` and in plain unit tests.
//!
//! Offsets are byte offsets into the concatenation of all run texts
//! ("global offsets"). They always sit on char boundaries.

use crate::fonts::{self, FontFace};

/// A piece of text in a single face and size.
#[derive(Debug, Clone, Copy)]
pub struct Run<'a> {
  /// The text. May contain `\n` for hard line breaks.
  pub text: &'a str,
  /// Font face.
  pub face: FontFace,
  /// Font size in logical pixels.
  pub size: f32,
  /// Extra space before and after the run's text. A run with padding
  /// is kept together on one line, like a word: a keycap
  /// ([`crate::kbd`]) uses it for its box.
  pub pad: f32,
}

impl<'a> Run<'a> {
  /// Creates a run.
  pub fn new(text: &'a str, face: FontFace, size: f32) -> Self {
    Self { text, face, size, pad: 0.0 }
  }

  /// This run with `pad` pixels of space before and after its text.
  pub fn padded(mut self, pad: f32) -> Self {
    self.pad = pad.max(0.0);
    self
  }
}

/// Paragraph-level layout settings.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ParagraphStyle {
  /// Size used for the height of an empty paragraph.
  pub default_size: f32,
  /// Line height as a multiple of the largest font size on the line. The
  /// line is never shorter than the font's ascent plus descent.
  pub line_height: f32,
  /// Left indent of the first line.
  pub first_indent: f32,
  /// Left indent of every following line (a hanging indent when it is
  /// larger than `first_indent`).
  pub rest_indent: f32,
  /// Width a tab character advances, in multiples of a space.
  pub tab_spaces: f32,
}

impl Default for ParagraphStyle {
  fn default() -> Self {
    Self {
      default_size: 14.0,
      line_height: 1.4,
      first_indent: 0.0,
      rest_indent: 0.0,
      tab_spaces: 4.0,
    }
  }
}

/// A piece of one run placed on a line.
#[derive(Debug, Clone, PartialEq)]
pub struct Fragment {
  /// Left edge, relative to the layout origin.
  pub x: f32,
  /// Advance width.
  pub width: f32,
  /// Index of the run this text comes from.
  pub run: usize,
  /// Byte range within that run's text.
  pub start: usize,
  /// End of the byte range within that run's text.
  pub end: usize,
  /// Global offset of `start`.
  pub global_start: usize,
  /// The fragment is only whitespace (nothing to draw).
  pub is_space: bool,
}

/// One visual line.
#[derive(Debug, Clone, PartialEq)]
pub struct TextLine {
  /// Top edge, relative to the layout origin.
  pub top: f32,
  /// Line box height.
  pub height: f32,
  /// Baseline position, relative to the layout origin.
  pub baseline: f32,
  /// Right edge of the last non-space fragment (includes the indent).
  pub width: f32,
  /// Global offset of the first char on the line.
  pub start: usize,
  /// Global offset after the last char on the line, excluding a hard
  /// newline that ends it.
  pub end: usize,
  /// Left indent of this line.
  pub indent: f32,
  /// Placed text, in order.
  pub fragments: Vec<Fragment>,
}

/// The result of laying out runs at a given width.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct TextLayout {
  /// Visual lines, top to bottom. Never empty.
  pub lines: Vec<TextLine>,
  /// Width of the widest line.
  pub width: f32,
  /// Total height.
  pub height: f32,
  /// Total byte length of all runs.
  pub len: usize,
}

/// A rectangle in layout coordinates.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LayoutRect {
  pub x: f32,
  pub y: f32,
  pub width: f32,
  pub height: f32,
}

#[derive(Debug, Clone, Copy)]
struct Segment {
  run: usize,
  start: usize,
  end: usize,
  global_start: usize,
  width: f32,
  kind: SegKind,
  /// A line may break after this segment.
  break_after: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum SegKind {
  Word,
  Space,
  Newline,
}

/// Returns true for characters that may break on either side (CJK).
fn is_cjk(c: char) -> bool {
  matches!(c as u32,
    0x2E80..=0x9FFF | 0xAC00..=0xD7AF | 0xF900..=0xFAFF | 0xFF00..=0xFFEF)
}

fn char_width(face: FontFace, size: f32, c: char, tab: f32) -> f32 {
  if c == '\t' {
    fonts::measure(face, size, " ") * tab
  } else {
    fonts::measure(face, size, c.encode_utf8(&mut [0u8; 4]))
  }
}

fn seg_width(run: &Run, start: usize, end: usize, tab: f32) -> f32 {
  let text = &run.text[start..end];
  if text.contains('\t') {
    text.chars().map(|c| char_width(run.face, run.size, c, tab)).sum()
  } else {
    fonts::measure(run.face, run.size, text)
  }
}

/// Splits runs into words, whitespace and newlines.
fn segments(runs: &[Run], tab: f32) -> Vec<Segment> {
  let mut out = Vec::new();
  let mut global = 0;
  for (ri, run) in runs.iter().enumerate() {
    let text = run.text;
    if run.pad > 0.0 && !text.is_empty() {
      // A padded run (a keycap) is one unbreakable piece.
      out.push(Segment {
        run: ri,
        start: 0,
        end: text.len(),
        global_start: global,
        width: seg_width(run, 0, text.len(), tab) + 2.0 * run.pad,
        kind: SegKind::Word,
        break_after: false,
      });
      global += text.len();
      continue;
    }
    let mut iter = text.char_indices().peekable();
    while let Some((start, c)) = iter.next() {
      let (kind, end, break_after) = if c == '\n' {
        (SegKind::Newline, start + 1, true)
      } else if c.is_whitespace() {
        let mut end = start + c.len_utf8();
        while let Some(&(i, n)) = iter.peek() {
          if n == '\n' || !n.is_whitespace() {
            break;
          }
          end = i + n.len_utf8();
          iter.next();
        }
        (SegKind::Space, end, true)
      } else if is_cjk(c) {
        (SegKind::Word, start + c.len_utf8(), true)
      } else {
        let mut end = start + c.len_utf8();
        let mut last = c;
        while let Some(&(i, n)) = iter.peek() {
          if n.is_whitespace() || is_cjk(n) || last == '-' || last == '/' {
            break;
          }
          end = i + n.len_utf8();
          last = n;
          iter.next();
        }
        (SegKind::Word, end, last == '-' || last == '/')
      };
      let width = match kind {
        SegKind::Newline => 0.0,
        _ => seg_width(run, start, end, tab),
      };
      out.push(Segment {
        run: ri,
        start,
        end,
        global_start: global + start,
        width,
        kind,
        break_after,
      });
    }
    global += text.len();
  }
  out
}

struct LineBuilder<'r, 'a> {
  runs: &'r [Run<'a>],
  style: ParagraphStyle,
  max_width: f32,
  lines: Vec<TextLine>,
  frags: Vec<Fragment>,
  x: f32,
  indent: f32,
  start: usize,
}

impl<'r, 'a> LineBuilder<'r, 'a> {
  fn available(&self) -> f32 {
    (self.max_width - self.indent).max(1.0)
  }

  fn push(&mut self, seg: &Segment) {
    // Merge with the previous fragment when it continues the same run.
    if let Some(last) = self.frags.last_mut() {
      if last.run == seg.run
        && last.end == seg.start
        && (last.is_space == (seg.kind == SegKind::Space))
      {
        last.end = seg.end;
        last.width += seg.width;
        self.x += seg.width;
        return;
      }
    }
    self.frags.push(Fragment {
      x: self.indent + self.x,
      width: seg.width,
      run: seg.run,
      start: seg.start,
      end: seg.end,
      global_start: seg.global_start,
      is_space: seg.kind == SegKind::Space,
    });
    self.x += seg.width;
  }

  /// Ends the current line. `end` is the global offset after its last
  /// char; `next_start` is where the next line begins.
  fn finish(&mut self, end: usize, next_start: usize) {
    let frags = std::mem::take(&mut self.frags);
    let mut asc: f32 = 0.0;
    let mut desc: f32 = 0.0;
    let mut max_size: f32 = 0.0;
    for f in &frags {
      let run = &self.runs[f.run];
      let m = fonts::line_metrics(run.face, run.size);
      asc = asc.max(m.ascent);
      desc = desc.max(m.descent);
      max_size = max_size.max(run.size);
    }
    if frags.is_empty() {
      // Empty line: use the size of the run it sits in, if any.
      let (face, size) = self
        .runs
        .iter()
        .scan(0usize, |g, r| {
          let s = *g;
          *g += r.text.len();
          Some((s, r))
        })
        .find(|(s, r)| self.start >= *s && self.start <= s + r.text.len())
        .map(|(_, r)| (r.face, r.size))
        .unwrap_or((FontFace::Sans, self.style.default_size));
      let m = fonts::line_metrics(face, size);
      asc = m.ascent;
      desc = m.descent;
      max_size = size;
    }
    let content = asc + desc;
    let height = content.max(max_size * self.style.line_height);
    let top = self.lines.last().map(|l| l.top + l.height).unwrap_or(0.0);
    let width = frags
      .iter()
      .rev()
      .find(|f| !f.is_space)
      .map(|f| f.x + f.width)
      .unwrap_or(self.indent);
    self.lines.push(TextLine {
      top,
      height,
      baseline: top + (height - content) * 0.5 + asc,
      width,
      start: self.start,
      end,
      indent: self.indent,
      fragments: frags,
    });
    self.x = 0.0;
    self.indent = self.style.rest_indent;
    self.start = next_start;
  }
}

/// Lays `runs` out into lines no wider than `max_width`.
///
/// Lines break after whitespace, after `-` and `/`, around CJK characters,
/// and at `\n`. A word wider than a whole line is split between
/// characters. Trailing whitespace hangs past the right edge rather than
/// causing a break.
pub fn layout_runs(
  runs: &[Run],
  max_width: f32,
  style: &ParagraphStyle,
) -> TextLayout {
  let tab = style.tab_spaces;
  let segs = segments(runs, tab);
  let len = runs.iter().map(|r| r.text.len()).sum();
  let mut b = LineBuilder {
    runs,
    style: *style,
    max_width: if max_width > 0.0 { max_width } else { f32::INFINITY },
    lines: Vec::new(),
    frags: Vec::new(),
    x: 0.0,
    indent: style.first_indent,
    start: 0,
  };

  let mut i = 0;
  while i < segs.len() {
    let seg = segs[i];
    if seg.kind == SegKind::Newline {
      b.finish(seg.global_start, seg.global_start + 1);
      i += 1;
      continue;
    }
    if seg.kind == SegKind::Space {
      b.push(&seg);
      i += 1;
      continue;
    }
    // Gather an unbreakable unit of words.
    let mut j = i;
    let mut unit_w = 0.0;
    loop {
      unit_w += segs[j].width;
      if segs[j].break_after
        || j + 1 >= segs.len()
        || segs[j + 1].kind != SegKind::Word
      {
        break;
      }
      j += 1;
    }
    let has_content = b.frags.iter().any(|f| !f.is_space);
    if b.x + unit_w > b.available() && (has_content || !b.frags.is_empty()) {
      // Break before the unit; whitespace before it hangs on this line.
      let end = seg.global_start;
      b.finish(end, end);
    }
    if unit_w > b.available() {
      // Emergency break inside the unit, between characters.
      for seg in &segs[i..=j] {
        let run = &runs[seg.run];
        let mut piece_start = seg.start;
        let mut piece_w = 0.0;
        for (ci, c) in run.text[seg.start..seg.end].char_indices() {
          let at = seg.start + ci;
          let cw = char_width(run.face, run.size, c, tab);
          if b.x + piece_w + cw > b.available() && (b.x + piece_w > 0.0) {
            if at > piece_start {
              b.push(&Segment {
                start: piece_start,
                end: at,
                global_start: seg.global_start - seg.start + piece_start,
                width: piece_w,
                ..*seg
              });
            }
            let g = seg.global_start - seg.start + at;
            b.finish(g, g);
            piece_start = at;
            piece_w = 0.0;
          }
          piece_w += cw;
        }
        if seg.end > piece_start {
          b.push(&Segment {
            start: piece_start,
            end: seg.end,
            global_start: seg.global_start - seg.start + piece_start,
            width: piece_w,
            ..*seg
          });
        }
      }
    } else {
      for seg in &segs[i..=j] {
        b.push(seg);
      }
    }
    i = j + 1;
  }
  b.finish(len, len);

  let width = b.lines.iter().map(|l| l.width).fold(0.0, f32::max);
  let height = b.lines.last().map(|l| l.top + l.height).unwrap_or(0.0);
  TextLayout { lines: b.lines, width, height, len }
}

/// Lays out a single plain string.
pub fn layout_plain(
  text: &str,
  face: FontFace,
  size: f32,
  max_width: f32,
  line_height: f32,
) -> TextLayout {
  let style =
    ParagraphStyle { default_size: size, line_height, ..Default::default() };
  layout_runs(&[Run::new(text, face, size)], max_width, &style)
}

impl TextLayout {
  /// Index of the line that holds `offset`. An offset at a soft wrap
  /// belongs to the following line; an offset at a hard newline belongs
  /// to the line the newline ends.
  pub fn line_of(&self, offset: usize) -> usize {
    let mut found = 0;
    for (i, line) in self.lines.iter().enumerate() {
      if offset >= line.start {
        found = i;
      } else {
        break;
      }
    }
    found
  }

  /// X position of the caret at `offset` on line `line`.
  pub fn caret_x_on(&self, runs: &[Run], line: usize, offset: usize) -> f32 {
    let line = &self.lines[line];
    let offset = offset.clamp(line.start, line.end);
    for f in &line.fragments {
      let fend = f.global_start + (f.end - f.start);
      if offset >= f.global_start && offset <= fend {
        let run = &runs[f.run];
        let local = f.start + (offset - f.global_start);
        if run.pad > 0.0 && local == run.text.len() {
          return f.x + f.width;
        }
        let pad = if local > 0 { run.pad } else { 0.0 };
        return f.x + pad + seg_width(run, f.start, local, 4.0);
      }
    }
    line.fragments.last().map(|f| f.x + f.width).unwrap_or(line.indent)
  }

  /// Line index and x position of the caret at `offset`.
  pub fn caret(&self, runs: &[Run], offset: usize) -> (usize, f32) {
    let line = self.line_of(offset);
    (line, self.caret_x_on(runs, line, offset))
  }

  /// The offset on line `line` closest to x position `x`.
  pub fn offset_on_line(&self, runs: &[Run], line: usize, x: f32) -> usize {
    let line = &self.lines[line.min(self.lines.len() - 1)];
    if line.fragments.is_empty() || x <= line.indent {
      return line.start;
    }
    for f in &line.fragments {
      if x < f.x + f.width {
        let run = &runs[f.run];
        let text = &run.text[f.start..f.end];
        let mut px = f.x + run.pad;
        for (ci, c) in text.char_indices() {
          let cw = char_width(run.face, run.size, c, 4.0);
          if x < px + cw * 0.5 {
            return (f.global_start + ci).min(line.end);
          }
          px += cw;
        }
        return (f.global_start + text.len()).min(line.end);
      }
    }
    line.end
  }

  /// The offset closest to point (`x`, `y`) in layout coordinates.
  pub fn offset_at(&self, runs: &[Run], x: f32, y: f32) -> usize {
    let line = self
      .lines
      .iter()
      .position(|l| y < l.top + l.height)
      .unwrap_or(self.lines.len() - 1);
    self.offset_on_line(runs, line, x)
  }

  /// Rectangles covering the text between offsets `a` and `b`, one per
  /// line. A selection that continues past the end of a line gets a
  /// small extra width there so selected newlines are visible.
  pub fn selection_rects(
    &self,
    runs: &[Run],
    a: usize,
    b: usize,
  ) -> Vec<LayoutRect> {
    let (start, end) = if a <= b { (a, b) } else { (b, a) };
    let mut out = Vec::new();
    if start == end {
      return out;
    }
    for (i, line) in self.lines.iter().enumerate() {
      if line.end < start || line.start > end {
        continue;
      }
      if line.start == end && i > 0 {
        continue;
      }
      let s = start.max(line.start);
      let e = end.min(line.end);
      let x0 = self.caret_x_on(runs, i, s);
      let mut x1 = self.caret_x_on(runs, i, e);
      if end > line.end {
        x1 += 4.0;
      }
      if x1 > x0 {
        out.push(LayoutRect {
          x: x0,
          y: line.top,
          width: x1 - x0,
          height: line.height,
        });
      }
    }
    out
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn a_padded_run_is_kept_together_with_room_around_it() {
    let style = ParagraphStyle::default();
    let w = |t: &str| fonts::measure(FontFace::Sans, 14.0, t);
    let runs = [
      Run::new("press ", FontFace::Sans, 14.0),
      Run::new("Ctrl Shift", FontFace::Sans, 14.0).padded(5.0),
      Run::new(" now", FontFace::Sans, 14.0),
    ];
    let l = layout_runs(&runs, 0.0, &style);
    let expect = w("press ") + w("Ctrl Shift") + 10.0 + w(" now");
    assert!((l.width - expect).abs() < 0.5, "{} vs {expect}", l.width);
    // The padded run is one fragment, even with a space inside.
    let frags = &l.lines[0].fragments;
    let pad = frags.iter().filter(|f| f.run == 1).collect::<Vec<_>>();
    assert_eq!(pad.len(), 1);
    assert!((pad[0].width - w("Ctrl Shift") - 10.0).abs() < 0.5);
    // Too narrow for both: it moves to the next line whole.
    let narrow = layout_runs(&runs, w("press ") + 30.0, &style);
    assert!(narrow.lines.len() >= 2);
    assert!(narrow.lines[1].fragments.iter().any(|f| f.run == 1));
    assert!(!narrow.lines[0].fragments.iter().any(|f| f.run == 1));
    // The caret steps over the padding.
    let (_, x_start) = l.caret(&runs, 6);
    let (_, x_end) = l.caret(&runs, 16);
    assert!((x_end - x_start - pad[0].width).abs() < 0.5);
  }

  fn texts(layout: &TextLayout, text: &str) -> Vec<String> {
    layout.lines.iter().map(|l| text[l.start..l.end].to_string()).collect()
  }

  #[test]
  fn short_text_is_one_line() {
    let l = layout_plain("hello world", FontFace::Sans, 14.0, 500.0, 1.4);
    assert_eq!(l.lines.len(), 1);
    assert!(l.width > 40.0 && l.width < 120.0);
    assert!((l.height - 14.0 * 1.4).abs() < 0.5);
  }

  #[test]
  fn wraps_at_word_boundaries() {
    let text = "the quick brown fox jumps over the lazy dog";
    let w = fonts::measure(FontFace::Sans, 14.0, "the quick brown fox ");
    let l = layout_plain(text, FontFace::Sans, 14.0, w + 1.0, 1.0);
    let lines = texts(&l, text);
    assert_eq!(lines[0], "the quick brown fox ");
    assert!(lines.len() >= 2);
    assert_eq!(lines.concat(), text);
    for line in &l.lines {
      assert!(line.width <= w + 1.0);
    }
  }

  #[test]
  fn hard_newlines_break_and_keep_empty_lines() {
    let text = "a\n\nb\n";
    let l = layout_plain(text, FontFace::Sans, 14.0, 500.0, 1.0);
    assert_eq!(texts(&l, text), vec!["a", "", "b", ""]);
    assert_eq!(l.lines[1].start, 2);
    assert_eq!(l.lines[3].start, 5);
    assert!(l.lines[1].height > 0.0);
  }

  #[test]
  fn long_word_is_split_between_chars() {
    let text = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    let l = layout_plain(text, FontFace::Sans, 14.0, 60.0, 1.0);
    assert!(l.lines.len() > 3);
    assert_eq!(texts(&l, text).concat(), text);
    assert!(l.lines.iter().all(|line| line.width <= 60.5));
  }

  #[test]
  fn breaks_after_hyphen() {
    let text = "state-of-the-art";
    let w = fonts::measure(FontFace::Sans, 14.0, "state-of-");
    let l = layout_plain(text, FontFace::Sans, 14.0, w + 0.5, 1.0);
    assert_eq!(texts(&l, text)[0], "state-of-");
  }

  #[test]
  fn runs_keep_words_together_across_styles() {
    let runs = [
      Run::new("un", FontFace::Sans, 14.0),
      Run::new("believ", FontFace::SansBold, 14.0),
      Run::new("able words", FontFace::Sans, 14.0),
    ];
    // Room for "unbelievable" but not for the next word.
    let w = fonts::measure(FontFace::SansBold, 14.0, "unbelievable w");
    let l = layout_runs(&runs, w, &ParagraphStyle::default());
    // "unbelievable" must not be split at a style change.
    let words: Vec<usize> = l.lines[0]
      .fragments
      .iter()
      .filter(|f| !f.is_space)
      .map(|f| f.run)
      .collect();
    assert_eq!(words, vec![0, 1, 2]);
    assert_eq!(l.lines[0].end, "unbelievable ".len());
  }

  #[test]
  fn hanging_indent_applies_to_continuation_lines() {
    let style = ParagraphStyle {
      first_indent: 0.0,
      rest_indent: 20.0,
      line_height: 1.0,
      ..Default::default()
    };
    let text = "one two three four five six seven eight nine ten";
    let l =
      layout_runs(&[Run::new(text, FontFace::Sans, 14.0)], 100.0, &style);
    assert!(l.lines.len() > 1);
    assert_eq!(l.lines[0].fragments[0].x, 0.0);
    assert_eq!(l.lines[1].fragments[0].x, 20.0);
  }

  #[test]
  fn caret_round_trips_through_offset_at() {
    let text = "hello wide world\nsecond line here";
    let runs = [Run::new(text, FontFace::Sans, 16.0)];
    let l = layout_runs(&runs, 90.0, &ParagraphStyle::default());
    for (offset, _) in text.char_indices() {
      let (line, x) = l.caret(&runs, offset);
      let y = l.lines[line].top + 2.0;
      assert_eq!(l.offset_at(&runs, x + 0.1, y), offset, "offset {offset}");
    }
  }

  #[test]
  fn offset_at_clamps_outside_points() {
    let text = "abc\ndef";
    let runs = [Run::new(text, FontFace::Sans, 16.0)];
    let l = layout_runs(&runs, 500.0, &ParagraphStyle::default());
    assert_eq!(l.offset_at(&runs, -5.0, -5.0), 0);
    assert_eq!(l.offset_at(&runs, 999.0, 2.0), 3);
    assert_eq!(l.offset_at(&runs, 999.0, 999.0), 7);
  }

  #[test]
  fn selection_rects_span_lines() {
    let text = "first\nsecond";
    let runs = [Run::new(text, FontFace::Sans, 16.0)];
    let l = layout_runs(&runs, 500.0, &ParagraphStyle::default());
    let rects = l.selection_rects(&runs, 2, 9);
    assert_eq!(rects.len(), 2);
    assert!(rects[0].x > 0.0);
    assert_eq!(rects[1].x, 0.0);
    assert!(rects[1].y > rects[0].y);
    assert!(l.selection_rects(&runs, 3, 3).is_empty());
  }

  #[test]
  fn empty_text_has_one_line_with_height() {
    let l = layout_plain("", FontFace::Sans, 14.0, 100.0, 1.5);
    assert_eq!(l.lines.len(), 1);
    assert!((l.height - 21.0).abs() < 0.5);
  }

  #[test]
  fn tabs_are_wide() {
    let tab = layout_plain("\tx", FontFace::Mono, 14.0, 500.0, 1.0);
    let sp = layout_plain(" x", FontFace::Mono, 14.0, 500.0, 1.0);
    assert!(tab.width > sp.width * 2.0);
  }
}
