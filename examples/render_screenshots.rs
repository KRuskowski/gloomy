//! Renders the README screenshot gallery without a window.
//!
//! Each scene is built in code, laid out and rendered offscreen with
//! `gloomy_driver::screenshot::HeadlessRenderer`, then written as an
//! optimized PNG. No display server is needed; on a machine without a
//! GPU, wgpu falls back to a software Vulkan driver such as lavapipe.
//!
//! Usage:
//!   cargo run --example render_screenshots
//!   cargo run --example render_screenshots -- --out DIR [SCENE...]
//!
//! By default every scene is written to `snapshots/gallery-<scene>.png`.
//! Passing scene names renders only those scenes.

use gloomy_core::data_source::{
  CellValue, DataProvider, DataSource, MapDataProvider, SortDirection,
  VecDataSource,
};
use gloomy_core::datagrid::{ColumnDef, ColumnWidth, DataGridStyle};
use gloomy_core::layout::TrackSize;
use gloomy_core::style::{Border, BoxStyle, ButtonStyle, TextInputStyle};
use gloomy_core::theme::Theme;
use gloomy_core::widget::{
  CheckboxStyle, Color, DropdownStyle, ProgressBarStyle, RadioButtonStyle,
  SliderStyle, TextAlign, ToggleSwitchStyle,
};
use gloomy_core::{
  Align, Direction, Justify, KpiCardStyle, KpiTrend, Layout, SelectionMode,
  TrendDirection, Widget, WidgetBounds,
};
use gloomy_driver::screenshot::HeadlessRenderer;
use image::codecs::png::{CompressionType, FilterType, PngEncoder};
use image::ImageEncoder;
use std::path::{Path, PathBuf};

/// The colors a scene is drawn with.
///
/// Colors are linear RGB and the render target is sRGB, so small values
/// still come out as visible dark greys (0.01 is about 12% grey).
pub struct Palette {
  bg: Color,
  surface: Color,
  raised: Color,
  line: Color,
  text: Color,
  muted: Color,
  accent: Color,
  green: Color,
  amber: Color,
}

/// The gallery's own dark palette.
const DARK: Palette = Palette {
  bg: (0.010, 0.010, 0.014, 1.0),
  surface: (0.028, 0.028, 0.036, 1.0),
  raised: (0.045, 0.045, 0.058, 1.0),
  line: (0.10, 0.10, 0.12, 1.0),
  text: (0.92, 0.92, 0.94, 1.0),
  muted: (0.45, 0.45, 0.50, 1.0),
  accent: (0.10, 0.32, 0.90, 1.0),
  green: (0.06, 0.50, 0.20, 1.0),
  amber: (0.90, 0.50, 0.06, 1.0),
};

impl Palette {
  /// Maps a theme's semantic colors onto the palette roles.
  fn from_theme(theme: &Theme) -> Self {
    let c = &theme.colors;
    Self {
      bg: c.background,
      surface: c.surface,
      raised: c.hover,
      line: c.border,
      text: c.text,
      muted: c.text_secondary,
      accent: c.primary,
      green: c.success,
      amber: c.warning,
    }
  }
}

/// A widget tree plus everything needed to render it.
pub struct Scene {
  /// Root widget; it is resized to fill the image.
  pub root: Widget,
  /// Data sources for DataGrid widgets, if any.
  pub provider: Option<MapDataProvider>,
  /// Color behind the root widget.
  pub clear: Color,
  /// Image width in pixels.
  pub width: u32,
  /// Image height in pixels.
  pub height: u32,
}

/// Names of all scenes, in gallery order.
pub const SCENES: &[&str] =
  &["widgets", "theme-dark", "theme-light", "datagrid", "dashboard", "layout"];

/// Builds the scene with the given name.
pub fn build_scene(name: &str) -> Option<Scene> {
  match name {
    "widgets" => Some(widgets_scene()),
    "theme-dark" => Some(theme_scene(&Theme::dark())),
    "theme-light" => Some(theme_scene(&Theme::light())),
    "datagrid" => Some(datagrid_scene()),
    "dashboard" => Some(dashboard_scene()),
    "layout" => Some(layout_scene()),
    _ => None,
  }
}

