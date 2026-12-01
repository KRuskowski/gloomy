# Gloomy

Gloomy is a GPU-rendered UI library for Rust, aimed at data-heavy desktop tools. It draws with `wgpu`, opens windows with `winit`, and describes the UI as a tree of `Widget` values that you build in Rust or load from RON files. Each frame you lay the tree out with `compute_layout` and draw it with `render_ui`. The same tree can be rendered offscreen to a PNG, which the test tooling uses.

The library is in early development. The API changes between commits and nothing is published on crates.io yet.

## Screenshots

| | |
|---|---|
| ![Widget set](snapshots/gallery-widgets.png) | ![Dashboard with KPI cards](snapshots/gallery-dashboard.png) |
| ![DataGrid](snapshots/gallery-datagrid.png) | ![Flex and grid layout](snapshots/gallery-layout.png) |
| ![Built-in dark theme](snapshots/gallery-theme-dark.png) | ![Built-in light theme](snapshots/gallery-theme-light.png) |

![Chat client demo in the Psychotropic theme](snapshots/gallery-chat.png)

The images are rendered headlessly by `examples/render_screenshots.rs`, and the chat client by `examples/chat_demo.rs`. To regenerate them into `snapshots/`, run:

```sh
cargo run --example render_screenshots
cargo run --example chat_demo -- --png snapshots/gallery-chat.png
```

It needs no display. On a machine without a GPU, wgpu uses a software Vulkan driver such as lavapipe if one is installed.

## Requirements

- Rust 1.90 or newer. The workspace uses edition 2021, but the newest dependency versions that Cargo resolves today need more: `ordered-float` 5.5 (pulled in through `wgpu_text`) declares `rust-version = "1.90"`, and `image` 0.25.10 declares 1.88. `Cargo.lock` is not committed, so this follows the dependency releases. The code is built and tested with Rust 1.92.
- A graphics backend that wgpu 0.20 supports (Vulkan, Metal, DX12 or OpenGL ES).

## Quick start

Gloomy is not on crates.io, so depend on the repository:

```toml
[dependencies]
gloomy-core = { git = "https://github.com/KRuskowski/gloomy" }
gloomy-app = { git = "https://github.com/KRuskowski/gloomy" }
anyhow = "1"
```

This is `examples/quickstart.rs`. Run it from a checkout with `cargo run --example quickstart`.

```rust
//! Smallest Gloomy app: a RON layout, laid out and drawn every frame.

use gloomy_app::{compute_layout, parse_ui, render_ui, GloomyApp};

const UI: &str = r#"
Container(
  padding: 24.0,
  style: (background: Some((0.02, 0.02, 0.03, 1.0))),
  layout: (direction: Column, spacing: 12.0),
  children: [
    Label(text: "Hello, Gloomy", size: 24.0),
    Button(
      text: "Click me",
      action: "click",
      width: Some(120.0),
      height: Some(36.0),
    ),
  ],
)
"#;

fn main() -> anyhow::Result<()> {
  let mut ui = parse_ui(UI)?;
  GloomyApp::new()
    .with_title("Hello, Gloomy")
    .on_draw(move |win, ctx| {
      let size = win.renderer.size();
      compute_layout(&mut ui, 0.0, 0.0, size.x, size.y);
      render_ui(&ui, &mut win.renderer, ctx.device, ctx.queue, None, None);
    })
    .run()
}
```

A window draws a frame only when there is a reason: input, a timer (`win.redraw_at`), a request for the next frame while something animates (`win.request_redraw`), or a wakeup from another thread through `GloomyApp::waker()`. In between, the process sleeps. See [docs/app_loop.md](docs/app_loop.md).

`GloomyApp` also takes `on_cursor_move`, `on_mouse_input`, `on_scroll`, `on_keyboard_input`, `on_modifiers_changed`, `on_ime` and `on_wake` callbacks. Input is not routed to widgets automatically: the examples keep an `InteractionState`, update it from these callbacks, find the widget under the cursor with `hit_test`, and pass the state to `render_ui` for hover and pressed styling. `handle_interactions` applies clicks and drags to checkboxes, sliders, tabs and text inputs, and `handle_keyboard_event` cycles focus with Tab and passes key presses to the focused widget. `examples/basic_components.rs` shows the full loop.

