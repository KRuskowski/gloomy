# Icons

![Every icon](../tests/snapshots/icons.png)

Gloomy ships about 120 icons from [Lucide](https://lucide.dev) (ISC licence, `crates/gloomy-core/src/icons/LICENSE-Lucide.txt`) as an icon font. Icons are glyphs, so they take the colour of the text they are in, stay sharp at every size and scale factor, and need no textures. The font is 45 KB.

```rust
use gloomy_core::icons::{icon_label, Icon};

// A label of its own: a square of 16 px in the theme's primary colour.
let send = icon_label(Icon::SendHorizontal, 16.0, theme.colors.primary);

// Inside any text: labels, buttons, tab titles, rich text, Markdown,
// toasts, menu entries.
let title = format!("{} Saved", Icon::Check);
let markup = format!("<color=\"#9ece6a\">{}</color> done", Icon::CircleCheck);
let button_text = format!("{}  Merge", Icon::GitMerge);
```

- `Icon` has one variant per icon, named after Lucide's name in CamelCase (`send-horizontal` is `Icon::SendHorizontal`). `Icon::ALL` lists them, `name()` and `from_name()` convert to and from Lucide's names, `glyph()` is the character, and `Display` prints it.
- `icon_label(icon, size, color)` is a `Label` in the icon font, `size` pixels square.
- A label or button whose text is a single icon and nothing else (plain, or in rich text markup such as `<color="#fff">…</color>`) draws it **optically centred**: the box of the glyph's ink sits in the middle of the label's box (horizontally by its alignment) or of the button, not on a text baseline. Lucide's glyphs do not all fill their square evenly (a play triangle leans right), so centring the square is not enough; `icons::ink_box(icon)` gives the ink's box in em and `icons::centred_origin` the place to draw it. An icon-only label thus centres in whatever box a layout gives it, and an icon-only button needs no padding tricks. `icons::lone_icon(text)` says whether a text is such an icon. An icon next to text keeps sitting on the capitals of the text, as before.
- In other text, an icon is drawn through the font fallback: the icon font sits right after the text faces in the font table and first in the fallback chain, so its private use characters are found in any text. There it is scaled to the size of the letters and centred on the capitals.
- `TabBarItem::with_icon(icon)` puts an icon before a tab's title.
- The font is registered as `icons` (`icons::FONT_NAME`): a widget's `font` field can name it.
- A loading sign that turns is not an icon but a [spinner](widgets/spinner.md): `spinner::GLYPH` goes into text the same way, and the renderer draws a turning ring in its place. Use it rather than `Icon::LoaderCircle`, which is a still picture of one.

## Adding icons

The list of shipped icons is `crates/gloomy-core/src/icons/icons.txt`. To ship another one, add its Lucide name and run

```sh
curl -sLO https://registry.npmjs.org/lucide-static/-/lucide-static-1.71.0.tgz
tar xzf lucide-static-1.71.0.tgz      # gives ./package
tools/icons/subset.py package
```

The script (Python 3 with fontTools) cuts Lucide's icon font down to the listed icons, moves the glyphs down so they sit on the capitals of Liberation Sans, and writes `lucide.ttf` and `list.rs` (the `Icon` enum).