// -- Builders -------------------------------------------------------

/// Builder for Container widgets, which have many fields.
#[derive(Default)]
struct Ctn {
  direction: Direction,
  spacing: f32,
  padding: f32,
  width: Option<f32>,
  height: Option<f32>,
  flex: f32,
  style: BoxStyle,
  align: Align,
  columns: Vec<TrackSize>,
  col_span: Option<usize>,
}

impl Ctn {
  fn column() -> Self {
    Self {
      direction: Direction::Column,
      align: Align::Stretch,
      ..Self::default()
    }
  }

  fn row() -> Self {
    Self { direction: Direction::Row, align: Align::Center, ..Self::default() }
  }

  fn grid(columns: Vec<TrackSize>) -> Self {
    Self {
      direction: Direction::Grid { columns: columns.len() },
      align: Align::Stretch,
      columns,
      ..Self::default()
    }
  }

  fn spacing(mut self, v: f32) -> Self {
    self.spacing = v;
    self
  }

  fn padding(mut self, v: f32) -> Self {
    self.padding = v;
    self
  }

  fn width(mut self, v: f32) -> Self {
    self.width = Some(v);
    self
  }

  fn height(mut self, v: f32) -> Self {
    self.height = Some(v);
    self
  }

  fn flex(mut self, v: f32) -> Self {
    self.flex = v;
    self
  }

  fn style(mut self, v: BoxStyle) -> Self {
    self.style = v;
    self
  }

  fn align(mut self, v: Align) -> Self {
    self.align = v;
    self
  }

  fn span(mut self, v: usize) -> Self {
    self.col_span = Some(v);
    self
  }

  fn with(self, kids: Vec<Widget>) -> Widget {
    let mut w = Widget::container();
    if let Widget::Container {
      style,
      padding,
      layout,
      width,
      height,
      flex,
      col_span,
      children,
      ..
    } = &mut w
    {
      *style = self.style;
      *padding = self.padding;
      *layout = Layout {
        direction: self.direction,
        spacing: self.spacing,
        align_items: self.align,
        justify_content: Justify::Start,
        template_columns: self.columns,
      };
      *width = self.width;
      *height = self.height;
      *flex = self.flex;
      *col_span = self.col_span.unwrap_or(1);
      *children = kids;
    }
    w
  }
}

/// A rounded panel with the surface color.
fn panel(p: &Palette) -> BoxStyle {
  BoxStyle {
    background: Some(p.surface),
    border: Some(Border { width: 1.0, color: p.line, radius: [0.0; 4] }),
    corner_radii: [8.0; 4],
    ..Default::default()
  }
}

/// A label of the given size and color.
fn label(text: &str, size: f32, color: Color) -> Widget {
  let mut w = Widget::label(text);
  if let Widget::Label { size: s, color: c, .. } = &mut w {
    *s = size;
    *c = color;
  }
  w
}

/// A label that grows to fill its row or column.
fn wide_label(text: &str, size: f32, color: Color) -> Widget {
  let mut w = label(text, size, color);
  if let Widget::Label { flex, .. } = &mut w {
    *flex = 1.0;
  }
  w
}

/// A solid button style with lighter hover and darker active fills.
fn button_style(fill: Color, text: Color) -> ButtonStyle {
  let shade = |k: f32| (fill.0 * k, fill.1 * k, fill.2 * k, fill.3);
  ButtonStyle {
    idle: BoxStyle::fill(fill).with_radius(6.0),
    hover: BoxStyle::fill(shade(1.25)).with_radius(6.0),
    active: BoxStyle::fill(shade(0.8)).with_radius(6.0),
    disabled: BoxStyle::fill((fill.0, fill.1, fill.2, 0.4)).with_radius(6.0),
    text_color: text,
  }
}

