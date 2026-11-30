//! Tests for the chat polish features: caret blinking, input method
//! placement, mouse cursor shapes, shrink-to-fit Markdown, selection
//! across transcript messages, keyboard scrolling, tooltips and context
//! menus.
//!
//! Rendering tests use the software adapter (`force_fallback_adapter`)
//! and skip with a note when none is available.

use gloomy_core::input::{InputEvent, Key, Modifiers};
use gloomy_core::layout::{Align, Direction, Layout};
use gloomy_core::style::BoxStyle;
use gloomy_core::text_area::{ime_cursor_area, TextAreaStyle};
use gloomy_core::theme::Theme;
use gloomy_core::{Vec2, Widget};
use gloomy_driver::GloomyDriver;
use std::time::{Duration, Instant};

/// One renderer at a time (see animation_icons.rs).
fn gpu() -> std::sync::MutexGuard<'static, ()> {
  static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
  LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

fn column(children: Vec<Widget>) -> Widget {
  let theme = Theme::psychotropic();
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
    *style = BoxStyle::fill(theme.colors.background);
    *c = children;
  }
  root
}

fn composer() -> Widget {
  let mut w = Widget::text_area("composer");
  if let Widget::TextArea { style, .. } = &mut w {
    *style = TextAreaStyle::from_theme(&Theme::psychotropic());
  }
  w
}

const SNAPSHOTS: &str =
  concat!(env!("CARGO_MANIFEST_DIR"), "/tests/snapshots");

/// Compares a render with the golden `name` (written when missing),
/// allowing a few anti-aliased pixels to differ.
fn check_snapshot(d: &mut GloomyDriver, name: &str) {
  use gloomy_driver::diff::{compare_images, DiffConfig};
  if let Err(e) = d.init_renderer(true) {
    eprintln!("skipping snapshot {name}: {e}");
    return;
  }
  let actual = d.render_to_image(None).expect("render");
  let path = std::path::Path::new(SNAPSHOTS).join(format!("{name}.png"));
  if !path.exists() {
    actual.save(&path).expect("save golden");
    eprintln!("wrote new golden {}", path.display());
    return;
  }
  let golden = image::open(&path).expect("read golden").to_rgba8();
  let config = DiffConfig { threshold: 24, ..Default::default() };
  let report = compare_images(&golden, &actual, &config, None);
  let size_ok = golden.dimensions() == actual.dimensions();
  if !size_ok || report.diff_ratio > 0.004 {
    let out = std::path::Path::new(SNAPSHOTS);
    actual.save(out.join(format!("{name}_actual.png"))).ok();
    panic!("{name}: differs from the golden ({:.4})", report.diff_ratio);
  }
}

/// A chat message: user messages are narrow bubbles on the right,
/// assistant messages use the full width on the left.
fn message(i: usize, text: &str, user: bool) -> Widget {
  let theme = Theme::psychotropic();
  let mut md = Widget::markdown(text);
  if let Widget::Markdown {
    id, style, fit_width, max_width_fraction, ..
  } = &mut md
  {
    *id = Some(format!("m{i}"));
    *style = gloomy_core::MarkdownStyle::from_theme(&theme);
    *fit_width = user;
    *max_width_fraction = 0.75;
  }
  let mut bubble = Widget::container();
  if let Widget::Container { id, layout, padding, style, children, .. } =
    &mut bubble
  {
    *id = Some(format!("bubble{i}"));
    *layout = Layout {
      direction: Direction::Column,
      align_items: Align::Stretch,
      ..Layout::default()
    };
    *padding = 10.0;
    if user {
      *style = BoxStyle::fill(theme.colors.surface).with_radius(10.0);
    }
    *children = vec![md];
  }
  let mut row = Widget::container();
  if let Widget::Container { layout, children, .. } = &mut row {
    *layout = Layout {
      direction: Direction::Column,
      align_items: if user { Align::End } else { Align::Stretch },
      ..Layout::default()
    };
    *children = vec![bubble];
  }
  row
}

