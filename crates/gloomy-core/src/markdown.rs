//! Markdown to rich text, and the `Markdown` widget.
//!
//! [`parse`] turns Markdown (CommonMark plus tables, strikethrough and task
//! lists) into a tree of [`Block`]s whose text is Gloomy rich text: runs of
//! [`TextSpan`]s with fully resolved [`TextStyle`]s. [`MarkdownStyle`] sets
//! the look and can be derived from a [`Theme`].
//!
//! Fenced code blocks can be syntax highlighted by a [`CodeHighlighter`]:
//! it receives the language and code and returns pre-highlighted spans,
//! one `Vec<TextSpan>` per line. This is the hook for syntect or
//! tree-sitter output.
//!
//! [`MarkdownDocument`] caches parsed blocks and their layout. When new
//! source text only appends to the old (a streamed reply), it re-parses
//! from the start of the last block and lays out only blocks that changed,
//! so streaming costs about the size of the last paragraph per update.

use crate::fonts::{self, FontFace};
use crate::paint::{self, RunPaint};
use crate::rich_text::{RichText, TextSpan, TextStyle};
use crate::text_layout::{layout_runs, ParagraphStyle, Run, TextLayout};
use crate::theme::Theme;
use crate::ui::RenderContext;
use crate::widget::Color;
use glam::Vec2;
use pulldown_cmark::{
  Alignment, CodeBlockKind, Event, HeadingLevel, Options, Parser, Tag, TagEnd,
};
use serde::{Deserialize, Serialize};
use std::cell::RefCell;
use std::ops::Range;
use std::sync::Arc;

/// Look of rendered Markdown. All sizes are logical pixels.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MarkdownStyle {
  /// Body font size.
  pub font_size: f32,
  /// Body line height, as a multiple of the font size.
  pub line_height: f32,
  /// Body text color.
  pub text: Color,
  /// Muted text (block quotes, list markers, code block labels).
  pub muted: Color,
  /// Heading color.
  pub heading: Color,
  /// Heading sizes for levels 1 to 6, as multiples of `font_size`.
  pub heading_scale: [f32; 6],
  /// Color of **strong** text, if different from the surrounding text.
  pub strong: Option<Color>,
  /// Color of *emphasized* text, if different from the surrounding text.
  pub emphasis: Option<Color>,
  /// Link color.
  pub link: Color,
  /// Inline code text color.
  pub code: Color,
  /// Inline code background.
  pub code_background: Color,
  /// Code size as a multiple of the surrounding size.
  pub code_scale: f32,
  /// Fenced code block background.
  pub code_block_background: Color,
  /// Fenced code block border (transparent for none).
  pub code_block_border: Color,
  /// Text color of un-highlighted code blocks.
  pub code_block_text: Color,
  /// Padding inside code blocks.
  pub code_block_padding: f32,
  /// Show the language name in the corner of code blocks.
  pub show_code_language: bool,
  /// Block quote bar color.
  pub quote_bar: Color,
  /// Block quote text color.
  pub quote_text: Color,
  /// Horizontal rule color.
  pub rule: Color,
  /// List bullet and number color.
  pub bullet: Color,
  /// Checked task box color.
  pub task_done: Color,
  /// Table grid line color.
  pub table_border: Color,
  /// Table header row background.
  pub table_header_background: Color,
  /// Space between blocks.
  pub block_spacing: f32,
  /// Indent of list item content.
  pub list_indent: f32,
  /// Indent of block quote content.
  pub quote_indent: f32,
  /// Corner radius of code blocks.
  pub radius: f32,
  /// Background of selected text.
  pub selection: Color,
}

impl Default for MarkdownStyle {
  fn default() -> Self {
    Self::from_theme(&Theme::dark())
  }
}

impl MarkdownStyle {
  /// Derives a Markdown style from a theme's semantic colors.
  pub fn from_theme(theme: &Theme) -> Self {
    let c = &theme.colors;
    Self {
      font_size: 14.0,
      line_height: 1.5,
      text: c.text,
      muted: c.text_secondary,
      heading: c.text,
      heading_scale: [1.6, 1.35, 1.17, 1.05, 1.0, 0.95],
      strong: None,
      emphasis: None,
      link: c.info,
      code: c.primary,
      code_background: c.hover,
      code_scale: 0.92,
      code_block_background: c.surface,
      code_block_border: c.divider,
      code_block_text: c.text,
      code_block_padding: 12.0,
      show_code_language: true,
      quote_bar: c.border,
      quote_text: c.text_secondary,
      rule: c.divider,
      bullet: c.text_secondary,
      task_done: c.success,
      table_border: c.border,
      table_header_background: c.surface,
      block_spacing: 10.0,
      list_indent: 22.0,
      quote_indent: 16.0,
      radius: 6.0,
      selection: crate::theme::mix(c.active, c.primary, 0.22),
    }
  }

  /// The body text style.
  pub fn body(&self) -> TextStyle {
    TextStyle {
      color: self.text,
      font_size: Some(self.font_size),
      ..Default::default()
    }
  }
}

/// Supplies syntax-highlighted spans for fenced code blocks.
pub trait CodeHighlighter: Send + Sync {
  /// Highlights `code` written in `lang` (the first word of the fence's
  /// info string, if any). Returns one span list per line, or `None` to
  /// fall back to plain code. Spans may leave `font_size` unset and need
  /// not set `monospace`; both are filled in.
  fn highlight(
    &self,
    lang: Option<&str>,
    code: &str,
  ) -> Option<Vec<Vec<TextSpan>>>;
}

/// A shared, optional [`CodeHighlighter`], as stored in a widget.
#[derive(Clone, Default)]
pub struct Highlighter(pub Option<Arc<dyn CodeHighlighter>>);

impl Highlighter {
  /// Wraps a highlighter.
  pub fn new(h: impl CodeHighlighter + 'static) -> Self {
    Self(Some(Arc::new(h)))
  }
}

impl std::fmt::Debug for Highlighter {
  fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
    f.write_str(if self.0.is_some() {
      "Highlighter(set)"
    } else {
      "Highlighter(none)"
    })
  }
}

impl PartialEq for Highlighter {
  fn eq(&self, other: &Self) -> bool {
    match (&self.0, &other.0) {
      (Some(a), Some(b)) => Arc::ptr_eq(a, b),
      (None, None) => true,
      _ => false,
    }
  }
}

/// Horizontal alignment of a table column.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CellAlign {
  Left,
  Center,
  Right,
}

/// One list item.
#[derive(Debug, Clone, PartialEq)]
pub struct ListItem {
  /// `Some` for task list items: whether the box is ticked.
  pub checked: Option<bool>,
  /// The item's content.
  pub blocks: Vec<Block>,
}

/// A block of Markdown content.
#[derive(Debug, Clone, PartialEq)]
pub enum Block {
  /// A paragraph of rich text.
  Paragraph(Vec<TextSpan>),
  /// A heading, level 1 to 6.
  Heading { level: u8, spans: Vec<TextSpan> },
  /// A fenced or indented code block. `lines` holds one span list per
  /// line, highlighted if a highlighter handled the language.
  CodeBlock { lang: Option<String>, code: String, lines: Vec<Vec<TextSpan>> },
  /// A block quote.
  Quote(Vec<Block>),
  /// A list; `start` is the first number of an ordered list. A tight
  /// list (no blank lines between items) is drawn with less spacing.
  List { start: Option<u64>, tight: bool, items: Vec<ListItem> },
  /// A table: column alignments, header cells and body rows.
  Table {
    aligns: Vec<CellAlign>,
    header: Vec<Vec<TextSpan>>,
    rows: Vec<Vec<Vec<TextSpan>>>,
  },
  /// A horizontal rule.
  Rule,
}

impl Block {
  /// The block's text without formatting, as it would be copied.
  pub fn plain_text(&self) -> String {
    let spans =
      |s: &[TextSpan]| s.iter().map(|t| t.text.as_str()).collect::<String>();
    match self {
      Block::Paragraph(s) | Block::Heading { spans: s, .. } => spans(s),
      Block::CodeBlock { code, .. } => code.clone(),
      Block::Quote(b) => {
        b.iter().map(Block::plain_text).collect::<Vec<_>>().join("\n\n")
      }
      Block::List { items, .. } => items
        .iter()
        .map(|i| {
          i.blocks.iter().map(Block::plain_text).collect::<Vec<_>>().join("\n")
        })
        .collect::<Vec<_>>()
        .join("\n"),
      Block::Table { header, rows, .. } => std::iter::once(header)
        .chain(rows.iter())
        .map(|r| r.iter().map(|c| spans(c)).collect::<Vec<_>>().join("\t"))
        .collect::<Vec<_>>()
        .join("\n"),
      Block::Rule => String::new(),
    }
  }
}

