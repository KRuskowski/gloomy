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