fn transcript(messages: &[(&str, bool)]) -> Widget {
  let items = messages
    .iter()
    .enumerate()
    .map(|(i, (t, user))| message(i, t, *user))
    .collect();
  let mut list = Widget::virtual_list("transcript", items);
  if let Widget::VirtualList { flex, spacing, padding, .. } = &mut list {
    *flex = 1.0;
    *spacing = 10.0;
    *padding = 4.0;
  }
  let mut root = column(vec![list]);
  if let Widget::Container { padding, .. } = &mut root {
    *padding = 12.0;
  }
  root
}

fn sans(text: &str) -> f32 {
  gloomy_core::fonts::measure(gloomy_core::fonts::FontFace::Sans, 14.0, text)
}

/// A point on the first line of Markdown `id`, `text` into it.
fn after(d: &GloomyDriver, id: &str, text: &str) -> Vec2 {
  let b = d.absolute_bounds(id).expect(id);
  Vec2::new(b.x + sans(text) + 0.5, b.y + 8.0)
}

// ── Shrink-to-fit bubbles ─────────────────────────────────────────────

#[test]
fn user_bubbles_hug_their_text_and_sit_on_the_right() {
  let long = "This message is long enough that it has to wrap, because a \
              bubble may only take three quarters of the width.";
  let d = GloomyDriver::new(
    transcript(&[
      ("Hi!", true),
      ("A reply that fills the width.", false),
      (long, true),
    ]),
    600.0,
    500.0,
  );
  let list = d.absolute_bounds("transcript").unwrap();
  // The list's items are 600 - 2 * 12 (root) - 2 * 4 (list) - 10
  // (scrollbar gutter) = 558 wide, starting at x = 16.
  let inner_right = list.x + 4.0 + 558.0;
  let short = d.absolute_bounds("bubble0").unwrap();
  assert!(short.width < 80.0, "short bubble is narrow: {short:?}");
  assert!((short.x + short.width - inner_right).abs() < 1.0, "{short:?}");
  let text = d.absolute_bounds("m0").unwrap();
  assert!(text.width >= sans("Hi!") && text.width < sans("Hi!") + 3.0);

  let reply = d.absolute_bounds("bubble1").unwrap();
  assert!((reply.width - 558.0).abs() < 1.0, "assistant fills: {reply:?}");

  let capped = d.absolute_bounds("bubble2").unwrap();
  let max = (558.0 - 20.0) * 0.75 + 20.0;
  assert!(capped.width <= max + 0.5, "{capped:?} > {max}");
  assert!(capped.width > max - 2.0, "wrapping text takes the cap");
  assert!(capped.height > 50.0, "and wraps onto more lines");
  assert!((capped.x + capped.width - inner_right).abs() < 1.0);
}

#[test]
fn bubbles_snapshot() {
  let _gpu = gpu();
  let mut d = GloomyDriver::new(
    transcript(&[
      ("Short question?", true),
      (
        "An answer from the assistant, which uses the **full width** of \
        the transcript and wraps as usual.",
        false,
      ),
      (
        "A longer follow-up that wraps inside its bubble once it reaches \
        three quarters of the width.",
        true,
      ),
      ("`ok`", true),
    ]),
    520.0,
    360.0,
  );
  d.relayout();
  check_snapshot(&mut d, "bubbles");
}

// ── Selection across messages ─────────────────────────────────────────

fn three_messages() -> GloomyDriver {
  GloomyDriver::new(
    transcript(&[
      ("First message.", false),
      ("Second message text.", false),
      ("Third one.", false),
    ]),
    500.0,
    400.0,
  )
}

#[test]
fn drag_selects_across_messages_and_copies_in_order() {
  let mut d = three_messages();
  d.drag(after(&d, "m0", "First "), after(&d, "m2", "Thi"));
  assert_eq!(d.interaction.focused_id.as_deref(), Some("transcript"));
  d.press_chord("ctrl+c");
  assert_eq!(
    d.clipboard.text.as_deref(),
    Some("message.\n\nSecond message text.\n\nThi")
  );
  // Dragging backwards selects the same text.
  d.drag(after(&d, "m2", "Thi"), after(&d, "m0", "First "));
  d.press_chord("ctrl+c");
  assert_eq!(
    d.clipboard.text.as_deref(),
    Some("message.\n\nSecond message text.\n\nThi")
  );
  // Escape clears it.
  assert!(d.press(Key::Escape, Modifiers::NONE));
  assert!(d.interaction.list_selections.is_empty());
}