## RON layouts

A RON file holds one widget tree, using the same field names as the `Widget` enum. Load it with `load_ui(path)` or `parse_ui(text)`. Fields that are left out take their defaults, and unknown fields are ignored without an error, so a misspelled field silently has no effect.

```ron
Container(
  padding: 16.0,
  layout: (
    direction: Grid(columns: 3),
    template_columns: [Fr(2.0), Fr(1.0), Fr(1.0)],
    spacing: 12.0,
  ),
  children: [
    Label(text: "Spans two columns", col_span: 2),
    Label(text: "Third column"),
    Button(text: "Save", action: "save", grid_col: Some(2)),
  ],
)
```

`examples/ui/` and `examples/assets/` contain larger layouts, and `tests/example_ron_files.rs` checks that they all load. `examples/ron_to_png.rs` renders any layout file to a PNG.

## Layout

Containers arrange their children according to `Layout`:

- `direction`: `Row`, `Column` (the default), `Grid { columns }`, or `None`, which leaves children at the bounds you set.
- `spacing`: the gap between children.
- `align_items`: `Start`, `Center`, `End` or `Stretch` on the cross axis.
- `justify_content`: `Start`, `Center`, `End`, `SpaceBetween` or `SpaceAround` on the main axis.
- `template_columns`: for grids, a list of `Px(f32)`, `Fr(f32)` or `Auto` tracks.

Children control their own size with `width`/`height` (fixed sizes, where the widget has them), `flex` (a share of the remaining space along the main axis), and, inside a grid, `grid_col`, `grid_row`, `col_span` and `row_span`. Containers add `padding` and can be `scrollable`, with the scroll offset kept in `InteractionState` and a scrollbar that can be dragged like a desktop application's (see [docs/widgets/scrollbar.md](docs/widgets/scrollbar.md)). Widgets without a fixed size use an intrinsic size estimated from their content; for text this is an estimate from the character count, not a measurement. See the layout scene in the screenshots and `examples/grid_ui.rs`.

## Styles and themes

Colors are `(r, g, b, a)` tuples of `f32` in linear space; windows and offscreen images use an sRGB target, so values come out lighter than the same numbers read as sRGB.

Containers, buttons, text inputs and list views are styled with `BoxStyle`, which has an optional background, a top-to-bottom gradient, a border, a drop shadow and per-corner radii. `ButtonStyle` holds one `BoxStyle` each for the idle, hover, active and disabled states plus a text color, and `TextInputStyle` has idle and focused boxes. Other widgets have their own style structs with plain color fields, such as `CheckboxStyle`, `SliderStyle` and `DataGridStyle`.

```rust
use gloomy_core::{BoxStyle, ButtonStyle};

let card = BoxStyle::fill((0.03, 0.03, 0.04, 1.0))
  .with_radius(8.0)
  .with_border((0.1, 0.1, 0.12, 1.0), 1.0)
  .with_shadow((0.0, 4.0), 12.0, (0.0, 0.0, 0.0, 0.5));
let button = ButtonStyle {
  idle: BoxStyle::fill((0.1, 0.3, 0.9, 1.0)).with_radius(6.0),
  hover: BoxStyle::fill((0.15, 0.4, 1.0, 1.0)).with_radius(6.0),
  ..Default::default()
};
```

A `Theme` is a named palette of semantic colors: background, surface, primary, text, success, warning, error, border and so on. `Theme::dark()`, `Theme::light()`, `Theme::high_contrast()` and `Theme::psychotropic()` (matching the psychotropic.nvim colorscheme) are built in, and `Theme::load` reads one from RON (see `themes/`). Widgets do not read the theme on their own: an application looks colors up through a `StyleContext` and puts them into widget styles, as `examples/theme_switcher.rs` does. `gloomy_driver::apply_theme` recolors an existing widget tree from a theme in one pass.

