# Changelog

All notable changes to Gloomy are listed here, newest first. Entries marked **Breaking** need changes in programs that use Gloomy.

## 0.3.3 - 2026-12-01

### Added

- Scrollbars can be dragged, as in any desktop program. Grab the handle (the thumb) of a scrolling area, a long list or a text box and move it: the content follows, in proportion to how far you move it. The drag keeps going when the mouse leaves the scrollbar or the window, and ends when you let go of the button, wherever that is; past the ends the content stops at its beginning or its end. Until now the handle only showed where you were.
- A click on the scrollbar beside the handle moves the content by a page towards the click. Holding the button down keeps paging, after a short pause, until the handle reaches the mouse.
- A scrollbar shows when the mouse is over it: the handle gets thicker and a faint track appears along the whole bar. While it is being dragged it is drawn brighter still. At rest it stays as thin as before.
- Scrolling areas made of ordinary containers now show a scrollbar too, when what they hold does not fit, both up and down and sideways.
- The handle is never shorter than 24 pixels, so it stays easy to grab even in a list of thousands of entries, and its size and place always reflect the whole list, not only the part on screen.
- Scrollbars work at every zoom: they grow with the window's zoom, and a click lands on the bar that is drawn under the mouse.

### Changed

- The mouse wheel stops at the end of a scrolling container's content instead of scrolling on into empty space; the wheel, dragging and programs that set a scroll position themselves all keep to the same limits.
- The mouse pointer stays an arrow over scrollbars and while one is dragged.
- The handle of a text box's scrollbar is at least 24 pixels long (it was 16), like the others.

## 0.3.2 - 2026-11-30

### Added

- A window can zoom its whole content, the way a web browser zooms a page: a program can make everything larger or smaller, for example when the user presses Ctrl and + or Ctrl and -, on top of the size the computer's display settings already give (`GloomyWindow::set_zoom`). Text is drawn anew at the new size and stays sharp; buttons, icons and pictures grow with it. The layout sees a correspondingly smaller (or larger) window, so screens that adapt to small windows adapt to a large zoom the same way. Mouse clicks land on what is drawn under the pointer at every zoom, and the input method's window for Chinese, Japanese and other languages stays next to the text cursor. A program can find out how large the window is without the zoom (`GloomyWindow::unzoomed_size`), for example to stop zooming before its layout gets too cramped. See docs/app_loop.md, "Zoom".
- A notification that is already shown can get a new text and its full time again, in its place and without sliding in a second time (`ToastQueue::update`), for a value that changes while it is shown, such as a zoom level pressed up and down.

## 0.3.1 - 2026-11-30

### Added

- Loading signs that really turn: a small ring whose arc runs round and grows and shrinks as it goes, smooth and sharp at every size. It can stand on its own (`Widget::spinner`) or sit inside any text, a button, a message or a notification, wherever an icon could go (`spinner::GLYPH`). Until now the only loading sign was a picture of a ring with a gap, which never moved. See docs/widgets/spinner.md.
- A window draws extra frames only while a spinner is actually on screen, about 60 a second, and goes back to sleep as soon as none is shown, also when it is scrolled out of view. Spinners move at the same speed however fast the computer draws, and tests and screenshots can fix the moment they show.
- People who prefer less motion (`GLOOMY_REDUCED_MOTION=1`) see a still ring with three dots in it instead, and no extra frames are drawn.
- A program can make spinners faster or slower, thicker or thinner, give them a faint full ring to run on, or draw fewer frames a second for them (`SpinnerStyle`).
- Arcs (part of a ring, with rounded ends) can be drawn as shapes (`PrimitiveRenderer::draw_arc`).

### Changed

- The icon font has one more character, an empty one that the spinner uses; the icons look the same as before.

## 0.3.0 - 2026-11-30

### Added