#[test]
fn ctrl_a_selects_the_whole_transcript() {
  let mut d = three_messages();
  d.click_at(after(&d, "m1", "Sec"));
  d.press_chord("ctrl+a");
  d.press_chord("ctrl+c");
  assert_eq!(
    d.clipboard.text.as_deref(),
    Some("First message.\n\nSecond message text.\n\nThird one.")
  );
}

#[test]
fn double_click_in_a_message_selects_a_word() {
  let mut d = three_messages();
  d.multi_click_at(after(&d, "m1", "Second mes"), 2);
  d.press_chord("ctrl+c");
  assert_eq!(d.clipboard.text.as_deref(), Some("message"));
}

#[test]
fn selection_across_messages_snapshot() {
  let _gpu = gpu();
  let mut d = three_messages();
  d.drag(after(&d, "m0", "First "), after(&d, "m2", "Thi"));
  check_snapshot(&mut d, "transcript_selection");
}

// ── Keyboard scrolling and change detection ───────────────────────────

fn long_transcript(n: usize) -> GloomyDriver {
  let texts: Vec<String> =
    (0..n).map(|i| format!("Message number {i}.")).collect();
  let msgs: Vec<(&str, bool)> =
    texts.iter().map(|t| (t.as_str(), false)).collect();
  GloomyDriver::new(transcript(&msgs), 500.0, 400.0)
}

#[test]
fn page_keys_scroll_the_focused_transcript() {
  let mut d = long_transcript(100);
  let list = d.absolute_bounds("transcript").unwrap();
  d.click_at(Vec2::new(list.x + 20.0, list.y + 20.0));
  assert_eq!(d.interaction.focused_id.as_deref(), Some("transcript"));
  let st = d.list_state("transcript").unwrap().clone();
  assert!(st.at_bottom());
  let bottom = st.scroll_y;
  let page = st.viewport_height() - 40.0;

  assert!(d.press(Key::PageUp, Modifiers::NONE));
  let st = d.list_state("transcript").unwrap();
  assert!((st.scroll_y - (bottom - page)).abs() < 0.5);
  assert!(!st.stuck);

  d.press(Key::Down, Modifiers::NONE);
  let st = d.list_state("transcript").unwrap();
  assert!((st.scroll_y - (bottom - page + 40.0)).abs() < 0.5);

  d.press(Key::Home, Modifiers::NONE);
  assert_eq!(d.list_state("transcript").unwrap().scroll_y, 0.0);
  d.press(Key::PageDown, Modifiers::NONE);
  assert!((d.list_state("transcript").unwrap().scroll_y - page).abs() < 0.5);

  d.press(Key::End, Modifiers::NONE);
  let st = d.list_state("transcript").unwrap();
  assert!(st.at_bottom() && st.stuck);

  // Typing is not for the list: the application can send it elsewhere.
  assert!(!d.send_input(InputEvent::typed('x')));
}

#[test]
fn items_changed_out_of_view_are_measured_again() {
  let mut d = long_transcript(60);
  let before = d.list_state("transcript").unwrap().clone();
  assert!(!before.visible_range().contains(&0));
  let h0 = before.item_height(0).unwrap();
  // Message 0, far above the viewport, gets much longer. Nothing calls
  // `invalidate`.
  if let Some(Widget::VirtualList { items, .. }) =
    gloomy_core::virtual_list::find_list_mut(&mut d.root, "transcript")
  {
    items[0] = message(0, &"A much longer message. ".repeat(40), false);
  }
  d.relayout();
  let after = d.list_state("transcript").unwrap();
  let h1 = after.item_height(0).unwrap();
  assert!(h1 > h0 * 3.0, "{h0} -> {h1}");
  assert!(
    (after.content_height() - before.content_height() - (h1 - h0)).abs() < 0.5
  );
  assert!(after.at_bottom(), "still showing the newest message");
}

// ── Mouse cursor shapes ───────────────────────────────────────────────