```rust
use gloomy_core::style::GlobalStyle;
use gloomy_core::{StyleContext, Theme};

let mut ctx = StyleContext::new(Theme::dark(), GlobalStyle::default());
ctx.set_theme(Theme::load("themes/light.ron")?);
let primary = ctx.get_theme_color_or("primary", (0.2, 0.5, 0.9, 1.0));
```

More detail is in [docs/theming.md](docs/theming.md).

## Widgets

| Widget | Purpose |
|---|---|
| `Container` | Lays out children; optional style, padding and scrolling. |
| `Label` | Text, with size, color, alignment and optional font. |
| `Markdown` | Markdown as wrapped rich text: headings, lists, quotes, code blocks with a highlighting hook, tables; updates incrementally while text streams in; can shrink to its text for chat bubbles. |
| `Button` | Clickable box that reports its `action` string. |
| `TextInput` | Single-line text field with cursor, selection, clipboard and optional validation rules. |
| `TextArea` | Multi-line text field that wraps, grows up to a maximum height and submits on Enter (configurable). For editing files: line numbers, current line, indent guides, unwrapped lines and syntax colours (`text_highlight`, with a Markdown highlighter). |
| `NumberInput` | Numeric field with min, max, step and spinner buttons. |
| `Autocomplete` | Text field with a list of suggestions. |
| `DatePicker` | Date field with a calendar popup. |
| `Checkbox` | Checked or unchecked box. |
| `ToggleSwitch` | On/off switch. |
| `RadioButton` | One option of a group. |
| `Dropdown` | Selection from a list of options. |
| `Slider` | Value in a range. |
| `ProgressBar` | Progress in a range. |
| `Widget::spinner` | A ring that turns while something loads (a label with `spinner::GLYPH`, which also works inside any text and buttons); asks for frames only while one is on screen. |
| `ListView` | Scrollable list with a selection. |
| `VirtualList` | Scrolling column of any widgets, drawing only the visible ones; sticks to the bottom for chat transcripts, selects and copies text across messages, scrolls with the keyboard. |
| `Tree` | Expandable tree of nodes. |
| `Tab` | Tab bar with one content widget per tab. |
| `TabBar` | Tabs with status dots, badges and close buttons for switching sessions or agents; holds no content. |
| `DataGrid` | Table over a `DataSource`, with sorting, selection, column widths and cell editing. |
| `KpiCard` | Title, value and trend for a dashboard metric. |
| `Scrollbar` | Scrollbar drawn from content size, viewport size and offset. |
| `Divider` | Horizontal or vertical separator line. |
| `Spacer` | Fixed or flexible empty space. |
| `Image` | Raster image loaded from a file path. |
| `Icon` | Texture registered with the renderer under a name. |

Further pages: [animation](docs/animation.md), [icons](docs/icons.md), [spinners](docs/widgets/spinner.md), [widget overview](docs/widgets/overview.md), [TextArea](docs/widgets/text_area.md), [Markdown](docs/widgets/markdown.md), [VirtualList](docs/widgets/virtual_list.md), [TabBar](docs/widgets/tab_bar.md), [dialogs, popovers, toasts, tooltips and menus](docs/overlays.md), [input, shortcuts and clipboard](docs/input.md), [the event loop](docs/app_loop.md), [fonts and fallback](docs/fonts.md), [Tab](docs/widgets/tab.md), [Tree](docs/widgets/tree.md), [DataGrid](docs/datagrid.md), [rich text markup](docs/rich_text.md).

Text is drawn with `wgpu_text`. The renderer embeds the Liberation Sans family (regular, bold, italic, bold italic) and Liberation Mono (regular, bold), registered as `regular`, `bold`, `italic`, `bold-italic`, `mono` and `mono-bold`; rich text `<b>`, `<i>` and `<code>` switch between them. Fira Code Regular and Bold come along as `fira-code` and `fira-code-bold` for code and editors (drawn without ligatures). `gloomy_core::fonts` measures text with the same faces on the CPU, which is how the text area and Markdown widgets wrap text during layout. Characters Liberation lacks (emoji, Chinese, Japanese, Korean, many symbols) are drawn with fallback fonts found on the system at runtime, emoji in color where a color emoji font is installed; see [docs/fonts.md](docs/fonts.md). `GloomyRenderer::add_font` registers more fonts by name for widgets' `font` field; text in them is measured with their own metrics. `svg_loader::load_svg_texture` rasterizes an SVG into a texture.

