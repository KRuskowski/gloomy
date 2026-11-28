# Overlays: dialogs and toasts

Within one widget tree, Gloomy's renderer draws all shapes before all text, so a widget placed on top of others in the same tree lets the text underneath shine through. Floating UI therefore goes into a separate *overlay layer*: a second widget tree, the size of the window, rendered after the main one with `ui::render_overlay` (headless: `HeadlessRenderer::render_with_overlay`, driver: `GloomyDriver::render_with_overlay`).

## Drawing order

The renderer draws in layers, lowest first, and each layer draws its shapes, then its images, then its text. A layer therefore covers everything below it, text included.

1. The main tree (`render_ui`).
2. The main tree's floating parts: an open dropdown or date picker, a list's "jump to latest" pill. They cover the whole main tree.
3. The overlay tree (`ui::render_overlay`). When its root is a free-layout container (`Direction::None`, which `overlay::stack`, `modal_layer` and `ToastQueue::layer` build), each child of the root is a layer of its own, later children on top: in `stack(vec![dialog, toasts, tooltip, menu], size)` a toast covers the dialog, text included, and the menu covers both. Each of these layers again has its floating parts right above it, so the pill of a list inside a dialog stays below a toast. Only the root's children are split: a stack nested inside a child is drawn as one layer, so to put something above an existing overlay, add it to the root's children instead of wrapping the root in another stack.

A dialog therefore covers everything of the main tree, including its floating parts. The layers come from `GloomyRenderer::begin_layer_group`, which `render_ui` and `render_overlay` call; `RenderContext::floating` draws a widget's own floating parts.

```rust
// Each frame:
compute_layout(&mut ui, 0.0, 0.0, w, h);
render_ui(&ui, &mut renderer, device, queue, Some(&interaction), None);
if let Some(mut layer) = build_overlay(&app) {
  compute_layout(&mut layer, 0.0, 0.0, w, h);
  gloomy_core::ui::render_overlay(&layer, &mut renderer, device, queue, Some(&interaction));
}
// Hit testing: overlay first, then the main tree.
let hit = layer.as_ref().and_then(|l| hit_test(l, pos, Some(&interaction)))
  .or_else(|| hit_test(&ui, pos, Some(&interaction)));
```

`gloomy_core::overlay` builds such layers from ordinary widgets.

## Modal dialogs

![Modal dialog](../tests/snapshots/modal.png)

`overlay::modal_layer(dialog, size, &ModalStyle::from_theme(&theme))` puts a dimming scrim over the whole window and centers `dialog` in a card. Clicking the scrim reports `overlay::SCRIM_ACTION`; clicks inside the card that miss its controls report `overlay::CARD_ACTION` (ignore it). While a modal is open, send keyboard input to it, not to the main tree.

`overlay::message_dialog(title, message, &[("Keep", "keep"), ("Close", "close")], &theme)` is a ready-made body: a bold title, a Markdown message and a row of buttons, the last one drawn as the primary action. Buttons report their action strings like any `Button`.

## Toasts

`ToastQueue` keeps notifications in application state:

```rust
let mut toasts = ToastQueue::new();
toasts.margin = Vec2::new(20.0, 110.0); // keep clear of a composer
toasts.push("**reviewer** needs your input", ToastKind::Warning, 5.0);
// Each frame:
toasts.tick(dt);
let layer = toasts.layer(window_size, &theme); // None when empty
// On a click:
toasts.handle_action(&action); // "toast:dismiss:{id}" from the × button
```

Kinds `Info`, `Success`, `Warning` and `Error` set the accent bar color. Text is Markdown. Toasts stack in the bottom-right corner, newest at the bottom, at most `max_visible` at a time; `f32::INFINITY` as duration keeps one until dismissed.

`toasts.next_expiry()` returns the seconds until the next toast disappears, so a window that only redraws on demand can schedule that frame (`win.redraw_after(...)`).

## Combining layers

`overlay::stack(vec![dialog, toasts, tooltip, menu], size)` puts several layers into one, later ones on top (`None` when the list is empty). Each one covers the ones before it completely, text included (see [drawing order](#drawing-order)). The layers are plain `Container`s with `Direction::None`, so any free-layout container works too.

## Tooltips

![Tooltip and context menu](../tests/snapshots/tooltip_menu.png)

`Tooltips` shows a short Markdown text next to the pointer after it rests on a widget:

```rust
let mut tips = Tooltips::new();          // delay 600 ms, max width 300 px
tips.set("send", "Send the message (**Enter**)");
// On every pointer move, with the action hit_test found (if any):
tips.hover(hovered_action.as_deref(), pos, Instant::now());
// On clicks and key presses:
tips.dismiss();
// Each frame:
let layer = tips.layer(now, window_size, &theme);   // None until it shows
if let Some(t) = tips.next_change(now) { win.redraw_at(t); }
```

Texts are keyed by the action `hit_test` reports: a button's action, a tab's action, `virtual_list::jump_action(id)` for the jump pill. The card sits below and to the right of the pointer, stays inside the window and takes no clicks.

## Context menu

`ContextMenu::new(pos, items)` is a small menu at the pointer; `layer(size, &theme)` draws it above a transparent click catcher. A click on an entry reports the entry's action, a click anywhere else reports `overlay::MENU_DISMISS_ACTION`; close the menu either way.

For text, `text_area::context_menu_at(&ui, &mut interaction, pos)` builds the entries for a right click: it focuses the text field, transcript or Markdown widget under the pointer (keeping an existing selection there) and returns "Copy" when something is selected, "Select all", and "Copy code block" over a code block. It returns no entries when there is no text under the pointer. Run the chosen entry with `text_area::handle_context_action(&mut ui, &mut interaction, action, menu.pos, &mut clipboard)`:

```rust
// Right button pressed:
let items = context_menu_at(&ui, &mut interaction, pos);
menu = (!items.is_empty()).then(|| ContextMenu::new(pos, items));
// Left button pressed while the menu is open, with the overlay's hit:
if let Some(m) = menu.take() {
  handle_context_action(&mut ui, &mut interaction, &action, m.pos, &mut clipboard);
}
```