/// A fixed-size button.
fn button(
  text: &str,
  style: ButtonStyle,
  width: f32,
  disabled: bool,
) -> Widget {
  Widget::Button {
    text: text.to_string(),
    action: text.to_lowercase(),
    bounds: WidgetBounds::default(),
    style,
    width: Some(width),
    height: Some(36.0),
    disabled,
    layout: Layout::default(),
    flex: 0.0,
    grid_col: None,
    grid_row: None,
    col_span: 1,
    row_span: 1,
    font: None,
  }
}

/// A text input with the gallery's dark style.
fn text_input(
  p: &Palette,
  id: &str,
  value: &str,
  placeholder: &str,
  width: f32,
) -> Widget {
  let field = |border: Color| BoxStyle {
    background: Some(p.bg),
    border: Some(Border { width: 1.0, color: border, radius: [0.0; 4] }),
    corner_radii: [6.0; 4],
    ..Default::default()
  };
  Widget::TextInput {
    value: value.to_string(),
    placeholder: placeholder.to_string(),
    id: id.to_string(),
    font_size: 15.0,
    text_align: TextAlign::Left,
    bounds: WidgetBounds::default(),
    validation: None,
    style: TextInputStyle {
      idle: field(p.line),
      focused: field(p.accent),
      placeholder_color: p.muted,
      text_color: p.text,
      cursor_color: p.accent,
      font: None,
    },
    width,
    height: 36.0,
    flex: 0.0,
    grid_col: None,
    grid_row: None,
    col_span: 1,
    row_span: 1,
  }
}

fn checkbox(p: &Palette, id: &str, checked: bool) -> Widget {
  Widget::Checkbox {
    id: id.to_string(),
    checked,
    size: 20.0,
    style: CheckboxStyle {
      background: p.bg,
      background_checked: p.accent,
      checkmark_color: p.text,
      border: Some(Border { width: 1.0, color: p.line, radius: [0.0; 4] }),
      corner_radius: 4.0,
    },
    bounds: WidgetBounds::default(),
    flex: 0.0,
    grid_col: None,
    grid_row: None,
    col_span: 1,
    row_span: 1,
  }
}

fn toggle(p: &Palette, id: &str, checked: bool) -> Widget {
  Widget::ToggleSwitch {
    id: id.to_string(),
    checked,
    style: ToggleSwitchStyle {
      track_color_on: Some(p.green),
      track_color_off: Some(p.line),
      thumb_color: Some((1.0, 1.0, 1.0, 1.0)),
      thumb_radius: 9.0,
      track_height: 22.0,
      width: 44.0,
    },
    bounds: WidgetBounds::default(),
    layout: Layout::default(),
    flex: 0.0,
    grid_col: None,
    grid_row: None,
    col_span: 1,
    row_span: 1,
  }
}

fn radio(p: &Palette, value: &str, selected: bool) -> Widget {
  Widget::RadioButton {
    group_id: "plan".to_string(),
    value: value.to_lowercase(),
    selected,
    label: value.to_string(),
    style: RadioButtonStyle {
      outer_color: Some(p.muted),
      inner_color: Some(p.accent),
      size: 20.0,
    },
    bounds: WidgetBounds::default(),
    layout: Layout::default(),
    flex: 0.0,
    grid_col: None,
    grid_row: None,
    col_span: 1,
    row_span: 1,
  }
}

fn slider(p: &Palette, id: &str, value: f32, active: Color) -> Widget {
  Widget::Slider {
    id: id.to_string(),
    value,
    min: 0.0,
    max: 100.0,
    style: SliderStyle {
      track_color: p.line,
      active_track_color: active,
      thumb_color: p.text,
      thumb_border: None,
      track_height: 6.0,
      thumb_radius: 8.0,
    },
    bounds: WidgetBounds::default(),
    width: 220.0,
    flex: 0.0,
    grid_col: None,
    grid_row: None,
    col_span: 1,
    row_span: 1,
  }
}

