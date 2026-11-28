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
| `min_lines` / `max_lines` | 1 / 8 | Height range in lines; longer text scrolls. |
| `submit` | `Enter` | `Enter` (Shift+Enter = newline), `ShiftEnter`, `CtrlEnter` (Cmd on macOS) or `Never`. |
| `clear_on_submit` | `true` | Empty the field after submitting. |
| `read_only` | `false` | Allow selection and copy, block edits. |
| `width` / `height` | `None` | Fixed size; otherwise the layout decides the width and the line count the height. |
| `style` | dark defaults | `TextAreaStyle`: idle/focused box, text, placeholder, cursor, selection and scrollbar colors, padding, line height. `TextAreaStyle::from_theme` derives one from a `Theme`. |

Inside a `Column` with `align_items: Stretch`, or as a flexible child of a `Row`, the text area wraps at the width it is given and its parent grows with it. `compute_layout` picks up text changes on its own; calling `ui.mark_dirty()` first is no longer needed (it is still accepted).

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
