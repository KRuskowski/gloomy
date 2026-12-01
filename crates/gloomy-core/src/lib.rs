//! Gloomy Core - GPU rendering primitives for the gloomy UI library.
//!
//! This crate provides the foundational rendering components:
//! - SDF-based primitive rendering (rectangles, circles, lines, arcs)
//! - TTF text rendering
//! - Container-based layout system
//! - RON-based declarative UI definitions
//! - Flexbox-style layout engine
//! - Interactive UI elements (buttons)
//! - GPU context management

pub mod animation;
pub mod clipboard;
mod color_glyphs;
pub mod container;
pub mod cursor;
pub mod data_source;
pub mod datagrid;
pub mod fonts;
pub mod headless;
pub mod icons;
pub mod image_renderer;
pub mod images;
pub mod input;
pub mod interaction;
pub mod kbd;
pub mod key_chord;
pub mod kpi;
pub mod layout;
pub mod layout_engine;
pub mod links;
pub mod markdown;
pub mod overlay;
pub mod paint;
pub mod primitives;
pub mod rect;
pub mod renderer;
pub mod rich_text;
pub mod scrollbar;
pub mod spinner;
pub mod style;
pub mod style_context;
pub mod svg_loader;
pub mod tab_bar;
pub mod text;
pub mod text_area;
pub mod text_edit;
pub mod text_highlight;
pub mod text_layout;
pub mod texture;
pub mod theme;
pub mod tree;
pub mod ui;
pub mod validation;
pub mod virtual_list;
pub mod widget;
pub mod widget_state;

#[cfg(test)]
mod tests;

pub use animation::{Animator, Easing, Effect, Spring};
pub use clipboard::{Clipboard, MemoryClipboard};
pub use container::Container;
pub use data_source::{CellValue, DataSource, VecDataSource};
pub use datagrid::{
  ColumnDef, ColumnWidth, DataGrid, DataGridStyle, SelectionMode,
  SortDirection,
};
pub use glam::{Vec2, Vec4};
pub use headless::{HeadlessConfig, HeadlessRenderer};
pub use icons::Icon;
pub use input::{InputEvent, Key, Modifiers, Shortcuts};
pub use interaction::InteractionState;
pub use kpi::{KpiCard, KpiCardStyle, KpiTrend, TrendDirection};
pub use layout::{Align, Direction, Justify, Layout};
pub use layout_engine::compute_layout;
pub use markdown::{CodeHighlighter, Highlighter, MarkdownStyle};
pub use primitives::{Instance, PrimitiveRenderer};
pub use rect::Rect;
pub use renderer::{GloomyRenderer, LayerGroup};
pub use style::{
  Border, BorderStyle, BoxStyle, ButtonStyle, GlobalStyle, Gradient, Shadow,
  TextInputStyle,
};
pub use style_context::StyleContext;
pub use tab_bar::{TabBarItem, TabBarStyle, TabStatus};
pub use text::TextRenderer;
pub use text_area::{
  handle_input_event, handle_pointer_event, scroll_at, PointerEvent,
  SubmitMode, TextAreaStyle, TextEvent,
};
pub use text_highlight::{
  LineHighlighter, MarkdownHighlighter, MarkdownSyntaxColors, TextHighlighter,
};
pub use theme::{srgb_hex, ColorPalette, PsychotropicPalette, Theme};
pub use ui::{hit_test, load_ui, parse_ui, render_ui, RenderContext};
pub use virtual_list::{tick, VirtualListState, VirtualListStyle};
pub use widget::{Widget, WidgetBounds};
