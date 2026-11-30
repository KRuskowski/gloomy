//! Text areas for editing files: Fira Code, line numbers, current line,
//! indent guides, unwrapped lines and syntax colours (`text_highlight`).
//! Pixels are drawn on a software adapter (lavapipe/llvmpipe via
//! `force_fallback_adapter`); without an adapter the pixel tests print a
//! note and pass, the others still run.

use gloomy_core::fonts::{self, FontFace};
use gloomy_core::input::{Key, Modifiers};
use gloomy_core::layout::{Align, Direction, Layout};
use gloomy_core::style::BoxStyle;
use gloomy_core::text_area::{ime_cursor_area, measure_text_area};
use gloomy_core::text_area::{SubmitMode, TextAreaStyle};
use gloomy_core::text_highlight::{
  MarkdownHighlighter, MarkdownSyntaxColors, TextHighlighter,
};
use gloomy_core::theme::Theme;
use gloomy_core::widget::Color;
use gloomy_core::{Vec2, Widget};
use gloomy_driver::diff::{compare_images, DiffConfig};
use gloomy_driver::GloomyDriver;

const SNAPSHOTS: &str =
  concat!(env!("CARGO_MANIFEST_DIR"), "/tests/snapshots");

/// One renderer at a time (see animation_icons.rs).
fn gpu() -> std::sync::MutexGuard<'static, ()> {
  static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
  LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