// ── Parsing ──────────────────────────────────────────────────────────

fn options() -> Options {
  Options::ENABLE_TABLES
    | Options::ENABLE_STRIKETHROUGH
    | Options::ENABLE_TASKLISTS
}

enum Frame {
  Root(Vec<(Block, Range<usize>)>),
  Quote(Vec<Block>),
  List { start: Option<u64>, tight: bool, items: Vec<ListItem> },
  Item { checked: Option<bool>, blocks: Vec<Block> },
}

#[derive(Default)]
struct TableBuild {
  aligns: Vec<CellAlign>,
  header: Vec<Vec<TextSpan>>,
  rows: Vec<Vec<Vec<TextSpan>>>,
  row: Vec<Vec<TextSpan>>,
  in_head: bool,
}

struct Builder<'s> {
  style: &'s MarkdownStyle,
  highlighter: Option<&'s dyn CodeHighlighter>,
  frames: Vec<Frame>,
  /// Open inline container: paragraph, heading or table cell.
  inline: Option<Vec<TextSpan>>,
  heading: Option<u8>,
  styles: Vec<TextStyle>,
  code: Option<(Option<String>, String)>,
  table: Option<TableBuild>,
  top_range: Range<usize>,
  offset: usize,
}

impl<'s> Builder<'s> {
  fn new(
    style: &'s MarkdownStyle,
    hl: Option<&'s dyn CodeHighlighter>,
    offset: usize,
  ) -> Self {
    Self {
      style,
      highlighter: hl,
      frames: vec![Frame::Root(Vec::new())],
      inline: None,
      heading: None,
      styles: vec![style.body()],
      code: None,
      table: None,
      top_range: 0..0,
      offset,
    }
  }

  fn cur_style(&self) -> TextStyle {
    self.styles.last().cloned().unwrap_or_default()
  }

  fn push_style(&mut self, f: impl FnOnce(&mut TextStyle, &MarkdownStyle)) {
    let mut s = self.cur_style();
    f(&mut s, self.style);
    self.styles.push(s);
  }

  fn pop_style(&mut self) {
    if self.styles.len() > 1 {
      self.styles.pop();
    }
  }

  fn push_block(&mut self, b: Block) {
    let range = self.top_range.clone();
    match self.frames.last_mut() {
      Some(Frame::Root(v)) => v.push((b, range)),
      Some(Frame::Quote(v)) => v.push(b),
      Some(Frame::Item { blocks, .. }) => blocks.push(b),
      Some(Frame::List { items, .. }) => {
        // Content directly in a list (should not happen): wrap it.
        items.push(ListItem { checked: None, blocks: vec![b] });
      }
      None => {}
    }
  }

  fn text(&mut self, t: &str) {
    if let Some((_, code)) = self.code.as_mut() {
      code.push_str(t);
      return;
    }
    if self.inline.is_none() {
      // Tight list items have text without a paragraph.
      self.inline = Some(Vec::new());
    }
    let style = self.cur_style();
    let spans = self.inline.as_mut().unwrap();
    if let Some(last) = spans.last_mut() {
      if last.style == style {
        last.text.push_str(t);
        return;
      }
    }
    spans.push(TextSpan { text: t.to_string(), style });
  }

  fn close_inline(&mut self) {
    if let Some(spans) = self.inline.take() {
      if spans.iter().any(|s| !s.text.trim().is_empty()) {
        let spans = trim_spans(spans);
        self.push_block(Block::Paragraph(spans));
      }
    }
  }

  fn event(&mut self, ev: Event, range: Range<usize>) {
    match ev {
      Event::Start(tag) => self.start(tag, range),
      Event::End(tag) => self.end(tag),
      Event::Text(t) => self.text(&t),
      Event::Code(t) => {
        self.push_style(|s, m| {
          s.monospace = true;
          s.color = m.code;
          s.background = Some(m.code_background);
          s.font_size = s.font_size.map(|f| f * m.code_scale);
        });
        self.text(&t);
        self.pop_style();
      }
      Event::SoftBreak => self.text(" "),
      Event::HardBreak => self.text("\n"),
      Event::Html(t) | Event::InlineHtml(t) => {
        let t = t.trim_end_matches('\n');
        if t.eq_ignore_ascii_case("<br>") || t.eq_ignore_ascii_case("<br/>") {
          self.text("\n");
        } else if t.eq_ignore_ascii_case("<kbd>") {
          // A keycap until </kbd>.
          self.push_style(|s, _| s.kbd = true);
        } else if t.eq_ignore_ascii_case("</kbd>") {
          if self.cur_style().kbd {
            self.pop_style();
          }
        } else if !t.is_empty() {
          self.text(t);
        }
      }
      Event::Rule => {
        self.close_inline();
        self.push_block(Block::Rule);
      }
      Event::TaskListMarker(done) => {
        if let Some(Frame::Item { checked, .. }) = self.frames.last_mut() {
          *checked = Some(done);
        }
      }
      Event::FootnoteReference(t) => self.text(&format!("[{t}]")),
      _ => {}
    }
  }

  fn start(&mut self, tag: Tag, range: Range<usize>) {
    if self.frames.len() == 1
      && self.inline.is_none()
      && self.code.is_none()
      && self.table.is_none()
    {
      self.top_range = (range.start + self.offset)..(range.end + self.offset);
    }
    match tag {
      Tag::Paragraph => {
        self.close_inline();
        self.inline = Some(Vec::new());
        // Paragraph tags inside items only appear in loose lists.
        let n = self.frames.len();
        if n >= 2 {
          let (outer, inner) = self.frames.split_at_mut(n - 1);
          if let (Some(Frame::List { tight, .. }), Some(Frame::Item { .. })) =
            (outer.last_mut(), inner.first())
          {
            *tight = false;
          }
        }
      }
      Tag::Heading { level, .. } => {
        self.close_inline();
        let lvl = match level {
          HeadingLevel::H1 => 1,
          HeadingLevel::H2 => 2,
          HeadingLevel::H3 => 3,
          HeadingLevel::H4 => 4,
          HeadingLevel::H5 => 5,
          HeadingLevel::H6 => 6,
        };
        self.heading = Some(lvl);
        self.inline = Some(Vec::new());
        self.push_style(|s, m| {
          s.bold = true;
          s.color = m.heading;
          s.font_size = Some(m.font_size * m.heading_scale[lvl as usize - 1]);
        });
      }
      Tag::BlockQuote(_) => {
        self.close_inline();
        self.frames.push(Frame::Quote(Vec::new()));
        self.push_style(|s, m| s.color = m.quote_text);
      }
      Tag::CodeBlock(kind) => {
        self.close_inline();
        let lang = match kind {
          CodeBlockKind::Fenced(info) => {
            info.split_whitespace().next().map(|s| s.to_string())
          }
          CodeBlockKind::Indented => None,
        };
        self.code = Some((lang, String::new()));
      }
      Tag::List(start) => {
        self.close_inline();
        self.frames.push(Frame::List {
          start,
          tight: true,
          items: Vec::new(),
        });
      }
      Tag::Item => {
        self.close_inline();
        self.frames.push(Frame::Item { checked: None, blocks: Vec::new() });
      }
      Tag::Emphasis => self.push_style(|s, m| {
        s.italic = true;
        if let Some(c) = m.emphasis {
          s.color = c;
        }
      }),
      Tag::Strong => self.push_style(|s, m| {
        s.bold = true;
        if let Some(c) = m.strong {
          s.color = c;
        }
      }),
      Tag::Strikethrough => self.push_style(|s, _| s.strikethrough = true),
      Tag::Link { dest_url, .. } => {
        let url = dest_url.to_string();
        self.push_style(move |s, m| {
          s.color = m.link;
          s.underline = true;
          s.link = Some(url);
        })
      }
      Tag::Image { dest_url, .. } => {
        let url = dest_url.to_string();
        self.push_style(move |s, m| {
          s.color = m.link;
          s.italic = true;
          s.link = Some(url);
        })
      }
      Tag::Table(aligns) => {
        self.close_inline();
        self.table = Some(TableBuild {
          aligns: aligns
            .iter()
            .map(|a| match a {
              Alignment::Center => CellAlign::Center,
              Alignment::Right => CellAlign::Right,
              _ => CellAlign::Left,
            })
            .collect(),
          ..Default::default()
        });
      }
      Tag::TableHead => {
        if let Some(t) = self.table.as_mut() {
          t.in_head = true;
          t.row.clear();
        }
        self.push_style(|s, _| s.bold = true);
      }
      Tag::TableRow => {
        if let Some(t) = self.table.as_mut() {
          t.row.clear();
        }
      }
      Tag::TableCell => self.inline = Some(Vec::new()),
      _ => {}
    }
  }

