//! Snapshot and interaction tests for the chat-oriented widgets.
//!
//! Snapshots are rendered on a software adapter (lavapipe/llvmpipe via
//! `force_fallback_adapter`) so they match across machines. Golden
//! images live in `tests/snapshots/`; a missing golden is written on the
//! first run. When no adapter is available the snapshot tests print a
//! note and pass, since the interaction tests cover the logic.

use gloomy_core::input::{Key, Modifiers};
use gloomy_core::layout::{Align, Direction, Layout};
use gloomy_core::style::BoxStyle;
use gloomy_core::text_area::TextAreaStyle;
use gloomy_core::theme::Theme;
use gloomy_core::Widget;
use gloomy_driver::diff::{compare_images, DiffConfig};
use gloomy_driver::GloomyDriver;

const SNAPSHOTS: &str =
  concat!(env!("CARGO_MANIFEST_DIR"), "/tests/snapshots");

/// Per-channel difference below which pixels count as equal.
const THRESHOLD: u8 = 24;

/// Share of pixels allowed to differ. The glyph cache rasterizes on
/// several threads, so a few anti-aliased glyph edges can vary between
/// runs; a layout change moves far more pixels than this.
const MAX_DIFF_RATIO: f64 = 0.004;

fn column(children: Vec<Widget>, bg: gloomy_core::widget::Color) -> Widget {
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
    *padding = 24.0;
    *style = BoxStyle::fill(bg);
    *c = children;
  }
  root
}

fn themed_area(id: &str, placeholder: &str, theme: &Theme) -> Widget {
  let mut w = Widget::text_area(id);
  if let Widget::TextArea { placeholder: p, style, max_lines, .. } = &mut w {
    *p = placeholder.to_string();
    *style = TextAreaStyle::from_theme(theme);
    *max_lines = 5;
  }
  w
}

/// Renders the driver's tree, or returns false when no adapter exists.
fn snapshot(driver: &mut GloomyDriver, name: &str) -> bool {
  if let Err(e) = driver.init_renderer(true) {
    eprintln!("skipping snapshot {name}: {e}");
    return false;
  }
  let actual = driver.render_to_image(None).expect("render");
  let dir = std::path::Path::new(SNAPSHOTS);
  let golden_path = dir.join(format!("{name}.png"));
  if !golden_path.exists() {
    std::fs::create_dir_all(dir).expect("snapshot dir");
    actual.save(&golden_path).expect("save golden");
    eprintln!("wrote new golden {}", golden_path.display());
    return true;
  }
  let golden = image::open(&golden_path).expect("read golden").to_rgba8();
  let config = DiffConfig { threshold: THRESHOLD, ..Default::default() };
  let report = compare_images(&golden, &actual, &config, None);
  let size_ok = golden.dimensions() == actual.dimensions();
  if !size_ok || report.diff_ratio > MAX_DIFF_RATIO {
    let actual_path = dir.join(format!("{name}_actual.png"));
    actual.save(&actual_path).expect("save actual");
    panic!(
      "snapshot {name}: {} of {} pixels differ ({:.3}%), size ok: \
       {size_ok}; see {}",
      report.diff_pixels,
      report.total_pixels,
      report.diff_ratio * 100.0,
      actual_path.display()
    );
  }
  true
}

#[test]
fn text_area_snapshot() {
  let theme = Theme::psychotropic();
  let root = column(
    vec![
      themed_area(
        "empty",
        "Ask anything…  (Enter sends, Shift+Enter: new line)",
        &theme,
      ),
      themed_area("filled", "", &theme),
      themed_area("long", "", &theme),
    ],
    theme.colors.background,
  );
  let mut d = GloomyDriver::new(root, 560.0, 360.0);
  d.type_text(
    "long",
    "A long message wraps at the edge of the box and the box grows line \
     by line until it reaches its maximum height. After that the text \
     scrolls inside the box and a thin scrollbar shows where you are. \
     Typing more keeps the cursor in view.\n\nA second paragraph makes \
     the text longer than five lines, so this box is scrolled to its end \
     and shows the scrollbar on the right.",
  );
  d.type_text("filled", "Selected words are highlighted\nsecond line");
  d.press(Key::Home, Modifiers::NONE);
  d.press(Key::Up, Modifiers::NONE);
  d.press(Key::Right, Modifiers::CTRL_SHIFT);
  d.press(Key::Right, Modifiers::CTRL_SHIFT);
  assert_eq!(d.selection("filled").as_deref(), Some("Selected words"));
  snapshot(&mut d, "text_area");
}

#[test]
fn text_area_parses_from_ron() {
  let ron = r#"TextArea(
    id: "composer",
    placeholder: "Message",
    max_lines: 10,
    submit: CtrlEnter,
  )"#;
  let w = gloomy_core::parse_ui(ron).expect("parses");
  match w {
    Widget::TextArea {
      id,
      max_lines,
      submit,
      min_lines,
      clear_on_submit,
      ..
    } => {
      assert_eq!(id, "composer");
      assert_eq!(max_lines, 10);
      assert_eq!(min_lines, 1);
      assert!(clear_on_submit);
      assert_eq!(submit, gloomy_core::text_area::SubmitMode::CtrlEnter);
    }
    other => panic!("{other:?}"),
  }
}
