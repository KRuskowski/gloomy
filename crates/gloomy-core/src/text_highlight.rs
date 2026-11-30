//! Syntax colouring for text areas.
//!
//! A [`LineHighlighter`] colours text one line at a time and carries a
//! state from each line to the next (inside a code fence, inside a
//! comment). Wrapped in a [`TextHighlighter`] it goes into a
//! `Widget::TextArea`'s `highlighter` field. The text area keeps the
//! result per line and, after an edit, highlights again only from the
//! first changed line until the state at a line start matches what it
//! was before, so typing in a long file costs about one line.
//!
//! [`MarkdownHighlighter`] colours Markdown source: headings, emphasis,
//! inline code, code fences, lists, links, block quotes and HTML
//! comments. The lines inside a code fence can be handed to a
//! [`FenceHighlighter`] for the fence's language (syntect, tree-sitter).

use crate::theme::{PsychotropicPalette, Theme};
use crate::widget::Color;
use std::any::Any;
use std::sync::Arc;

/// How a piece of text is drawn.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SpanStyle {
  pub color: Color,
  /// Bold face (Liberation Mono Bold, Fira Code Bold, ...).
  pub bold: bool,
  /// Italic face where the font has one (monospace faces stay upright).
  pub italic: bool,
  pub underline: bool,
  pub strikethrough: bool,
}

impl SpanStyle {
  /// Plain text in `color`.
  pub fn color(color: Color) -> Self {
    Self {
      color,
      bold: false,
      italic: false,
      underline: false,
      strikethrough: false,
    }
  }

  /// This style in bold.
  pub fn bold(mut self) -> Self {
    self.bold = true;
    self
  }

  /// This style in italic.
  pub fn italic(mut self) -> Self {
    self.italic = true;
    self
  }

  /// This style underlined.
  pub fn underline(mut self) -> Self {
    self.underline = true;
    self
  }
}

/// A styled byte range `start..end` of one line.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StyledRange {
  pub start: usize,
  pub end: usize,
  pub style: SpanStyle,
}

/// Colours text line by line.
///
/// `highlight_line` gets each line without its `\n` and the state left
/// by the line before (`start()` for the first), updates the state and
/// appends ranges to `out`. Ranges are byte offsets into the line, on
/// char boundaries; text they leave out is drawn in the text area's text
/// color. Later ranges win where ranges overlap.
///
/// The state must compare equal exactly when the rest of the text would
/// be coloured the same: that is how the text area knows it can stop
/// highlighting again after an edit.
pub trait LineHighlighter: Send + Sync + 'static {
  type State: Clone + PartialEq + Send + 'static;

  /// The state at the start of the text.
  fn start(&self) -> Self::State;

  /// Colours `line` and moves `state` past it.
  fn highlight_line(
    &self,
    line: &str,
    state: &mut Self::State,
    out: &mut Vec<StyledRange>,
  );
}

// ── Type erasure, so a widget can hold any highlighter ──────────────

trait AnyState: Send {
  fn clone_box(&self) -> Box<dyn AnyState>;
  fn same(&self, other: &dyn AnyState) -> bool;
  fn as_any(&self) -> &dyn Any;
  fn as_any_mut(&mut self) -> &mut dyn Any;
}

impl<T: Clone + PartialEq + Send + 'static> AnyState for T {
  fn clone_box(&self) -> Box<dyn AnyState> {
    Box::new(self.clone())
  }

  fn same(&self, other: &dyn AnyState) -> bool {
    other.as_any().downcast_ref::<T>() == Some(self)
  }

  fn as_any(&self) -> &dyn Any {
    self
  }

  fn as_any_mut(&mut self) -> &mut dyn Any {
    self
  }
}

trait DynHighlighter: Send + Sync {
  fn start(&self) -> Box<dyn AnyState>;
  fn line(
    &self,
    line: &str,
    state: &mut dyn AnyState,
    out: &mut Vec<StyledRange>,
  );
}

impl<H: LineHighlighter> DynHighlighter for H {
  fn start(&self) -> Box<dyn AnyState> {
    Box::new(LineHighlighter::start(self))
  }

  fn line(
    &self,
    line: &str,
    state: &mut dyn AnyState,
    out: &mut Vec<StyledRange>,
  ) {
    let state = state
      .as_any_mut()
      .downcast_mut::<H::State>()
      .expect("state of this highlighter");
    self.highlight_line(line, state, out);
  }
}

/// A shared, optional [`LineHighlighter`], as stored in a
/// `Widget::TextArea`. Two are equal when they wrap the same highlighter
/// object, so make it once and clone it into the widget every frame.
#[derive(Clone, Default)]
pub struct TextHighlighter(Option<Arc<dyn DynHighlighter>>);

