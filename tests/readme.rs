//! Keeps the code in README.md compiling and accurate.
//!
//! - The first `rust` block must equal `examples/quickstart.rs`, which
//!   cargo builds with the other examples.
//! - Every other `rust` block must appear, ignoring indentation, in one
//!   of the snippet functions below, which the compiler checks.
//! - Every `ron` block must parse as a widget tree.

use std::path::Path;

/// Reads a file relative to the crate root.
fn read(path: &str) -> String {
  let full = Path::new(env!("CARGO_MANIFEST_DIR")).join(path);
  std::fs::read_to_string(&full)
    .unwrap_or_else(|e| panic!("read {}: {}", full.display(), e))
}

/// Returns the bodies of all fenced code blocks with the given language.
fn blocks(markdown: &str, lang: &str) -> Vec<String> {
  let fence = format!("```{lang}");
  let mut out = Vec::new();
  let mut current: Option<Vec<&str>> = None;
  for line in markdown.lines() {
    match current.as_mut() {
      None if line.trim_end() == fence => current = Some(Vec::new()),
      Some(lines) if line.trim_end() == "```" => {
        out.push(lines.join("\n"));
        current = None;
      }
      Some(lines) => lines.push(line),
      None => {}
    }
  }
  out
}

/// Strips each line's leading whitespace and drops blank lines.
fn normalize(code: &str) -> String {
  code
    .lines()
    .map(str::trim)
    .filter(|l| !l.is_empty())
    .collect::<Vec<_>>()
    .join("\n")
}

#[test]
fn quickstart_block_matches_example() {
  let readme = read("README.md");
  let rust = blocks(&readme, "rust");
  assert!(!rust.is_empty(), "README has no rust blocks");
  assert_eq!(
    rust[0].trim(),
    read("examples/quickstart.rs").trim(),
    "README quickstart differs from examples/quickstart.rs"
  );
}

#[test]
fn other_rust_blocks_are_compiled_snippets() {
  let readme = read("README.md");
  let source = normalize(&read("tests/readme.rs"));
  for block in blocks(&readme, "rust").iter().skip(1) {
    assert!(
      source.contains(&normalize(block)),
      "README block is not in tests/readme.rs:\n{block}"
    );
  }
}

#[test]
fn ron_blocks_parse() {
  let readme = read("README.md");
  let ron = blocks(&readme, "ron");
  assert!(!ron.is_empty(), "README has no ron blocks");
  for block in ron {
    if let Err(e) = gloomy_core::parse_ui(&block) {
      panic!("README RON block does not parse: {e}\n{block}");
    }
  }
}

#[test]
fn theme_files_load() {
  snippet_theme().expect("theme snippet");
}

#[test]
fn style_snippet_builds() {
  snippet_style();
}

// -- Snippets shown in README.md ------------------------------------

fn snippet_theme() -> anyhow::Result<()> {
  use gloomy_core::style::GlobalStyle;
  use gloomy_core::{StyleContext, Theme};

  let mut ctx = StyleContext::new(Theme::dark(), GlobalStyle::default());
  ctx.set_theme(Theme::load("themes/light.ron")?);
  let primary = ctx.get_theme_color_or("primary", (0.2, 0.5, 0.9, 1.0));
  assert_eq!(primary, ctx.theme.colors.primary);
  Ok(())
}

fn snippet_style() {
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
  assert_eq!(card.corner_radii, [8.0; 4]);
  assert!(button.idle.background.is_some());
}

/// Compiled but not run: it needs a GPU adapter or lavapipe.
#[allow(dead_code)]
fn snippet_headless() -> anyhow::Result<()> {
  use gloomy_core::{load_ui, HeadlessConfig, HeadlessRenderer};

  let mut ui = load_ui("examples/ui/style_demo.ron")?;
  let mut renderer = HeadlessRenderer::new(HeadlessConfig {
    width: 800,
    height: 600,
    ..Default::default()
  })?;
  renderer.save_screenshot(&mut ui, "style_demo.png", None, None)?;
  Ok(())
}
