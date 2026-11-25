//! Borders and visual effects showcase.
//!
//! Demonstrates gradient borders, a neon glow (border plus shadow), a
//! custom-styled text input and a gradient button with a drop shadow.
//!
//! Run with: cargo run --example borders_showcase

use gloomy_app::GloomyApp;
use gloomy_core::{
  interaction::InteractionState,
  layout::{Align, Direction, Justify, Layout},
  layout_engine::compute_layout,
  style::{Border, BoxStyle, ButtonStyle, Gradient, Shadow, TextInputStyle},
  ui::render_ui,
  widget::{TextAlign, Widget, WidgetBounds},
  Vec2,
};
use std::{cell::RefCell, rc::Rc};

struct AppState {
  interaction: InteractionState,
}

fn main() -> anyhow::Result<()> {
  env_logger::init();

  let state =
    Rc::new(RefCell::new(AppState { interaction: InteractionState::new() }));

  let state_draw = state.clone();
  let state_move = state.clone();

  GloomyApp::new()
    .on_cursor_move(move |_win, x, y| {
      state_move.borrow_mut().interaction.update_mouse(Vec2::new(x, y));
    })
    .on_draw(move |win, ctx| {
      let s = state_draw.borrow_mut();
      let (w, h) = (win.config.width as f32, win.config.height as f32);

      let mut ui = build_ui(w, h);
      compute_layout(&mut ui, 0.0, 0.0, w, h);

      render_ui(
        &ui,
        &mut win.renderer,
        ctx.device,
        ctx.queue,
        Some(&s.interaction),
        None,
      );
    })
    .run()
}

/// Builds the showcase widget tree for a window of the given size.
pub fn build_ui(w: f32, h: f32) -> Widget {
  let mut root = Widget::container();
  if let Widget::Container {
    id,
    scrollable,
    bounds,
    width,
    height,
    style,
    padding,
    layout,
    children,
    ..
  } = &mut root
  {
    *id = Some("root".to_string());
    *scrollable = true;
    *bounds = WidgetBounds { x: 0.0, y: 0.0, width: w, height: h };
    *width = Some(w);
    *height = Some(h);
    *style = BoxStyle::fill((0.1, 0.1, 0.12, 1.0));
    *padding = 20.0;
    *layout = Layout {
      direction: Direction::Column,
      spacing: 30.0,
      // Start to prevent left-cutoff on small screens.
      align_items: Align::Start,
      ..Default::default()
    };
    *children = vec![
      Widget::label("Advanced Visuals Showcase"),
      gradient_border_card(),
      neon_glow_card(),
      styled_input(),
      gradient_button(),
    ];
  }
  root
}

/// Returns a centered label.
fn centered_label(text: &str) -> Widget {
  let mut w = Widget::label(text);
  if let Widget::Label { text_align, .. } = &mut w {
    *text_align = TextAlign::Center;
  }
  w
}

/// Returns a fixed-size container that centers its children.
fn card(
  width: f32,
  height: f32,
  style: BoxStyle,
  padding: f32,
  children: Vec<Widget>,
) -> Widget {
  let mut w = Widget::container();
  if let Widget::Container {
    width: cw,
    height: ch,
    style: cs,
    padding: cp,
    layout,
    children: cc,
    ..
  } = &mut w
  {
    *cw = Some(width);
    *ch = Some(height);
    *cs = style;
    *cp = padding;
    *layout = Layout {
      justify_content: Justify::Center,
      align_items: Align::Center,
      ..Default::default()
    };
    *cc = children;
  }
  w
}

/// A 4px gradient border.
///
/// Borders are a single solid color, so the gradient border is drawn as a
/// gradient-filled outer box whose padding is the border width, with a
/// solid inner box on top.
fn gradient_border_card() -> Widget {
  const BORDER: f32 = 4.0;
  const RADIUS: f32 = 16.0;
  let mut inner = card(
    400.0 - 2.0 * BORDER,
    80.0 - 2.0 * BORDER,
    BoxStyle::fill((0.15, 0.15, 0.2, 1.0)).with_radius(RADIUS - BORDER),
    0.0,
    vec![centered_label("Gradient Border (4px)")],
  );
  if let Widget::Container { flex, .. } = &mut inner {
    *flex = 1.0;
  }
  let mut outer = card(
    400.0,
    80.0,
    BoxStyle {
      gradient: Some(Gradient {
        // Pink to cyan.
        start: (1.0, 0.0, 0.5, 1.0),
        end: (0.0, 1.0, 1.0, 1.0),
      }),
      corner_radii: [RADIUS; 4],
      ..Default::default()
    },
    BORDER,
    vec![inner],
  );
  if let Widget::Container { layout, .. } = &mut outer {
    layout.align_items = Align::Stretch;
  }
  outer
}