  fn end(&mut self, tag: TagEnd) {
    match tag {
      TagEnd::Paragraph => self.close_inline(),
      TagEnd::Heading(_) => {
        let spans = trim_spans(self.inline.take().unwrap_or_default());
        let level = self.heading.take().unwrap_or(1);
        self.pop_style();
        self.push_block(Block::Heading { level, spans });
      }
      TagEnd::BlockQuote(_) => {
        self.close_inline();
        self.pop_style();
        if let Some(Frame::Quote(blocks)) = self.frames.pop() {
          self.push_block(Block::Quote(blocks));
        }
      }
      TagEnd::CodeBlock => {
        if let Some((lang, mut code)) = self.code.take() {
          if code.ends_with('\n') {
            code.pop();
          }
          let code = code.replace('\t', "    ");
          let lines = self.code_lines(lang.as_deref(), &code);
          self.push_block(Block::CodeBlock { lang, code, lines });
        }
      }
      TagEnd::List(_) => {
        self.close_inline();
        if let Some(Frame::List { start, tight, items }) = self.frames.pop() {
          self.push_block(Block::List { start, tight, items });
        }
      }
      TagEnd::Item => {
        self.close_inline();
        if let Some(Frame::Item { checked, blocks }) = self.frames.pop() {
          if let Some(Frame::List { items, .. }) = self.frames.last_mut() {
            items.push(ListItem { checked, blocks });
          }
        }
      }
      TagEnd::Emphasis
      | TagEnd::Strong
      | TagEnd::Strikethrough
      | TagEnd::Link
      | TagEnd::Image => self.pop_style(),
      TagEnd::TableCell => {
        let cell = trim_spans(self.inline.take().unwrap_or_default());
        if let Some(t) = self.table.as_mut() {
          t.row.push(cell);
        }
      }
      TagEnd::TableHead => {
        self.pop_style();
        if let Some(t) = self.table.as_mut() {
          t.header = std::mem::take(&mut t.row);
          t.in_head = false;
        }
      }
      TagEnd::TableRow => {
        if let Some(t) = self.table.as_mut() {
          let row = std::mem::take(&mut t.row);
          t.rows.push(row);
        }
      }
      TagEnd::Table => {
        if let Some(t) = self.table.take() {
          self.push_block(Block::Table {
            aligns: t.aligns,
            header: t.header,
            rows: t.rows,
          });
        }
      }
      _ => {}
    }
  }

  fn code_lines(&self, lang: Option<&str>, code: &str) -> Vec<Vec<TextSpan>> {
    let size = self.style.font_size * self.style.code_scale;
    let fix = |mut s: TextSpan| {
      s.style.monospace = true;
      if s.style.font_size.is_none() {
        s.style.font_size = Some(size);
      }
      s.text = s.text.replace('\t', "    ");
      s
    };
    if let Some(hl) = self.highlighter {
      if let Some(lines) = hl.highlight(lang, code) {
        return lines
          .into_iter()
          .map(|l| l.into_iter().map(fix).collect())
          .collect();
      }
    }
    let base = TextStyle {
      color: self.style.code_block_text,
      font_size: Some(size),
      monospace: true,
      ..Default::default()
    };
    code
      .split('\n')
      .map(|l| vec![TextSpan { text: l.to_string(), style: base.clone() }])
      .collect()
  }

  fn finish(mut self) -> Vec<(Block, Range<usize>)> {
    self.close_inline();
    // Close anything left open by truncated input.
    if let Some((lang, code)) = self.code.take() {
      let lines = self.code_lines(lang.as_deref(), &code);
      self.push_block(Block::CodeBlock { lang, code, lines });
    }
    while self.frames.len() > 1 {
      match self.frames.pop() {
        Some(Frame::Quote(b)) => self.push_block(Block::Quote(b)),
        Some(Frame::List { start, tight, items }) => {
          self.push_block(Block::List { start, tight, items })
        }
        Some(Frame::Item { checked, blocks }) => {
          if let Some(Frame::List { items, .. }) = self.frames.last_mut() {
            items.push(ListItem { checked, blocks });
          }
        }
        _ => {}
      }
    }
    match self.frames.pop() {
      Some(Frame::Root(v)) => v,
      _ => Vec::new(),
    }
  }
}

/// Removes leading and trailing whitespace of a span list.
fn trim_spans(mut spans: Vec<TextSpan>) -> Vec<TextSpan> {
  while let Some(first) = spans.first_mut() {
    let t = first.text.trim_start().to_string();
    if t.is_empty() {
      spans.remove(0);
    } else {
      first.text = t;
      break;
    }
  }
  while let Some(last) = spans.last_mut() {
    let t = last.text.trim_end().to_string();
    if t.is_empty() {
      spans.pop();
    } else {
      last.text = t;
      break;
    }
  }
  spans
}

fn parse_ranges(
  src: &str,
  offset: usize,
  style: &MarkdownStyle,
  hl: Option<&dyn CodeHighlighter>,
) -> Vec<(Block, Range<usize>)> {
  let mut b = Builder::new(style, hl, offset);
  for (ev, range) in Parser::new_ext(src, options()).into_offset_iter() {
    b.event(ev, range);
  }
  b.finish()
}

/// Parses Markdown into blocks.
pub fn parse(src: &str, style: &MarkdownStyle) -> Vec<Block> {
  parse_with(src, style, None)
}

/// Parses Markdown into blocks, highlighting code with `highlighter`.
pub fn parse_with(
  src: &str,
  style: &MarkdownStyle,
  highlighter: Option<&dyn CodeHighlighter>,
) -> Vec<Block> {
  parse_ranges(src, 0, style, highlighter)
    .into_iter()
    .map(|(b, _)| b)
    .collect()
}

/// Converts Markdown to a single [`RichText`], for labels and other
/// places that only show inline text. Blocks are separated by blank
/// lines; list items get a bullet.
pub fn to_rich_text(src: &str, style: &MarkdownStyle) -> RichText {
  fn flatten(
    blocks: &[Block],
    style: &MarkdownStyle,
    out: &mut Vec<TextSpan>,
  ) {
    for (i, b) in blocks.iter().enumerate() {
      if i > 0 {
        out.push(TextSpan { text: "\n\n".into(), style: style.body() });
      }
      match b {
        Block::Paragraph(s) | Block::Heading { spans: s, .. } => {
          out.extend(s.iter().cloned())
        }
        Block::CodeBlock { lines, .. } => {
          for (j, l) in lines.iter().enumerate() {
            if j > 0 {
              out.push(TextSpan { text: "\n".into(), style: style.body() });
            }
            out.extend(l.iter().cloned());
          }
        }
        Block::Quote(inner) => flatten(inner, style, out),
        Block::List { start, items, .. } => {
          for (j, item) in items.iter().enumerate() {
            if j > 0 {
              out.push(TextSpan { text: "\n".into(), style: style.body() });
            }
            let marker = match start {
              Some(n) => format!("{}. ", n + j as u64),
              None => "• ".to_string(),
            };
            out.push(TextSpan { text: marker, style: style.body() });
            flatten(&item.blocks, style, out);
          }
        }
        Block::Table { .. } => {
          out.push(TextSpan { text: b.plain_text(), style: style.body() })
        }
        Block::Rule => {}
      }
    }
  }
  let mut spans = Vec::new();
  flatten(&parse(src, style), style, &mut spans);
  RichText { spans, is_plain: false }
}

// ── Layout ───────────────────────────────────────────────────────────

