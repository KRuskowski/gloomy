# TextArea

`Widget::TextArea` is a multi-line text field for composing messages: it wraps text, grows from `min_lines` to `max_lines` as you type and then scrolls inside, and it submits on a configurable key. `TextInput` shares the same editing engine in single-line form.

![TextArea snapshot](../../tests/snapshots/text_area.png)

## Creating one

```rust
use gloomy_core::text_area::{SubmitMode, TextAreaStyle};
use gloomy_core::{Theme, Widget};

let mut input = Widget::text_area("composer");
if let Widget::TextArea { placeholder, max_lines, submit, style, flex, .. } = &mut input {
  *placeholder = "Message (Enter sends, Shift+Enter: new line)".into();
  *max_lines = 10;
  *submit = SubmitMode::Enter;
  *style = TextAreaStyle::from_theme(&Theme::psychotropic());
  *flex = 1.0;
}
```

In RON:

```ron
TextArea(id: "composer", placeholder: "Message", max_lines: 10, submit: CtrlEnter)
```

| Field | Default | Meaning |
|---|---|---|
| `value` | `""` | The text. Edits write it back. |
| `placeholder` | `""` | Shown while empty. |
| `font_size` | 0 (= 14) | Font size in logical pixels. |
| `monospace` | `false` | Use Liberation Mono. |
| `font` | `None` | A font by name, overriding `monospace`: `fonts::FIRA_CODE` for the bundled Fira Code, `"mono"`, or a registered font. |
| `wrap` | `true` | Wrap long lines at the edge. Off, they run on and the field scrolls sideways: with the caret, and with the x part of a wheel delta (a horizontal wheel or touchpad). |
| `line_numbers` | `false` | Line numbers in a gutter on the left. |
| `indent_guides` | `false` | Faint vertical lines at each indent level (`style.indent_width` columns). |
| `highlighter` | none | A `text_highlight::TextHighlighter` that colours the text; not in RON. |
| `min_lines` / `max_lines` | 1 / 8 | Height range in lines; longer text scrolls. |
| `submit` | `Enter` | `Enter` (Shift+Enter = newline), `ShiftEnter`, `CtrlEnter` (Cmd on macOS) or `Never`. |
| `clear_on_submit` | `true` | Empty the field after submitting. |
| `read_only` | `false` | Allow selection and copy, block edits. |
| `width` / `height` | `None` | Fixed size; otherwise the layout decides the width and the line count the height. |
| `style` | dark defaults | `TextAreaStyle`: idle/focused box, text, placeholder, cursor, selection and scrollbar colors, padding, line height, and for editors the current line, gutter and indent guide colors and the indent width. `TextAreaStyle::from_theme` derives one from a `Theme`; `TextAreaStyle::editor` does too and adds a current-line background and a gutter background. |

Inside a `Column` with `align_items: Stretch`, or as a flexible child of a `Row`, the text area wraps at the width it is given and its parent grows with it. `compute_layout` picks up text changes on its own; calling `ui.mark_dirty()` first is no longer needed (it is still accepted).

## Editing files

![Editor snapshot](../../tests/snapshots/text_editor.png)

For editing files rather than writing messages, a text area can look like a small code editor:

```rust
use gloomy_core::fonts;
use gloomy_core::text_area::{SubmitMode, TextAreaStyle};
use gloomy_core::text_highlight::{MarkdownHighlighter, MarkdownSyntaxColors, TextHighlighter};

// Make the highlighter once and clone it into the widget every frame:
// text areas compare highlighters by identity.
let markdown = TextHighlighter::new(MarkdownHighlighter::new(MarkdownSyntaxColors::psychotropic()));

let mut editor = Widget::text_area("notes");
if let Widget::TextArea { font, line_numbers, indent_guides, wrap, highlighter, style, submit, clear_on_submit, min_lines, max_lines, .. } = &mut editor {
  *font = Some(fonts::FIRA_CODE.into());
  *line_numbers = true;
  *indent_guides = true;
  *wrap = true;
  *highlighter = markdown.clone();
  *style = TextAreaStyle::editor(&theme);
  *submit = SubmitMode::Never;
  *clear_on_submit = false;
  (*min_lines, *max_lines) = (30, 30);
}
```

