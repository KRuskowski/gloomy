# Markdown

`Widget::Markdown` shows Markdown as rich text: headings, paragraphs, **bold**, *italic*, `inline code`, ~~strikethrough~~, links, bullet, numbered and task lists with hanging indents, block quotes, fenced code blocks with optional syntax highlighting, tables and horizontal rules. It wraps at the width it gets and is as tall as its content, so it fits inside columns, chat bubbles and `VirtualList` items.

![Markdown snapshot](../../tests/snapshots/markdown.png)

## Usage

```rust
use gloomy_core::{Highlighter, MarkdownStyle, Theme, Widget};

let mut reply = Widget::markdown("# Hello\n\nSome *Markdown* text.");
if let Widget::Markdown { id, style, highlighter, .. } = &mut reply {
  *id = Some("reply-1".into());
  *style = MarkdownStyle::from_theme(&Theme::psychotropic());
  *highlighter = Highlighter::new(MySyntectHighlighter::new());
}
```

In RON: `Markdown(id: Some("intro"), source: "**Hi** there")`.

To stream a reply, append to `source` (or replace it with a longer string) each time a chunk arrives and re-run layout. The widget notices that the new text extends the old one, re-parses only from the start of the last block and lays out only the blocks that changed, so an update costs roughly the size of the paragraph being written, not of the whole reply. Any other change (editing the middle, a different style or highlighter) re-parses everything.

## Styling

`MarkdownStyle` holds sizes and colors: body size and line height, text, muted and heading colors, heading scales, optional colors for strong and emphasized text, link color, inline code text and background, code block background, border, text and padding, quote bar and text, rule, bullet and table colors, block spacing and indents. `MarkdownStyle::from_theme(&theme)` derives everything from a `Theme`; adjust fields afterwards as needed. Styles are resolved while parsing, so changing the style re-parses.

## Syntax highlighting

Code blocks call a `CodeHighlighter` if one is set:

```rust
use gloomy_core::markdown::CodeHighlighter;
use gloomy_core::rich_text::{TextSpan, TextStyle};

struct MyHighlighter;

impl CodeHighlighter for MyHighlighter {
  fn highlight(&self, lang: Option<&str>, code: &str) -> Option<Vec<Vec<TextSpan>>> {
    // One Vec<TextSpan> per line of `code`. Return None to show the
    // block un-highlighted (unknown language, say).
    Some(code.lines().map(|l| vec![TextSpan {
      text: l.to_string(),
      style: TextStyle::colored(my_color_for(l)),
    }]).collect())
  }
}
```

The spans' font size and monospace flag are filled in when left unset, so a highlighter only needs to choose colors (and bold or italic). syntect's `(Style, &str)` pairs map one to one onto `TextSpan`s; convert its sRGB colors with `gloomy_core::srgb_hex` or `srgb_to_linear`. While a code block is still streaming, only that block is re-highlighted.

## Links and copying

Give the widget an `id` and `hit_test` reports a link under the pointer as the action `"{id}:link:{url}"`; `markdown::parse_link_action` splits it. Opening the URL is up to the application.

A Markdown widget with an `id` is selectable like a read-only text field: dragging selects across paragraphs, list items, table cells and code lines, Shift+click extends, a double-click selects a word, and with the widget focused (clicking it focuses it) Ctrl+C copies the selection as plain text, Ctrl+A selects everything and Escape clears the selection. This goes through the same `handle_pointer_event` and `handle_input_event` calls as text fields; the selection lives in `InteractionState::text_selections` and is drawn in `MarkdownStyle::selection`. Copied text joins lines of one block with a newline and blocks with a blank line.

![Selected Markdown](../../tests/snapshots/markdown_selection.png)

For a "copy message" button, copy the Markdown `source` itself, or plain text from `MarkdownDocument::plain_text()` / `Block::plain_text()`.

## Lower-level API

- `markdown::parse(src, &style)` / `parse_with(src, &style, highlighter)` return `Vec<Block>`: `Paragraph`, `Heading`, `CodeBlock`, `Quote`, `List` (items with an optional task check state), `Table` and `Rule`, whose text is `Vec<TextSpan>` (Gloomy rich text).
- `markdown::to_rich_text(src, &style)` flattens Markdown into one `RichText` for labels.
- `MarkdownDocument` is the incremental parser and layout cache the widget uses (`update`, `layout(width)`, `draw`, `link_at`, `plain_text`, and `stats` for how much work it did).
- `layout_block` / `draw_block` lay out and draw single blocks.

Images are shown as their alt text in link style; raw HTML is shown as text, except `<br>`, which breaks the line. Footnotes, math and definition lists are not supported.
