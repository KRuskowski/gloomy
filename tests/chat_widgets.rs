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

/// One renderer at a time (see animation_icons.rs).
fn gpu() -> std::sync::MutexGuard<'static, ()> {
  static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
  LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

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
  check_image(name, &actual);
  true
}

/// Compares `actual` with the golden `name`, writing the golden if it
/// is missing.
fn check_image(name: &str, actual: &image::RgbaImage) {
  let dir = std::path::Path::new(SNAPSHOTS);
  let golden_path = dir.join(format!("{name}.png"));
  if !golden_path.exists() {
    std::fs::create_dir_all(dir).expect("snapshot dir");
    actual.save(&golden_path).expect("save golden");
    eprintln!("wrote new golden {}", golden_path.display());
    return;
  }
  let golden = image::open(&golden_path).expect("read golden").to_rgba8();
  let config = DiffConfig { threshold: THRESHOLD, ..Default::default() };
  let report = compare_images(&golden, actual, &config, None);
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
}

#[test]
fn text_area_snapshot() {
  let _gpu = gpu();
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

/// A tiny Rust highlighter standing in for syntect: keywords, strings,
/// comments and numbers in psychotropic colors.
struct MiniRust;

impl gloomy_core::markdown::CodeHighlighter for MiniRust {
  fn highlight(
    &self,
    lang: Option<&str>,
    code: &str,
  ) -> Option<Vec<Vec<gloomy_core::rich_text::TextSpan>>> {
    use gloomy_core::rich_text::{TextSpan, TextStyle};
    if lang != Some("rust") {
      return None;
    }
    let p = gloomy_core::PsychotropicPalette::new();
    let kw = ["fn", "let", "mut", "for", "in", "if", "return", "use", "pub"];
    let span = |text: &str, color, bold: bool| TextSpan {
      text: text.to_string(),
      style: TextStyle { color, bold, ..Default::default() },
    };
    Some(
      code
        .lines()
        .map(|line| {
          if let Some(i) = line.find("//") {
            let mut v = highlight_words(&line[..i], &kw, &p, &span);
            v.push(span(&line[i..], p.grey62, false));
            return v;
          }
          highlight_words(line, &kw, &p, &span)
        })
        .collect(),
    )
  }
}

fn highlight_words(
  line: &str,
  kw: &[&str],
  p: &gloomy_core::PsychotropicPalette,
  span: &dyn Fn(
    &str,
    gloomy_core::widget::Color,
    bool,
  ) -> gloomy_core::rich_text::TextSpan,
) -> Vec<gloomy_core::rich_text::TextSpan> {
  let mut out = Vec::new();
  let mut word = String::new();
  let mut in_str = false;
  let flush = |w: &mut String, out: &mut Vec<_>| {
    if w.is_empty() {
      return;
    }
    let (color, bold) = if kw.contains(&w.as_str()) {
      (p.lime, true)
    } else if w.chars().all(|c| c.is_ascii_digit()) {
      (p.coral, false)
    } else if w.chars().next().is_some_and(char::is_uppercase) {
      (p.turquoise, false)
    } else {
      (p.white, false)
    };
    out.push(span(w, color, bold));
    w.clear();
  };
  for c in line.chars() {
    if in_str {
      word.push(c);
      if c == '"' {
        out.push(span(&word, p.khaki, false));
        word.clear();
        in_str = false;
      }
    } else if c == '"' {
      flush(&mut word, &mut out);
      word.push(c);
      in_str = true;
    } else if c.is_alphanumeric() || c == '_' {
      word.push(c);
    } else {
      flush(&mut word, &mut out);
      out.push(span(&c.to_string(), p.white, false));
    }
  }
  if in_str {
    out.push(span(&word, p.khaki, false));
  } else {
    flush(&mut word, &mut out);
  }
  out
}

const SAMPLE_MD: &str = r#"## Streaming reply

Gloomy renders **Markdown** with *emphasis*, `inline code`, ~~strikes~~
and [links](https://example.com).

- Lists with hanging indents wrap long lines under the text, not under the
  bullet marker.
- [x] Task lists
- [ ] Nested:
  1. first
  2. second

> Block quotes are indented and muted, with a bar on the left.

```rust
// Highlighted by the CodeHighlighter hook.
fn main() {
    let answer = 42;
    println!("answer = {answer}");
}
```

| Widget | Purpose | Lines |
|:--|:--|--:|
| TextArea | compose | 120 |
| Markdown | show replies | 900 |
"#;

#[test]
fn markdown_snapshot() {
  let _gpu = gpu();
  let theme = Theme::psychotropic();
  let mut md = Widget::markdown(SAMPLE_MD);
  if let Widget::Markdown { style, highlighter, id, .. } = &mut md {
    *style = gloomy_core::MarkdownStyle::from_theme(&theme);
    *highlighter = gloomy_core::Highlighter::new(MiniRust);
    *id = Some("reply".into());
  }
  let root = column(vec![md], theme.colors.background);
  let mut d = GloomyDriver::new(root, 640.0, 760.0);
  let b = d.find_bounds("reply").expect("markdown laid out");
  assert!(b.height > 400.0, "markdown height {}", b.height);
  snapshot(&mut d, "markdown");
}

#[test]
fn markdown_links_hit_test() {
  let mut md = Widget::markdown("Go to [the docs](https://docs.rs) now.");
  if let Widget::Markdown { id, .. } = &mut md {
    *id = Some("m".into());
  }
  let d =
    GloomyDriver::new(column(vec![md], (0.0, 0.0, 0.0, 1.0)), 400.0, 200.0);
  let b = d.absolute_bounds("m").unwrap();
  let x = b.x
    + gloomy_core::fonts::measure(
      gloomy_core::fonts::FontFace::Sans,
      14.0,
      "Go to th",
    );
  let hit =
    gloomy_core::hit_test(&d.root, gloomy_core::Vec2::new(x, b.y + 8.0), None)
      .expect("link hit");
  assert_eq!(
    gloomy_core::markdown::parse_link_action(&hit.action),
    Some(("m", "https://docs.rs"))
  );
}

#[test]
fn markdown_parses_from_ron() {
  let w = gloomy_core::parse_ui(
    r#"Markdown(id: Some("intro"), source: "**Hi** there")"#,
  )
  .expect("parses");
  assert!(
    matches!(w, Widget::Markdown { ref source, .. } if source == "**Hi** there")
  );
}

/// A chat message: a muted header line and a Markdown body in a box.
fn message(i: usize, author: &str, body: &str, theme: &Theme) -> Widget {
  let c = &theme.colors;
  let mut header = Widget::label(format!("{author}  ·  message {i}"));
  if let Widget::Label { size, color, .. } = &mut header {
    *size = 12.0;
    *color = c.text_secondary;
  }
  let mut md = Widget::markdown(body);
  if let Widget::Markdown { style, highlighter, .. } = &mut md {
    *style = gloomy_core::MarkdownStyle::from_theme(theme);
    *highlighter = gloomy_core::Highlighter::new(MiniRust);
  }
  let mut bubble = Widget::container();
  if let Widget::Container { children, layout, padding, style, id, .. } =
    &mut bubble
  {
    *id = Some(format!("msg-{i}"));
    *layout = Layout {
      direction: Direction::Column,
      spacing: 8.0,
      align_items: Align::Stretch,
      ..Layout::default()
    };
    *padding = 14.0;
    *style = if author == "you" {
      BoxStyle::fill(c.surface).with_radius(10.0)
    } else {
      BoxStyle::fill(c.background)
        .with_radius(10.0)
        .with_border(c.divider, 1.0)
    };
    *children = vec![header, md];
  }
  bubble
}

fn transcript(n: usize, theme: &Theme) -> Widget {
  let items = (0..n)
    .map(|i| {
      if i % 2 == 0 {
        message(i, "you", &format!("Question number **{i}**?"), theme)
      } else {
        message(
          i,
          "assistant",
          &format!(
            "Answer {i}. Here is a longer paragraph that wraps over a \
             couple of lines so items have different heights.\n\n- one\n- two"
          ),
          theme,
        )
      }
    })
    .collect();
  let mut list = Widget::virtual_list("log", items);
  if let Widget::VirtualList { flex, padding, style, .. } = &mut list {
    *flex = 1.0;
    *padding = 4.0;
    *style = gloomy_core::VirtualListStyle::from_theme(theme);
  }
  list
}

fn list_driver(n: usize) -> GloomyDriver {
  let theme = Theme::psychotropic();
  let root = column(vec![transcript(n, &theme)], theme.colors.background);
  GloomyDriver::new(root, 600.0, 500.0)
}

fn list_items(d: &mut GloomyDriver) -> &mut Vec<Widget> {
  match d.find_mut("log") {
    Some(Widget::VirtualList { items, .. }) => items,
    _ => panic!("no list"),
  }
}

#[test]
fn transcript_virtualizes_and_starts_at_bottom() {
  let d = list_driver(2000);
  let s = d.list_state("log").unwrap();
  assert!(s.at_bottom());
  assert!(s.stuck);
  let range = s.visible_range();
  assert_eq!(range.end, 2000);
  assert!(range.len() < 10, "visible {range:?}");
  // Items far above were never placed.
  assert_eq!(d.find_bounds("msg-0").unwrap().width, 0.0);
  assert!(d.find_bounds("msg-1999").unwrap().width > 500.0);
}

#[test]
fn wheel_up_detaches_and_streaming_does_not_move_view() {
  let mut d = list_driver(200);
  let b = d.absolute_bounds("log").unwrap();
  let center = gloomy_core::Vec2::new(b.x + 100.0, b.y + 100.0);
  assert!(d.scroll_at(center, -600.0));
  let s = d.list_state("log").unwrap();
  assert!(!s.stuck && s.shows_jump());
  let before = s.scroll_y;
  let first = s.visible_range().start;
  // A reply streams into the last item while we read older ones.
  let theme = Theme::psychotropic();
  for k in 1..5 {
    let text = "streamed words ".repeat(40 * k);
    *list_items(&mut d).last_mut().unwrap() =
      message(199, "assistant", &text, &theme);
    d.relayout();
  }
  let s = d.list_state("log").unwrap();
  assert_eq!(s.scroll_y, before);
  assert_eq!(s.visible_range().start, first);
  // New messages are counted for the pill.
  list_items(&mut d).push(message(200, "you", "new", &theme));
  d.relayout();
  assert_eq!(d.list_state("log").unwrap().unseen_items(), 1);
  // Jump to latest re-attaches.
  assert!(d.click_jump_to_latest("log"));
  let s = d.list_state("log").unwrap();
  assert!(s.stuck && s.at_bottom());
  assert!(!d.click_jump_to_latest("log"), "pill hides at the bottom");
}

#[test]
fn stuck_list_follows_streaming_reply() {
  let mut d = list_driver(50);
  let theme = Theme::psychotropic();
  for k in 1..6 {
    let text =
      format!("{}\n\n```rust\nfn f() {{}}\n```", "word ".repeat(60 * k));
    *list_items(&mut d).last_mut().unwrap() =
      message(49, "assistant", &text, &theme);
    d.relayout();
    let s = d.list_state("log").unwrap();
    assert!(s.at_bottom(), "step {k}: {} / {}", s.scroll_y, s.max_scroll());
  }
}

#[test]
fn item_growth_above_view_keeps_reading_position() {
  let mut d = list_driver(100);
  let b = d.absolute_bounds("log").unwrap();
  d.scroll_at(gloomy_core::Vec2::new(b.x + 50.0, b.y + 50.0), -3000.0);
  let s = d.list_state("log").unwrap();
  let first = s.visible_range().start;
  let top_before = d.absolute_bounds(&format!("msg-{first}")).unwrap().y;
  // Grow an item far above the viewport and tell the list.
  let theme = Theme::psychotropic();
  list_items(&mut d)[2] = message(2, "you", &"long ".repeat(400), &theme);
  if let Some(Widget::VirtualList { state, .. }) = d.find_mut("log") {
    state.invalidate(2);
  }
  d.relayout();
  let s = d.list_state("log").unwrap();
  assert_eq!(s.visible_range().start, first);
  let top_after = d.absolute_bounds(&format!("msg-{first}")).unwrap().y;
  assert!((top_after - top_before).abs() < 0.5, "{top_before} -> {top_after}");
}

#[test]
fn smooth_scrolling_eases_once_ticking() {
  let mut d = list_driver(100);
  d.tick(0.016);
  let start = d.list_state("log").unwrap().scroll_y;
  let b = d.absolute_bounds("log").unwrap();
  d.scroll_at(gloomy_core::Vec2::new(b.x + 50.0, b.y + 50.0), -400.0);
  assert_eq!(d.list_state("log").unwrap().scroll_y, start);
  assert!(d.tick(0.016));
  let mid = d.list_state("log").unwrap().scroll_y;
  assert!(mid < start && mid > start - 400.0);
  while d.tick(0.016) {}
  assert!(
    (d.list_state("log").unwrap().scroll_y - (start - 400.0)).abs() < 0.01
  );
}

#[test]
fn transcript_snapshot() {
  let _gpu = gpu();
  let mut d = list_driver(40);
  // Scroll up a little so the "jump to latest" pill shows.
  let b = d.absolute_bounds("log").unwrap();
  d.scroll_at(gloomy_core::Vec2::new(b.x + 50.0, b.y + 50.0), -180.0);
  snapshot(&mut d, "transcript");
}

fn agent_tabs(theme: &Theme) -> Widget {
  use gloomy_core::{TabBarItem, TabBarStyle, TabStatus};
  let mut bar = Widget::tab_bar(
    "agents",
    vec![
      TabBarItem::new("planner").with_status(TabStatus::Running),
      TabBarItem::new("reviewer")
        .with_badge("12")
        .with_status(TabStatus::Attention),
      TabBarItem::new("a rather long agent name")
        .with_status(TabStatus::Error),
      TabBarItem::new("docs").with_status(TabStatus::Done),
      TabBarItem::new("shell").closable(false),
    ],
  );
  if let Widget::TabBar { style, .. } = &mut bar {
    *style = TabBarStyle::from_theme(theme);
  }
  bar
}

#[test]
fn tab_bar_clicks_select_and_report_close() {
  use gloomy_core::tab_bar::{parse_action, TabBarAction};
  let theme = Theme::psychotropic();
  let mut d = GloomyDriver::new(
    column(vec![agent_tabs(&theme)], theme.colors.background),
    900.0,
    120.0,
  );
  let b = d.absolute_bounds("agents").unwrap();
  let geo = match d.find("agents") {
    Some(Widget::TabBar { tabs, style, bounds, .. }) => {
      gloomy_core::tab_bar::tab_geometry(bounds, tabs, style)
    }
    _ => panic!(),
  };
  // Click the middle of the second tab.
  let pos =
    gloomy_core::Vec2::new(b.x + geo[1].x + 20.0, b.y + b.height * 0.5);
  let hit = gloomy_core::hit_test(&d.root, pos, None).unwrap().action;
  assert_eq!(parse_action(&hit), Some(("agents", TabBarAction::Select(1))));
  d.interaction.set_clicked(Some(hit));
  gloomy_core::ui::handle_interactions(
    &mut d.root,
    &d.interaction,
    gloomy_core::Vec2::ZERO,
  );
  assert_eq!(d.get_selected("agents"), Some(1));
  // The close button of the first tab reports a close.
  let (p, s) = geo[0].close.unwrap();
  let pos = gloomy_core::Vec2::new(b.x + p.x + s * 0.5, b.y + p.y + s * 0.5);
  let hit = gloomy_core::hit_test(&d.root, pos, None).unwrap().action;
  assert_eq!(parse_action(&hit), Some(("agents", TabBarAction::Close(0))));
}

#[test]
fn tab_bar_toast_and_modal_snapshot() {
  let _gpu = gpu();
  use gloomy_core::overlay::{
    message_dialog, modal_layer, ModalStyle, ToastKind, ToastQueue,
  };
  let theme = Theme::psychotropic();
  let mut body = Widget::markdown(
    "Background content: the dialog and toasts are drawn in the overlay layer, \
     so this text does not shine through them.",
  );
  if let Widget::Markdown { style, .. } = &mut body {
    *style = gloomy_core::MarkdownStyle::from_theme(&theme);
  }
  let root = column(vec![agent_tabs(&theme), body], theme.colors.background);
  let (w, h) = (720.0, 420.0);
  let mut d = GloomyDriver::new(root, w, h);
  d.interaction.hovered_action = Some("agents:select:3".into());
  if d.init_renderer(true).is_err() {
    eprintln!("skipping tab_bar_toast_and_modal_snapshot: no adapter");
    return;
  }
  // Toasts alone.
  let mut toasts = ToastQueue::new();
  toasts.push("**reviewer** needs your input", ToastKind::Warning, 5.0);
  toasts.push("Build finished in 41 s", ToastKind::Success, 5.0);
  // Both have slid in.
  toasts.tick(gloomy_core::overlay::TOAST_ENTER);
  let mut layer = toasts.layer(gloomy_core::Vec2::new(w, h), &theme).unwrap();
  let img = d.render_with_overlay(&mut layer).expect("render");
  check_image("tab_bar_toasts", &img);
  // A modal dialog.
  let dialog = message_dialog(
    "Close “reviewer”?",
    "Its transcript is discarded. This cannot be undone.",
    &[("Keep", "keep"), ("Close agent", "close")],
    &theme,
  );
  let mut layer = modal_layer(
    dialog,
    gloomy_core::Vec2::new(w, h),
    &ModalStyle::from_theme(&theme),
  );
  let img = d.render_with_overlay(&mut layer).expect("render");
  check_image("modal", &img);
}

#[test]
fn tab_bar_parses_from_ron() {
  let ron = r#"TabBar(
    id: "agents",
    tabs: [
      (title: "planner", status: Running),
      (title: "shell", closable: false),
    ],
  )"#;
  match gloomy_core::parse_ui(ron).expect("parses") {
    Widget::TabBar { tabs, selected, .. } => {
      assert_eq!(tabs.len(), 2);
      assert_eq!(selected, 0);
      assert_eq!(tabs[0].status, gloomy_core::TabStatus::Running);
      assert!(tabs[0].closable && !tabs[1].closable);
    }
    other => panic!("{other:?}"),
  }
}

fn selectable_markdown(src: &str) -> GloomyDriver {
  let theme = Theme::psychotropic();
  let mut md = Widget::markdown(src);
  if let Widget::Markdown { id, style, .. } = &mut md {
    *id = Some("reply".into());
    *style = gloomy_core::MarkdownStyle::from_theme(&theme);
  }
  GloomyDriver::new(column(vec![md], theme.colors.background), 600.0, 400.0)
}

#[test]
fn markdown_drag_select_and_copy() {
  let mut d =
    selectable_markdown("First paragraph here.\n\nSecond **bold** one.");
  let b = d.absolute_bounds("reply").unwrap();
  let face = gloomy_core::fonts::FontFace::Sans;
  let x0 = b.x + gloomy_core::fonts::measure(face, 14.0, "First ") + 1.0;
  let y0 = b.y + 8.0;
  // Drag from "paragraph" into the second paragraph, after "Second".
  let p2 = d.find("reply").and_then(|w| match w {
    Widget::Markdown { cache, .. } => {
      let doc = cache.0.borrow();
      Some(
        doc.selection_rects(
          gloomy_core::markdown::DocPos { item: 1, offset: 0 },
          gloomy_core::markdown::DocPos { item: 1, offset: 1 },
        )[0],
      )
    }
    _ => None,
  });
  let r = p2.unwrap();
  let x1 = b.x + gloomy_core::fonts::measure(face, 14.0, "Second") + 0.5;
  let y1 = b.y + r.y + r.height * 0.5;
  d.drag(gloomy_core::Vec2::new(x0, y0), gloomy_core::Vec2::new(x1, y1));
  assert_eq!(d.interaction.focused_id.as_deref(), Some("reply"));
  d.press_chord("ctrl+c");
  assert_eq!(d.clipboard.text.as_deref(), Some("paragraph here.\n\nSecond"));
  // Double-click selects a word.
  d.multi_click_at(gloomy_core::Vec2::new(x0 + 5.0, y0), 2);
  d.press_chord("ctrl+c");
  assert_eq!(d.clipboard.text.as_deref(), Some("paragraph"));
  // Ctrl+A selects the whole reply.
  d.press_chord("ctrl+a");
  d.press_chord("ctrl+c");
  assert_eq!(
    d.clipboard.text.as_deref(),
    Some("First paragraph here.\n\nSecond bold one.")
  );
  // Clicking elsewhere clears the selection.
  d.click_at(gloomy_core::Vec2::new(590.0, 390.0));
  assert!(d.interaction.text_selections.is_empty());
}

#[test]
fn markdown_selection_snapshot() {
  let _gpu = gpu();
  let mut d = selectable_markdown(
    "Select **across** paragraphs, list items and code:\n\n- one\n- two\n\n\
     ```\nlet copied = true;\n```",
  );
  let b = d.absolute_bounds("reply").unwrap();
  d.drag(
    gloomy_core::Vec2::new(b.x + 50.0, b.y + 8.0),
    gloomy_core::Vec2::new(b.x + 100.0, b.y + 108.0),
  );
  snapshot(&mut d, "markdown_selection");
}