- **Line numbers** (`line_numbers`) are right-aligned in a gutter left of the text; a wrapped line shows its number on its first row only. The number of the line with the caret is drawn in `gutter_current_color` while the field has focus. A click on a number selects that line with its newline, Shift+click extends the selection by whole lines.
- **Current line**: `style.current_line_color` (set by `TextAreaStyle::editor`) is drawn behind every row of the line with the caret while the field has focus.
- **Indent guides** (`indent_guides`) mark every `style.indent_width` columns of a line's leading whitespace (a tab counts four columns); blank lines continue the guides of the lines around them.
- **Wrapping** (`wrap`): off, long lines run on, the caret is followed sideways and a horizontal scrollbar appears; `scroll_at` takes the x part of a wheel delta (a horizontal wheel or touchpad); turning a vertical wheel with Shift held into a horizontal one is up to the application.
- **Scrollbars**: both can be dragged and their tracks pressed to page, without moving the caret or the focus; see [Scrollbars](scrollbar.md).
- **Colours** (`highlighter`): see below.

Layout and colours are cached per widget id between frames. Typing lays out only the hard line that changed and highlights from the first changed line until the highlighter's state matches the old one again. For a 32 KiB Markdown file (`a_32_kib_markdown_file_stays_fast` in `tests/text_editor.rs`, unoptimised test build) the first layout takes about 140 ms, a key press about 6 ms and a frame without changes about 1.5 ms; an optimised build is several times faster. A text area whose `min_lines` equals `max_lines` is not laid out to find its height.

### Syntax colours

`text_highlight::LineHighlighter` colours text one line at a time:

```rust
impl LineHighlighter for MyHighlighter {
  type State = MyState; // Clone + PartialEq: where the previous line left off
  fn start(&self) -> MyState { ... }
  fn highlight_line(&self, line: &str, state: &mut MyState, out: &mut Vec<StyledRange>) { ... }
}
```

Each `StyledRange` gives byte offsets in the line and a `SpanStyle` (color, bold, italic, underline, strikethrough); text without a range keeps the field's text color, later ranges win where they overlap. Bold and italic switch to the bold and italic face of the field's font where it has one (Fira Code and Liberation Mono have bold, no italic). The state must compare equal exactly when the rest of the text would come out the same; that is what lets an edit stop highlighting early. `TextHighlighter::highlight_all(text)` runs a highlighter over a whole text, for tests.

`MarkdownHighlighter` colours Markdown source: headings (bold), `*emphasis*`, `**strong**`, `~~strikethrough~~`, inline code, links and their targets, autolinks and HTML tags, list markers and task boxes, block quotes, rules, table pipes, code fences and HTML comments (dimmed, also over several lines). It looks at one line at a time, so emphasis that spans lines stays plain. `MarkdownSyntaxColors::psychotropic()` and `MarkdownSyntaxColors::from_theme(&theme)` give its colours. Lines inside a fenced code block go to a `FenceHighlighter` for the fence's language (`MarkdownHighlighter::new(colors).with_fences(my_syntect_fences)`); without one they are drawn in `code_block` color.

## Caret and input method

The caret is solid while typing and for half a second after the last key press, then blinks; after ten seconds without input it stays on. Settings are in `InteractionState::caret`; `interaction.next_caret_change(now)` tells a window when to draw the next blink, see [the event loop](../app_loop.md). `text_area::ime_cursor_area(&ui, &interaction)` returns the caret rectangle of the focused field so the input method's candidate window can open next to it (`GloomyWindow::update_text_input` does this).

## State and events