## Headless rendering and testing

`HeadlessRenderer` in `gloomy-core` renders a widget tree into an offscreen texture and returns an image or writes a PNG. It needs a wgpu adapter but no window or display server.

```rust
use gloomy_core::{load_ui, HeadlessConfig, HeadlessRenderer};

let mut ui = load_ui("examples/ui/style_demo.ron")?;
let mut renderer = HeadlessRenderer::new(HeadlessConfig {
  width: 800,
  height: 600,
  ..Default::default()
})?;
renderer.save_screenshot(&mut ui, "style_demo.png", None, None)?;
```

`gloomy-driver` builds on it for tests: `GloomyDriver` lays out a tree and simulates clicks, text entry and selection by widget id; `dump_layout` and `dump_text` inspect the result; and snapshot helpers compare renders against stored images. `examples/visual_test.rs` is a command-line front end for snapshot comparison. See [docs/testing.md](docs/testing.md).

## Examples

Run any example with `cargo run --example <name>`. A few starting points:

| Example | Shows |
|---|---|
| `quickstart` | The code above. |
| `basic_components` | Input handling with buttons, a text input, a checkbox and a slider. |
| `widgets_showcase` | Toggle switches, radio buttons, a dropdown and a progress bar. |
| `theme_switcher` | Switching between the built-in themes at runtime. |
| `chat_demo` | A chat client: agent tabs, a Markdown transcript with message bubbles and emoji, a growing composer, toasts, tooltips, a right-click menu and a dialog; replies stream in from a background thread. |
| `simple_datagrid` | DataGrid with sorting, multi-selection and column resizing. |
| `dashboard_demo` | KPI cards in a grid. |
| `grid_ui` | A calculator keypad laid out as a grid from RON. |
| `borders_showcase` | Gradients, borders and shadows. |
| `headless_demo` | Rendering to a PNG without a window. |
| `render_screenshots` | The screenshot gallery above. |

[examples/README.md](examples/README.md) describes more of them. Windowed examples need a display; `headless_demo`, `ron_to_png`, `visual_test`, `render_screenshots` and `chat_demo --png` do not.

## Crate layout

| Path | Contents |
|---|---|
| `crates/gloomy-core` | Widgets, layout engine, styles and themes, RON loading, the wgpu renderer (primitives, text, images) and headless rendering. |
| `crates/gloomy-app` | `GloomyApp`: window creation, event loop and input callbacks over `winit`. Re-exports the most used `gloomy-core` items. |
| `crates/gloomy-driver` | Test automation: simulated input, layout and text inspection, snapshot comparison and `apply_theme`. |
| `crates/gloomy-designer` | An early visual editor binary (`cargo run -p gloomy-designer`): add, select and delete widgets from a palette and inspect their properties. It cannot save or load files yet. |
| `examples/`, `tests/` | The examples and the integration tests, in the root `gloomy` package. |
| `themes/` | Theme files for `Theme::load`. |
| `docs/` | Design notes and widget documentation, starting with [docs/architecture.md](docs/architecture.md). |

## Building and testing

```sh
cargo build --workspace --all-targets
cargo test --workspace
```

The repository's `rustfmt.toml` uses two-space indentation and a 79-column limit.

## Known issues

- KPI cards in a centered row are drawn offset to the right (`examples/ui/showcase.ron`).
- Text is not clipped to its container in headless renders (`text_clipping_demo`).
- `Divider` widgets do not appear in `divider_demo`.
- DataGrid cell text sits below the vertical center of its row.
- The checkbox check mark is drawn as U+2713, which the embedded Liberation Sans font does not contain. It comes from a system fallback font where one has it, and shows as a placeholder box otherwise.
- There is no text shaping: emoji joined with zero-width joiners, skin-tone modifiers and flags show as their parts, and Arabic or Indic text is not joined correctly.

## License

MIT. See [LICENSE](LICENSE).
