# Input: events, shortcuts, clipboard

## InputEvent

winit's `KeyEvent` cannot be created outside winit, which makes it unusable in tests. Gloomy's editing widgets take `gloomy_core::input::InputEvent` instead:

- `InputEvent::Key { key, mods, text }`: a key press with `Key` (a lowercase `Character`, or `Enter`, `Tab`, arrows, `Home`, `PageUp`, `F(n)` ...), `Modifiers` (`shift`, `ctrl`, `alt`, `logo`) and the text the key types, if any.
- `InputEvent::Text(s)`: committed text from an input method.
- `InputEvent::Preedit { text, cursor }`: an input method's composition in progress; empty text ends it.

Convert from winit with `InputEvent::from_winit(&key_event, modifiers_state)` and `InputEvent::from_winit_ime(&ime)`; build them directly in tests with `InputEvent::key(Key::Enter, Modifiers::SHIFT)` or `InputEvent::typed('a')`. `Modifiers::command()` is Command on macOS and Ctrl elsewhere. `GloomyApp::on_ime` enables IME on the window and delivers its events.

## Routing

- `text_area::handle_input_event(&mut ui, &mut interaction, &event, &mut clipboard)` sends an event to the focused `TextArea` or `TextInput`. It returns `false` for events the field does not use (Tab, Escape, unknown shortcuts), so the application can handle them.
- `text_area::handle_pointer_event(&ui, &mut interaction, PointerEvent::{Down, Move, Up})` handles clicks, multi-clicks and drag selection in text fields and in `Markdown` widgets that have an id; pressing on one focuses it.
- `text_area::scroll_at(&mut ui, &mut interaction, pos, delta)` scrolls the innermost text area, `VirtualList` or scrollable container under the pointer, no further than its content goes.
- Scrollbars come first in `handle_pointer_event`: a press on one drags its thumb or pages, and it keeps the pointer until the release. See [Scrollbars](widgets/scrollbar.md).

Text fields report changes and submits as `TextEvent`s; read them with `interaction.drain_text_events()`.

Pressing on a message in a `VirtualList` focuses the list; with the list focused, `handle_input_event` copies the selection across messages (Ctrl+C), selects the whole transcript (Ctrl+A) and scrolls with PageUp, PageDown, Home, End and the arrow keys. See [VirtualList](widgets/virtual_list.md#selecting-and-copying-messages).

## Mouse cursor, right-click menu, links

- `cursor::cursor_icon_at(&ui, overlay, &interaction, pos)` returns the cursor shape for a point (I-beam, pointing hand or arrow); `GloomyWindow::set_cursor_icon` applies it.
- `text_area::context_menu_at` and `handle_context_action` provide Copy, Select all and Copy code block for a right click; `overlay::ContextMenu` draws the menu. See [overlays](overlays.md#context-menu).
- Links in Markdown are reported as `"{id}:link:{url}"` actions. `links::open_url(url)` opens `http`, `https` and `mailto` links in the browser when the application decides to; Gloomy never opens anything by itself.
- `Modifiers::COMMAND` is the platform's shortcut modifier on its own (Command on macOS, Ctrl elsewhere), handy for building shortcut events.

## Input method placement

`text_area::ime_cursor_area(&ui, &interaction)` returns the caret rectangle of the focused text field (window coordinates). `GloomyWindow::update_text_input(&ui, &interaction)` enables the input method while a text field has focus and moves its candidate window to the caret; call it after each layout.

## Shortcuts

`Shortcuts` maps key chords to action names, for application-level keys that should work whatever has focus:

```rust
let mut keys = Shortcuts::new();
keys.bind("ctrl+k", "palette")?;
keys.bind("shift+tab", "prev_agent")?;
keys.bind("cmd+enter", "send")?;      // Command on macOS, Ctrl elsewhere
// On each key event:
if let Some(action) = keys.action_for(&event) {
  run(action);
} else {
  handle_input_event(&mut ui, &mut interaction, &event, &mut clipboard);
}
```

Chords are written `modifier+...+key` with the modifiers `ctrl`, `shift`, `alt`, `super` and `cmd`; keys use the names of `Key` (`enter`, `tab`, `page_up`, `f5`, `plus` for `+`, or a single character). Matching requires exactly the given modifiers. `chord_for(action)` returns the chord to show in menus.

## Clipboard

Editing takes a `&mut dyn Clipboard`. `MemoryClipboard` stores text in memory (tests, headless use). `SystemClipboard` (cargo feature `clipboard` of `gloomy-core`, on by default in `gloomy-app`) uses the operating system clipboard through `arboard` on X11, Wayland (data-control protocol), Windows and macOS, and falls back to memory when no clipboard can be opened.

Besides text, `get_image` returns a picture on the clipboard as RGBA pixels (`ClipboardImage`) and `get_files` the files copied in a file manager; both are empty for clipboards that cannot hold them. An application that takes pictures or files on paste asks for them when Ctrl+V reaches it and falls back to text otherwise. `MemoryClipboard`'s `image` and `files` fields stand in for them in tests.

## Dropping files

`GloomyApp::on_file_drop` gets a `FileDrop` for each file dragged over a window (`Hovered`), when the drag leaves (`Cancelled`) and for each file dropped (`Dropped`). Windows and X11 deliver them; winit 0.29 has no drag and drop on Wayland, so offer another way there (a file picker, paste).
