# The event loop: when windows redraw

`GloomyApp` draws a window only when there is a reason to. When nothing happens, the event loop sleeps and the process uses no CPU. The reasons for a new frame are:

- **Input.** Any window event other than a redraw (key presses, IME text, mouse moves and clicks, wheel, resize, focus changes) draws one frame after the callbacks ran.
- **Animation.** The draw callback calls `win.request_redraw()` when something is still moving and needs the next frame, for example while `gloomy_core::tick` reports eased scrolling.
- **Timers.** `win.redraw_at(instant)` and `win.redraw_after(duration)` ask for a frame at a later time: the next caret blink, the moment a toast expires, when a tooltip should appear. Of several requests the earliest wins; requests further out survive frames drawn in between.
- **Spinners.** A frame that drew a loading [spinner](widgets/spinner.md) asks for the next one a sixtieth of a second later, until no spinner is on screen. `GloomyApp` sets the renderer's animation clock (`renderer.set_animation_time`) to the seconds since the window opened before each frame; the draw callback can set its own.
- **A held scrollbar track.** While the user holds the button on a scrollbar's track, paging repeats: the window sends the last pointer position to `on_cursor_move` again at the time the renderer reports (`renderer.scroll_repeat_at()`), then draws. See [Scrollbars](widgets/scrollbar.md#wiring).
- **Wakeups from other threads.** `GloomyApp::waker()` returns a `Waker` that any thread can call; the loop wakes, runs the `on_wake` callback for each window and redraws.

The draw callback receives `ctx.now` (the frame time) and `ctx.dt` (seconds since the window's previous frame). Because frames only come when needed, `dt` can be long after a quiet period; clamp it before feeding animations.

## A typical draw callback

```rust
use std::time::Duration;

let mut app = GloomyApp::new().with_title("chat");
let waker = app.waker()?; // before run(), on the main thread

// A background thread (a JSON-RPC connection, say) delivers events:
std::thread::spawn(move || {
  for event in connection.events() {
    queue.push(event);   // a channel or a Mutex<Vec<_>>
    waker.wake();        // make the window draw it
  }
});

app
  .on_draw(move |win, ctx| {
    let dt = ctx.dt.min(0.1);
    apply_new_events(&mut state);          // drain the queue
    state.toasts.tick(dt);
    if gloomy_core::tick(&mut state.ui, dt) {
      win.request_redraw();                // eased scrolling continues
    }
    compute_layout(&mut state.ui, 0.0, 0.0, size.x, size.y);
    render_ui(&state.ui, &mut win.renderer, ctx.device, ctx.queue, Some(&state.interaction), None);
    win.update_text_input(&state.ui, &state.interaction); // IME position
    // Timers for the next frame:
    if let Some(t) = state.interaction.next_caret_change(ctx.now) {
      win.redraw_at(t);
    }
    if let Some(s) = state.toasts.next_expiry() {
      win.redraw_after(Duration::from_secs_f32(s));
    }
    if let Some(t) = state.tooltips.next_change(ctx.now) {
      win.redraw_at(t);
    }
  })
  .run()
```

`examples/chat_demo.rs` is a complete version: its canned replies come from a background thread through a `Waker`.

## Zoom

A window can zoom its whole UI, the way a web browser zooms a page: `win.set_zoom(ctx.queue, 1.25)` in the draw callback makes everything a quarter larger, on top of the system's scale factor (a HiDPI screen). The UI is then laid out in logical pixels of the zoomed size: at 150 % a window 1500 physical pixels wide is 1000 logical pixels wide (`win.renderer.size()`), so layouts adapt to the smaller room as they would in a smaller window. Text is laid out and drawn again at the new size and stays sharp; shapes, icons and pictures scale with it, and mouse positions reach `on_cursor_move` in the same logical pixels (`gloomy_app::physical_to_logical`), so a click lands on what is drawn under the pointer. The input method's candidate window follows the caret at every zoom.

```rust
.on_draw(move |win, ctx| {
  // The user's choice (Ctrl+= / Ctrl+-), applied before laying out.
  win.set_zoom(ctx.queue, state.zoom);
  let size = win.renderer.size();
  // ... lay out and render at `size` ...
})
```

`win.zoom()` returns the zoom, `win.scale_factor()` the product of the system's scale and the zoom, and `win.unzoomed_size()` the window's size without the zoom, for an application that caps its zoom so its layout keeps a smallest size. The zoom is kept between a quarter and five times (`ZOOM_RANGE`). Headless rendering (`HeadlessConfig::scale_factor`, the driver's `scale_factor`) shows a zoomed UI the same way: render 1650 × 1140 pixels at scale 1.5 for a 1100 × 760 layout at 150 %.

## Animations

An [`Animator`](animation.md) keeps tweens and springs on a clock the draw callback advances with `anim.tick(dt)`. Ask for the next frame while `anim.is_animating()` is true, and for stepped loops (a sprite with a few poses) set a timer with `anim.next_change()` instead, so they draw a dozen frames a second rather than one per display refresh. With `GLOOMY_REDUCED_MOTION=1` nothing moves and nothing asks for frames.

## Caret blinking

The caret of the focused text field is solid while the user types and for 500 ms after the last key press, then blinks with a 500 ms period. Ten seconds after the last input it stops blinking and stays on, so an idle window with a focused composer stops drawing too. The settings are in `InteractionState::caret` (`enabled`, `interval`, `timeout`); `next_caret_change(now)` returns the next moment the caret turns on or off, or `None` when it is not blinking. The headless driver turns blinking off so screenshots do not depend on timing.

## Mouse cursor and input method

- `gloomy_core::cursor::cursor_icon_at(&ui, overlay, &interaction, pos)` returns the cursor for a point: an I-beam over text fields and selectable text, a pointing hand over links, buttons and tabs, the default arrow elsewhere, scrollbars included (and the I-beam while a selection is being dragged, the arrow while a scrollbar is). Pass it to `win.set_cursor_icon(icon)` on every mouse move; repeated values are ignored.
- `gloomy_core::text_area::ime_cursor_area(&ui, &interaction)` returns the caret rectangle of the focused text field. `win.update_text_input(&ui, &interaction)` uses it to enable the input method while a text field has focus and to place its candidate window at the caret.

## Testing the schedule

The decisions are made by `gloomy_app::FrameScheduler`, plain state with an explicit clock. Its unit tests run an event loop simulation on a fake clock and check, for example, that an idle window draws exactly one frame in a minute and that a blinking caret draws about twenty frames and then stops.