/// A drawable piece of laid-out Markdown, in block-local coordinates.
#[derive(Debug, Clone, PartialEq)]
pub enum DocItem {
  /// Wrapped rich text with its top-left corner at `origin`.
  Text { origin: Vec2, layout: TextLayout, spans: Vec<TextSpan> },
  /// A filled rectangle.
  Rect { pos: Vec2, size: Vec2, color: Color, radius: f32 },
  /// A rectangle outline.
  Frame { pos: Vec2, size: Vec2, color: Color, radius: f32 },
  /// A check mark inside a `size` square at `pos`.
  Check { pos: Vec2, size: f32, color: Color },
  /// A single unwrapped line of text (bullets, numbers, labels).
  Label {
    pos: Vec2,
    baseline: f32,
    text: String,
    face: FontFace,
    size: f32,
    color: Color,
  },
}

/// A laid-out block: drawable items and total height.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct BlockLayout {
  pub items: Vec<DocItem>,
  pub height: f32,
}

fn runs_of(spans: &[TextSpan], default_size: f32) -> Vec<Run<'_>> {
  spans
    .iter()
    .map(|s| {
      let size = s.style.font_size.unwrap_or(default_size);
      if s.style.kbd {
        // A keycap: its text a little smaller, room for the box around.
        let cap = crate::kbd::Keycap::new(&s.text, s.style.face(), size);
        Run::new(&s.text, s.style.face(), cap.text_size).padded(cap.side())
      } else {
        Run::new(&s.text, s.style.face(), size)
      }
    })
    .collect()
}

fn paints_of(spans: &[TextSpan]) -> Vec<RunPaint> {
  spans
    .iter()
    .map(|s| RunPaint {
      color: s.style.color,
      underline: s.style.underline,
      strikethrough: s.style.strikethrough,
      background: s.style.background,
      keycap: s.style.kbd,
    })
    .collect()
}

fn text_item(
  spans: &[TextSpan],
  x: f32,
  y: f32,
  width: f32,
  style: &MarkdownStyle,
  line_height: f32,
) -> (DocItem, f32) {
  let runs = runs_of(spans, style.font_size);
  let p = ParagraphStyle {
    default_size: style.font_size,
    line_height,
    ..Default::default()
  };
  let layout = layout_runs(&runs, width, &p);
  let h = layout.height;
  (DocItem::Text { origin: Vec2::new(x, y), layout, spans: spans.to_vec() }, h)
}

/// Width of `spans` set on one line (no wrapping).
fn unwrapped_width(spans: &[TextSpan], style: &MarkdownStyle) -> f32 {
  let runs = runs_of(spans, style.font_size);
  layout_runs(&runs, 0.0, &ParagraphStyle::default()).width
}

/// How wide `block` is when nothing has to wrap: the longest line of
/// each paragraph, code block or table, plus indents and padding.
/// Rules and heading underlines take no width of their own.
pub fn natural_width(block: &Block, style: &MarkdownStyle) -> f32 {
  natural_width_at(block, 0.0, style)
}

fn natural_width_at(block: &Block, x: f32, style: &MarkdownStyle) -> f32 {
  match block {
    Block::Paragraph(spans) | Block::Heading { spans, .. } => {
      x + unwrapped_width(spans, style)
    }
    Block::CodeBlock { lang, lines, .. } => {
      let pad = style.code_block_padding;
      let longest =
        lines.iter().map(|l| unwrapped_width(l, style)).fold(0.0, f32::max);
      let label = match (style.show_code_language, lang) {
        (true, Some(lang)) => {
          fonts::measure(FontFace::Sans, style.font_size * 0.78, lang) + 20.0
        }
        _ => 0.0,
      };
      x + (longest + pad * 2.0).max(label + pad)
    }
    Block::Quote(blocks) => blocks
      .iter()
      .map(|b| natural_width_at(b, x + style.quote_indent, style))
      .fold(x, f32::max),
    Block::List { start, items, .. } => {
      let indent = match start {
        Some(n) => {
          let last = n + items.len() as u64;
          let digits = last.to_string().len() as f32;
          style.list_indent.max(digits * style.font_size * 0.6 + 12.0)
        }
        None => style.list_indent,
      };
      items
        .iter()
        .flat_map(|item| item.blocks.iter())
        .map(|b| natural_width_at(b, x + indent, style))
        .fold(x + indent, f32::max)
    }
    Block::Table { header, rows, .. } => {
      let cols =
        header.len().max(rows.iter().map(|r| r.len()).max().unwrap_or(0));
      let mut natural = vec![0.0f32; cols];
      for row in std::iter::once(header.as_slice())
        .chain(rows.iter().map(|r| r.as_slice()))
      {
        for (c, cell) in row.iter().enumerate() {
          natural[c] = natural[c].max(unwrapped_width(cell, style) + 20.0);
        }
      }
      x + natural.iter().sum::<f32>()
    }
    Block::Rule => x,
  }
}

/// Lays out `blocks` stacked vertically at `x`, `width` wide, starting at
/// `y`. Returns the y after the last block.
fn layout_blocks(
  blocks: &[Block],
  x: f32,
  y: f32,
  width: f32,
  style: &MarkdownStyle,
  out: &mut Vec<DocItem>,
  tight: bool,
) -> f32 {
  let mut y = y;
  for (i, b) in blocks.iter().enumerate() {
    if i > 0 {
      y +=
        if tight { style.block_spacing * 0.35 } else { style.block_spacing };
    }
    y = layout_block_into(b, x, y, width, style, out);
  }
  y
}

fn layout_block_into(
  block: &Block,
  x: f32,
  y: f32,
  width: f32,
  style: &MarkdownStyle,
  out: &mut Vec<DocItem>,
) -> f32 {
  let width = width.max(20.0);
  match block {
    Block::Paragraph(spans) => {
      let (item, h) = text_item(spans, x, y, width, style, style.line_height);
      out.push(item);
      y + h
    }
    Block::Heading { level, spans } => {
      let top = if *level <= 2 { y + 4.0 } else { y + 2.0 };
      let (item, h) = text_item(spans, x, top, width, style, 1.3);
      out.push(item);
      let mut end = top + h;
      if *level <= 2 {
        end += 5.0;
        out.push(DocItem::Rect {
          pos: Vec2::new(x, end),
          size: Vec2::new(width, 1.0),
          color: style.rule,
          radius: 0.0,
        });
        end += 3.0;
      }
      end
    }
    Block::CodeBlock { lang, lines, .. } => {
      let pad = style.code_block_padding;
      let inner_w = width - pad * 2.0;
      let mut ty = y + pad;
      let mut texts = Vec::new();
      let code_size = style.font_size * style.code_scale;
      for line in lines {
        let spans: Vec<TextSpan> = if line.is_empty() {
          vec![TextSpan {
            text: String::new(),
            style: TextStyle {
              monospace: true,
              font_size: Some(code_size),
              ..Default::default()
            },
          }]
        } else {
          line.clone()
        };
        let (item, h) = text_item(&spans, x + pad, ty, inner_w, style, 1.45);
        texts.push(item);
        ty += h;
      }
      let height = ty + pad - y;
      out.push(DocItem::Rect {
        pos: Vec2::new(x, y),
        size: Vec2::new(width, height),
        color: style.code_block_background,
        radius: style.radius,
      });
      if style.code_block_border.3 > 0.0 {
        out.push(DocItem::Frame {
          pos: Vec2::new(x, y),
          size: Vec2::new(width, height),
          color: style.code_block_border,
          radius: style.radius,
        });
      }
      if let (true, Some(lang)) = (style.show_code_language, lang) {
        let size = style.font_size * 0.78;
        let tw = fonts::measure(FontFace::Sans, size, lang);
        let m = fonts::line_metrics(FontFace::Sans, size);
        out.push(DocItem::Label {
          pos: Vec2::new(x + width - tw - 10.0, y + 6.0),
          baseline: y + 6.0 + m.ascent,
          text: lang.clone(),
          face: FontFace::Sans,
          size,
          color: style.muted,
        });
      }
      out.extend(texts);
      y + height
    }
    Block::Quote(blocks) => {
      let start = out.len();
      let end = layout_blocks(
        blocks,
        x + style.quote_indent,
        y,
        width - style.quote_indent,
        style,
        out,
        false,
      );
      out.insert(
        start,
        DocItem::Rect {
          pos: Vec2::new(x + 1.0, y),
          size: Vec2::new(3.0, end - y),
          color: style.quote_bar,
          radius: 1.5,
        },
      );
      end
    }
    Block::List { start, tight, items } => {
      let tight = *tight;
      let mut cy = y;
      let indent = match start {
        Some(n) => {
          let last = n + items.len() as u64;
          let digits = last.to_string().len() as f32;
          style.list_indent.max(digits * style.font_size * 0.6 + 12.0)
        }
        None => style.list_indent,
      };
      for (i, item) in items.iter().enumerate() {
        if i > 0 {
          cy += if tight {
            style.block_spacing * 0.35
          } else {
            style.block_spacing
          };
        }
        let m = fonts::line_metrics(FontFace::Sans, style.font_size);
        let line_h =
          (m.ascent + m.descent).max(style.font_size * style.line_height);
        let content = m.ascent + m.descent;
        let baseline = cy + (line_h - content) * 0.5 + m.ascent;
        match (item.checked, start) {
          (Some(done), _) => {
            let s = style.font_size * 0.95;
            let bx = x + indent - s - 7.0;
            let by = baseline - m.ascent * 0.8;
            if done {
              out.push(DocItem::Rect {
                pos: Vec2::new(bx, by),
                size: Vec2::new(s, s),
                color: style.task_done,
                radius: 3.0,
              });
              // The embedded fonts have no check mark glyph; draw one.
              out.push(DocItem::Check {
                pos: Vec2::new(bx, by),
                size: s,
                color: style.code_block_background,
              });
            } else {
              out.push(DocItem::Frame {
                pos: Vec2::new(bx, by),
                size: Vec2::new(s, s),
                color: style.bullet,
                radius: 3.0,
              });
            }
          }
          (None, Some(n)) => {
            let label = format!("{}.", n + i as u64);
            let tw = fonts::measure(FontFace::Sans, style.font_size, &label);
            out.push(DocItem::Label {
              pos: Vec2::new(x + indent - tw - 7.0, cy),
              baseline,
              text: label,
              face: FontFace::Sans,
              size: style.font_size,
              color: style.bullet,
            });
          }
          (None, None) => {
            let r = (style.font_size * 0.16).max(2.0);
            let cx = x + indent - 12.0;
            let cyy = baseline - m.ascent * 0.33;
            out.push(DocItem::Rect {
              pos: Vec2::new(cx - r, cyy - r),
              size: Vec2::new(r * 2.0, r * 2.0),
              color: style.bullet,
              radius: r,
            });
          }
        }
        let content_end = if item.blocks.is_empty() {
          cy + line_h
        } else {
          layout_blocks(
            &item.blocks,
            x + indent,
            cy,
            width - indent,
            style,
            out,
            tight,
          )
        };
        cy = content_end;
      }
      cy
    }
    Block::Table { aligns, header, rows } => {
      layout_table(aligns, header, rows, x, y, width, style, out)
    }
    Block::Rule => {
      out.push(DocItem::Rect {
        pos: Vec2::new(x, y + 6.0),
        size: Vec2::new(width, 1.0),
        color: style.rule,
        radius: 0.0,
      });
      y + 13.0
    }
  }
}

