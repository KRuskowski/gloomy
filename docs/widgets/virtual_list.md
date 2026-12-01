# VirtualList

`Widget::VirtualList` is a scrolling column of arbitrary widgets built for long, growing content such as a chat transcript or a log. Only the items inside the viewport are laid out and drawn, so thousands of messages cost about as much as the dozen on screen.

![VirtualList snapshot](../../tests/snapshots/transcript.png)

## Usage

```rust
use gloomy_core::{Theme, VirtualListStyle, Widget};

let mut log = Widget::virtual_list("transcript", Vec::new());
if let Widget::VirtualList { flex, padding, spacing, style, .. } = &mut log {
  *flex = 1.0;
  *padding = 4.0;
  *spacing = 8.0;
  *style = VirtualListStyle::from_theme(&Theme::psychotropic());
}

// Later, as messages arrive:
if let Some(Widget::VirtualList { items, .. }) = find_list(&mut ui) {
  items.push(message_widget(&msg));                 // a new message
  *items.last_mut().unwrap() = message_widget(&msg); // a reply growing
}
```

Items can be any widget: a `Markdown`, or a `Container` column with a header label and a `Markdown` body. Each item gets the list's inner width (list width minus padding and a 10 px scrollbar gutter) and is as tall as it needs at that width (`layout_engine::measure_height`).

| Field | Default | Meaning |
|---|---|---|
| `items` | `[]` | The widgets, top to bottom. |
| `spacing` | 8 | Gap between items. |
| `padding` | 0 | Space around the items. |
| `stick_to_bottom` | `true` | Follow the end while content grows, until the user scrolls up. |
| `style` | dark defaults | `VirtualListStyle`: background box, scrollbar color, and the jump pill's colors and label. |
| `width` / `height` / `flex` | | Size, as for other widgets; usually `flex: 1.0` in a column. |

`virtual_list::find_list_mut(&mut root, id)` finds a list in a tree.

## How it stays fast and stable

- **Height cache.** Every item is measured once at the current width and the height is cached in the widget's `state` (`VirtualListState`). A width change re-measures everything.
- **Fresh where it matters.** Items that were on screen in the last layout, and the last item, are re-measured every layout, so a message that is streaming in or changes while visible always has the right height. Every item also has a fingerprint of what decides its height (texts, sizes, children); an item whose fingerprint changed is re-measured too, even far out of view, so applications do not need to call `state.invalidate(i)`. It is still there (with `invalidate_all()`) for changes the fingerprint does not see, such as a different font size inside a `MarkdownStyle`.
- **Stable scroll position.** When an item above the viewport changes height, the scroll offset moves by the same amount, so the message you are reading does not jump.
- **Stick to bottom.** While attached, the list shows the end of the content and follows it as items grow or arrive. Scrolling up detaches; scrolling back to the end re-attaches. While detached, a "Jump to latest" pill appears at the bottom; clicking it re-attaches. `state.unseen_items()` counts items added since the view was last at the bottom.
- **Smooth scrolling.** Wheel scrolling is applied immediately until the application calls `gloomy_core::tick(&mut ui, dt)` once per frame; from then on scrolling eases towards its target, and `tick` returns `true` while still moving.

Because layout needs it, the list's scroll state lives in the widget (`state`), like `ListView`'s offset, and not in `InteractionState`. Keep the list widget between frames and change `items` in place, or move `state` into the new widget when you rebuild the tree.

## Input

- Mouse wheel: `text_area::scroll_at(&mut ui, &mut interaction, pos, Vec2::new(0.0, dy))` scrolls the innermost list (or text area, or scrollable container) under the pointer. Positive `dy` moves towards the end.
- Scrollbar: the thumb in the gutter can be dragged and the track pressed to page, through `text_area::handle_pointer_event`; the thumb's size and position come from the whole list (`state.content_height()`), at least 24 px long however many items there are. See [Scrollbars](scrollbar.md).
- The pill: `hit_test` reports `virtual_list::jump_action(id)` (`"{id}:jump_to_latest"`) over it; put that in `interaction.clicked_id` and call `handle_interactions`, as for other widgets, or call `state.jump_to_latest()` directly.
- Other calls on `VirtualListState`: `scroll_by(dy)`, `scroll_to_item(i, spacing, padding)`, `at_bottom()`, `max_scroll()`, `visible_range()`, `item_height(i)`.
- Hit testing, text fields and pointer events reach widgets inside visible items.

`compute_layout` picks up changed items on its own; `ui.mark_dirty()` is no longer needed.

## Selecting and copying messages

The Markdown widgets inside the items are selectable as one text, with or without ids. Pressing on a message (through `text_area::handle_pointer_event`) focuses the list and starts a selection; dragging into other messages extends it across them, double-click selects a word and Shift+click extends. With the list focused, `handle_input_event` handles:

| Keys | Action |
|---|---|
| Ctrl+C, Ctrl+Insert | Copy the selection: the messages' text in order, separated by blank lines |
| Ctrl+A | Select the whole transcript |
| Escape | Clear the selection |
| PageUp / PageDown | Scroll by a page (the viewport less one line) |
| Home / End | Scroll to the first message / jump to the latest |
| Up / Down | Scroll by 40 px |

Other keys (typing) return `false`, so the application can send them to the composer. The selection is kept in `InteractionState::list_selections` by list id; `virtual_list::selection_text(items, &selection)` returns its text. A right-click menu with Copy, Select all and Copy code block comes from `text_area::context_menu_at` (see [overlays](../overlays.md#context-menu)).

![Selection across messages](../../tests/snapshots/transcript_selection.png)

## Chat bubbles

Give a message's `Markdown` widget `fit_width: true` and put it in a container (the bubble) inside a column with `align_items: End`: the bubble is only as wide as its text, sits on the right, and wraps once it reaches `max_width_fraction` of the transcript. See [Markdown](markdown.md#fitting-the-text).

![Chat bubbles](../../tests/snapshots/bubbles.png)

## Testing

`GloomyDriver::list_state(id)`, `click_jump_to_latest(id)`, `scroll_at(pos, dy)` and `tick(dt)` drive a list in tests; see `tests/chat_widgets.rs`.