fn progress(p: &Palette, value: f32, fill: Color, width: f32) -> Widget {
  Widget::ProgressBar {
    value,
    min: 0.0,
    max: 100.0,
    style: ProgressBarStyle {
      background_color: Some(p.line),
      fill_color: Some(fill),
      border: None,
      corner_radius: 5.0,
    },
    width: Some(width),
    height: Some(10.0),
    bounds: WidgetBounds::default(),
    layout: Layout::default(),
    flex: 0.0,
    grid_col: None,
    grid_row: None,
    col_span: 1,
    row_span: 1,
  }
}

fn dropdown(p: &Palette) -> Widget {
  Widget::Dropdown {
    id: "region".to_string(),
    options: vec!["Europe".to_string(), "Americas".to_string()],
    selected_index: Some(0),
    expanded: false,
    style: DropdownStyle {
      background: Some(p.raised),
      border: Some(Border { width: 1.0, color: p.line, radius: [0.0; 4] }),
      corner_radius: 6.0,
      text_color: Some(p.text),
      font: None,
    },
    bounds: WidgetBounds::default(),
    width: Some(200.0),
    height: Some(36.0),
    layout: Layout::default(),
    flex: 0.0,
    grid_col: None,
    grid_row: None,
    col_span: 1,
    row_span: 1,
  }
}

fn kpi(
  p: &Palette,
  title: &str,
  value: &str,
  trend: Option<(TrendDirection, &str)>,
) -> Widget {
  Widget::KpiCard {
    id: Some(title.to_lowercase().replace(' ', "_")),
    title: title.to_string(),
    value: value.to_string(),
    trend: trend
      .map(|(direction, v)| KpiTrend { direction, value: v.to_string() }),
    style: KpiCardStyle {
      background: p.surface,
      border_color: p.line,
      border_width: 1.0,
      corner_radius: 8.0,
      label_color: p.muted,
      label_size: 14.0,
      value_color: p.text,
      value_size: 28.0,
      trend_up_color: (0.10, 0.70, 0.25, 1.0),
      trend_down_color: (0.85, 0.15, 0.12, 1.0),
      trend_neutral_color: p.muted,
    },
    bounds: WidgetBounds { x: 0.0, y: 0.0, width: 0.0, height: 104.0 },
    flex: 0.0,
    grid_col: None,
    grid_row: None,
    col_span: 1,
    row_span: 1,
  }
}

/// A row of a control and its caption.
///
/// An auto-sized Row or Column reports the size of its largest child as
/// its own, not the sum, so rows nested in rows get an explicit width
/// from the control width and an estimate of the caption width.
fn captioned(
  p: &Palette,
  control: Widget,
  control_w: f32,
  caption: &str,
) -> Widget {
  let caption_w = caption.len() as f32 * 14.0 * 0.6 + 8.0;
  Ctn::row()
    .spacing(10.0)
    .width(control_w + 10.0 + caption_w)
    .with(vec![control, label(caption, 14.0, p.text)])
}

/// A small grey heading for a group of widgets.
fn heading(p: &Palette, title: &str) -> Widget {
  label(title, 13.0, p.muted)
}

// -- Scenes ---------------------------------------------------------