impl TextHighlighter {
  /// Wraps a highlighter.
  pub fn new(h: impl LineHighlighter) -> Self {
    Self(Some(Arc::new(h)))
  }

  /// No colouring.
  pub fn none() -> Self {
    Self(None)
  }

  /// Whether a highlighter is set.
  pub fn is_some(&self) -> bool {
    self.0.is_some()
  }

  /// Highlights a whole text at once: one range list per line (lines
  /// split at `\n`). For tests and one-off use; text areas highlight
  /// incrementally with a [`HighlightCache`].
  pub fn highlight_all(&self, text: &str) -> Vec<Vec<StyledRange>> {
    let mut cache = HighlightCache::default();
    cache.update(self, text);
    cache.lines.into_iter().map(|l| l.spans).collect()
  }
}

impl std::fmt::Debug for TextHighlighter {
  fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
    f.write_str(if self.0.is_some() {
      "TextHighlighter(set)"
    } else {
      "TextHighlighter(none)"
    })
  }
}

impl PartialEq for TextHighlighter {
  fn eq(&self, other: &Self) -> bool {
    match (&self.0, &other.0) {
      (Some(a), Some(b)) => Arc::ptr_eq(a, b),
      (None, None) => true,
      _ => false,
    }
  }
}

// ── Incremental highlighting ─────────────────────────────────────────

struct CachedLine {
  text: String,
  /// State at the start of the line.
  start: Box<dyn AnyState>,
  spans: Vec<StyledRange>,
}

/// Highlighting of a text, kept per line, updated incrementally.
#[derive(Default)]
pub struct HighlightCache {
  highlighter: TextHighlighter,
  lines: Vec<CachedLine>,
  /// State after the last line.
  end: Option<Box<dyn AnyState>>,
}

impl std::fmt::Debug for HighlightCache {
  fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
    write!(f, "HighlightCache({} lines)", self.lines.len())
  }
}

impl HighlightCache {
  /// Brings the cache up to date with `text`. Lines before the first
  /// change are kept; lines after the last change are kept once the
  /// state at their start is what it was. Returns how many lines were
  /// highlighted.
  pub fn update(
    &mut self,
    highlighter: &TextHighlighter,
    text: &str,
  ) -> usize {
    let Some(hl) = highlighter.0.clone() else {
      self.lines.clear();
      self.end = None;
      self.highlighter = TextHighlighter::none();
      return 0;
    };
    if self.highlighter != *highlighter {
      self.lines.clear();
      self.end = None;
      self.highlighter = highlighter.clone();
    }
    let new: Vec<&str> = text.split('\n').collect();
    let old_n = self.lines.len();
    let max_common = old_n.min(new.len());
    let mut prefix = 0;
    while prefix < max_common && self.lines[prefix].text == new[prefix] {
      prefix += 1;
    }
    let mut suffix = 0;
    while suffix < max_common - prefix
      && self.lines[old_n - 1 - suffix].text == new[new.len() - 1 - suffix]
    {
      suffix += 1;
    }
    if prefix == old_n && old_n == new.len() && self.end.is_some() {
      return 0;
    }
    let mut old = std::mem::take(&mut self.lines);
    let old_end = self.end.take();
    let mut state: Box<dyn AnyState> = if prefix < old_n {
      old[prefix].start.clone_box()
    } else if let Some(e) = &old_end {
      e.clone_box()
    } else {
      hl.start()
    };
    let mut tail: Vec<CachedLine> = old.split_off(prefix);
    let mut lines = old;
    lines.reserve(new.len().saturating_sub(lines.len()));
    // Old lines that may be reused, aligned with the end of the text.
    let tail_keep = tail.split_off(tail.len() - suffix);
    let mut done = 0;
    let first_reusable = new.len() - suffix;
    let mut reuse_from = None;
    for (i, line) in new.iter().enumerate().skip(prefix) {
      if i >= first_reusable {
        let k = i - first_reusable;
        if tail_keep[k].start.same(&*state) {
          reuse_from = Some(k);
          break;
        }
      }
      let start = state.clone_box();
      let mut spans = Vec::new();
      hl.line(line, &mut *state, &mut spans);
      done += 1;
      lines.push(CachedLine { text: line.to_string(), start, spans });
    }
    match reuse_from {
      Some(k) => {
        lines.extend(tail_keep.into_iter().skip(k));
        self.end = old_end;
      }
      None => self.end = Some(state),
    }
    self.lines = lines;
    done
  }

