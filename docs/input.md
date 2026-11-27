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
- `text_area::scroll_at(&mut ui, &mut interaction, pos, delta)` scrolls the innermost text area, `VirtualList` or scrollable container under the pointer.

Text fields report changes and submits as `TextEvent`s; read them with `interaction.drain_text_events()`.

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