#[test]
fn cursor_shapes_follow_what_is_under_the_pointer() {
  use gloomy_core::cursor::{cursor_icon_at, CursorIcon};
  let theme = Theme::psychotropic();
  let mut md = Widget::markdown("See [the docs](https://example.com) here.");
  if let Widget::Markdown { id, style, .. } = &mut md {
    *id = Some("reply".into());
    *style = gloomy_core::MarkdownStyle::from_theme(&theme);
  }
  let button = Widget::Button {
    text: "Send".into(),
    action: "send".into(),
    bounds: Default::default(),
    style: Default::default(),
    width: Some(80.0),
    height: Some(30.0),
    disabled: false,
    layout: Layout::default(),
    flex: 0.0,
    grid_col: None,
    grid_row: None,
    col_span: 1,
    row_span: 1,
    font: None,
  };
  let mut d = GloomyDriver::new(
    column(vec![md, composer(), button, Widget::label("plain label")]),
    500.0,
    400.0,
  );
  let at = |d: &GloomyDriver, p: Vec2| {
    cursor_icon_at(&d.root, None, &d.interaction, p)
  };
  let reply = d.absolute_bounds("reply").unwrap();
  let link = Vec2::new(reply.x + sans("See the d"), reply.y + 8.0);
  assert_eq!(at(&d, link), CursorIcon::Pointer);
  let text = Vec2::new(reply.x + sans("Se"), reply.y + 8.0);
  assert_eq!(at(&d, text), CursorIcon::Text);
  let field = d.absolute_bounds("composer").unwrap();
  let in_field = Vec2::new(field.x + 30.0, field.y + 10.0);
  assert_eq!(at(&d, in_field), CursorIcon::Text);
  let Widget::Container { children, .. } = &d.root else { panic!() };
  let b = children[2].bounds();
  assert_eq!(at(&d, Vec2::new(b.x + 10.0, b.y + 10.0)), CursorIcon::Pointer);
  assert_eq!(at(&d, Vec2::new(490.0, 390.0)), CursorIcon::Default);
  // While dragging a selection, the I-beam stays everywhere.
  d.mouse_down(text, Modifiers::NONE);
  d.mouse_move(Vec2::new(490.0, 390.0));
  assert_eq!(at(&d, Vec2::new(490.0, 390.0)), CursorIcon::Text);
  d.mouse_up(Vec2::new(490.0, 390.0));
  assert_eq!(at(&d, Vec2::new(490.0, 390.0)), CursorIcon::Default);

  // Messages in a transcript are selectable even without an id.
  let mut t = three_messages();
  if let Some(Widget::VirtualList { items, .. }) =
    gloomy_core::virtual_list::find_list_mut(&mut t.root, "transcript")
  {
    for item in items.iter_mut() {
      if let Widget::Container { children, .. } = item {
        if let Widget::Container { children, .. } = &mut children[0] {
          if let Widget::Markdown { id, .. } = &mut children[0] {
            *id = None;
          }
        }
      }
    }
  }
  t.relayout();
  let list = t.absolute_bounds("transcript").unwrap();
  let p = Vec2::new(list.x + 4.0 + sans("Fi"), list.y + 4.0 + 18.0);
  assert_eq!(
    cursor_icon_at(&t.root, None, &t.interaction, p),
    CursorIcon::Text
  );
}

// ── Tooltips and context menus ────────────────────────────────────────