  /// The ranges of every line, with offsets into the whole text, in
  /// order and without overlaps.
  pub fn flatten(&self) -> Vec<StyledRange> {
    let mut out = Vec::new();
    let mut base = 0;
    for line in &self.lines {
      let len = line.text.len();
      push_flat(&mut out, &line.spans, base, len);
      base += len + 1;
    }
    out
  }

  /// Number of lines held.
  pub fn len(&self) -> usize {
    self.lines.len()
  }

  /// Whether nothing is held.
  pub fn is_empty(&self) -> bool {
    self.lines.is_empty()
  }
}

/// Appends `spans` (of a line `len` bytes long starting at `base`) to
/// `out` as non-overlapping ranges in order; later spans win.
fn push_flat(
  out: &mut Vec<StyledRange>,
  spans: &[StyledRange],
  base: usize,
  len: usize,
) {
  if spans.is_empty() {
    return;
  }
  // Paint spans into per-byte slots, later ones on top. Lines are
  // short, so this is cheaper than interval arithmetic and always
  // right.
  let mut slots: Vec<Option<usize>> = vec![None; len];
  for (i, s) in spans.iter().enumerate() {
    let end = s.end.min(len);
    for slot in slots.iter_mut().take(end).skip(s.start.min(end)) {
      *slot = Some(i);
    }
  }
  let mut i = 0;
  while i < len {
    let Some(si) = slots[i] else {
      i += 1;
      continue;
    };
    let mut j = i + 1;
    while j < len && slots[j] == Some(si) {
      j += 1;
    }
    let style = spans[si].style;
    match out.last_mut() {
      Some(last) if last.end == base + i && last.style == style => {
        last.end = base + j;
      }
      _ => out.push(StyledRange { start: base + i, end: base + j, style }),
    }
    i = j;
  }
}

// ── Markdown ─────────────────────────────────────────────────────────

/// Colours of [`MarkdownHighlighter`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MarkdownSyntaxColors {
  /// Headings (drawn bold).
  pub heading: Color,
  /// Markup characters: `#`, `*`, `_`, backticks, `>`, fences, rules.
  pub marker: Color,
  /// *Emphasized* text.
  pub emphasis: Color,
  /// **Strong** text (drawn bold).
  pub strong: Color,
  /// `Inline code`.
  pub code: Color,
  /// Lines in a code fence the fence highlighter does not colour.
  pub code_block: Color,
  /// The language after an opening fence.
  pub fence_info: Color,
  /// Link text.
  pub link: Color,
  /// Link targets and autolinks.
  pub url: Color,
  /// List bullets, numbers and task boxes.
  pub list: Color,
  /// Text in block quotes.
  pub quote: Color,
  /// HTML comments, dimmed.
  pub comment: Color,
  /// HTML tags such as `<kbd>`.
  pub html: Color,
}

impl MarkdownSyntaxColors {
  /// The psychotropic palette, matching chook's terminal theme.
  pub fn psychotropic() -> Self {
    let p = PsychotropicPalette::new();
    Self {
      heading: p.sky,
      marker: p.grey50,
      emphasis: p.lavender,
      strong: p.sand,
      code: p.khaki,
      code_block: p.grey70,
      fence_info: p.orchid,
      link: p.lightblue,
      url: p.grey62,
      list: p.turquoise,
      quote: p.grey70,
      comment: p.grey50,
      html: p.coral,
    }
  }

  /// Colours from a theme's semantic colors.
  pub fn from_theme(theme: &Theme) -> Self {
    let c = &theme.colors;
    Self {
      heading: c.info,
      marker: c.text_disabled,
      emphasis: c.secondary,
      strong: c.text,
      code: c.primary,
      code_block: c.text_secondary,
      fence_info: c.accent,
      link: c.info,
      url: c.text_secondary,
      list: c.success,
      quote: c.text_secondary,
      comment: c.text_disabled,
      html: c.accent,
    }
  }
}

impl Default for MarkdownSyntaxColors {
  fn default() -> Self {
    Self::psychotropic()
  }
}

/// Colours the lines of a code fence in its language.
pub trait FenceHighlighter: Send + Sync + 'static {
  type State: Clone + PartialEq + Send + 'static;

  /// The state for a fence in `lang` (the first word after the
  /// backticks), or `None` to leave the fence plain.
  fn start(&self, lang: &str) -> Option<Self::State>;

  /// Colours one line of the fence, as [`LineHighlighter`] does.
  fn highlight_line(
    &self,
    line: &str,
    state: &mut Self::State,
    out: &mut Vec<StyledRange>,
  );
}