#[allow(clippy::too_many_arguments)]
fn layout_table(
  aligns: &[CellAlign],
  header: &[Vec<TextSpan>],
  rows: &[Vec<Vec<TextSpan>>],
  x: f32,
  y: f32,
  width: f32,
  style: &MarkdownStyle,
  out: &mut Vec<DocItem>,
) -> f32 {
  let cols = header.len().max(rows.iter().map(|r| r.len()).max().unwrap_or(0));
  if cols == 0 {
    return y;
  }
  let pad_x = 10.0;
  let pad_y = 6.0;
  // Natural (unwrapped) width of every column.
  let mut natural = vec![0.0f32; cols];
  for row in std::iter::once(header).chain(rows.iter().map(|r| r.as_slice())) {
    for (c, cell) in row.iter().enumerate() {
      let runs = runs_of(cell, style.font_size);
      let w = layout_runs(&runs, 0.0, &ParagraphStyle::default()).width;
      natural[c] = natural[c].max(w + pad_x * 2.0);
    }
  }
  let total: f32 = natural.iter().sum();
  let widths: Vec<f32> = if total <= width {
    natural.clone()
  } else {
    // Shrink wide columns first, but keep every column readable.
    let min_w = 60.0f32.min(width / cols as f32);
    let mut w: Vec<f32> = natural.iter().map(|n| n.max(min_w)).collect();
    let mut excess = w.iter().sum::<f32>() - width;
    for _ in 0..8 {
      if excess <= 0.5 {
        break;
      }
      let shrinkable: f32 = w.iter().map(|v| (v - min_w).max(0.0)).sum();
      if shrinkable <= 0.0 {
        break;
      }
      for v in w.iter_mut() {
        let share = (*v - min_w).max(0.0) / shrinkable;
        *v -= excess * share;
      }
      excess = w.iter().sum::<f32>() - width;
    }
    w
  };
  let table_w: f32 = widths.iter().sum();
  let start = out.len();
  let mut cy = y;
  let mut row_lines = vec![y];
  for (ri, row) in std::iter::once(header)
    .chain(rows.iter().map(|r| r.as_slice()))
    .enumerate()
  {
    let mut cells = Vec::new();
    let mut row_h: f32 = 0.0;
    let mut cx = x;
    for (c, w) in widths.iter().enumerate() {
      let empty = Vec::new();
      let cell = row.get(c).unwrap_or(&empty);
      let runs = runs_of(cell, style.font_size);
      let layout = layout_runs(
        &runs,
        w - pad_x * 2.0,
        &ParagraphStyle {
          default_size: style.font_size,
          line_height: 1.4,
          ..Default::default()
        },
      );
      let tx = match aligns.get(c).copied().unwrap_or(CellAlign::Left) {
        CellAlign::Left => cx + pad_x,
        CellAlign::Center => cx + (w - layout.width) * 0.5,
        CellAlign::Right => cx + w - pad_x - layout.width,
      };
      row_h = row_h.max(layout.height + pad_y * 2.0);
      cells.push(DocItem::Text {
        origin: Vec2::new(tx, cy + pad_y),
        layout,
        spans: cell.clone(),
      });
      cx += w;
    }
    if ri == 0 {
      out.push(DocItem::Rect {
        pos: Vec2::new(x, cy),
        size: Vec2::new(table_w, row_h),
        color: style.table_header_background,
        radius: 0.0,
      });
    }
    out.extend(cells);
    cy += row_h;
    row_lines.push(cy);
  }
  // Grid: outer frame, row lines, column lines.
  out.push(DocItem::Frame {
    pos: Vec2::new(x, y),
    size: Vec2::new(table_w, cy - y),
    color: style.table_border,
    radius: 0.0,
  });
  for ly in &row_lines[1..row_lines.len() - 1] {
    out.push(DocItem::Rect {
      pos: Vec2::new(x, *ly),
      size: Vec2::new(table_w, 1.0),
      color: style.table_border,
      radius: 0.0,
    });
  }
  let mut lx = x;
  for w in &widths[..widths.len() - 1] {
    lx += w;
    out.push(DocItem::Rect {
      pos: Vec2::new(lx, y),
      size: Vec2::new(1.0, cy - y),
      color: style.table_border,
      radius: 0.0,
    });
  }
  let _ = start;
  cy
}

/// Lays out one block at the origin.
pub fn layout_block(
  block: &Block,
  width: f32,
  style: &MarkdownStyle,
) -> BlockLayout {
  let mut items = Vec::new();
  let height = layout_block_into(block, 0.0, 0.0, width, style, &mut items);
  BlockLayout { items, height }
}