- Text areas can work as a small editor for files: line numbers on the left (a click on a number selects that line), a soft background on the line with the text cursor, faint guides that show how far lines are indented, and long lines that run on and scroll sideways instead of wrapping. See docs/widgets/text_area.md, "Editing files".
- Coloured text in text areas: a program can colour what is typed, line by line (`text_highlight::LineHighlighter`, set as the text area's `highlighter`). Gloomy comes with one for Markdown that colours headings, bold and italic text, code, links, lists, quotes, code blocks and comments; the lines of a code block can be coloured in their own language by the program (for example with syntect).
- The Fira Code font comes with Gloomy, for code and editors (`fonts::FIRA_CODE`, regular and bold). A program can also make it the font of all code in its windows, in messages as well as in editors (`fonts::set_mono_family`). Its joined signs for `->` or `!=` (ligatures) are not shown: Gloomy draws one character at a time, so they appear as their separate characters.
- Long texts stay quick to edit: a text area keeps its layout and colours between frames and, after a key press, lays out and colours again only the line that changed. A 32 KiB file takes a few milliseconds per key press instead of re-doing the whole text.

### Changed

- **Breaking**: `Widget::TextArea` has five more fields (`font`, `wrap`, `line_numbers`, `indent_guides`, `highlighter`) and `TextAreaStyle` six more (`current_line_color`, `gutter_color`, `gutter_current_color`, `gutter_background`, `indent_guide_color`, `indent_width`). Programs that create them with `Widget::text_area(id)`, `TextAreaStyle::from_theme` or `..Default::default()`, or match them with `..`, need no change; programs that write out every field add the new ones. RON files are unaffected (all new fields have defaults).
- `FontFace::is_mono()` is also true for Fira Code, and `FontFace::bolder()` turns Fira Code into Fira Code Bold.
- The height of a text area in a layout now takes its font, line numbers and wrapping into account (`text_area::measure_text_area`); `text_area_height` and `text_area_layout` are unchanged for code that calls them.

## 0.2.0 - 2026-11-29

### Added

- Pictures that a program has in memory can be shown, not only picture files: a thumbnail it made, an image that arrived over the network, a screenshot pasted from the clipboard. The program hands the picture to Gloomy under a name (`images::insert`, or `images::insert_encoded` for PNG or JPEG bytes) and an image widget shows it by that name. A picture can be replaced under the same name, and removed again when it is no longer needed. See docs/widgets/overview.md.
- Paste can bring pictures and files: the clipboard now also answers whether it holds a picture (for example a screenshot, or an image copied in a web browser) and which files were copied in a file manager (`Clipboard::get_image`, `Clipboard::get_files`).
- Five more icons: a paperclip, a camera, a picture, a crossed-out eye and a "show larger" arrow (`Icon::Paperclip`, `Camera`, `Image`, `EyeOff`, `Maximize2`).
- Files dragged onto a window are reported to the program: while they are over the window, when the drag leaves, and when they are dropped (`GloomyApp::on_file_drop`). This works on Windows and X11; on Wayland the window system library Gloomy uses does not support dragging files yet.

### Changed

- **Breaking**: `MemoryClipboard` has two more fields (`image` and `files`). Programs that build one with all its fields written out add `..MemoryClipboard::default()`.

## 0.1.0 - 2026-11-29

The first release on crates.io: `gloomy` (everything), and its parts `gloomy-core`, `gloomy-app`, `gloomy-driver` and the `gloomy-designer` tool.

### Added

- Keycaps: a key or shortcut can be shown as a small rounded box with a thin border, like the keys on a keyboard, for hints such as "press Y" or "Esc stops". Write `<kbd>Y</kbd>` in rich text (labels, buttons) or in Markdown (messages, tooltips, notifications); the box takes the color of the text around it. Menu entries can show their shortcut this way on the right (`MenuItem::with_keys`), and `kbd::label` makes a label of one keycap. See docs/rich_text.md.
- A notification can carry a button of its own, such as "Show" or "Undo", that reports an action to the application (`ToastQueue::push_with_action`), and notifications can be removed by that action (`dismiss_action`).

- Icons: about 120 icons from the Lucide set come with Gloomy, for buttons, tabs, lists, status lines and messages (`icons::Icon`, `icons::icon_label`). They take the color of the text around them and stay sharp at every size. An icon can go into any text, a button's label, a tab's title, a message or a notification, or stand on its own. Tabs can show an icon before their name (`TabBarItem::with_icon`). The icons are free to use (ISC license, included); docs/icons.md shows all of them and how to add more.
- Animations: things on screen can now move smoothly instead of jumping, for example a button that changes color, a card that fades and slides in, or a dot that pulses while work is going on (`animation::Animator` with easing curves and springs). Any area of the screen can be faded and moved as a whole, and clicks follow it (`animation::Effect`). A window only draws extra frames while something actually moves. Animations run on a clock the application controls, so screenshots and recorded demos come out the same every time. People who prefer less motion can switch all of it off with `GLOOMY_REDUCED_MOTION=1`; see docs/animation.md.
- Notifications slide in from the edge of the window with a little bounce and slide out when they expire.
- A working tab can pulse: a soft glow around its status dot (`TabBarItem::with_pulse`).
- Popovers: a small card that opens right next to the button or status line entry that opened it, without darkening the rest of the window, for choosing something on the spot (`overlay::popover_layer`). It opens above or below its anchor, flips when there is no room, and closes when you click elsewhere.

- Emoji, Chinese, Japanese and Korean text and many symbols now appear instead of empty boxes. Gloomy looks for suitable fonts installed on the computer (such as Noto Color Emoji or Noto Sans CJK) and uses them for the characters its built-in fonts lack. Emoji appear in color when a color emoji font is installed. Applications can also ship their own fallback fonts so text looks the same everywhere (`fonts::add_fallback_font`), or switch the search off (`GLOOMY_SYSTEM_FONTS=0`).
- Windows can now be woken from a background task, for example when a message arrives from a server, so the new content appears right away (`GloomyApp::waker`).
- The text cursor in text fields blinks. It stays solid while you type, starts blinking half a second after you stop, and stops blinking after ten seconds without input.
- The input method window for Chinese, Japanese and other languages opens right next to the text cursor instead of in a corner of the screen.
- The mouse pointer changes shape: a text cursor over text fields and text you can select, a pointing hand over links and buttons.
- Chat messages can be shown as bubbles that are only as wide as their text: short messages get small bubbles (for example on the right for the user's own messages), long ones wrap at a chosen share of the width (`Markdown` settings `fit_width` and `max_width_fraction`).
- Text can be selected across several chat messages at once: drag from one message into another, then copy with Ctrl+C; the messages are copied in order. Ctrl+A selects the whole conversation.
- The conversation can be scrolled with the keyboard once you have clicked into it: Page Up and Page Down by a page, Home to the start, End to the newest message, and the arrow keys a little at a time.
- Tooltips: short help texts that appear next to the mouse pointer when it rests on a button for a moment (`overlay::Tooltips`).
- A right-click menu for text, with "Copy", "Select all" and "Copy code block" (`overlay::ContextMenu`, `text_area::context_menu_at`).
- Links in messages can be opened in the web browser when the application chooses to (`links::open_url`). Only web and e-mail links are accepted, and nothing is ever opened automatically.
- The chat demo shows the new features: an emoji in a message, narrow message bubbles on the right, a tooltip on the Send button, a right-click menu, and replies that arrive from a background task.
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

- A label or button that shows only an icon now draws the icon exactly in its middle: the visible shape of the icon is centred, not the square it is drawn in, and not on a line of text. Icon-only buttons and icons placed in larger boxes no longer sit too high or lean to one side. An icon next to text stays aligned with the text as before.
- A button now takes the width and height it is given. Before, a button inside a row or column ignored its own size and guessed one from the length of its text, so buttons with formatted text came out far too wide. Buttons without a size of their own are sized as before.
- Formatted text in a button is centred by its real width (it used to be estimated, which put bold or wide text off centre), and text set in a smaller size with `<size>` is centred vertically for that size. A button's bold font is kept when its label uses formatting.
- **Breaking:** new fields for keycaps and buttons in notifications and menus: rich text styles have `kbd`, text runs (`text_layout::Run`) have `pad`, run paints (`paint::RunPaint`) have `keycap`, notifications (`Toast`) have `action` and menu entries (`MenuItem`) have `keys`. Code that builds them field by field must add these; `TextStyle::default()`, `Run::new`, `RunPaint::color`, `MenuItem::new` and `ToastQueue::push` are not affected.

- Notifications now slide in instead of appearing at once. Programs that redraw only on demand should draw the next frame while `ToastQueue::is_animating()` is true (as they do for eased scrolling); with `animate` switched off notifications appear in place as before.
- **Breaking:** the interaction state has a new part for fades and moves (`effects`), tab entries (`TabBarItem`) have two new settings (`icon`, `pulse`), and notifications (`Toast`) know their age (`age`). Code that builds them field by field must add these; `InteractionState::new()`, `default()` and `TabBarItem::new()` are not affected.
- The icon font is part of the font table from the start, right after the six text faces, so the first font an application registers now gets index 7 instead of 6. Programs that look fonts up by name, as intended, are not affected.

- **Breaking:** windows no longer redraw continuously. A window now draws a new picture only after input, when a timer the application set runs out, when the application asks for the next frame, or when a background task wakes it. When nothing changes, the application uses no processor time. Programs that animate something must ask for the next frame (`GloomyWindow::request_redraw`) or set a timer (`redraw_at`, `redraw_after`); programs that receive data in the background should wake the window (`GloomyApp::waker`).
- **Breaking:** the Markdown widget has two new settings (`fit_width`, `max_width_fraction`). Code that spells out every setting of a Markdown widget must add them; files and code that leave settings out are not affected.
- **Breaking:** font faces (`FontFace`) can now also be fonts the application added (`FontFace::Custom`). Programs that handle every kind of face in a `match` must add a case for it.
- **Breaking:** the interaction state has new parts for the blinking cursor and for selections across messages (`caret`, `list_selections`). Code that builds an `InteractionState` field by field must add them; `InteractionState::new()` and `default()` are not affected.
- **Breaking:** text in Markdown messages inside a scrolling message list is now selected for the whole list (it can span messages) and kept in `list_selections` instead of `text_selections`.
- Layouts now notice every change on their own. Before, after changing text or adding widgets, programs had to call `mark_dirty()` first or parts of the screen kept their old positions; the call is no longer needed and does no harm.
- Messages in a long conversation that change while scrolled out of view are now measured again automatically, so the list no longer needs to be told about them (`invalidate`).
- Fonts added with `add_font` are now measured with their own letter widths, so text in them wraps at the right place (it used to wrap as if it were set in Liberation Sans). Drawing text in such a font no longer risks a crash, and the font works in dialogs and pop-ups too.
- **Breaking:** there are new kinds of widgets (`TextArea`, `Markdown`, `VirtualList`, `TabBar`). Programs that handle every kind of widget in a `match` must add cases for them (or a catch-all).
- **Breaking:** rich text styles (`TextStyle`) have new settings (strikethrough, monospace, background, link). Code that spells out every setting must add them or end with `..Default::default()`. Saved styles in RON files still load.
- **Breaking:** text fields now keep their cursor and selection in the interaction state; key presses for text fields should go through `handle_input_event` (the old `handle_keyboard_event` still works for plain typing).
- The built-in font was always Liberation Sans, although the file was named "Inter". The file now carries its real name and its license is included.
- Text inside scrolling areas whose size changes often (such as a growing text box) no longer uses more and more graphics memory.

### Fixed

- In text with color markup, a character taken from a fallback font (an emoji, a Chinese character, an icon) no longer overlaps the character after it. The space after it was measured with the wrong font.

- A notification shown on top of a dialog now covers the dialog completely. Before, the dialog's text (button labels, for example) showed through the notification. In general, whatever lies on top now hides everything underneath, text included: dialogs hide everything behind them, an open drop-down list or date picker hides the text below it, and later notifications, tooltips and menus hide earlier ones.
- The "Jump to latest" button of a scrolling list now covers the list's text instead of letting it show through, and it only appears in lists that follow their newest entry (such as a conversation). Lists that are read from the top, such as a list of changes in a dialog, no longer show a "Jump to latest" button that did nothing.
- Images inside dialogs are now shown; before, they were hidden behind the dialog's background.
- Drop-down lists and date pickers inside dialogs now open; before, they stayed closed.
- The application no longer slows down and uses more and more memory the longer a window stays open. Shapes drawn for earlier pictures were kept and sent to the graphics card again with every new picture.

- The short tag names in rich text that the documentation promises, `<c="#hex">`, `<s="20">` and `<f="name">`, now work. Before, text using them was shown with its tags instead of in color.
- Rows and columns without a fixed size now take the room of all their children together, not just of the largest one, so content nested in them no longer overlaps what comes after.
- Email fields with the `Email` validation rule now accept valid addresses. Before, the rule's pattern was itself invalid, so every email address was reported as an error.