/// A [`FenceHighlighter`] that knows no language.
#[derive(Debug, Clone, Copy, Default)]
pub struct NoFences;

impl FenceHighlighter for NoFences {
  type State = ();

  fn start(&self, _lang: &str) -> Option<()> {
    None
  }

  fn highlight_line(&self, _: &str, _: &mut (), _: &mut Vec<StyledRange>) {}
}

/// Colours Markdown source (CommonMark plus tables, strikethrough and
/// task lists) for editing: block structure per line, inline markup
/// within the line. It is a highlighter, not a parser: it looks at one
/// line at a time, so emphasis that spans lines is not coloured.
#[derive(Debug, Clone, Default)]
pub struct MarkdownHighlighter<F = NoFences> {
  pub colors: MarkdownSyntaxColors,
  pub fences: F,
}

impl MarkdownHighlighter<NoFences> {
  /// A Markdown highlighter with `colors` that shows code fences in the
  /// plain code color.
  pub fn new(colors: MarkdownSyntaxColors) -> Self {
    Self { colors, fences: NoFences }
  }
}

impl<F> MarkdownHighlighter<F> {
  /// The same highlighter, with `fences` colouring code fences.
  pub fn with_fences<G: FenceHighlighter>(
    self,
    fences: G,
  ) -> MarkdownHighlighter<G> {
    MarkdownHighlighter { colors: self.colors, fences }
  }
}

/// Where [`MarkdownHighlighter`] is between lines.
#[derive(Debug, Clone, PartialEq)]
pub struct MarkdownState<S> {
  /// Inside an HTML comment (`<!--` without its `-->` yet).
  comment: bool,
  fence: Option<Fence<S>>,
}

#[derive(Debug, Clone, PartialEq)]
struct Fence<S> {
  ch: u8,
  len: usize,
  code: Option<S>,
}

impl<F: FenceHighlighter> LineHighlighter for MarkdownHighlighter<F> {
  type State = MarkdownState<F::State>;

  fn start(&self) -> Self::State {
    MarkdownState { comment: false, fence: None }
  }

  fn highlight_line(
    &self,
    line: &str,
    state: &mut Self::State,
    out: &mut Vec<StyledRange>,
  ) {
    let c = &self.colors;
    let span = |out: &mut Vec<StyledRange>, s: usize, e: usize, st| {
      if e > s {
        out.push(StyledRange { start: s, end: e, style: st });
      }
    };
    let marker = SpanStyle::color(c.marker);
    // Inside a code fence: the closing fence, or code.
    if let Some(fence) = &mut state.fence {
      if let Some((indent, ch, n, rest)) = fence_marker(line) {
        if ch == fence.ch && n >= fence.len && rest.trim().is_empty() {
          span(out, indent, line.len(), marker);
          state.fence = None;
          return;
        }
      }
      match &mut fence.code {
        Some(code) => {
          let at = out.len();
          self.fences.highlight_line(line, code, out);
          // Under the language's colours, the plain code color.
          out.insert(
            at,
            StyledRange {
              start: 0,
              end: line.len(),
              style: SpanStyle::color(c.code_block),
            },
          );
        }
        None => span(out, 0, line.len(), SpanStyle::color(c.code_block)),
      }
      return;
    }
    let mut from = 0;
    // The rest of an HTML comment.
    if state.comment {
      match line.find("-->") {
        Some(i) => {
          span(out, 0, i + 3, SpanStyle::color(c.comment));
          state.comment = false;
          from = i + 3;
          if line[from..].trim().is_empty() {
            return;
          }
        }
        None => {
          span(out, 0, line.len(), SpanStyle::color(c.comment));
          return;
        }
      }
    }
    if from == 0 {
      // An opening fence.
      if let Some((indent, ch, n, rest)) = fence_marker(line) {
        if ch == b'~' || !rest.contains('`') {
          let info = rest.trim();
          let lang = info.split_whitespace().next().unwrap_or("");
          let info_at = line.len() - rest.trim_start().len();
          span(out, indent, info_at, marker);
          span(out, info_at, line.len(), SpanStyle::color(c.fence_info));
          let code =
            if lang.is_empty() { None } else { self.fences.start(lang) };
          state.fence = Some(Fence { ch, len: n, code });
          return;
        }
      }
    }
    let (block_end, base) = self.block(&line[from..], from, out);
    self.inline(line, from.max(block_end), base, state, out);
  }
}