/// Draws a block layout with its top-left corner at `origin`, skipping
/// items outside the vertical range `visible`.
pub fn draw_block(
  ctx: &mut RenderContext,
  layout: &BlockLayout,
  origin: Vec2,
  visible: (f32, f32),
) {
  for item in &layout.items {
    match item {
      DocItem::Rect { pos, size, color, radius } => {
        let p = origin + *pos;
        if p.y > visible.1 || p.y + size.y < visible.0 {
          continue;
        }
        paint::fill_rect(ctx, p.x, p.y, size.x, size.y, *color, *radius);
      }
      DocItem::Frame { pos, size, color, radius } => {
        let p = origin + *pos;
        if p.y > visible.1 || p.y + size.y < visible.0 {
          continue;
        }
        paint::stroke_rect(
          ctx, p.x, p.y, size.x, size.y, *color, *radius, 1.0,
        );
      }
      DocItem::Check { pos, size, color } => {
        let p = origin + *pos;
        if p.y > visible.1 || p.y + size < visible.0 {
          continue;
        }
        let c = glam::Vec4::from(*color);
        let w = (size * 0.13).max(1.5);
        let a = p + Vec2::new(size * 0.24, size * 0.52);
        let b = p + Vec2::new(size * 0.43, size * 0.72);
        let e = p + Vec2::new(size * 0.78, size * 0.3);
        ctx.primitives.draw_line(a, b, w, c);
        ctx.primitives.draw_line(b, e, w, c);
      }
      DocItem::Label { pos, baseline, text, face, size, color } => {
        let p = origin + *pos;
        if p.y > visible.1 || p.y + size * 1.5 < visible.0 {
          continue;
        }
        paint::draw_glyphs(
          ctx,
          text,
          p.x,
          origin.y + baseline,
          *face,
          *size,
          *color,
        );
      }
      DocItem::Text { origin: o, layout, spans } => {
        let p = origin + *o;
        if p.y > visible.1 || p.y + layout.height < visible.0 {
          continue;
        }
        let runs = runs_of(spans, 14.0);
        paint::draw_layout(ctx, p, layout, &runs, &paints_of(spans), visible);
      }
    }
  }
}

// ── Incremental document ─────────────────────────────────────────────

#[derive(Debug, Clone, PartialEq)]
struct CachedBlock {
  block: Block,
  range: Range<usize>,
  layout: Option<(f32, BlockLayout)>,
  /// Width without wrapping, once measured.
  natural: Option<f32>,
}

/// Parsed and laid-out Markdown that updates incrementally.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct MarkdownDocument {
  source: String,
  style: Option<MarkdownStyle>,
  highlighter: Highlighter,
  blocks: Vec<CachedBlock>,
  width: f32,
  height: f32,
  /// Counts full and partial re-parses, for tests and diagnostics.
  pub stats: DocStats,
}

/// How much work a [`MarkdownDocument`] has done.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct DocStats {
  /// Parses of the whole source.
  pub full_parses: usize,
  /// Parses of only the tail after an append.
  pub tail_parses: usize,
  /// Blocks laid out.
  pub block_layouts: usize,
}

impl MarkdownDocument {
  /// Creates an empty document.
  pub fn new() -> Self {
    Self::default()
  }

  /// The current source.
  pub fn source(&self) -> &str {
    &self.source
  }

  /// The parsed blocks.
  pub fn blocks(&self) -> impl Iterator<Item = &Block> {
    self.blocks.iter().map(|b| &b.block)
  }

  /// Updates source, style and highlighter. Re-parses only what changed:
  /// nothing if all are unchanged, the last block onwards if `source`
  /// extends the old source, everything otherwise.
  pub fn update(
    &mut self,
    source: &str,
    style: &MarkdownStyle,
    highlighter: &Highlighter,
  ) {
    let style_changed =
      self.style.as_ref() != Some(style) || self.highlighter != *highlighter;
    if !style_changed && source == self.source {
      return;
    }
    self.style = Some(style.clone());
    self.highlighter = highlighter.clone();
    let hl = highlighter.0.as_deref();
    if !style_changed
      && !self.blocks.is_empty()
      && source.starts_with(&self.source)
    {
      // Append: keep all blocks but the last, re-parse from its line.
      let last = self.blocks.pop().expect("non-empty");
      let mut restart = last.range.start.min(source.len());
      restart = source[..restart].rfind('\n').map(|i| i + 1).unwrap_or(0);
      while self.blocks.last().map(|b| b.range.end > restart).unwrap_or(false)
      {
        // A kept block overlapping the restart point is re-parsed too.
        let b = self.blocks.pop().expect("non-empty");
        restart = source[..b.range.start.min(restart)]
          .rfind('\n')
          .map(|i| i + 1)
          .unwrap_or(0);
      }
      let parsed = parse_ranges(&source[restart..], restart, style, hl);
      self.stats.tail_parses += 1;
      self.blocks.extend(parsed.into_iter().map(|(block, range)| {
        CachedBlock { block, range, layout: None, natural: None }
      }));
    } else {
      let parsed = parse_ranges(source, 0, style, hl);
      self.stats.full_parses += 1;
      self.blocks = parsed
        .into_iter()
        .map(|(block, range)| CachedBlock {
          block,
          range,
          layout: None,
          natural: None,
        })
        .collect();
    }
    self.source = source.to_string();
    self.width = -1.0;
  }

  /// How wide the document is when nothing has to wrap (the widest of
  /// its blocks' [`natural_width`]s). Cached per block, so a streaming
  /// reply only measures its newest block again.
  pub fn natural_width(&mut self) -> f32 {
    let Some(style) = self.style.as_ref() else { return 0.0 };
    let mut w = 0.0f32;
    for b in &mut self.blocks {
      let n = *b.natural.get_or_insert_with(|| natural_width(&b.block, style));
      w = w.max(n);
    }
    w
  }

  /// Lays out at `width` (re-using cached block layouts) and returns the
  /// total height.
  pub fn layout(&mut self, width: f32) -> f32 {
    let Some(style) = self.style.clone() else { return 0.0 };
    if (self.width - width).abs() < 0.01 {
      return self.height;
    }
    let mut y = 0.0;
    for (i, b) in self.blocks.iter_mut().enumerate() {
      let fresh =
        matches!(&b.layout, Some((w, _)) if (*w - width).abs() < 0.01);
      if !fresh {
        b.layout = Some((width, layout_block(&b.block, width, &style)));
        self.stats.block_layouts += 1;
      }
      if i > 0 {
        y += style.block_spacing;
      }
      y += b.layout.as_ref().map(|(_, l)| l.height).unwrap_or(0.0);
    }
    self.width = width;
    self.height = y;
    y
  }

  /// Height from the last [`layout`](Self::layout).
  pub fn height(&self) -> f32 {
    self.height
  }

  /// Draws the document with its top-left corner at `origin`, skipping
  /// blocks outside `visible` (absolute y range).
  pub fn draw(
    &self,
    ctx: &mut RenderContext,
    origin: Vec2,
    visible: (f32, f32),
  ) {
    let spacing = self.style.as_ref().map(|s| s.block_spacing).unwrap_or(0.0);
    let mut y = origin.y;
    for b in &self.blocks {
      let Some((_, l)) = &b.layout else { continue };
      if y <= visible.1 && y + l.height >= visible.0 {
        draw_block(ctx, l, Vec2::new(origin.x, y), visible);
      }
      y += l.height + spacing;
    }
  }

  /// Every text item in reading order, with its origin relative to the
  /// document: paragraphs, headings, list items, quote text, code lines
  /// and table cells.
  fn text_items(&self) -> Vec<(Vec2, &TextLayout, &[TextSpan], usize)> {
    let spacing = self.style.as_ref().map(|s| s.block_spacing).unwrap_or(0.0);
    let mut out = Vec::new();
    let mut y = 0.0;
    for (bi, b) in self.blocks.iter().enumerate() {
      let Some((_, l)) = &b.layout else { continue };
      for item in &l.items {
        if let DocItem::Text { origin, layout, spans } = item {
          out.push((
            *origin + Vec2::new(0.0, y),
            layout,
            spans.as_slice(),
            bi,
          ));
        }
      }
      y += l.height + spacing;
    }
    out
  }

  /// The text position nearest to `point` (relative to the document
  /// origin), for selecting with the pointer.
  pub fn position_at(&self, point: Vec2) -> Option<DocPos> {
    let items = self.text_items();
    let mut best: Option<(f32, usize)> = None;
    for (i, (origin, layout, _, _)) in items.iter().enumerate() {
      let w = layout.width.max(1.0);
      let dx = if point.x < origin.x {
        origin.x - point.x
      } else if point.x > origin.x + w {
        point.x - origin.x - w
      } else {
        0.0
      };
      let dy = if point.y < origin.y {
        origin.y - point.y
      } else if point.y > origin.y + layout.height {
        point.y - origin.y - layout.height
      } else {
        0.0
      };
      // Vertical distance matters more: a point beside a line belongs to
      // that line.
      let d = dy * 4.0 + dx;
      if best.map(|(bd, _)| d < bd).unwrap_or(true) {
        best = Some((d, i));
      }
    }
    let (_, i) = best?;
    let (origin, layout, spans, _) = items[i];
    let runs = runs_of(spans, 14.0);
    let local = point - origin;
    Some(DocPos { item: i, offset: layout.offset_at(&runs, local.x, local.y) })
  }