/// The main widget set: buttons, inputs, toggles, sliders, progress.
fn widgets_scene() -> Scene {
  let p = &DARK;
  let buttons = Ctn::row().spacing(12.0).with(vec![
    button("Save", button_style(p.accent, p.text), 110.0, false),
    button("Confirm", button_style(p.green, p.text), 110.0, false),
    button("Cancel", button_style(p.raised, p.text), 110.0, false),
    button("Disabled", button_style(p.raised, p.text), 110.0, true),
  ]);
  let inputs = Ctn::row().spacing(12.0).with(vec![
    text_input(p, "name", "Ada Lovelace", "", 220.0),
    text_input(p, "email", "", "Email address", 220.0),
    dropdown(p),
  ]);
  let choices = Ctn::row().spacing(28.0).with(vec![
    captioned(p, checkbox(p, "terms", false), 20.0, "Accept terms"),
    captioned(p, checkbox(p, "news", false), 20.0, "Newsletter"),
    captioned(p, toggle(p, "sync", true), 44.0, "Sync"),
    captioned(p, toggle(p, "beta", false), 44.0, "Beta"),
    radio(p, "Monthly", true),
    radio(p, "Yearly", false),
  ]);
  let sliders = Ctn::row().spacing(24.0).with(vec![
    slider(p, "volume", 35.0, p.accent),
    slider(p, "balance", 70.0, p.green),
    slider(p, "gain", 90.0, p.amber),
  ]);
  let bars = Ctn::row().spacing(24.0).with(vec![
    progress(p, 25.0, p.accent, 220.0),
    progress(p, 60.0, p.green, 220.0),
    progress(p, 85.0, p.amber, 220.0),
  ]);
  let body = Ctn::column()
    .spacing(14.0)
    .padding(24.0)
    .flex(1.0)
    .style(panel(p))
    .align(Align::Start)
    .with(vec![
      heading(p, "Buttons"),
      buttons,
      heading(p, "Text input and dropdown"),
      inputs,
      heading(p, "Checkbox, toggle and radio"),
      choices,
      heading(p, "Sliders"),
      sliders,
      heading(p, "Progress"),
      bars,
    ]);
  let root = Ctn::column()
    .spacing(18.0)
    .padding(28.0)
    .with(vec![label("Gloomy widgets", 26.0, p.text), body]);
  Scene { root, provider: None, clear: p.bg, width: 1000, height: 480 }
}

/// A settings form drawn with a built-in theme's color palette.
fn theme_scene(theme: &Theme) -> Scene {
  let p = &Palette::from_theme(theme);
  let primary = button_style(p.accent, (1.0, 1.0, 1.0, 1.0));
  let secondary = ButtonStyle {
    idle: BoxStyle::fill(p.bg).with_border(p.line, 1.0).with_radius(6.0),
    hover: BoxStyle::fill(p.raised).with_border(p.line, 1.0).with_radius(6.0),
    active: BoxStyle::fill(p.raised).with_border(p.line, 1.0).with_radius(6.0),
    disabled: BoxStyle::fill(p.bg).with_radius(6.0),
    text_color: p.text,
  };
  let form = Ctn::column()
    .spacing(18.0)
    .padding(24.0)
    .style(panel(p))
    .flex(1.0)
    .align(Align::Start)
    .with(vec![
      label("Account", 20.0, p.text),
      Ctn::row().spacing(12.0).with(vec![
        text_input(p, "user", "ada", "", 220.0),
        text_input(p, "mail", "", "Email address", 220.0),
      ]),
      Ctn::row().spacing(28.0).with(vec![
        captioned(p, toggle(p, "alerts", true), 44.0, "Alerts"),
        captioned(p, checkbox(p, "2fa", false), 20.0, "Two-factor login"),
      ]),
      Ctn::row().spacing(16.0).with(vec![
        label("Storage", 14.0, p.muted),
        progress(p, 60.0, p.accent, 380.0),
      ]),
      Ctn::row().spacing(12.0).with(vec![
        button("Save", primary, 110.0, false),
        button("Reset", secondary, 110.0, false),
      ]),
    ]);
  let root = Ctn::column()
    .spacing(16.0)
    .padding(28.0)
    .with(vec![label(&format!("{} theme", theme.name), 24.0, p.text), form]);
  Scene { root, provider: None, clear: p.bg, width: 560, height: 340 }
}

/// Column definitions shared by the datagrid scene and its data.
fn order_columns() -> Vec<ColumnDef> {
  vec![
    ColumnDef::new("Order", "order").width(ColumnWidth::Fixed(90.0)),
    ColumnDef::new("Customer", "customer").width(ColumnWidth::Flex(2.0)),
    ColumnDef::new("Region", "region").width(ColumnWidth::Flex(1.0)),
    ColumnDef::new("Items", "items")
      .width(ColumnWidth::Fixed(80.0))
      .align(TextAlign::Right),
    ColumnDef::new("Total", "total")
      .width(ColumnWidth::Fixed(110.0))
      .align(TextAlign::Right),
    ColumnDef::new("Status", "status")
      .width(ColumnWidth::Fixed(110.0))
      .align(TextAlign::Center),
  ]
}