const NOTES: &str = concat!(
  "# Project notes\n\n<!-- read before every session -->\n",
  "Answer **briefly** and in *plain* words. Run `cargo test` before a ",
  "commit, and keep the changelog up to date for every change.\n",
  r#"
## Style

- Two-space indents, see [the guide](https://example.org/style).
  - No trailing comments
- [x] Keep the changelog

> Ask before deleting files.

```rust
fn main() {
    println!("hi");
}
```
"#
);

fn markdown() -> TextHighlighter {
  TextHighlighter::new(MarkdownHighlighter::new(
    MarkdownSyntaxColors::psychotropic(),
  ))
}

/// An editor: Fira Code, line numbers, indent guides, Markdown colours.
fn editor(id: &str, text: &str, lines: usize, theme: &Theme) -> Widget {
  let mut w = Widget::text_area(id);
  if let Widget::TextArea {
    value,
    font,
    line_numbers,
    indent_guides,
    highlighter,
    style,
    min_lines,
    max_lines,
    submit,
    clear_on_submit,
    font_size,
    ..
  } = &mut w
  {
    *value = text.to_string();
    *font = Some(fonts::FIRA_CODE.to_string());
    *line_numbers = true;
    *indent_guides = true;
    *highlighter = markdown();
    *style = TextAreaStyle::editor(theme);
    style.indent_width = 2;
    *min_lines = lines;
    *max_lines = lines;
    *submit = SubmitMode::Never;
    *clear_on_submit = false;
    *font_size = 14.0;
  }
  w
}

fn column(children: Vec<Widget>, bg: Color) -> Widget {
  let mut root = Widget::container();
  if let Widget::Container { children: c, layout, padding, style, .. } =
    &mut root
  {
    *layout = Layout {
      direction: Direction::Column,
      spacing: 14.0,
      align_items: Align::Stretch,
      ..Layout::default()
    };
    *padding = 20.0;
    *style = BoxStyle::fill(bg);
    *c = children;
  }
  root
}

fn set(w: &mut Widget, f: impl FnOnce(&mut Widget)) {
  f(w);
}

/// Renders the driver, or `None` without an adapter.
fn render(d: &mut GloomyDriver) -> Option<image::RgbaImage> {
  if let Err(e) = d.init_renderer(true) {
    eprintln!("skipping pixels: {e}");
    return None;
  }
  Some(d.render_to_image(None).expect("render"))
}

/// Compares with the golden `name`, writing it when missing.
fn check_image(name: &str, actual: &image::RgbaImage) {
  let dir = std::path::Path::new(SNAPSHOTS);
  let golden_path = dir.join(format!("{name}.png"));
  if !golden_path.exists() {
    actual.save(&golden_path).expect("save golden");
    eprintln!("wrote new golden {}", golden_path.display());
    return;
  }
  let golden = image::open(&golden_path).expect("read golden").to_rgba8();
  let config = DiffConfig { threshold: 24, ..Default::default() };
  let report = compare_images(&golden, actual, &config, None);
  let size_ok = golden.dimensions() == actual.dimensions();
  if !size_ok || report.diff_ratio > 0.004 {
    let actual_path = dir.join(format!("{name}_actual.png"));
    actual.save(&actual_path).expect("save actual");
    panic!(
      "snapshot {name}: {:.3}% of pixels differ, size ok: {size_ok}; see {}",
      report.diff_ratio * 100.0,
      actual_path.display()
    );
  }
}

/// How many pixels in the rectangle are close to `color` (sRGB 0-255).
fn count_near(
  img: &image::RgbaImage,
  rect: (u32, u32, u32, u32),
  color: [u8; 3],
  tolerance: i32,
) -> usize {
  let (x0, y0, w, h) = rect;
  let mut n = 0;
  for y in y0..(y0 + h).min(img.height()) {
    for x in x0..(x0 + w).min(img.width()) {
      let p = img.get_pixel(x, y).0;
      let near =
        (0..3).all(|i| (p[i] as i32 - color[i] as i32).abs() <= tolerance);
      if near {
        n += 1;
      }
    }
  }
  n
}

const RED: Color = (1.0, 0.0, 0.0, 1.0);

fn srgb(c: Color) -> [u8; 3] {
  let f = |v: f32| {
    let s = if v <= 0.0031308 {
      v * 12.92
    } else {
      1.055 * v.powf(1.0 / 2.4) - 0.055
    };
    (s.clamp(0.0, 1.0) * 255.0).round() as u8
  };
  [f(c.0), f(c.1), f(c.2)]
}

#[test]
fn fira_code_is_bundled_monospace_with_a_bold_face() {
  let face = fonts::fira_code();
  assert!(matches!(face, FontFace::Custom(_)));
  assert_eq!(FontFace::from_name(Some(fonts::FIRA_CODE)), face);
  assert_eq!(face.name(), fonts::FIRA_CODE);
  assert!(face.is_mono());
  assert_eq!(face.bolder(), fonts::fira_code_bold());
  assert!(fonts::fira_code_bold().is_mono());
  let i = fonts::measure(face, 14.0, "iiii");
  let w = fonts::measure(face, 14.0, "WWWW");
  assert!((i - w).abs() < 0.01, "{i} vs {w}");
  // Bold has the same advance, so bold words keep the columns.
  let b = fonts::measure(fonts::fira_code_bold(), 14.0, "WWWW");
  assert!((b - w).abs() < 0.01, "{b} vs {w}");
  // Not Liberation Mono under another name.
  let lib = fonts::measure(FontFace::Mono, 14.0, "WWWW");
  assert!((lib - w).abs() > 0.5, "{lib} vs {w}");
  // No ligatures: `->` is as wide as two characters.
  let arrow = fonts::measure(face, 14.0, "->");
  assert!((arrow - fonts::measure(face, 14.0, "ab")).abs() < 0.01);
}

#[test]
fn without_wrapping_long_lines_stay_one_line_and_scroll_sideways() {
  let theme = Theme::psychotropic();
  let long = "word ".repeat(60);
  let mut area = editor("e", &long, 1, &theme);
  set(&mut area, |w| {
    if let Widget::TextArea { max_lines, .. } = w {
      *max_lines = 10;
    }
  });
  let wrapped = measure_text_area(&area, 400.0);
  if let Widget::TextArea { wrap, .. } = &mut area {
    *wrap = false;
  }
  let unwrapped = measure_text_area(&area, 400.0);
  assert!(wrapped > unwrapped * 2.0, "{wrapped} vs {unwrapped}");

  let root = column(vec![area], theme.colors.background);
  let mut d = GloomyDriver::new(root, 440.0, 200.0);
  d.focus("e");
  d.press(Key::End, Modifiers::NONE);
  let state = d.interaction.text_edit("e").expect("state");
  assert!(state.scroll_x > 1000.0, "scroll_x {}", state.scroll_x);
  assert_eq!(state.scroll_y, 0.0);
  // The caret is in view, right of the gutter.
  let (caret, _) = ime_cursor_area(&d.root, &d.interaction).expect("caret");
  let b = d.absolute_bounds("e").unwrap();
  assert!(caret.x > b.x + 40.0 && caret.x < b.x + b.width, "{caret}");
  d.press(Key::Home, Modifiers::NONE);
  let state = d.interaction.text_edit("e").expect("state");
  assert!(state.scroll_x < 0.5, "scroll_x {}", state.scroll_x);
}

/// Window position of the start of `line` (0-based) of editor `id`'s
/// text, a little into the line.
fn line_point(d: &GloomyDriver, id: &str, line: usize, x: f32) -> Vec2 {
  let b = d.absolute_bounds(id).unwrap();
  let Some(Widget::TextArea { style, font_size, .. }) = d.find(id) else {
    panic!("no editor {id}");
  };
  let h = (font_size * style.line_height)
    .max(fonts::line_metrics(fonts::fira_code(), *font_size).height());
  Vec2::new(b.x + x, b.y + style.padding + h * (line as f32 + 0.5))
}

#[test]
fn clicks_find_the_text_right_of_the_gutter() {
  let theme = Theme::psychotropic();
  let text = "alpha\nbravo charlie\ndelta";
  let root = column(vec![editor("e", text, 5, &theme)], (0.0, 0.0, 0.0, 1.0));
  let mut d = GloomyDriver::new(root, 400.0, 200.0);
  let b = d.absolute_bounds("e").unwrap();
  // Where the text of line 2 starts: the caret there sits right of the
  // gutter.
  d.focus("e");
  d.press(Key::Down, Modifiers::NONE);
  d.press(Key::Home, Modifiers::NONE);
  let (start, _) = ime_cursor_area(&d.root, &d.interaction).unwrap();
  let gutter = start.x - b.x;
  assert!(gutter > 30.0, "text starts {gutter} px in");
  // A click just right of that start lands at the start of the line.
  d.click_at(line_point(&d, "e", 1, gutter + 2.0));
  assert_eq!(d.cursor("e"), Some(6));
  // A click on a line number selects the whole line.
  d.click_at(line_point(&d, "e", 1, 12.0));
  assert_eq!(d.selection("e").as_deref(), Some("bravo charlie\n"));
  // Shift+click on another number takes that line in too.
  let p = line_point(&d, "e", 2, 12.0);
  d.mouse_down(p, Modifiers::SHIFT);
  d.mouse_up(p);
  assert_eq!(d.selection("e").as_deref(), Some("bravo charlie\ndelta"));
}

#[test]
fn editor_snapshot() {
  let _gpu = gpu();
  let theme = Theme::psychotropic();
  let mut wrapped = editor("notes", NOTES, 14, &theme);
  let mut unwrapped = editor("long", NOTES, 5, &theme);
  set(&mut unwrapped, |w| {
    if let Widget::TextArea { wrap, .. } = w {
      *wrap = false;
    }
  });
  set(&mut wrapped, |_| {});
  let root = column(vec![wrapped, unwrapped], theme.colors.background);
  let mut d = GloomyDriver::new(root, 620.0, 520.0);
  // The caret on line 4 (the long paragraph), its line highlighted.
  d.focus("notes");
  d.press(Key::Home, Modifiers::CTRL);
  for _ in 0..3 {
    d.press(Key::Down, Modifiers::NONE);
  }
  d.press(Key::End, Modifiers::NONE);
  let Some(img) = render(&mut d) else { return };
  check_image("text_editor", &img);
}

#[test]
fn line_numbers_and_colours_reach_the_screen() {
  let _gpu = gpu();
  let theme = Theme::psychotropic();
  let colors = MarkdownSyntaxColors::psychotropic();
  let text = "# Heading here\nplain\n`code code code`";
  let bg = (0.0, 0.0, 0.0, 1.0);
  let make = |numbers: bool, hl: bool| {
    let mut w = editor("e", text, 4, &theme);
    if let Widget::TextArea {
      line_numbers,
      highlighter,
      font_size,
      style,
      ..
    } = &mut w
    {
      *line_numbers = numbers;
      *font_size = 20.0;
      // A color no text has, to find the numbers by.
      style.gutter_color = RED;
      if !hl {
        *highlighter = TextHighlighter::none();
      }
    }
    GloomyDriver::new(column(vec![w], bg), 400.0, 200.0)
  };
  let mut d = make(true, true);
  let Some(img) = render(&mut d) else { return };
  let b = d.absolute_bounds("e").unwrap();
  let gutter = (b.x as u32 + 4, b.y as u32, 30, b.height as u32);
  let gutter_text = srgb(RED);
  let numbers = count_near(&img, gutter, gutter_text, 40);
  assert!(numbers > 20, "line numbers: {numbers} pixels");
  let body = (b.x as u32 + 40, b.y as u32, b.width as u32 - 50, 120);
  let heading = count_near(&img, body, srgb(colors.heading), 30);
  let code = count_near(&img, body, srgb(colors.code), 30);
  assert!(heading > 20, "heading color: {heading} pixels");
  assert!(code > 20, "code color: {code} pixels");

  let mut plain = make(false, false);
  let img = render(&mut plain).unwrap();
  let numbers = count_near(&img, gutter, gutter_text, 40);
  assert!(numbers < 5, "no line numbers: {numbers} pixels");
  let heading = count_near(&img, body, srgb(colors.heading), 30);
  assert!(heading < 5, "no heading color: {heading} pixels");
}

/// Layout and highlighting of a 32 KiB Markdown file, the size limit of
/// chook's instruction files: the first time, an edit, and a frame with
/// nothing changed. Timings are printed (`--nocapture`); the bound is
/// loose so a slow debug build on a busy machine still passes.
#[test]
fn a_32_kib_markdown_file_stays_fast() {
  let theme = Theme::psychotropic();
  let mut text = String::new();
  while text.len() < 32 * 1024 {
    text.push_str(NOTES);
    text.push('\n');
  }
  let root =
    column(vec![editor("big", &text, 30, &theme)], (0.0, 0.0, 0.0, 1.0));
  let mut d = GloomyDriver::new(root, 900.0, 800.0);
  d.focus("big");
  // The first key lays the whole text out and highlights it.
  let t = std::time::Instant::now();
  d.press(Key::End, Modifiers::CTRL);
  let first = t.elapsed();
  let t = std::time::Instant::now();
  d.type_text("big", "x");
  let edit = t.elapsed();
  let t = std::time::Instant::now();
  d.relayout();
  let _ = ime_cursor_area(&d.root, &d.interaction);
  let idle = t.elapsed();
  eprintln!(
    "32 KiB Markdown: first layout {first:?}, one key {edit:?}, \
     unchanged frame {idle:?}"
  );
  // Which lines are laid out again is checked exactly in text_area's
  // unit tests; timings on a shared machine only get a loose bound.
  assert!(edit.as_secs_f32() < 2.0 && idle.as_secs_f32() < 2.0);
}