#[test]
fn tooltip_shows_after_the_pointer_rests() {
  use gloomy_core::overlay::Tooltips;
  let theme = Theme::psychotropic();
  let size = Vec2::new(400.0, 300.0);
  let mut tips = Tooltips::new();
  tips.set("send", "Send the message (**Enter**)");
  let t0 = Instant::now();
  let ms = |m: u64| t0 + Duration::from_millis(m);
  tips.hover(Some("send"), Vec2::new(100.0, 100.0), t0);
  assert!(tips.visible(ms(100)).is_none());
  assert_eq!(tips.next_change(t0), Some(t0 + tips.delay));
  tips.hover(Some("send"), Vec2::new(104.0, 101.0), ms(200));
  let (text, at) = tips.visible(ms(700)).expect("shown");
  assert_eq!(text, "Send the message (**Enter**)");
  assert_eq!(at, Vec2::new(104.0, 101.0));
  assert_eq!(tips.next_change(ms(700)), None);
  let layer = tips.layer(ms(700), size, &theme).expect("layer");
  let Widget::Container { children, .. } = &layer else { panic!() };
  let card = children[0].bounds();
  assert!(card.x > 104.0 && card.y > 101.0);
  assert!(card.width < 300.0 && card.width > 60.0, "{card:?}");
  // It takes no clicks.
  let hit =
    gloomy_core::hit_test(&layer, Vec2::new(card.x + 5.0, card.y + 5.0), None);
  assert!(hit.is_none());
  // Near the window edge it stays inside.
  tips.hover(None, Vec2::ZERO, ms(800));
  tips.hover(Some("send"), Vec2::new(395.0, 295.0), ms(800));
  let layer = tips.layer(ms(1500), size, &theme).expect("layer");
  let Widget::Container { children, .. } = &layer else { panic!() };
  let card = children[0].bounds();
  assert!(card.x + card.width <= 396.0 && card.y + card.height <= 296.0);
  // Clicking hides it; unknown widgets have none.
  tips.dismiss();
  assert!(tips.visible(ms(3000)).is_none());
  tips.hover(Some("other"), Vec2::ZERO, ms(3000));
  assert!(tips.visible(ms(9000)).is_none());
}

const CODE_MESSAGE: &str =
  "Run this:\n\n```sh\ncargo test --workspace\n```\n\nThen look.";

#[test]
fn context_menu_copies_code_blocks_and_selections() {
  use gloomy_core::overlay::{ContextMenu, MENU_DISMISS_ACTION};
  use gloomy_core::text_area::{
    context_menu_at, handle_context_action, COPY_ACTION, COPY_CODE_ACTION,
    SELECT_ALL_ACTION,
  };
  let mut d = GloomyDriver::new(
    transcript(&[("First message.", false), (CODE_MESSAGE, false)]),
    500.0,
    400.0,
  );
  let code = d.absolute_bounds("m1").unwrap();
  // The code block is the second block, below "Run this:".
  let over_code = Vec2::new(code.x + 40.0, code.y + 45.0);
  let items = context_menu_at(&d.root, &mut d.interaction, over_code);
  let actions: Vec<&str> = items.iter().map(|i| i.action.as_str()).collect();
  assert_eq!(actions, vec![SELECT_ALL_ACTION, COPY_CODE_ACTION]);
  assert_eq!(d.interaction.focused_id.as_deref(), Some("transcript"));
  assert!(handle_context_action(
    &mut d.root,
    &mut d.interaction,
    COPY_CODE_ACTION,
    over_code,
    &mut d.clipboard,
  ));
  assert_eq!(d.clipboard.text.as_deref(), Some("cargo test --workspace"));

  // With a selection, Copy comes first and copies it.
  d.drag(after(&d, "m0", "First "), after(&d, "m0", "First message"));
  let p = after(&d, "m0", "Fi");
  let items = context_menu_at(&d.root, &mut d.interaction, p);
  assert_eq!(items[0].action, COPY_ACTION);
  assert_eq!(items.len(), 2, "no code block under the pointer");
  handle_context_action(
    &mut d.root,
    &mut d.interaction,
    COPY_ACTION,
    Vec2::ZERO,
    &mut d.clipboard,
  );
  assert_eq!(d.clipboard.text.as_deref(), Some("message"));
  // Select all covers the whole transcript.
  handle_context_action(
    &mut d.root,
    &mut d.interaction,
    SELECT_ALL_ACTION,
    Vec2::ZERO,
    &mut d.clipboard,
  );
  d.press_chord("ctrl+c");
  let all = d.clipboard.text.clone().unwrap();
  assert!(all.starts_with("First message.") && all.ends_with("Then look."));

  // Nothing to offer away from text.
  assert!(context_menu_at(&d.root, &mut d.interaction, Vec2::new(2.0, 2.0))
    .is_empty());

  // The menu layer reports entries and dismissal.
  let menu = ContextMenu::new(over_code, items);
  let layer = menu.layer(Vec2::new(500.0, 400.0), &Theme::psychotropic());
  let hit = |p: Vec2| gloomy_core::hit_test(&layer, p, None).map(|h| h.action);
  let first = Vec2::new(menu.pos.x + 20.0, menu.pos.y + 4.0 + 14.0);
  assert_eq!(hit(first).as_deref(), Some(COPY_ACTION));
  assert_eq!(hit(Vec2::new(5.0, 5.0)).as_deref(), Some(MENU_DISMISS_ACTION));
  assert!(menu.contains(SELECT_ALL_ACTION) && !menu.contains("x"));
}