/// Sample orders for the datagrid scene.
fn order_data() -> VecDataSource {
  let customers = [
    "Northwind Traders",
    "Contoso Ltd",
    "Fabrikam Inc",
    "Adventure Works",
    "Tailspin Toys",
    "Wide World Importers",
    "Litware Inc",
    "Proseware",
    "Lucerne Publishing",
    "Margie's Travel",
  ];
  let regions = ["Europe", "Americas", "Asia"];
  let status = ["Shipped", "Pending", "Shipped", "Returned"];
  let columns = ["order", "customer", "region", "items", "total", "status"];
  let rows = customers
    .iter()
    .enumerate()
    .map(|(i, name)| {
      let items = 3 + (i * 7) % 11;
      vec![
        CellValue::Text(format!("#{}", 10421 + i)),
        CellValue::Text(name.to_string()),
        CellValue::Text(regions[i % regions.len()].to_string()),
        CellValue::Integer(items as i64),
        CellValue::Text(format!("{:.2}", items as f64 * 18.75)),
        CellValue::Text(status[i % status.len()].to_string()),
      ]
    })
    .collect();
  VecDataSource::new(columns.iter().map(|c| c.to_string()).collect(), rows)
}

/// A sortable, striped DataGrid with one selected row.
fn datagrid_scene() -> Scene {
  let p = &DARK;
  let grid = Widget::DataGrid {
    id: Some("orders".to_string()),
    bounds: WidgetBounds::default(),
    columns: order_columns(),
    data_source_id: Some("orders".to_string()),
    header_height: 38.0,
    row_height: 34.0,
    striped: true,
    selection_mode: SelectionMode::Single,
    show_vertical_lines: false,
    show_horizontal_lines: true,
    selected_rows: vec![2],
    sort_column: Some(1),
    sort_direction: Some(SortDirection::Ascending),
    style: DataGridStyle {
      header_background: p.raised,
      header_text_color: p.text,
      row_background: p.surface,
      alt_row_background: (0.036, 0.036, 0.046, 1.0),
      row_text_color: p.text,
      hover_background: p.raised,
      selected_background: (0.04, 0.12, 0.36, 1.0),
      grid_line_color: p.line,
      grid_line_width: 1.0,
      cell_padding: 10.0,
    },
    flex: 1.0,
    grid_col: None,
    grid_row: None,
    col_span: 1,
    row_span: 1,
  };
  let root = Ctn::column()
    .spacing(16.0)
    .padding(28.0)
    .with(vec![label("Orders", 24.0, p.text), grid]);
  let mut provider = MapDataProvider::new();
  let mut data = order_data();
  data.sort(1, SortDirection::Ascending);
  provider.register("orders", data);
  Scene {
    root,
    provider: Some(provider),
    clear: p.bg,
    width: 900,
    height: 500,
  }
}

/// KPI cards in a stretched grid above two panels.
fn dashboard_scene() -> Scene {
  let p = &DARK;
  let cards = Ctn::grid(vec![TrackSize::Fr(1.0); 4]).spacing(16.0).with(vec![
    kpi(p, "Revenue", "$48,210", Some((TrendDirection::Up, "+8.4%"))),
    kpi(p, "Active users", "3,842", Some((TrendDirection::Up, "+5.1%"))),
    kpi(p, "Churn", "2.3%", Some((TrendDirection::Down, "-0.4%"))),
    kpi(p, "Open tickets", "17", Some((TrendDirection::Neutral, "0.0%"))),
  ]);
  let usage_row = |name: &str, value: f32, fill: Color| {
    Ctn::row().spacing(12.0).with(vec![
      Ctn::column().width(110.0).with(vec![wide_label(name, 14.0, p.text)]),
      progress(p, value, fill, 300.0),
      label(&format!("{value:.0}%"), 14.0, p.muted),
    ])
  };
  let usage =
    Ctn::column().spacing(16.0).padding(20.0).flex(1.0).style(panel(p)).with(
      vec![
        label("Capacity", 16.0, p.text),
        usage_row("CPU", 62.0, p.accent),
        usage_row("Memory", 78.0, p.amber),
        usage_row("Storage", 41.0, p.green),
        usage_row("Network", 23.0, p.accent),
      ],
    );
  let actions = Ctn::column()
    .spacing(12.0)
    .padding(20.0)
    .width(260.0)
    .style(panel(p))
    .align(Align::Start)
    .with(vec![
      label("Actions", 16.0, p.text),
      button("Export report", button_style(p.accent, p.text), 200.0, false),
      button("Invite user", button_style(p.raised, p.text), 200.0, false),
      captioned(p, toggle(p, "maint", false), 44.0, "Maintenance mode"),
    ]);
  let lower = Ctn::row()
    .spacing(16.0)
    .align(Align::Stretch)
    .flex(1.0)
    .with(vec![usage, actions]);
  let root = Ctn::column().spacing(18.0).padding(28.0).with(vec![
    label("Operations", 24.0, p.text),
    cards,
    lower,
  ]);
  Scene { root, provider: None, clear: p.bg, width: 1000, height: 560 }
}