/// `(indent, char, count, rest)` when `line` starts with a fence: up to
/// three spaces, then three or more backticks or tildes.
fn fence_marker(line: &str) -> Option<(usize, u8, usize, &str)> {
  let indent = line.len() - line.trim_start_matches(' ').len();
  if indent > 3 {
    return None;
  }
  let body = &line[indent..];
  let ch = *body.as_bytes().first()?;
  if ch != b'`' && ch != b'~' {
    return None;
  }
  let n = body.bytes().take_while(|&b| b == ch).count();
  (n >= 3).then(|| (indent, ch, n, &body[n..]))
}

/// Byte length of a list marker at the start of `s` (`- `, `* `, `+ `,
/// `1. `, `2) `), including the space after it.
fn list_marker(s: &str) -> Option<usize> {
  let b = s.as_bytes();
  match b.first()? {
    b'-' | b'*' | b'+' => {
      (b.len() == 1 || b[1] == b' ' || b[1] == b'\t').then_some(b.len().min(2))
    }
    b'0'..=b'9' => {
      let digits = b.iter().take_while(|c| c.is_ascii_digit()).count();
      if digits > 9 {
        return None;
      }
      match b.get(digits) {
        Some(b'.') | Some(b')') => {
          let after = b.get(digits + 1);
          (after.is_none() || after == Some(&b' ') || after == Some(&b'\t'))
            .then_some((digits + 2).min(b.len()))
        }
        _ => None,
      }
    }
    _ => None,
  }
}

/// Whether `s` is a thematic break: three or more of the same `-`, `*`
/// or `_`, spaces allowed between them.
fn is_rule(s: &str) -> bool {
  let t = s.trim();
  let Some(ch) = t.bytes().next() else { return false };
  matches!(ch, b'-' | b'*' | b'_')
    && t.bytes().filter(|&b| b != b' ').all(|b| b == ch)
    && t.bytes().filter(|&b| b == ch).count() >= 3
}

impl<F: FenceHighlighter> MarkdownHighlighter<F> {
  /// Colours the block markup at the start of `line` (which starts at
  /// `at` in the full line). Returns where inline text starts and the
  /// base style of that text, if not the plain text color.
  fn block(
    &self,
    line: &str,
    at: usize,
    out: &mut Vec<StyledRange>,
  ) -> (usize, Option<SpanStyle>) {
    let c = &self.colors;
    let marker = SpanStyle::color(c.marker);
    let mut i = line.len() - line.trim_start_matches([' ', '\t']).len();
    let mut base = None;
    // Block quote markers, possibly nested (`> > text`).
    while line[i..].starts_with('>') {
      out.push(StyledRange { start: at + i, end: at + i + 1, style: marker });
      i += 1;
      i += line[i..].len() - line[i..].trim_start_matches(' ').len();
      base = Some(SpanStyle::color(c.quote));
    }
    let rest = &line[i..];
    // A heading: the whole line.
    let hashes = rest.bytes().take_while(|&b| b == b'#').count();
    if (1..=6).contains(&hashes)
      && rest.as_bytes().get(hashes).is_none_or(|&b| b == b' ' || b == b'\t')
    {
      let style = SpanStyle::color(c.heading).bold();
      out.push(StyledRange {
        start: at + i,
        end: at + i + hashes,
        style: SpanStyle::color(c.marker).bold(),
      });
      out.push(StyledRange {
        start: at + i + hashes,
        end: at + line.len(),
        style,
      });
      return (at + i + hashes, Some(style));
    }
    if is_rule(rest) {
      out.push(StyledRange {
        start: at + i,
        end: at + line.len(),
        style: marker,
      });
      return (at + line.len(), base);
    }
    // A setext heading's underline.
    let t = rest.trim_end();
    if !t.is_empty() && t.bytes().all(|b| b == b'=') {
      out.push(StyledRange {
        start: at + i,
        end: at + line.len(),
        style: marker,
      });
      return (at + line.len(), base);
    }
    if let Some(n) = list_marker(rest) {
      let list = SpanStyle::color(c.list);
      out.push(StyledRange { start: at + i, end: at + i + n, style: list });
      i += n;
      // A task box.
      let r = &line[i..];
      if r.starts_with("[ ]") || r.starts_with("[x]") || r.starts_with("[X]") {
        out.push(StyledRange { start: at + i, end: at + i + 3, style: list });
        i += 3;
      }
    }
    if let Some(b) = base {
      out.push(StyledRange { start: at + i, end: at + line.len(), style: b });
    }
    (at + i, base)
  }

