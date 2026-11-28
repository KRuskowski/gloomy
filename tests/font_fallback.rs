//! Font fallback: emoji and CJK text from system fonts, and fonts added
//! by the application.
//!
//! These tests live in their own test binary because the font table and
//! the system-font switch are process-wide. Tests that need system fonts
//! print a note and pass when the machine has none of the fallback
//! families (Noto Color Emoji, Noto Sans CJK, ...).

use gloomy_core::fonts::{self, FontFace, FontSource};
use gloomy_core::layout::{Align, Direction, Layout};
use gloomy_core::style::BoxStyle;
use gloomy_core::theme::Theme;
use gloomy_core::{HeadlessConfig, HeadlessRenderer, Widget};

const MONO: &[u8] =
  include_bytes!("../crates/gloomy-core/src/fonts/LiberationMono-Regular.ttf");

const SNAPSHOTS: &str =
  concat!(env!("CARGO_MANIFEST_DIR"), "/tests/snapshots");

/// The font settings are process-wide; tests take turns.
fn serial() -> std::sync::MutexGuard<'static, ()> {
  static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
  LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

fn has_family(name: &str) -> bool {
  fonts::system_fallback_families().iter().any(|f| *f == name)
}

fn column(children: Vec<Widget>) -> Widget {
  let theme = Theme::psychotropic();
  let mut root = Widget::container();
  if let Widget::Container { children: c, layout, padding, style, .. } =
    &mut root
  {
    *layout = Layout {
      direction: Direction::Column,
      spacing: 10.0,
      align_items: Align::Stretch,
      ..Layout::default()
    };
    *padding = 16.0;
    *style = BoxStyle::fill(theme.colors.background);
    *c = children;
  }
  root
}

fn renderer(w: u32, h: u32) -> Option<HeadlessRenderer> {
  match HeadlessRenderer::new(HeadlessConfig {
    width: w,
    height: h,
    force_fallback_adapter: true,
    ..Default::default()
  }) {
    Ok(r) => Some(r),
    Err(e) => {
      eprintln!("skipping: no adapter ({e})");
      None
    }
  }
}

#[test]
fn cjk_characters_are_measured_with_a_fallback_font() {
  let _guard = serial();
  fonts::set_system_fallback(true);
  let cjk_fonts = [
    "Noto Sans CJK SC",
    "Source Han Sans SC",
    "PingFang SC",
    "Microsoft YaHei",
    "WenQuanYi Zen Hei",
    "Droid Sans Fallback",
  ];
  if !cjk_fonts.iter().any(|f| has_family(f)) {
    eprintln!("skipping: no system font with CJK characters");
    return;
  }
  let index = fonts::fallback_for('中').expect("a CJK font is installed");
  let (name, source) = fonts::font_info(index).unwrap();
  assert_eq!(source, FontSource::System, "{name}");
  // A character no font has is drawn as Liberation's box.
  let missing = fonts::measure(FontFace::Sans, 14.0, "\u{10FFFD}");
  let cjk = fonts::measure(FontFace::Sans, 14.0, "中");
  assert!(cjk > 0.0);
  assert!((cjk - missing).abs() > 0.5, "{name}: {cjk} vs box {missing}");
  // Full-width characters are about one em wide, as wide as a capital
  // M is tall-ish: between the widths of "n" and "MM".
  let n = fonts::measure(FontFace::Sans, 14.0, "n");
  let mm = fonts::measure(FontFace::Sans, 14.0, "MM");
  assert!(cjk > n && cjk < mm, "{cjk} not in {n}..{mm}");
  // Caret positions agree with the measured width.
  let xs = fonts::caret_positions(FontFace::Sans, 14.0, "a中b");
  assert!((xs[3] - fonts::measure(FontFace::Sans, 14.0, "a中b")).abs() < 0.01);
}

#[test]
fn emoji_render_in_color() {
  let _guard = serial();
  fonts::set_system_fallback(true);
  let color_fonts =
    ["Noto Color Emoji", "Apple Color Emoji", "Twemoji", "JoyPixels"];
  if !color_fonts.iter().any(|f| has_family(f)) {
    eprintln!("skipping: no color emoji font installed");
    return;
  }
  let index = fonts::fallback_for('😀').expect("an emoji font is found");
  assert!(fonts::is_color_font(index));
  let Some(mut r) = renderer(420, 120) else { return };
  let theme = Theme::psychotropic();
  let mut md = Widget::markdown("Hello 😀🚀🎉 and 中文字 ✓");
  if let Widget::Markdown { style, .. } = &mut md {
    let mut s = gloomy_core::MarkdownStyle::from_theme(&theme);
    s.font_size = 22.0;
    *style = s;
  }
  let mut root = column(vec![md]);
  let img = r.render_to_image(&mut root, None, None).expect("render");
  // The theme is grey and khaki; saturated pixels come from the emoji.
  let colorful = img
    .pixels()
    .filter(|p| {
      let [r, g, b, _] = p.0;
      r.max(g).max(b) - r.min(g).min(b) > 90
    })
    .count();
  assert!(colorful > 150, "only {colorful} colored pixels");
  let out = std::path::Path::new(env!("CARGO_TARGET_TMPDIR"));
  img.save(out.join("font_fallback.png")).ok();
}

