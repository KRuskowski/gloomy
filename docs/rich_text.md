# Rich Text System

Gloomy supports a universal rich text system across most widgets (Labels, Buttons, DataGrid cells, Tree nodes, etc.). It uses an HTML-like markup syntax to style text segments.

## Syntax

Rich text is defined using XML-like tags. Any text not within tags is rendered with the widget's default style.

```xml
This is <bold>bold</bold> and this is <color="#FF0000">red</color>.
```

## Supported Tags

### Style Modifiers

- `<bold>` or `<b>`: Makes text **bold**.
- `<italic>` or `<i>`: Makes text *italic*.
- `<underline>` or `<u>`: Adds an <u>underline</u>.
- `<strike>` or `<del>`: Crosses text out.
- `<code>` or `<mono>`: Sets text in the monospace face.

Bold and italic use the embedded Liberation Sans Bold, Italic and Bold Italic faces; `<code>` uses Liberation Mono.

For Markdown input, see [the Markdown widget](widgets/markdown.md); `markdown::to_rich_text` converts Markdown into the same `RichText` spans.

### Color

- `<color="#RRGGBB">` or `<c="#RRGGBB">`: Changes text color.
- `<color="#RRGGBBAA">`: Changes text color with alpha.

### Keycaps

- `<kbd>`: draws the text as a keycap, a small rounded box with a thin border around a key's name, for hints like "press <kbd>Y</kbd>". The key's name is set a little smaller than the text around it, on the same baseline; the box takes the text's color (faintly filled, with a stronger border), so it suits any theme. A keycap is at least as wide as it is high, so single narrow letters get a square.

```xml
Answer with <kbd>Y</kbd> or stop with <kbd>Esc</kbd>.
```

`kbd::markup("Ctrl+T")` writes the tag (and replaces angle brackets in the keys), `kbd::label(keys, size, color)` is a label of one keycap measured to its box, and `kbd::Keycap::new(text, face, size)` gives its geometry. Markdown takes the same `<kbd>…</kbd>` (tooltips and toasts are Markdown), and context menu entries can show their shortcut as a keycap (`MenuItem::with_keys`). `RichText::width(size)` measures a line as it is drawn, keycaps included.

### Size

- `<size="24">` or `<s="24">`: Changes font size in pixels.

### Font Family

- `<font="Arial">` or `<f="Arial">`: Changes the font family (must be loaded).

### Generic Span

The `<span>` tag allows combining multiple attributes.

```xml
<span color="#00FF00" size="20" bold>Big Green Bold Text</span>
```

Supported attributes on `span`:
- `color` or `c`
- `size` or `s`
- `font` or `f`
- `bold`, `italic`, `underline` (boolean attributes)

A button's label centres by its real width, and a label set entirely in one `<size>` is centred vertically for that size, so `<size="13">Yes <kbd>Y</kbd></size>` makes a compact button. A widget's own font (`bold` on a button) counts for the measuring and drawing of its rich text.

## Parsing

The system uses `RichText::parse(text, default_style)` internally. If parsing fails (e.g., malformed tags), it falls back to rendering the raw text string.

## Performance

The rich text parser is efficient, but heavy use of complex markup in large DataGrids (thousands of rows) may have a small impact. It is generally negligible for typical UI usage.