#[test]
fn context_menu_in_a_text_field() {
  use gloomy_core::text_area::{
    context_menu_at, handle_context_action, COPY_ACTION, SELECT_ALL_ACTION,
  };
  let mut d = GloomyDriver::new(column(vec![composer()]), 400.0, 200.0);
  d.type_text("composer", "draft text");
  d.interaction.focused_id = None;
  let f = d.absolute_bounds("composer").unwrap();
  let p = Vec2::new(f.x + 20.0, f.y + 12.0);
  let items = context_menu_at(&d.root, &mut d.interaction, p);
  assert_eq!(items.len(), 1);
  assert_eq!(items[0].action, SELECT_ALL_ACTION);
  assert_eq!(d.interaction.focused_id.as_deref(), Some("composer"));
  handle_context_action(
    &mut d.root,
    &mut d.interaction,
    SELECT_ALL_ACTION,
    p,
    &mut d.clipboard,
  );
  assert_eq!(d.selection("composer").as_deref(), Some("draft text"));
  let items = context_menu_at(&d.root, &mut d.interaction, p);
  assert_eq!(items[0].action, COPY_ACTION);
  handle_context_action(
    &mut d.root,
    &mut d.interaction,
    COPY_ACTION,
    p,
    &mut d.clipboard,
  );
  assert_eq!(d.clipboard.text.as_deref(), Some("draft text"));
}

#[test]
fn tooltip_and_menu_snapshot() {
  let _gpu = gpu();
  use gloomy_core::overlay::{stack, ContextMenu, Tooltips};
  use gloomy_core::text_area::context_menu_at;
  let theme = Theme::psychotropic();
  let mut d = GloomyDriver::new(
    transcript(&[("A question?", true), (CODE_MESSAGE, false)]),
    520.0,
    360.0,
  );
  let size = Vec2::new(520.0, 360.0);
  let code = d.absolute_bounds("m1").unwrap();
  let at = Vec2::new(code.x + 60.0, code.y + 45.0);
  let items = context_menu_at(&d.root, &mut d.interaction, at);
  let menu = ContextMenu::new(at, items).layer(size, &theme);
  let mut tips = Tooltips::new();
  tips.set("send", "Send the message (Enter)");
  let t0 = Instant::now();
  tips.hover(Some("send"), Vec2::new(300.0, 30.0), t0);
  let tip = tips.layer(t0 + tips.delay, size, &theme).expect("tooltip");
  let mut layer = stack(vec![tip, menu], size).unwrap();
  if let Err(e) = d.init_renderer(true) {
    eprintln!("skipping: {e}");
    return;
  }
  let img = d.render_with_overlay(&mut layer).expect("render");
  let path = std::path::Path::new(SNAPSHOTS).join("tooltip_menu.png");
  if !path.exists() {
    img.save(&path).expect("save");
    return;
  }
  let golden = image::open(&path).unwrap().to_rgba8();
  let config =
    gloomy_driver::diff::DiffConfig { threshold: 24, ..Default::default() };
  let report =
    gloomy_driver::diff::compare_images(&golden, &img, &config, None);
  if report.diff_ratio > 0.004 {
    img
      .save(std::path::Path::new(SNAPSHOTS).join("tooltip_menu_actual.png"))
      .ok();
    panic!("tooltip_menu differs ({:.4})", report.diff_ratio);
  }
}

// ── Caret blinking ────────────────────────────────────────────────────