#[test]
fn emoji_render_as_boxes_without_system_fonts() {
  let _guard = serial();
  // The same text with system fonts off: no color at all. This is what
  // every machine showed before fallback existed.
  let Some(mut r) = renderer(420, 120) else { return };
  fonts::set_system_fallback(false);
  let mut md = Widget::markdown("Hello 😀🚀🎉");
  if let Widget::Markdown { style, .. } = &mut md {
    style.font_size = 22.0;
  }
  let mut root = column(vec![md]);
  let img = r.render_to_image(&mut root, None, None).expect("render");
  fonts::set_system_fallback(true);
  let colorful = img
    .pixels()
    .filter(|p| {
      let [r, g, b, _] = p.0;
      r.max(g).max(b) - r.min(g).min(b) > 90
    })
    .count();
  assert_eq!(colorful, 0);
}

#[test]
fn added_fonts_draw_and_measure_with_their_own_metrics() {
  let _guard = serial();
  let Some(mut r) = renderer(360, 70) else { return };
  // Liberation Mono under another name: drawn and measured as a custom
  // font it must look exactly like the built-in monospace face.
  r.renderer_mut().add_font("app-mono", MONO);
  let face = FontFace::from_name(Some("app-mono"));
  assert!(matches!(face, FontFace::Custom(_)));
  let text = "iiii WWWW";
  assert!(
    (fonts::measure(face, 18.0, text)
      - fonts::measure(FontFace::Mono, 18.0, text))
    .abs()
      < 0.01
  );

  let label = |font: &str| {
    let mut l = Widget::label(text);
    if let Widget::Label { font: f, size, color, .. } = &mut l {
      *f = Some(font.to_string());
      *size = 18.0;
      *color = (1.0, 1.0, 1.0, 1.0);
    }
    column(vec![l])
  };
  let custom = r.render_to_image(&mut label("app-mono"), None, None).unwrap();
  let builtin = r.render_to_image(&mut label("mono"), None, None).unwrap();
  let sans = r.render_to_image(&mut label("regular"), None, None).unwrap();
  let differs = |a: &image::RgbaImage, b: &image::RgbaImage| {
    a.pixels()
      .zip(b.pixels())
      .filter(|(p, q)| {
        p.0.iter().zip(q.0.iter()).any(|(x, y)| x.abs_diff(*y) > 40)
      })
      .count()
  };
  assert!(differs(&custom, &builtin) < 20, "custom font draws like mono");
  assert!(differs(&custom, &sans) > 100, "and not like sans");

  // Rich text naming the font measures with it too.
  let style = gloomy_core::rich_text::TextStyle {
    font_family: Some("app-mono".into()),
    ..Default::default()
  };
  assert_eq!(style.face(), face);
}

#[test]
fn snapshot_with_noto_fonts() {
  let _guard = serial();
  // Only where the expected families are installed, so the golden image
  // means the same thing everywhere it is compared.
  fonts::set_system_fallback(true);
  if !(has_family("Noto Color Emoji") && has_family("Noto Sans CJK SC")) {
    eprintln!("skipping: Noto Color Emoji or Noto Sans CJK SC missing");
    return;
  }
  let Some(mut r) = renderer(460, 150) else { return };
  let theme = Theme::psychotropic();
  let mut md = Widget::markdown(
    "**Fallback:** emoji 😀 🚀 ☕ 🎉, 中文 日本語 한국어,\nsymbols ✓ ★ → ∑",
  );
  if let Widget::Markdown { style, .. } = &mut md {
    let mut s = gloomy_core::MarkdownStyle::from_theme(&theme);
    s.font_size = 18.0;
    *style = s;
  }
  let mut root = column(vec![md]);
  let img = r.render_to_image(&mut root, None, None).expect("render");
  let path = std::path::Path::new(SNAPSHOTS).join("noto_fallback.png");
  if !path.exists() {
    img.save(&path).expect("save golden");
    eprintln!("wrote new golden {}", path.display());
    return;
  }
  let golden = image::open(&path).unwrap().to_rgba8();
  let config =
    gloomy_driver::diff::DiffConfig { threshold: 24, ..Default::default() };
  let report =
    gloomy_driver::diff::compare_images(&golden, &img, &config, None);
  if report.diff_ratio > 0.004 {
    img
      .save(std::path::Path::new(SNAPSHOTS).join("noto_fallback_actual.png"))
      .ok();
    panic!("noto_fallback differs ({:.4})", report.diff_ratio);
  }
}