  /// The position after the last character of the document.
  pub fn end_position(&self) -> DocPos {
    let items = self.text_items();
    match items.last() {
      Some((_, layout, _, _)) => {
        DocPos { item: items.len() - 1, offset: layout.len }
      }
      None => DocPos::default(),
    }
  }

  /// The word at `pos`, as a selection.
  pub fn word_at(&self, pos: DocPos) -> (DocPos, DocPos) {
    let items = self.text_items();
    let Some((_, _, spans, _)) = items.get(pos.item) else {
      return (pos, pos);
    };
    let text: String = spans.iter().map(|s| s.text.as_str()).collect();
    let (a, b) = crate::text_edit::word_range(&text, pos.offset);
    (
      DocPos { item: pos.item, offset: a },
      DocPos { item: pos.item, offset: b },
    )
  }

  /// Rectangles (relative to the document origin) covering the text
  /// between `a` and `b`.
  pub fn selection_rects(
    &self,
    a: DocPos,
    b: DocPos,
  ) -> Vec<crate::text_layout::LayoutRect> {
    let (a, b) = if a <= b { (a, b) } else { (b, a) };
    let mut out = Vec::new();
    for (i, (origin, layout, spans, _)) in
      self.text_items().into_iter().enumerate()
    {
      if i < a.item || i > b.item {
        continue;
      }
      let start = if i == a.item { a.offset } else { 0 };
      let end = if i == b.item { b.offset } else { layout.len };
      let runs = runs_of(spans, 14.0);
      for mut r in layout.selection_rects(&runs, start, end) {
        r.x += origin.x;
        r.y += origin.y;
        out.push(r);
      }
    }
    out
  }

  /// The plain text between `a` and `b`. Items of the same block are
  /// joined with a newline, blocks with a blank line.
  pub fn text_between(&self, a: DocPos, b: DocPos) -> String {
    let (a, b) = if a <= b { (a, b) } else { (b, a) };
    let mut out = String::new();
    let mut last_block = None;
    for (i, (_, layout, spans, block)) in
      self.text_items().into_iter().enumerate()
    {
      if i < a.item || i > b.item {
        continue;
      }
      let text: String = spans.iter().map(|s| s.text.as_str()).collect();
      let start = if i == a.item { a.offset } else { 0 };
      let end = if i == b.item { b.offset } else { layout.len };
      if let Some(lb) = last_block {
        out.push_str(if lb == block { "\n" } else { "\n\n" });
      }
      out
        .push_str(text.get(start.min(end)..end.min(text.len())).unwrap_or(""));
      last_block = Some(block);
    }
    out
  }

  /// The link URL at `point` (relative to the document origin), if any.
  pub fn link_at(&self, point: Vec2) -> Option<&str> {
    let spacing = self.style.as_ref().map(|s| s.block_spacing).unwrap_or(0.0);
    let mut y = 0.0;
    for b in &self.blocks {
      let Some((_, l)) = &b.layout else { continue };
      if point.y >= y && point.y <= y + l.height {
        let local = point - Vec2::new(0.0, y);
        for item in &l.items {
          if let DocItem::Text { origin, layout, spans } = item {
            let p = local - *origin;
            if p.y < 0.0 || p.y > layout.height {
              continue;
            }
            for line in &layout.lines {
              if p.y < line.top || p.y > line.top + line.height {
                continue;
              }
              for f in &line.fragments {
                if p.x >= f.x && p.x <= f.x + f.width {
                  if let Some(url) = spans[f.run].style.link.as_deref() {
                    return Some(url);
                  }
                }
              }
            }
          }
        }
      }
      y += l.height + spacing;
    }
    None
  }

  /// The code of the code block at `point` (relative to the document
  /// origin), for a "copy code" command. Only top-level code blocks
  /// count, not ones inside lists or quotes.
  pub fn code_block_at(&self, point: Vec2) -> Option<&str> {
    let spacing = self.style.as_ref().map(|s| s.block_spacing).unwrap_or(0.0);
    let mut y = 0.0;
    for b in &self.blocks {
      let Some((_, l)) = &b.layout else { continue };
      if point.y >= y && point.y <= y + l.height {
        return match &b.block {
          Block::CodeBlock { code, .. } => Some(code.as_str()),
          _ => None,
        };
      }
      y += l.height + spacing;
    }
    None
  }

  /// The whole document as plain text (what "copy" should put on the
  /// clipboard), blocks separated by blank lines.
  pub fn plain_text(&self) -> String {
    self
      .blocks
      .iter()
      .map(|b| b.block.plain_text())
      .collect::<Vec<_>>()
      .join("\n\n")
  }
}

/// A position in a document's text: a text item (in reading order) and
/// a byte offset into it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
pub struct DocPos {
  pub item: usize,
  pub offset: usize,
}

/// Selection state of a Markdown widget, kept in
/// `InteractionState::text_selections` by widget id.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct DocSelection {
  pub anchor: DocPos,
  pub cursor: DocPos,
  /// The pointer is held down.
  pub dragging: bool,
}

impl DocSelection {
  /// Whether anything is selected.
  pub fn is_empty(&self) -> bool {
    self.anchor == self.cursor
  }
}

/// Interior-mutable [`MarkdownDocument`] stored inside `Widget::Markdown`,
/// so measuring (which only borrows the widget) can fill the cache.
#[derive(Debug, Clone, Default)]
pub struct MarkdownCache(pub RefCell<MarkdownDocument>);

impl MarkdownCache {
  /// Brings the cache up to date and returns the height at `width`.
  pub fn height_for(
    &self,
    source: &str,
    style: &MarkdownStyle,
    highlighter: &Highlighter,
    width: f32,
  ) -> f32 {
    let mut doc = self.0.borrow_mut();
    doc.update(source, style, highlighter);
    doc.layout(width)
  }

  /// Brings the cache up to date and returns the width the text needs
  /// without wrapping.
  pub fn natural_width(
    &self,
    source: &str,
    style: &MarkdownStyle,
    highlighter: &Highlighter,
  ) -> f32 {
    let mut doc = self.0.borrow_mut();
    doc.update(source, style, highlighter);
    doc.natural_width()
  }
}

/// Action that `hit_test` reports for a link in the Markdown widget
/// `id`: `"{id}:link:{url}"`.
pub fn link_action(id: &str, url: &str) -> String {
  format!("{id}:link:{url}")
}

/// Splits an action from [`link_action`] into widget id and URL.
pub fn parse_link_action(action: &str) -> Option<(&str, &str)> {
  action.split_once(":link:")
}