/// A labelled cell for the layout scene.
fn cell(p: &Palette, fill: Color) -> Ctn {
  Ctn::column().padding(14.0).style(BoxStyle {
    background: Some(fill),
    border: Some(Border { width: 1.0, color: p.line, radius: [0.0; 4] }),
    corner_radii: [6.0; 4],
    ..Default::default()
  })
}

/// Flex rows and a grid with fractional columns and a spanning cell.
fn layout_scene() -> Scene {
  let p = &DARK;
  let sidebar = Ctn::column()
    .spacing(10.0)
    .padding(18.0)
    .width(200.0)
    .style(panel(p))
    .with(vec![
      label("Sidebar", 16.0, p.text),
      label("width: Some(200.0)", 13.0, p.muted),
    ]);
  let grid = Ctn::grid(vec![
    TrackSize::Fr(2.0),
    TrackSize::Fr(1.0),
    TrackSize::Fr(1.0),
  ])
  .spacing(12.0)
  .flex(1.0)
  .with(vec![
    cell(p, p.raised)
      .height(90.0)
      .with(vec![wide_label("Fr(2.0)", 15.0, p.text)]),
    cell(p, p.raised)
      .height(90.0)
      .with(vec![wide_label("Fr(1.0)", 15.0, p.text)]),
    cell(p, p.raised)
      .height(90.0)
      .with(vec![wide_label("Fr(1.0)", 15.0, p.text)]),
    cell(p, (0.03, 0.08, 0.22, 1.0))
      .height(90.0)
      .span(2)
      .with(vec![wide_label("col_span: 2", 15.0, p.text)]),
    cell(p, p.raised)
      .height(90.0)
      .with(vec![wide_label("Fr(1.0)", 15.0, p.text)]),
    cell(p, (0.03, 0.08, 0.22, 1.0))
      .height(90.0)
      .span(3)
      .with(vec![wide_label("col_span: 3", 15.0, p.text)]),
  ]);
  let toolbar =
    Ctn::row().spacing(12.0).padding(12.0).style(panel(p)).with(vec![
      wide_label(
        "Row: a label with flex: 1.0 and two fixed buttons",
        14.0,
        p.text,
      ),
      button("Left", button_style(p.raised, p.text), 80.0, false),
      button("Right", button_style(p.accent, p.text), 80.0, false),
    ]);
  let content =
    Ctn::column().spacing(16.0).padding(18.0).flex(1.0).style(panel(p)).with(
      vec![
        label("Content, flex: 1.0", 16.0, p.text),
        toolbar,
        label(
          "Grid, template_columns: [Fr(2.0), Fr(1.0), Fr(1.0)]",
          14.0,
          p.muted,
        ),
        grid,
      ],
    );
  let body = Ctn::row()
    .spacing(16.0)
    .align(Align::Stretch)
    .flex(1.0)
    .with(vec![sidebar, content]);
  let root = Ctn::column()
    .spacing(18.0)
    .padding(28.0)
    .with(vec![label("Layout", 24.0, p.text), body]);
  Scene { root, provider: None, clear: p.bg, width: 1000, height: 560 }
}

