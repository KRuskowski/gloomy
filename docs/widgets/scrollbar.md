# Scrollbars

Scrollable containers, [`VirtualList`](virtual_list.md)s and [text areas](text_area.md) show a scrollbar on each side their content overflows, and the scrollbars work the way they do in a desktop application:

- **Drag the thumb.** The content follows the pointer in proportion: moving the thumb a quarter of the way down the track shows the content a quarter of the way down. The point where the thumb was grabbed stays under the pointer.
- **The bar keeps the pointer.** Once the thumb is grabbed, the drag goes on when the pointer leaves the bar or the window, and ends when the button is released, wherever that is. Past either end of the track the content stops at its start or its end.
- **Press on the track.** A press beside the thumb scrolls by a page (90 % of what is in view) towards the pointer. Holding the button pages again after 400 ms, then 20 times a second, until the thumb reaches the pointer; it pauses while the pointer is off the track and goes on when it comes back.
- **Pointing and holding show.** Pointed at, the thumb gets twice as thick and a faint track shows along the whole bar; while it is held it is drawn stronger still. At rest only the thin thumb shows.
- **A thumb that can be grabbed.** The thumb is as long as the visible share of the content, but never shorter than 24 logical pixels (`scrollbar::MIN_THUMB`), so it stays easy to grab in a list of thousands of rows. Its length and position come from the whole content: a `VirtualList`'s total height, not the items on screen.
- **Zoom.** All sizes are logical pixels: bars grow with the window's [zoom](../app_loop.md#zoom), and a press lands on the bar that is drawn under the pointer.
- **Keys and wheel are unchanged.** The wheel (`text_area::scroll_at`) and offsets the program sets use the same offsets and the same limits as dragging, so they always agree. The wheel now also stops at the end of a scrollable container's content, not only at its start.

| Widget | Vertical bar | Horizontal bar | Offset kept in |
|---|---|---|---|
| `Container` with `scrollable: true` and an `id` | a 10 px strip along the right edge | a 10 px strip along the bottom edge | `InteractionState::scroll_offsets[id]` |
| `VirtualList` | its 10 px scrollbar gutter | (none) | the list's `state` |
| `TextArea` | a 12 px strip along the right edge | with `wrap: false`, a strip along the bottom | `InteractionState::text_edits[id]` (`scroll_y`, `scroll_x`) |

A container's content is the space up to the right and bottom edges of its furthest children, plus its padding (`scrollbar::content_size`); it can scroll by the difference to its own size (`scrollbar::max_scroll`). Containers whose content fits show no bars. Container bars lie over the content (like overlay scrollbars) in a grey that shows on light and dark backgrounds; list and text area bars take their style's `scrollbar_color`, and a transparent color hides the bar and turns it off.

## Wiring

Nothing beyond what text fields and lists already need:

- `hit_test` reports a bar under the pointer as `scrollbar:v:<id>` or `scrollbar:h:<id>` (`scrollbar::action`, `scrollbar::parse_action`). The bar covers what lies under it. An application that sets `interaction.hovered_action` from `hit_test` on mouse moves gets the hover look; one that runs its own action on every hit can ignore these, as unknown actions.
- `text_area::handle_pointer_event` handles presses, moves and releases on bars before anything else (text selection, caret placement). While a bar is held, every move goes to it and nothing else, wherever the pointer is. `interaction.active_action` names the held bar.
- `cursor::cursor_icon_at` shows the arrow over bars and during a drag.
- Paging repeats on a timer: while a track is held, `scrollbar::next_repeat(&interaction)` says when to send the pointer position again as `PointerEvent::Move`. `GloomyApp` does this by itself: the renderer reports the time (`GloomyRenderer::scroll_repeat_at`) and the window sends the last pointer position to `on_cursor_move` again at that moment, before drawing the frame. An application with its own event loop does the same with `next_repeat`.
- If the application keeps `interaction.is_pressed` up to date (`set_pressed` on button down and up), a release it saw ends a drag even if the release never reached `handle_pointer_event`.

A `VirtualList` takes the offset a drag asks for at its next layout (`compute_layout`), because `handle_pointer_event` only borrows the tree; dragging jumps there without easing. Dragging up leaves the end of a list that follows its end (`stick_to_bottom`), dragging to the end follows it again, as with the wheel.

`scrollbar::find_bar(&ui, &interaction, id, Axis::Vertical)` returns a bar's geometry in window coordinates (track, thumb, offsets), for tests and for applications that draw something next to it.

## Testing

`GloomyDriver::drag`, `mouse_down`, `mouse_move`, `mouse_up` and `click_at` go through `handle_pointer_event`, so they drive bars like a user. See `tests/scrollbars.rs`: dragging in proportion, stopping at the ends, paging, capture outside the window, a list of 5000 rows, a text area, a horizontal bar, hit testing at 150 % zoom, and the look when pointed at and held. The repeat timing is unit tested on an explicit clock in `crates/gloomy-core/src/scrollbar.rs`.