#[test]
fn caret_is_hidden_in_the_off_phase_of_a_blink() {
  let _gpu = gpu();
  let mut d = GloomyDriver::new(column(vec![composer()]), 400.0, 160.0);
  d.type_text("composer", "abc");
  if let Err(e) = d.init_renderer(true) {
    eprintln!("skipping: {e}");
    return;
  }
  // Long phases, so rendering time cannot move the frame into the next
  // phase.
  d.interaction.caret.enabled = true;
  d.interaction.caret.interval = Duration::from_secs(20);
  d.interaction.caret.timeout = Duration::from_secs(120);
  d.interaction.reset_caret_blink_at(Instant::now());
  let on = d.render_to_image(None).expect("render");
  d.interaction.reset_caret_blink_at(Instant::now() - Duration::from_secs(30));
  let off = d.render_to_image(None).expect("render");
  let (pos, size) =
    ime_cursor_area(&d.root, &d.interaction).expect("caret area");
  let mut inside = 0;
  let mut outside = 0;
  for (x, y, p) in on.enumerate_pixels() {
    let q = off.get_pixel(x, y);
    let diff = p.0.iter().zip(q.0.iter()).any(|(a, b)| a.abs_diff(*b) > 24);
    if !diff {
      continue;
    }
    let (fx, fy) = (x as f32, y as f32);
    if fx >= pos.x - 3.0
      && fx <= pos.x + 3.0
      && fy >= pos.y - 2.0
      && fy <= pos.y + size.y + 2.0
    {
      inside += 1;
    } else {
      outside += 1;
    }
  }
  assert!(inside >= 10, "the caret disappears ({inside} pixels)");
  assert_eq!(outside, 0, "nothing else changes");
}

// ── Input method placement ────────────────────────────────────────────

#[test]
fn ime_area_follows_the_caret() {
  let mut d = GloomyDriver::new(column(vec![composer()]), 400.0, 200.0);
  assert_eq!(ime_cursor_area(&d.root, &d.interaction), None);
  d.focus("composer");
  let (start, size) = ime_cursor_area(&d.root, &d.interaction).unwrap();
  let field = d.absolute_bounds("composer").unwrap();
  assert!(start.x > field.x && start.x < field.x + 20.0);
  assert!(start.y > field.y && start.y + size.y < field.y + field.height);
  assert!(size.y > 10.0);

  d.type_text("composer", "hello");
  let (typed, _) = ime_cursor_area(&d.root, &d.interaction).unwrap();
  assert!(typed.x > start.x + 20.0, "{typed:?} vs {start:?}");
  assert_eq!(typed.y, start.y);

  // A composition in progress moves the caret to its end.
  d.send_input(InputEvent::Preedit { text: "にほん".into(), cursor: None });
  let (pre, _) = ime_cursor_area(&d.root, &d.interaction).unwrap();
  assert!(pre.x > typed.x + 10.0);
  d.send_input(InputEvent::Preedit { text: String::new(), cursor: None });

  // A new line moves it down and back to the left.
  d.press(Key::Enter, Modifiers::SHIFT);
  let (next, _) = ime_cursor_area(&d.root, &d.interaction).unwrap();
  assert!(next.y > typed.y + 10.0);
  assert!((next.x - start.x).abs() < 1.0);

  d.interaction.focused_id = None;
  assert_eq!(ime_cursor_area(&d.root, &d.interaction), None);
}

#[test]
fn ime_area_works_for_single_line_inputs() {
  let input = Widget::TextInput {
    value: String::new(),
    placeholder: String::new(),
    id: "name".into(),
    font_size: 14.0,
    text_align: Default::default(),
    bounds: Default::default(),
    validation: None,
    style: Default::default(),
    width: 200.0,
    height: 32.0,
    flex: 0.0,
    grid_col: None,
    grid_row: None,
    col_span: 1,
    row_span: 1,
  };
  let mut d = GloomyDriver::new(column(vec![input]), 400.0, 200.0);
  d.type_text("name", "abc");
  let (pos, size) = ime_cursor_area(&d.root, &d.interaction).unwrap();
  let field = d.absolute_bounds("name").unwrap();
  assert!(pos.x > field.x + 10.0);
  assert!(pos.y >= field.y && pos.y + size.y <= field.y + field.height);
}