/// An orange border with a matching soft shadow, giving a glow.
fn neon_glow_card() -> Widget {
  card(
    400.0,
    80.0,
    BoxStyle {
      background: Some((0.1, 0.1, 0.1, 1.0)),
      border: Some(Border {
        width: 2.0,
        color: (1.0, 0.6, 0.0, 1.0),
        ..Default::default()
      }),
      shadow: Some(Shadow {
        offset: (0.0, 0.0),
        blur: 20.0,
        color: (1.0, 0.6, 0.0, 0.6),
      }),
      corner_radii: [8.0; 4],
      ..Default::default()
    },
    0.0,
    vec![centered_label("Neon Glow (Border + Shadow)")],
  )
}

/// A text input with a dark idle style and a green focus border.
fn styled_input() -> Widget {
  let fill = Some((0.05, 0.05, 0.05, 1.0));
  Widget::TextInput {
    id: "styled_input".to_string(),
    value: "Custom Input Style".to_string(),
    placeholder: "Type here...".to_string(),
    font_size: 16.0,
    text_align: TextAlign::Left,
    bounds: WidgetBounds { x: 0.0, y: 0.0, width: 400.0, height: 40.0 },
    validation: None,
    width: 400.0,
    height: 40.0,
    flex: 0.0,
    grid_col: None,
    grid_row: None,
    col_span: 1,
    row_span: 1,
    style: TextInputStyle {
      idle: BoxStyle {
        background: fill,
        border: Some(Border {
          width: 1.0,
          color: (0.4, 0.4, 0.4, 1.0),
          ..Default::default()
        }),
        ..Default::default()
      },
      focused: BoxStyle {
        background: fill,
        border: Some(Border {
          width: 2.0,
          // Green focus ring.
          color: (0.2, 0.8, 0.2, 1.0),
          ..Default::default()
        }),
        ..Default::default()
      },
      ..Default::default()
    },
  }
}

/// Returns a rounded gradient box with a drop shadow and a light border.
fn gradient_box(
  start: (f32, f32, f32, f32),
  end: (f32, f32, f32, f32),
) -> BoxStyle {
  BoxStyle {
    gradient: Some(Gradient { start, end }),
    border: Some(Border {
      width: 2.0,
      color: (1.0, 1.0, 1.0, 0.3),
      ..Default::default()
    }),
    shadow: Some(Shadow {
      offset: (0.0, 4.0),
      blur: 12.0,
      color: (0.0, 0.0, 0.0, 0.6),
    }),
    corner_radii: [25.0; 4],
    ..Default::default()
  }
}

/// A purple-to-pink gradient button that lightens on hover.
fn gradient_button() -> Widget {
  Widget::Button {
    text: "Gradient Button".to_string(),
    action: "btn".to_string(),
    bounds: WidgetBounds { x: 0.0, y: 0.0, width: 250.0, height: 50.0 },
    style: ButtonStyle {
      idle: gradient_box((0.4, 0.0, 0.8, 1.0), (0.8, 0.0, 0.4, 1.0)),
      hover: gradient_box((0.5, 0.1, 0.9, 1.0), (0.9, 0.1, 0.5, 1.0)),
      active: gradient_box((0.3, 0.0, 0.6, 1.0), (0.6, 0.0, 0.3, 1.0)),
      ..Default::default()
    },
    width: Some(250.0),
    height: Some(50.0),
    disabled: false,
    layout: Layout::default(),
    flex: 0.0,
    grid_col: None,
    grid_row: None,
    col_span: 1,
    row_span: 1,
    font: None,
  }
}
