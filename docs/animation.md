# Animation

`gloomy_core::animation` moves things smoothly: a button that changes colour, a card that fades and slides in, a dot that pulses while something works. It has three parts:

- **`Animator`**: tweens (a start, an end, a duration and an easing curve) and springs (stiffness and damping), each kept under an id of your choosing, on a clock the application advances once per frame.
- **`Effect`**: an opacity and an offset for a container. Put one into `InteractionState::effects` under the container's `id`, and the renderer draws the container and everything in it faded and moved; clicks follow the move, and a container faded to 0 takes no clicks.
- **`Easing`** and **`Spring`**: the curves (`Linear`, `InQuad`, `OutQuad`, `InOutQuad`, `InCubic`, `OutCubic`, `InOutCubic`, `OutBack`) and the spring presets (`SNAPPY`, `GENTLE`, `BOUNCY`).

Values move only when the application advances the clock. A fixed time step therefore gives the same frames on every run, which is what snapshot tests and recorded demos need.

## Each frame

```rust
use gloomy_core::animation::{Animator, Easing, Effect};

// In application state:
let mut anim = Animator::new();

// Each frame, before building the widgets:
anim.tick(dt);

// While building: the value to draw with. The id is any string; the
// target is where it should end up.
let stop = anim.tween("send-button", busy as u8 as f32, 0.3, Easing::OutCubic);
let fill = mix(theme.colors.primary, theme.colors.error, stop);

// Something that fades and slides in the first time it is built:
let shown = anim.tween_from("approval-card", 0.0, 1.0, 0.3, Easing::OutCubic);
interaction.effects.insert(
  "approval-card".into(),
  Effect::fade(shown).shifted(0.0, (1.0 - shown) * 16.0),
);

// After building: ask for the next frame only while something moves.
if anim.is_animating() {
  win.request_redraw();
}
if let Some(s) = anim.next_change() {
  win.redraw_after(Duration::from_secs_f32(s));
}
```

- `tween(id, target, secs, easing)` returns the value now. The first call for an id starts at the target, so nothing moves; when the target changes, a new tween starts from wherever the value is, so reversing halfway is smooth.
- `tween_from(id, from, target, …)` is the same, except that an id seen for the first time starts at `from`: for things that appear.
- `spring(id, target, Spring::BOUNCY)` and `spring_from` follow the target with a spring; `kick(id, velocity, spring)` pushes one for a bounce that settles back.
- `start(id, from, to, secs, easing)` restarts a tween whatever it was doing: a press that dips a button, a flash when a message arrives.
- `value(id)` reads without changing anything; `get(id, default)` reads and keeps the id alive.

An id that is not read between two ticks is forgotten once it has arrived, so a widget that goes away takes its animations with it, and shows its entrance again when it comes back.

## Loops

- `wave(period)` is a phase from 0 to 1 that repeats every `period` seconds; `pulse(period)` goes smoothly from 0 to 1 and back. Reading either asks for the next frame (through `is_animating`), for smooth motion such as a shimmer.
- `steps(fps, poses)` is the pose of a stepped loop, a sprite with a few frames. It does not ask for every frame; `next_change()` says when the next pose is due, so a window that redraws on demand draws only `fps` frames a second.

A loop that is not read stops asking for frames, so only what is on screen costs anything.

Loading spinners need none of this: they are a [widget](widgets/spinner.md) that turns on the renderer's clock. Set it to the animator's with `win.renderer.set_animation_time(anim.now())` so they share the clock of everything else.

## Reduced motion

With `GLOOMY_REDUCED_MOTION=1` in the environment (anything but empty, `0` or `off`), or after `set_reduced_motion(true)`, every tween and spring jumps to its target at once, loops stand still (`wave`, `pulse` and `steps` return 0) and nothing asks for frames. Spinners follow the renderer's own switch (`GloomyRenderer::set_reduced_motion`, which reads the same variable), and then show three dots instead of turning. `ToastQueue::animate` starts off in the same case. Applications can offer their own switch and call `set_reduced_motion`.

## Snapshots and tests

`settle()` ends every animation at its target. A snapshot test builds the frame once (so animations that start on appearance are registered), calls `settle()`, builds again and renders. `ToastQueue::settle()` does the same for toasts sliding in.

## Effects in detail

`Effect { opacity, offset }` applies to a `Container` with an `id`:

- the container's box, its children's shapes, images and text are drawn with their alpha multiplied by `opacity` (nested effects multiply), and moved by `offset`;
- `hit_test` and text field hit testing follow the offset;
- at an opacity of 0 the container is neither drawn nor hit.

Effects are looked up by id in `InteractionState::effects`, which the application refills each frame. A container without an id, or without an entry, is drawn as it is.

## Toasts and tabs

`ToastQueue` slides new toasts in from the right edge, with a little overshoot, and slides expiring ones out (`TOAST_ENTER`, `TOAST_EXIT` seconds). While one moves, `is_animating()` is true. `TabBarItem::with_pulse(p)` draws a halo around a tab's status dot; feed it a pulse to make a working tab breathe.
