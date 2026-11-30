# Spinner

A spinner is a small ring that turns while something loads: an arc that runs round and grows and shrinks as it goes, smooth and anti-aliased at every size.

![Spinners at two moments](../../tests/snapshots/spinner_early.png) ![](../../tests/snapshots/spinner_late.png)

The same spinners a moment apart: alone, in front of a label, in coloured rich text, in a button and in Markdown.

## Using one

A spinner is a character, like an [icon](../icons.md): put `spinner::GLYPH` into any text and it takes the size and colour of the text around it. Text makes room for it as wide as an icon, and the renderer draws the ring there.

```rust
use gloomy_core::spinner;
use gloomy_core::Widget;

// On its own: 16 px square, centred in its box.
let busy = Widget::spinner(16.0, theme.colors.info);

// In front of text, where an icon would be:
let line = format!("{} Loading the conversation…", spinner::GLYPH);
let markup = format!(
  "<color=\"#7aa2f7\">{} </color>counting…",
  spinner::GLYPH,
);

// In a button, in place of its icon, or alone in an icon button:
let saving = format!("{}  Saving", spinner::GLYPH);
let only = spinner::text();
```

- `Widget::spinner(size, color)` is a label holding the glyph in the icon font, `size` pixels square. Like a lone icon, a label or button whose text is only the spinner (plain or in `<color>` markup) draws it in the middle of its box.
- Anywhere else the glyph goes, it works too: labels, buttons, rich text, Markdown, tab titles, toasts.
- `spinner::lone(text)` says whether a text is a lone spinner.

## Turning: the clock and the frames

The arc's position is worked out from time, not counted up frame by frame: `spinner::arc_at(seconds)` gives its start and length, so it turns at the same speed at 30 or 144 frames a second, and the same moment always gives the same picture.

- The renderer keeps the clock: `renderer.set_animation_time(seconds)`. `GloomyApp` sets it before every frame to the seconds since the window opened. An application that runs an [`Animator`](../animation.md) can set it to `anim.now()` in its draw callback instead, so spinners share the clock of its other animations (and stand still in its snapshots).
- After a frame, `renderer.spinners_drawn()` is the number of spinners it drew on screen; spinners scrolled out of their container or outside the window do not count. `renderer.spinning()` is true when that is more than zero and motion is on.
- `GloomyApp` then asks for the next frame a sixtieth of a second later (`SpinnerStyle::fps`, `spinner::FPS` by default). When no spinner is drawn any more, it asks for nothing and the window goes back to sleep. Applications with their own event loop do the same with `spinning()`.

## Reduced motion

With `GLOOMY_REDUCED_MOTION=1` in the environment, or after `renderer.set_reduced_motion(true)`, spinners stand still: a faint ring with three dots in it, which says "busy" without moving, and no frames are asked for.

## Looks

`renderer.set_spinner_style(SpinnerStyle { .. })` sets, for every spinner of that renderer:

- `speed`: 1 is normal (a turn every 1.6 s plus the growing; a breath every 1.4 s, the arc between about 30 and 270 degrees long), 2 twice as fast.
- `thickness`: the ring's line as a share of the font size, 0.1 by default (Lucide's icons draw theirs at 1/12).
- `track`: the opacity of a faint full ring under the arc; 0 (none) by default, because at the size of text a ring behind the arc reads as a letter O.
- `fps`: how many frames a second a window draws while a spinner turns, 60 by default. Fewer cost less where building a frame is expensive.

## How it is drawn

The icon font has an empty glyph at U+F8F0 (`spinner::GLYPH`), as wide as an icon, so measuring, wrapping and aligning text need nothing new. When the renderer lays out text it notes where these glyphs land and draws an arc there with the shape renderer (a signed distance field with round ends, `PrimitiveRenderer::draw_arc`), on the layer and inside the clip rectangle of its text. `tools/icons/subset.py` adds the glyph whenever it rebuilds the icon font.

## Testing

`tests/spinner.rs` renders spinners on a software adapter at two moments and compares them with golden images, checks that only the spinners changed, that the renderer counts what is on screen (and not what is scrolled away), that reduced motion stands still, and that a lone spinner is centred. The arc's motion (`spinner::arc_at`) and the frame pacing (`FrameScheduler::spinner_drawn`) have unit tests of their own.
