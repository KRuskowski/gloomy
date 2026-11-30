# Fonts and fallback

Gloomy embeds Liberation Sans (regular, bold, italic, bold italic) and Liberation Mono (regular, bold). They cover Latin, Greek and Cyrillic. The renderer and the CPU-side text layout use the same fonts, which is how text areas and Markdown wrap text during layout.

## Fira Code

Gloomy also bundles Fira Code 6.2 Regular and Bold (SIL Open Font License 1.1, `crates/gloomy-core/src/fonts/LICENSE-FiraCode.txt`), unchanged from the upstream release, as a second monospace family for code and editors. Use the name `fonts::FIRA_CODE` (`"fira-code"`) or `fonts::FIRA_CODE_BOLD` wherever a font name goes (a text area's `font`, `TextInputStyle::font`, rich text's `font_family`, a highlighter's spans), or get the faces with `fonts::fira_code()` and `fonts::fira_code_bold()`. `FontFace::bolder()` turns Fira Code Regular into Bold, and `is_mono()` is true for both. Both faces have the same advance for every character, so bold words keep the columns.

`fonts::set_mono_family(MonoFamily::FiraCode)` makes Fira Code the family of all monospace text in the process: rich text `<code>`, inline code and code blocks in Markdown, `monospace` styles and text areas with `monospace`. Call it at startup, before text is laid out. Fira Code is a little smaller than Liberation Mono at the same font size (its letters take less of the line height), so code may want a slightly larger size. `FontFace::Mono` stays Liberation Mono.

The faces join the font table the first time they are asked for, so programs that do not use them only carry the 610 KB of font data in the binary. Fira Code covers Latin, Greek, Cyrillic, box drawing and many arrows and symbols; other characters fall back as below.

**No ligatures.** Fira Code's ligatures (`->`, `!=`, `>=` drawn as one sign) need text shaping, which gloomy does not do: text is drawn glyph by glyph with kerning only. Fira Code therefore shows `->` as its two characters. A shaping engine (`rustybuzz`, `swash`) would have to replace the text pipeline, which draws characters through `wgpu_text`, not shaped glyph ids; that is not planned for now.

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

A font registered by the application under the name `fira-code` or `fira-code-bold` before first use takes the place of the bundled one.

`GloomyRenderer::add_font(name, bytes)` (or `fonts::register_font(name, bytes)`) registers a TrueType or OpenType font under a name. Use the name as a widget's `font`, in `TextInputStyle::font`, or as `font_family` of rich text. Text in a registered font is measured with that font's own metrics, so it wraps correctly; before, wrapping used Liberation Sans' widths. The glyph cache is rebuilt once when a font is added.

## Cost

No new libraries are downloaded or compiled: `fontdb` (with `fontconfig-parser` and `roxmltree`) was already part of the build through `resvg`, and emoji bitmaps are decoded with the `png` crate that `image` already uses. Those parts were previously left out of the binary by the linker; now about 125 KB of them stay in. For the release build of `chat_demo`, everything added in this round (fallback, color emoji, tooltips, menus, selection, redraw scheduling) grew the binary from 24.8 MB to 25.5 MB.

At run time, the system scan reads the names of all installed fonts once; on a machine with about 3,400 font files it takes roughly one second, on a background thread started with the first renderer, so it is usually done before the first emoji appears (if not, that first frame waits for it). Fonts that are used are memory-mapped, so only the pages actually read count towards memory, and the emoji atlas is one 1024×1024 texture, created when the first color emoji is drawn.