  /// Colours inline markup in `line[from..]`. `base` is the style of
  /// the text around it (a heading's, a quote's).
  fn inline(
    &self,
    line: &str,
    from: usize,
    base: Option<SpanStyle>,
    state: &mut MarkdownState<F::State>,
    out: &mut Vec<StyledRange>,
  ) {
    let c = &self.colors;
    let marker = SpanStyle::color(c.marker);
    let bold = base.is_some_and(|b| b.bold);
    let b = line.as_bytes();
    // Emphasis openers waiting for their closer: (delimiter, count, at).
    let mut open: Vec<(u8, usize, usize)> = Vec::new();
    let mut i = from;
    if line[from..].trim_start().starts_with('|') || line.contains(" | ") {
      // Table pipes.
      for (k, ch) in line[from..].bytes().enumerate() {
        if ch == b'|' {
          out.push(StyledRange {
            start: from + k,
            end: from + k + 1,
            style: marker,
          });
        }
      }
    }
    while i < b.len() {
      match b[i] {
        b'\\' if i + 1 < b.len() && b[i + 1].is_ascii_punctuation() => {
          out.push(StyledRange { start: i, end: i + 1, style: marker });
          i += 2;
        }
        b'`' => {
          let n = b[i..].iter().take_while(|&&x| x == b'`').count();
          let ticks = &line[i..i + n];
          // The matching run of exactly as many backticks.
          let mut j = i + n;
          let mut close = None;
          while let Some(k) = line[j..].find(ticks) {
            let s = j + k;
            let m = b[s..].iter().take_while(|&&x| x == b'`').count();
            if m == n {
              close = Some(s);
              break;
            }
            j = s + m;
          }
          match close {
            Some(s) => {
              out.push(StyledRange { start: i, end: i + n, style: marker });
              out.push(StyledRange {
                start: i + n,
                end: s,
                style: SpanStyle::color(c.code),
              });
              out.push(StyledRange { start: s, end: s + n, style: marker });
              i = s + n;
            }
            None => i += n,
          }
        }
        b'<' => {
          if line[i..].starts_with("<!--") {
            match line[i + 4..].find("-->") {
              Some(k) => {
                let end = i + 4 + k + 3;
                out.push(StyledRange {
                  start: i,
                  end,
                  style: SpanStyle::color(c.comment),
                });
                i = end;
              }
              None => {
                out.push(StyledRange {
                  start: i,
                  end: line.len(),
                  style: SpanStyle::color(c.comment),
                });
                state.comment = true;
                return;
              }
            }
          } else if let Some(end) = autolink_or_tag(&line[i..]) {
            let inner = &line[i + 1..i + end - 1];
            let link = inner.contains("://") || inner.contains('@');
            let style = if link {
              SpanStyle::color(c.url).underline()
            } else {
              SpanStyle::color(c.html)
            };
            out.push(StyledRange { start: i, end: i + end, style });
            i += end;
          } else {
            i += 1;
          }
        }
        b'[' => match link_at(line, i) {
          Some((text_end, url_end)) => {
            let style = SpanStyle::color(c.link);
            out.push(StyledRange { start: i, end: i + 1, style: marker });
            out.push(StyledRange { start: i + 1, end: text_end, style });
            out.push(StyledRange {
              start: text_end,
              end: text_end + 2,
              style: marker,
            });
            out.push(StyledRange {
              start: text_end + 2,
              end: url_end,
              style: SpanStyle::color(c.url).underline(),
            });
            out.push(StyledRange {
              start: url_end,
              end: url_end + 1,
              style: marker,
            });
            i = url_end + 1;
          }
          None => i += 1,
        },
        ch @ (b'*' | b'_' | b'~') => {
          let n = b[i..].iter().take_while(|&&x| x == ch).count();
          let before = line[..i].chars().next_back();
          let after = line[i + n..].chars().next();
          let space_after = after.is_none_or(char::is_whitespace);
          let space_before = before.is_none_or(char::is_whitespace);
          let word = |c: Option<char>| c.is_some_and(char::is_alphanumeric);
          // `_` inside a word (snake_case) is not emphasis.
          let intraword = ch == b'_' && word(before) && word(after);
          let can_close = !space_before && !intraword;
          let can_open = !space_after && !intraword;
          let opener = open.iter().rposition(|&(d, m, _)| d == ch && m == n);
          if let (true, Some(k)) = (can_close, opener) {
            let (_, _, at) = open[k];
            open.truncate(k);
            let style = match (ch, n) {
              (b'~', _) => SpanStyle {
                strikethrough: true,
                ..SpanStyle::color(base.map_or(c.marker, |b| b.color))
              },
              (_, 1) => SpanStyle::color(c.emphasis).italic(),
              (_, 2) => SpanStyle::color(c.strong).bold(),
              _ => SpanStyle::color(c.strong).bold().italic(),
            };
            let style = SpanStyle { bold: style.bold || bold, ..style };
            out.push(StyledRange { start: at, end: at + n, style: marker });
            out.push(StyledRange { start: at + n, end: i, style });
            out.push(StyledRange { start: i, end: i + n, style: marker });
          } else if can_open && (ch != b'~' || n == 2) {
            open.push((ch, n, i));
          }
          i += n;
        }
        _ => i += line[i..].chars().next().map_or(1, char::len_utf8),
      }
    }
  }
}