// -- Output ---------------------------------------------------------

/// Renders a scene to an RGBA image.
pub fn render(scene: &mut Scene) -> anyhow::Result<image::RgbaImage> {
  let mut renderer = HeadlessRenderer::new(scene.width, scene.height, 1.0)?;
  let (r, g, b, a) = scene.clear;
  renderer
    .renderer_mut()
    .set_clear_color(r as f64, g as f64, b as f64, a as f64);
  let provider = scene.provider.as_ref().map(|p| p as &dyn DataProvider);
  renderer.render_to_image(&mut scene.root, None, provider)
}

/// Writes an image as a PNG with the strongest compression.
pub fn save_png(image: &image::RgbaImage, path: &Path) -> anyhow::Result<()> {
  let file = std::io::BufWriter::new(std::fs::File::create(path)?);
  let encoder = PngEncoder::new_with_quality(
    file,
    CompressionType::Best,
    FilterType::Adaptive,
  );
  encoder.write_image(
    image.as_raw(),
    image.width(),
    image.height(),
    image::ExtendedColorType::Rgba8,
  )?;
  Ok(())
}

fn main() -> anyhow::Result<()> {
  let mut out = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("snapshots");
  let mut names: Vec<String> = Vec::new();
  let mut args = std::env::args().skip(1);
  while let Some(arg) = args.next() {
    if arg == "--out" {
      out = PathBuf::from(args.next().expect("--out needs a directory"));
    } else {
      names.push(arg);
    }
  }
  if names.is_empty() {
    names = SCENES.iter().map(|s| s.to_string()).collect();
  }
  std::fs::create_dir_all(&out)?;
  for name in &names {
    let Some(mut scene) = build_scene(name) else {
      anyhow::bail!("unknown scene {name}; known: {}", SCENES.join(", "));
    };
    let image = render(&mut scene)?;
    let path = out.join(format!("gallery-{name}.png"));
    save_png(&image, &path)?;
    let size = std::fs::metadata(&path)?.len();
    println!("{} ({} KB)", path.display(), size / 1024);
  }
  Ok(())
}

#[cfg(test)]
mod tests {
  use super::*;
  use gloomy_core::compute_layout;

  /// Lays a scene out at its image size.
  fn laid_out(name: &str) -> Scene {
    let mut scene = build_scene(name).expect("scene");
    let (w, h) = (scene.width as f32, scene.height as f32);
    // Same as HeadlessRenderer::render_to_image.
    if let Widget::Container { bounds, .. } = &mut scene.root {
      bounds.width = w;
      bounds.height = h;
    }
    compute_layout(&mut scene.root, 0.0, 0.0, w, h);
    scene
  }

  /// Collects every widget in a tree.
  fn walk<'a>(w: &'a Widget, out: &mut Vec<&'a Widget>) {
    out.push(w);
    if let Widget::Container { children, .. } = w {
      for c in children {
        walk(c, out);
      }
    }
  }

  #[test]
  fn every_scene_builds() {
    for name in SCENES {
      assert!(build_scene(name).is_some(), "{name}");
    }
    assert!(build_scene("nope").is_none());
  }

  #[test]
  fn kpi_cards_get_width_and_stay_inside_image() {
    let scene = laid_out("dashboard");
    let mut all = Vec::new();
    walk(&scene.root, &mut all);
    let cards: Vec<WidgetBounds> = all
      .iter()
      .filter(|w| matches!(w, Widget::KpiCard { .. }))
      .map(|w| w.bounds())
      .collect();
    assert_eq!(cards.len(), 4);
    for b in cards {
      assert!(b.width > 100.0, "card too narrow: {b:?}");
      assert!(b.x >= 0.0);
    }
  }

  #[test]
  fn datagrid_scene_has_data() {
    let scene = build_scene("datagrid").expect("scene");
    let provider = scene.provider.expect("provider");
    let source = provider.get_source("orders").expect("orders");
    assert_eq!(source.row_count(), 10);
  }
}
