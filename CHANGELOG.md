# Changelog

All notable changes to Gloomy are listed here, newest first. Gloomy is in early development and has no releases yet, so everything is under "Unreleased". Entries marked **Breaking** need changes in programs that use Gloomy.

## Unreleased

### Added

- A tab bar (`TabBar`) for switching between agents or sessions. Each tab can show a colored status dot (working, needs attention, failed, done), a badge such as an unread count, and a close button. Long names are shortened with "…".
- Pop-up notifications ("toasts") that appear in a corner and disappear on their own, and confirmation dialogs that dim the rest of the window. Both are drawn above everything else, so text underneath no longer shows through.
- A chat client example (`chat_demo`) that combines all of the above in the Psychotropic theme. It can also save a picture of itself without opening a window.
- A fast scrolling list for long conversations (`VirtualList`). Only the messages on screen are drawn, so thousands of messages scroll smoothly. While new text arrives the list keeps showing the newest message; when you scroll up to read, it stays where you are and offers a "Jump to latest" button. Messages above that change size no longer make the view jump.
- Markdown display (`Markdown`). Replies written in Markdown appear formatted: headings, bold and italic, code, links, bullet, numbered and checkbox lists, quotes, tables and code blocks. Code blocks can be colored by a syntax highlighter supplied by the application. When a reply arrives piece by piece, only the newest part is processed again, so long replies stay fast. Text in a reply can be selected with the mouse and copied.
- A multi-line text box (`TextArea`) for writing messages. It wraps long lines, grows as you type up to a set number of lines and then scrolls, shows a placeholder while empty, and sends the message on Enter (Shift+Enter starts a new line; Ctrl+Enter or Shift+Enter can be chosen instead). It supports selecting with keyboard and mouse (double-click selects a word, triple-click a line), copy, cut and paste, undo and redo, word-by-word movement, and input methods for languages such as Chinese and Japanese.
- Single-line text fields (`TextInput`) now have a movable cursor, text selection, undo and redo, copy and paste, and report Enter as "submitted".
- Windows can receive input method (IME) text through the new `on_ime` callback.
- Applications can give their window an icon (`with_window_icon`) and an application id (`with_app_id`), which Linux desktops use to show the right name and icon in the task bar.
- Keyboard shortcuts for applications: bind key combinations such as `ctrl+k` or `shift+tab` to named actions with `Shortcuts` and look up which action a key press means.
- Copy and paste can use the system clipboard on Linux (X11 and Wayland), Windows and macOS when Gloomy is built with the `clipboard` feature. Without it, an in-memory clipboard keeps copy and paste working inside the application.
- A new built-in color theme, "Psychotropic": a near-black dark theme with warm khaki accents that matches the psychotropic.nvim editor colorscheme. It is available in code and as `themes/psychotropic.ron`.
- Colors can be written as the usual hex codes (`#f9cb52`) with `srgb_hex`, which converts them so they appear exactly as in design tools and editors.
- Bold, italic and monospace text. Gloomy now ships the complete Liberation Sans family and Liberation Mono, so `<b>`, `<i>` and the new `<code>` tag in rich text really change the font. The new `<strike>` tag crosses text out.
- Screenshots can be pinned to a specific graphics adapter with the `WGPU_ADAPTER_NAME` environment variable (for example `llvmpipe`), so they look identical on every machine.

### Changed

- **Breaking:** there are new kinds of widgets (`TextArea`, `Markdown`, `VirtualList`, `TabBar`). Programs that handle every kind of widget in a `match` must add cases for them (or a catch-all).
- **Breaking:** rich text styles (`TextStyle`) have new settings (strikethrough, monospace, background, link). Code that spells out every setting must add them or end with `..Default::default()`. Saved styles in RON files still load.
- **Breaking:** text fields now keep their cursor and selection in the interaction state; key presses for text fields should go through `handle_input_event` (the old `handle_keyboard_event` still works for plain typing).
- The built-in font was always Liberation Sans, although the file was named "Inter". The file now carries its real name and its license is included.
- Text inside scrolling areas whose size changes often (such as a growing text box) no longer uses more and more graphics memory.

### Fixed

- The short tag names in rich text that the documentation promises, `<c="#hex">`, `<s="20">` and `<f="name">`, now work. Before, text using them was shown with its tags instead of in color.
- Rows and columns without a fixed size now take the room of all their children together, not just of the largest one, so content nested in them no longer overlaps what comes after.
- Email fields with the `Email` validation rule now accept valid addresses. Before, the rule's pattern was itself invalid, so every email address was reported as an error.
