# Overlays: dialogs and toasts

Gloomy's renderer draws all shapes of a frame before all text, so a widget placed on top of others in the same tree lets the text underneath shine through. Floating UI therefore goes into a separate *overlay layer*: a second widget tree, the size of the window, rendered after the main one with `ui::render_overlay` (headless: `HeadlessRenderer::render_with_overlay`, driver: `GloomyDriver::render_with_overlay`).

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

To show a dialog and toasts at the same time, put both into one free-layout container (the layers are plain `Container`s with `Direction::None`).