/// Length of an autolink (`<https://…>`) or HTML tag (`<kbd>`,
/// `</kbd>`, `<br/>`) at the start of `s`.
fn autolink_or_tag(s: &str) -> Option<usize> {
  let end = s.find('>')?;
  let inner = &s[1..end];
  let first = inner.chars().next()?;
  if !(first.is_ascii_alphabetic() || first == '/') || inner.contains('<') {
    return None;
  }
  let link = inner.contains("://") || inner.contains('@');
  // A link has no spaces; a tag's name is letters, digits and `-`.
  let name_ok =
    inner.trim_start_matches('/').split([' ', '/']).next().is_some_and(|n| {
      n.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
    });
  let ok = if link { !inner.contains(' ') } else { name_ok };
  ok.then_some(end + 1)
}

/// For an inline link `[text](url)` starting at `i`: the offsets of the
/// `]` and of the `)`.
fn link_at(line: &str, i: usize) -> Option<(usize, usize)> {
  let b = line.as_bytes();
  let mut depth = 0;
  let mut j = i;
  let text_end = loop {
    match b.get(j)? {
      b'[' => depth += 1,
      b']' => {
        depth -= 1;
        if depth == 0 {
          break j;
        }
      }
      _ => {}
    }
    j += 1;
  };
  if b.get(text_end + 1) != Some(&b'(') {
    return None;
  }
  let close = line[text_end + 2..].find(')')? + text_end + 2;
  Some((text_end, close))
}

#[cfg(test)]
mod tests {
  use super::*;

  fn md() -> TextHighlighter {
    TextHighlighter::new(MarkdownHighlighter::new(
      MarkdownSyntaxColors::psychotropic(),
    ))
  }

  /// The color of the byte at `at` of `line` in the highlight of `text`.
  fn color_at(text: &str, line: usize, at: usize) -> Option<Color> {
    let lines = md().highlight_all(text);
    let mut flat = Vec::new();
    push_flat(&mut flat, &lines[line], 0, text.split('\n').nth(line)?.len());
    flat.iter().find(|r| r.start <= at && at < r.end).map(|r| r.style.color)
  }

  #[test]
  fn headings_emphasis_code_and_links_get_their_colors() {
    let c = MarkdownSyntaxColors::psychotropic();
    let text = "# Title\nsome *em* and **strong** and `code`\n\
                [link](https://example.org) here\n- item\n> quoted";
    assert_eq!(color_at(text, 0, 3), Some(c.heading));
    assert_eq!(color_at(text, 0, 0), Some(c.marker));
    let l1 = "some *em* and **strong** and `code`";
    assert_eq!(color_at(text, 1, l1.find("em*").unwrap()), Some(c.emphasis));
    assert_eq!(color_at(text, 1, l1.find("strong").unwrap()), Some(c.strong));
    assert_eq!(color_at(text, 1, l1.find("code").unwrap()), Some(c.code));
    assert_eq!(color_at(text, 1, 0), None);
    assert_eq!(color_at(text, 2, 1), Some(c.link));
    assert_eq!(color_at(text, 2, 10), Some(c.url));
    assert_eq!(color_at(text, 3, 0), Some(c.list));
    assert_eq!(color_at(text, 4, 0), Some(c.marker));
    assert_eq!(color_at(text, 4, 3), Some(c.quote));
  }

  #[test]
  fn snake_case_is_not_emphasis() {
    assert_eq!(color_at("a snake_case_name here", 0, 8), None);
  }

  #[test]
  fn comments_and_fences_carry_over_lines() {
    let c = MarkdownSyntaxColors::psychotropic();
    let text =
      "<!-- a\nstill comment\n-->after\n```rust\nlet x = 1;\n```\nplain";
    assert_eq!(color_at(text, 0, 0), Some(c.comment));
    assert_eq!(color_at(text, 1, 3), Some(c.comment));
    assert_eq!(color_at(text, 2, 1), Some(c.comment));
    assert_eq!(color_at(text, 2, 4), None);
    assert_eq!(color_at(text, 3, 0), Some(c.marker));
    assert_eq!(color_at(text, 3, 4), Some(c.fence_info));
    assert_eq!(color_at(text, 4, 0), Some(c.code_block));
    assert_eq!(color_at(text, 5, 0), Some(c.marker));
    assert_eq!(color_at(text, 6, 0), None);
  }

