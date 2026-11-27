# Theming System

Gloomy features a robust, runtime-switchable theming system based on semantic colors.

## Concepts

### Semantic Palette
Instead of hardcoding colors (e.g., `(0.1, 0.1, 0.1)`), widgets refer to semantic names like `background`, `primary`, or `error`. This ensures consistency and makes theme switching effortless.

Key categories:
- **Base**: `background`, `surface` (cards/panels).
- **Brand**: `primary`, `secondary`, `accent`.
- **Text**: `text` (primary), `text_secondary` (muted), `text_disabled`.
- **Feedback**: `success` (green), `warning` (orange), `error` (red), `info` (blue).
- **UI**: `border`, `divider`, `hover`, `active`, `focus`.

### Theme Structure

```rust
pub struct Theme {
    pub name: String,
    pub colors: ColorPalette,
}
```

## Built-in Themes

Gloomy comes with four built-in themes:

1.  **Dark** (Default): High contrast dark mode.
2.  **Light**: Standard light mode.
3.  **High Contrast**: Pure black/white/primary for accessibility.
4.  **Psychotropic**: near-black, warm-accented dark theme matching the psychotropic.nvim colorscheme (`Theme::psychotropic()`, also `themes/psychotropic.ron`).

`Theme::builtin("psychotropic")` looks a built-in theme up by name.

### Linear colors and `srgb_hex`

Gloomy colors are linear-light `f32` tuples, and windows and screenshots use an sRGB target, so a hex color from a design tool or an editor theme must be converted before use. `srgb_hex("#f9cb52")` does that (alpha stays as given), and `srgb_to_linear` / `linear_to_srgb` convert single channels. Writing the hex bytes divided by 255 directly makes every color look washed out. `mix(a, b, t)` and `with_alpha(color, a)` help derive shades.

### Psychotropic

The palette comes from psychotropic.nvim's `palette.lua`; `PsychotropicPalette::new()` exposes all of its named colors (khaki, lime, turquoise, the greys, ...) for syntax highlighting and accents. The semantic slots are mapped like the editor uses them:

| Slot | Color | In Neovim |
|---|---|---|
| `background` | `#101010` bg | `Normal` background |
| `surface` | `#1c1c1c` grey11 | `CursorLine`, `StatusLine` |
| `primary` | `#f9cb52` khaki | `String` |
| `secondary` | `#adadf3` lavender | |
| `accent` | `#e196a2` orchid | |
| `text` | `#F6FAFA` white | `Normal` foreground |
| `text_secondary` | `#9e9e9e` grey62 | `Comment` |
| `text_disabled` | `#626262` grey39 | |
| `hover` | `#262626` grey15 | `PmenuSbar` |
| `active` | `#2e2e2e` grey18 | `Visual`, `PmenuSel` |
| `focus` | khaki at 60% alpha | |
| `success` | `#6fcf25` green | `Conditional` |
| `warning` | `#e4ba4e` yellow | `WarningMsg` |
| `error` | `#ff5454` red | `ErrorMsg` |
| `info` | `#4DB9F4` lightblue | `Identifier` |
| `border` | `#3a3a3a` grey23 | |
| `divider` | `#2e2e2e` grey18 | |

## Using Themes

### In Code

Access colors via the `Theme` struct:

```rust
let theme = Theme::dark();
let my_color = theme.colors.primary;
```

### In RON Files

Themes can be loaded from `.ron` files.

**Example `themes/custom.ron`:**
```ron
(
    name: "Dracula",
    colors: (
        background: (0.15, 0.16, 0.21, 1.0),
        surface: (0.26, 0.27, 0.35, 1.0),
        primary: (0.74, 0.47, 0.85, 1.0), // Purple
        // ... all other fields ...
    )
)
```

## Runtime Switching

To switch themes at runtime:
1.  Store the current `Theme` in your `AppState`.
2.  Pass the theme (or derived colors) to your widgets during the `view` function.
3.  Update the `Theme` in `AppState` when a user selects a new one.

See `examples/theme_switcher.rs` for a complete implementation.
