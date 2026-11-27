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
- **Fresh where it matters.** Items that were on screen in the last layout, and the last item, are re-measured every layout, so a message that is streaming in or changes while visible always has the right height. If an item changes while scrolled out of view, call `state.invalidate(i)` (or `invalidate_all()`).
- **Stable scroll position.** When an item above the viewport changes height, the scroll offset moves by the same amount, so the message you are reading does not jump.
- **Stick to bottom.** While attached, the list shows the end of the content and follows it as items grow or arrive. Scrolling up detaches; scrolling back to the end re-attaches. While detached, a "Jump to latest" pill appears at the bottom; clicking it re-attaches. `state.unseen_items()` counts items added since the view was last at the bottom.
- **Smooth scrolling.** Wheel scrolling is applied immediately until the application calls `gloomy_core::tick(&mut ui, dt)` once per frame; from then on scrolling eases towards its target, and `tick` returns `true` while still moving.

Because layout needs it, the list's scroll state lives in the widget (`state`), like `ListView`'s offset, and not in `InteractionState`. Keep the list widget between frames and change `items` in place, or move `state` into the new widget when you rebuild the tree.

## Input

- Mouse wheel: `text_area::scroll_at(&mut ui, &mut interaction, pos, Vec2::new(0.0, dy))` scrolls the innermost list (or text area, or scrollable container) under the pointer. Positive `dy` moves towards the end.
- The pill: `hit_test` reports `virtual_list::jump_action(id)` (`"{id}:jump_to_latest"`) over it; put that in `interaction.clicked_id` and call `handle_interactions`, as for other widgets, or call `state.jump_to_latest()` directly.
- Other calls on `VirtualListState`: `scroll_by(dy)`, `scroll_to_item(i, spacing, padding)`, `at_bottom()`, `max_scroll()`, `visible_range()`, `item_height(i)`.
- Hit testing, text fields and pointer events reach widgets inside visible items.

Remember to call `ui.mark_dirty()` before `compute_layout` when items changed, so containers' cached layouts are recomputed.

## Testing

`GloomyDriver::list_state(id)`, `click_jump_to_latest(id)`, `scroll_at(pos, dy)` and `tick(dt)` drive a list in tests; see `tests/chat_widgets.rs`.
