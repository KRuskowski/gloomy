# Widget Overview

Gloomy provides a comprehensive set of widgets for building data-driven UIs.

## Layout & Containers

- **[Container](container.md)**: The fundamental building block. Supports Flexbox and Grid layouts, padding, margins, borders, and shadows.
- **Divider**: Visual separator (horizontal or vertical).
- **Spacer**: Empty space for layout adjustments.
- **Scrollbar**: A stand-alone scrollbar widget that shows a position. Scrollable containers, lists and text areas draw their own [scrollbars](scrollbar.md), which can be dragged, paged and pointed at like a desktop application's.
- **Tab**: Tabbed container for switching views. [Read more](tab.md).
- **[TabBar](tab_bar.md)**: Content-less tab row with status dots, badges and close buttons, for switching sessions or agents.

Dialogs and toasts are built as an overlay layer from ordinary widgets; see [overlays](../overlays.md).

## Data Display

- **Label**: Basic text display.
- **[Markdown](markdown.md)**: Markdown rendered as wrapped rich text, with code highlighting hooks and incremental updates for streamed text.
- **[DataGrid](datagrid.md)**: High-performance table for tabular data with sorting, resizing, and virtual scrolling.
- **[Tree](tree.md)**: Hierarchical data display with expandable nodes.
- **ListView**: Simple list of items.
- **[VirtualList](virtual_list.md)**: Scrolling column of arbitrary widgets that only lays out and draws what is visible, with stick-to-bottom for chat transcripts.
- **KpiCard**: Specialized card for analytics dashboards showing key performance indicators and trends.
- **Image**: Display a picture: a file (its `path`), or a picture the program keeps in memory under a name (`images::insert(name, rgba)`, `images::insert_encoded(name, png_bytes)`; the widget's `path` is then that name). A name holds one picture: inserting under it again replaces the picture, `images::remove` frees it. The picture is stretched to the widget's size; `images::fit(images::size(name)?, max_w, max_h)` gives a size that keeps its shape.
- **Icon**: Display vector icons (if supported/loaded).
- **[Spinner](spinner.md)**: A ring that turns while something loads, on its own (`Widget::spinner`) or inside any text, including buttons (`spinner::GLYPH`).

## Input & Interaction

- **Button**: Clickable button.
- **TextInput**: Single-line text entry with cursor, selection, undo and clipboard.
- **[TextArea](text_area.md)**: Multi-line text entry that wraps, grows to a maximum height and submits on a configurable key.
- **NumberInput**: Numeric entry with optional spinners.
- **Autocomplete**: Text input with a dropdown of suggestions.
- **DatePicker**: Date selection with a calendar popup.
- **Checkbox**: Boolean toggle (box).
- **ToggleSwitch**: Boolean toggle (switch).
- **RadioButton**: Mutually exclusive selection.
- **Dropdown**: Select one option from a list.
- **Slider**: Select a value from a continuous range.
- **ProgressBar**: Visual indicator of progress.

## Common Properties

All widgets share common layout properties defined in `Widget`:
- `id`: Optional unique identifier for interaction and finding.
- `bounds`: Calculated position and size (managed by layout engine).
- `flex`: Flex grow/shrink factor.
- `grid_col` / `grid_row`: Explicit placement in Grid layout.
- `col_span` / `row_span`: Spanning multiple cells in Grid layout.