The widget holds only `value` and its settings. Cursor, selection, undo history and scroll offset live in `InteractionState::text_edits` under the widget's id, like focus and container scroll offsets. If the application changes `value` (for example to clear it), the editor follows on the next input event.

User edits are reported as `TextEvent`s:

```rust
for event in interaction.drain_text_events() {
  match event {
    TextEvent::Changed { id, text } => draft = text,
    TextEvent::Submitted { id, text } => send(text),
  }
}
```

`Submitted` carries the text as it was when submitted, even with `clear_on_submit`.

## Wiring input in a window

```rust
use gloomy_core::input::{InputEvent, Modifiers};
use gloomy_core::text_area::{handle_input_event, handle_pointer_event, scroll_at, PointerEvent};
use gloomy_core::clipboard::SystemClipboard; // feature "clipboard"

// Keyboard (keep the latest ModifiersState from on_modifiers_changed):
if let Some(ev) = InputEvent::from_winit(&key_event, modifiers) {
  if !handle_input_event(&mut ui, &mut interaction, &ev, &mut clipboard) {
    // Not used by a text field: Tab, Escape, your shortcuts...
  }
}
// IME (GloomyApp::on_ime enables it on the window):
if let Some(ev) = InputEvent::from_winit_ime(&ime) {
  handle_input_event(&mut ui, &mut interaction, &ev, &mut clipboard);
}
// Mouse:
handle_pointer_event(&ui, &mut interaction, PointerEvent::Down { pos, mods, time_ms });
handle_pointer_event(&ui, &mut interaction, PointerEvent::Move { pos });
handle_pointer_event(&ui, &mut interaction, PointerEvent::Up { pos });
// Wheel (positive dy scrolls towards the end):
scroll_at(&mut ui, &mut interaction, pos, Vec2::new(0.0, dy));
```

The older `handle_keyboard_event(root, interaction, key_event)` still works and now uses the same editor, but it has no modifier state, so selection, word jumps and shortcuts need `handle_input_event`.

## Keys

| Keys | Action |
|---|---|
| Typing, IME commit | Insert, replacing the selection |
| Left / Right | Move by character; with Ctrl (or Alt) by word |
| Up / Down | Move by visual line, keeping the column |
| Home / End | Start / end of the visual line; with Ctrl the whole text |
| PageUp / PageDown | Move by a page of lines |
| Shift + any move | Extend the selection |
| Backspace / Delete | Delete a character; with Ctrl a word |
| Ctrl+A | Select all |
| Ctrl+C / Ctrl+X / Ctrl+V | Copy / cut / paste (also Ctrl+Insert, Shift+Delete, Shift+Insert) |
| Ctrl+Z / Ctrl+Y, Ctrl+Shift+Z | Undo / redo (typing is undone word by word) |
| Enter | Submit or newline, per `submit` |
| Tab, Escape | Not used; left to the application |

On macOS, Command takes the place of Ctrl for shortcuts.

Mouse: click places the cursor, Shift+click extends the selection, double-click selects a word, triple-click the whole line, and dragging selects. A right-click menu with Copy and Select all comes from `text_area::context_menu_at` (see [overlays](../overlays.md#context-menu)).

## Clipboard

Editing functions take a `&mut dyn Clipboard`. `MemoryClipboard` keeps text in memory (tests, headless). With the `clipboard` feature of `gloomy-core` (on by default in `gloomy-app`), `SystemClipboard` uses the operating system clipboard through `arboard`, including Wayland via the data-control protocol, and falls back to memory when no clipboard is reachable.

## Testing

`GloomyDriver` has helpers that go through the same functions: `type_text`, `press`, `press_chord("ctrl+a")`, `click_at`, `multi_click_at`, `drag`, `scroll_at`, `selection`, `cursor`, `submitted` and `text_events`, and a `clipboard` field. See `crates/gloomy-driver/src/editing.rs` and `tests/chat_widgets.rs`.