/// Renders a `Widget::Markdown`.
pub(crate) fn render_markdown(
  widget: &crate::widget::Widget,
  ctx: &mut RenderContext,
) {
  let crate::widget::Widget::Markdown {
    source,
    style,
    bounds,
    highlighter,
    cache,
    ..
  } = widget
  else {
    return;
  };
  cache.height_for(source, style, highlighter, bounds.width);
  let pos = ctx.offset + Vec2::new(bounds.x, bounds.y);
  let visible = match ctx.current_scissor {
    Some((_, y, _, h)) => {
      let s = ctx.scale_factor;
      (y as f32 / s, (y + h) as f32 / s)
    }
    None => (f32::NEG_INFINITY, f32::INFINITY),
  };
  let id = widget.id();
  let doc = cache.0.borrow();
  // Inside a list item, a selection spanning messages decides what is
  // selected here; otherwise the widget's own selection does.
  let range = match ctx.selection_scope.as_mut() {
    Some(scope) => {
      let part = scope.next_part;
      scope.next_part += 1;
      scope.range_for(part, doc.end_position())
    }
    None => id
      .and_then(|id| ctx.interaction.and_then(|i| i.text_selections.get(id)))
      .filter(|s| !s.is_empty())
      .map(|s| (s.anchor, s.cursor)),
  };
  doc.draw(ctx, pos, visible);
  // Shapes are drawn before all text, so the selection goes over code
  // block backgrounds and still under the glyphs.
  if let Some((anchor, cursor)) = range {
    for r in doc.selection_rects(anchor, cursor) {
      paint::fill_rect(
        ctx,
        pos.x + r.x,
        pos.y + r.y,
        r.width,
        r.height,
        style.selection,
        2.0,
      );
    }
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  fn style() -> MarkdownStyle {
    MarkdownStyle::default()
  }

  fn text(spans: &[TextSpan]) -> String {
    spans.iter().map(|s| s.text.as_str()).collect()
  }

  #[test]
  fn paragraphs_and_inline_styles() {
    let blocks = parse(
      "Hello **bold** and *it* and `code` ~~gone~~.\n\nSecond.",
      &style(),
    );
    assert_eq!(blocks.len(), 2);
    let Block::Paragraph(spans) = &blocks[0] else {
      panic!("{:?}", blocks[0])
    };
    assert_eq!(text(spans), "Hello bold and it and code gone.");
    let find =
      |t: &str| spans.iter().find(|s| s.text == t).unwrap().style.clone();
    assert!(find("bold").bold);
    assert!(find("it").italic);
    let code = find("code");
    assert!(code.monospace && code.background.is_some());
    assert_eq!(code.font_size, Some(14.0 * 0.92));
    assert!(find("gone").strikethrough);
  }

  #[test]
  fn headings_get_level_and_size() {
    let blocks = parse("# Title\n\n### Small", &style());
    match &blocks[0] {
      Block::Heading { level: 1, spans } => {
        assert_eq!(text(spans), "Title");
        assert!(spans[0].style.bold);
        assert_eq!(spans[0].style.font_size, Some(14.0 * 1.6));
      }
      b => panic!("{b:?}"),
    }
    assert!(matches!(&blocks[1], Block::Heading { level: 3, .. }));
  }

  #[test]
  fn links_carry_url() {
    let blocks = parse("See [docs](https://example.com) now", &style());
    let Block::Paragraph(spans) = &blocks[0] else { panic!() };
    let link = spans.iter().find(|s| s.text == "docs").unwrap();
    assert_eq!(link.style.link.as_deref(), Some("https://example.com"));
    assert!(link.style.underline);
  }

  #[test]
  fn nested_lists_and_tasks() {
    let src =
      "- one\n- two\n  - nested\n- [x] done\n- [ ] todo\n\n3. three\n4. four";
    let blocks = parse(src, &style());
    assert_eq!(blocks.len(), 2);
    let Block::List { start: None, tight: true, items } = &blocks[0] else {
      panic!("{:?}", blocks[0])
    };
    assert_eq!(items.len(), 4);
    assert!(matches!(items[1].blocks[1], Block::List { .. }));
    assert_eq!(items[2].checked, Some(true));
    assert_eq!(items[3].checked, Some(false));
    let Block::List { start: Some(3), items, .. } = &blocks[1] else {
      panic!()
    };
    let loose = parse("- a\n\n- b", &style());
    assert!(matches!(&loose[0], Block::List { tight: false, .. }));
    assert_eq!(items.len(), 2);
  }

  #[test]
  fn code_blocks_keep_lines_and_language() {
    let blocks =
      parse("```rust\nfn main() {\n\tprintln!();\n}\n```", &style());
    let Block::CodeBlock { lang, code, lines } = &blocks[0] else { panic!() };
    assert_eq!(lang.as_deref(), Some("rust"));
    assert_eq!(code, "fn main() {\n    println!();\n}");
    assert_eq!(lines.len(), 3);
    assert!(lines[0][0].style.monospace);
  }

  struct Upper;
  impl CodeHighlighter for Upper {
    fn highlight(
      &self,
      lang: Option<&str>,
      code: &str,
    ) -> Option<Vec<Vec<TextSpan>>> {
      if lang != Some("up") {
        return None;
      }
      Some(
        code
          .lines()
          .map(|l| {
            vec![TextSpan {
              text: l.to_uppercase(),
              style: TextStyle {
                color: (1.0, 0.0, 0.0, 1.0),
                ..Default::default()
              },
            }]
          })
          .collect(),
      )
    }
  }

  #[test]
  fn highlighter_supplies_spans() {
    let blocks = parse_with(
      "```up\nab\ncd\n```\n\n```py\nx\n```",
      &style(),
      Some(&Upper),
    );
    let Block::CodeBlock { lines, .. } = &blocks[0] else { panic!() };
    assert_eq!(lines[1][0].text, "CD");
    assert_eq!(lines[1][0].style.color, (1.0, 0.0, 0.0, 1.0));
    assert!(lines[1][0].style.monospace);
    assert!(lines[1][0].style.font_size.is_some());
    let Block::CodeBlock { lines, .. } = &blocks[1] else { panic!() };
    assert_eq!(lines[0][0].text, "x");
  }

  #[test]
  fn quotes_tables_rules() {
    let src =
      "> quoted *text*\n\n---\n\n| a | b |\n|:--|--:|\n| 1 | 2 |\n| 3 | 4 |";
    let blocks = parse(src, &style());
    assert!(matches!(&blocks[0], Block::Quote(inner) if inner.len() == 1));
    assert_eq!(blocks[1], Block::Rule);
    let Block::Table { aligns, header, rows } = &blocks[2] else {
      panic!("{:?}", blocks[2])
    };
    assert_eq!(aligns, &vec![CellAlign::Left, CellAlign::Right]);
    assert_eq!(text(&header[1]), "b");
    assert!(header[0][0].style.bold);
    assert_eq!(rows.len(), 2);
    assert_eq!(text(&rows[1][0]), "3");
  }

  #[test]
  fn unterminated_fence_still_renders_as_code() {
    let blocks = parse("text\n\n```js\nlet a = 1;\nlet b", &style());
    assert_eq!(blocks.len(), 2);
    let Block::CodeBlock { code, .. } = &blocks[1] else { panic!() };
    assert!(code.contains("let b"));
  }

  #[test]
  fn to_rich_text_flattens() {
    let rt = to_rich_text("# Hi\n\n- a\n- b", &style());
    assert_eq!(rt.to_plain(), "Hi\n\n• a\n• b");
  }

  #[test]
  fn layout_heights_grow_with_content() {
    let s = style();
    let short = layout_block(&parse("one line", &s)[0], 400.0, &s);
    let long = layout_block(&parse(&"word ".repeat(200), &s)[0], 400.0, &s);
    assert!(short.height > 10.0);
    assert!(long.height > short.height * 5.0);
  }

  #[test]
  fn table_shrinks_to_width() {
    let s = style();
    let src =
      format!("| {} | {} |\n|--|--|\n| x | y |", "long ".repeat(40), "b");
    let b = layout_block(&parse(&src, &s)[0], 300.0, &s);
    let right = b
      .items
      .iter()
      .filter_map(|i| match i {
        DocItem::Frame { pos, size, .. } => Some(pos.x + size.x),
        _ => None,
      })
      .fold(0.0, f32::max);
    assert!(right <= 300.5, "table is {right} wide");
  }

  #[test]
  fn streaming_appends_reparse_only_the_tail() {
    let s = style();
    let hl = Highlighter::default();
    let mut doc = MarkdownDocument::new();
    let full = "# Title\n\nFirst paragraph.\n\n- a\n- b\n\nLast para grows";
    let mut src = String::new();
    for ch in full.chars() {
      src.push(ch);
      doc.update(&src, &s, &hl);
      doc.layout(500.0);
    }
    assert_eq!(doc.stats.full_parses, 1);
    assert!(doc.stats.tail_parses > 10);
    // The result equals a fresh parse.
    let fresh: Vec<Block> = parse(full, &s);
    let inc: Vec<Block> = doc.blocks().cloned().collect();
    assert_eq!(inc, fresh);
    // Only the last block is laid out per append once settled.
    let before = doc.stats.block_layouts;
    src.push_str(" more");
    doc.update(&src, &s, &hl);
    doc.layout(500.0);
    assert_eq!(doc.stats.block_layouts - before, 1);
  }

  #[test]
  fn non_append_change_reparses_everything() {
    let s = style();
    let hl = Highlighter::default();
    let mut doc = MarkdownDocument::new();
    doc.update("a\n\nb", &s, &hl);
    doc.update("x\n\nb", &s, &hl);
    assert_eq!(doc.stats.full_parses, 2);
    assert_eq!(doc.plain_text(), "x\n\nb");
  }

  #[test]
  fn link_hit_testing() {
    let s = style();
    let mut doc = MarkdownDocument::new();
    doc.update("[click](https://x.y) here", &s, &Highlighter::default());
    doc.layout(400.0);
    assert_eq!(doc.link_at(Vec2::new(5.0, 8.0)), Some("https://x.y"));
    assert_eq!(doc.link_at(Vec2::new(300.0, 8.0)), None);
  }
}
