# Fonts and fallback

Gloomy embeds Liberation Sans (regular, bold, italic, bold italic) and Liberation Mono (regular, bold). They cover Latin, Greek and Cyrillic. The renderer and the CPU-side text layout use the same fonts, which is how text areas and Markdown wrap text during layout.

## Fallback for emoji, CJK and symbols

A character the current face lacks is drawn and measured with the first font that has it:

1. the icon font ([icons](icons.md)), which has only the icons' characters in the private use area;
2. fonts the application added with `fonts::add_fallback_font(name, bytes)`, in order;
3. fonts installed on the system, found at runtime with `fontdb` (the fontconfig directories on Linux, the font folders on macOS and Windows). Gloomy looks for these families, in this order: Noto Color Emoji, Apple Color Emoji, Segoe UI Emoji, Twemoji, JoyPixels and Noto Emoji for emoji; Noto Sans CJK (SC, JP, TC, KR), Source Han Sans, PingFang SC, Hiragino Sans, Microsoft YaHei, Yu Gothic UI, Meiryo, Malgun Gothic, Apple SD Gothic Neo, WenQuanYi and Droid Sans Fallback for Chinese, Japanese and Korean; then Noto Sans, DejaVu Sans, Segoe UI Symbol, Noto Sans Symbols and Math, Symbola and Arial Unicode MS. For emoji characters, color emoji fonts are tried first.

The system is scanned once, on a background thread started when the first renderer is created; fonts are memory-mapped and loaded only when a character needs them. `fonts::system_fallback_families()` lists what was found.

Fallback text is scaled so its em matches the surrounding text, and its baseline is kept where the primary font puts it, so a 中 or a 😀 sits in the line like any other character. Rich text (labels with markup) advances past a fallback character by that font's width, so the next character does not overlap it.

**Color.** Fonts with color bitmap glyphs (Noto Color Emoji, Apple Color Emoji) are drawn in color: the bitmap of each emoji is decoded once into an atlas and drawn as a small image in the text pass. Outline emoji fonts (Noto Emoji, Symbola) are drawn in the text color. Text opacity applies to emoji too.

**Turning it off.** Set the environment variable `GLOOMY_SYSTEM_FONTS=0`, or call `fonts::set_system_fallback(false)`, to use only the embedded and application fonts. Screenshot tests do this when they must look the same on every machine; shipping an emoji or CJK font with `add_fallback_font` gives the same result with fallback.

**Limits.** There is no text shaping: emoji sequences joined with zero-width joiners (family emoji, some professions), skin-tone modifiers and flags show as their separate parts, and scripts that need shaping (Arabic, the Indic scripts) are not joined correctly. Right-to-left text is laid out left to right.

## Adding fonts

`GloomyRenderer::add_font(name, bytes)` (or `fonts::register_font(name, bytes)`) registers a TrueType or OpenType font under a name. Use the name as a widget's `font`, in `TextInputStyle::font`, or as `font_family` of rich text. Text in a registered font is measured with that font's own metrics, so it wraps correctly; before, wrapping used Liberation Sans' widths. The glyph cache is rebuilt once when a font is added.

## Cost

No new libraries are downloaded or compiled: `fontdb` (with `fontconfig-parser` and `roxmltree`) was already part of the build through `resvg`, and emoji bitmaps are decoded with the `png` crate that `image` already uses. Those parts were previously left out of the binary by the linker; now about 125 KB of them stay in. For the release build of `chat_demo`, everything added in this round (fallback, color emoji, tooltips, menus, selection, redraw scheduling) grew the binary from 24.8 MB to 25.5 MB.

At run time, the system scan reads the names of all installed fonts once; on a machine with about 3,400 font files it takes roughly one second, on a background thread started with the first renderer, so it is usually done before the first emoji appears (if not, that first frame waits for it). Fonts that are used are memory-mapped, so only the pages actually read count towards memory, and the emoji atlas is one 1024×1024 texture, created when the first color emoji is drawn.