  /// A fence highlighter that colours digits, to see it is called with
  /// the fence's language and only inside the fence.
  struct Digits;
  impl FenceHighlighter for Digits {
    type State = usize;
    fn start(&self, lang: &str) -> Option<usize> {
      (lang == "num").then_some(0)
    }
    fn highlight_line(
      &self,
      line: &str,
      state: &mut usize,
      out: &mut Vec<StyledRange>,
    ) {
      *state += 1;
      for (i, ch) in line.char_indices() {
        if ch.is_ascii_digit() {
          out.push(StyledRange {
            start: i,
            end: i + 1,
            style: SpanStyle::color((1.0, 0.0, 0.0, 1.0)),
          });
        }
      }
    }
  }

  #[test]
  fn fences_go_to_the_fence_highlighter_for_their_language() {
    let hl = TextHighlighter::new(
      MarkdownHighlighter::new(MarkdownSyntaxColors::psychotropic())
        .with_fences(Digits),
    );
    let lines = hl.highlight_all("```num\na1\n```\n```txt\na1\n```\n1");
    let red = |l: &Vec<StyledRange>| {
      l.iter().any(|r| r.style.color == (1.0, 0.0, 0.0, 1.0))
    };
    assert!(red(&lines[1]));
    assert!(!red(&lines[4]));
    assert!(!red(&lines[6]));
  }

  /// Counts the lines it is asked to colour; the state is the number of
  /// `{` minus `}` so far.
  struct Braces;
  impl LineHighlighter for Braces {
    type State = i32;
    fn start(&self) -> i32 {
      0
    }
    fn highlight_line(
      &self,
      line: &str,
      state: &mut i32,
      out: &mut Vec<StyledRange>,
    ) {
      *state += line.matches('{').count() as i32;
      *state -= line.matches('}').count() as i32;
      let g = (*state as f32) / 10.0;
      out.push(StyledRange {
        start: 0,
        end: line.len(),
        style: SpanStyle::color((g, g, g, 1.0)),
      });
    }
  }

  #[test]
  fn edits_highlight_again_only_what_changed() {
    let hl = TextHighlighter::new(Braces);
    let mut text: String =
      (0..1000).map(|i| format!("line {i}\n")).collect::<String>();
    let mut cache = HighlightCache::default();
    assert_eq!(cache.update(&hl, &text), 1001);
    assert_eq!(cache.update(&hl, &text), 0);
    // Typing in one line: that line only.
    text.insert(text.find("line 500").unwrap(), 'x');
    assert_eq!(cache.update(&hl, &text), 1);
    // A new line in the middle: that line only.
    text.insert_str(text.find("line 300").unwrap(), "new\n");
    assert_eq!(cache.update(&hl, &text), 1);
    assert_eq!(cache.len(), 1002);
    // Deleting a line.
    let at = text.find("new\n").unwrap();
    text.replace_range(at..at + 4, "");
    assert!(cache.update(&hl, &text) <= 1);
    // Opening and closing a brace on one line: the state after it is
    // as before, so only that line.
    text.insert_str(text.find("line 900").unwrap(), "{}");
    assert_eq!(cache.update(&hl, &text), 1);
    // A `{` changes the state of every following line.
    text.insert(text.find("line 900").unwrap(), '{');
    assert_eq!(cache.update(&hl, &text), 101);
    // Closing it on the next line: every line after changes back.
    text.insert(text.find("line 901").unwrap(), '}');
    assert_eq!(cache.update(&hl, &text), 100);
    assert_eq!(cache.flatten(), {
      let mut fresh = HighlightCache::default();
      fresh.update(&hl, &text);
      fresh.flatten()
    });
  }

  #[test]
  fn overlapping_ranges_flatten_with_the_later_on_top() {
    let a = SpanStyle::color((1.0, 0.0, 0.0, 1.0));
    let b = SpanStyle::color((0.0, 1.0, 0.0, 1.0));
    let spans = [
      StyledRange { start: 0, end: 10, style: a },
      StyledRange { start: 3, end: 5, style: b },
    ];
    let mut out = Vec::new();
    push_flat(&mut out, &spans, 100, 8);
    let got: Vec<_> = out.iter().map(|r| (r.start, r.end)).collect();
    assert_eq!(got, vec![(100, 103), (103, 105), (105, 108)]);
    assert_eq!(out[1].style, b);
  }
}
