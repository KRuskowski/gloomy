//! Scrollbars that can be dragged: the thumb follows the pointer, the
//! track pages, the bar keeps the pointer until the release, the wheel
//! stops at the same ends, and all of it at every zoom.
//!
//! The geometry the tests expect is written out here (a container's
//! bar is the 10 px strip along its right edge, its track 4 px short of
//! both ends; the thumb is at least 24 px long), so they check what the
//! user sees, not what the code computes.

use gloomy_core::layout::{Align, Direction, Layout};
use gloomy_core::text_area::scroll_at;
use gloomy_core::{hit_test, Vec2, Widget};
use gloomy_driver::GloomyDriver;

/// A fixed-size block.
fn block(width: Option<f32>, height: Option<f32>) -> Widget {
  let mut w = Widget::container();
  if let Widget::Container { width: w0, height: h0, .. } = &mut w {
    *w0 = width;
    *h0 = height;
  }
  w
}

/// A scrollable container `id` of `size` holding `children`.
fn scroller(
  id: &str,
  size: Vec2,
  direction: Direction,
  children: Vec<Widget>,
) -> Widget {
  let mut w = block(Some(size.x), Some(size.y));
  if let Widget::Container { id: i, scrollable, layout, children: c, .. } =
    &mut w
  {
    *i = Some(id.into());
    *scrollable = true;
    *layout = Layout {
      direction,
      spacing: 0.0,
      align_items: Align::Stretch,
      ..Layout::default()
    };
    *c = children;
  }
  w
}

fn root(children: Vec<Widget>) -> Widget {
  let mut w = Widget::container();
  if let Widget::Container { layout, children: c, .. } = &mut w {
    *layout = Layout {
      direction: Direction::Column,
      spacing: 0.0,
      align_items: Align::Start,
      ..Layout::default()
    };
    *c = children;
  }
  w
}

/// A 300 x 200 column holding 20 rows of 50: 1000 high, 800 to scroll.
fn column_driver() -> GloomyDriver {
  let rows = (0..20).map(|_| block(None, Some(50.0))).collect();
  let col = scroller("col", Vec2::new(300.0, 200.0), Direction::Column, rows);
  GloomyDriver::new(root(vec![col]), 600.0, 400.0)
}

// The column's vertical bar: x 290..300, track y 4..196 (192 long), a
// thumb of 192 * 200 / 1000 = 38.4, moving in 153.6 for 800 of content.
const TRACK_TOP: f32 = 4.0;
const THUMB: f32 = 38.4;
const ROOM: f32 = 192.0 - THUMB;
const MAX: f32 = 800.0;
const BAR_X: f32 = 295.0;

fn offset(d: &GloomyDriver, id: &str) -> Vec2 {
  d.interaction.scroll_offsets.get(id).copied().unwrap_or(Vec2::ZERO)
}

fn close(a: f32, b: f32) -> bool {
  (a - b).abs() < 0.5
}

#[test]
fn dragging_the_thumb_scrolls_in_proportion() {
  let mut d = column_driver();
  let grip = Vec2::new(BAR_X, TRACK_TOP + THUMB * 0.5);
  d.drag(grip, grip + Vec2::new(0.0, 50.0));
  let y = offset(&d, "col").y;
  assert!(close(y, 50.0 * MAX / ROOM), "offset {y}");
  // Grabbing the thumb where it is now and dragging back up returns to
  // the top: the grab point stays under the pointer.
  let grip = Vec2::new(BAR_X, TRACK_TOP + 50.0 + 3.0);
  d.drag(grip, grip - Vec2::new(0.0, 50.0));
  assert!(close(offset(&d, "col").y, 0.0));
}

#[test]
fn dragging_past_the_ends_stops_at_the_ends() {
  let mut d = column_driver();
  let grip = Vec2::new(BAR_X, TRACK_TOP + 10.0);
  d.mouse_down(grip, Default::default());
  d.mouse_move(grip + Vec2::new(0.0, 5000.0));
  assert_eq!(offset(&d, "col").y, MAX);
  d.mouse_move(grip - Vec2::new(0.0, 5000.0));
  assert_eq!(offset(&d, "col").y, 0.0);
  d.mouse_up(grip);
}

#[test]
fn a_press_on_the_track_scrolls_a_page_towards_it() {
  let mut d = column_driver();
  let below = Vec2::new(BAR_X, 150.0);
  assert!(d.click_at(below));
  // A page is 90 % of the 200 in view.
  assert!(close(offset(&d, "col").y, 180.0));
  d.click_at(below);
  assert!(close(offset(&d, "col").y, 360.0));
  // Above the thumb: back up.
  d.click_at(Vec2::new(BAR_X, 6.0));
  assert!(close(offset(&d, "col").y, 180.0));
  // Nothing else took the click: no text field or selection.
  assert_eq!(d.interaction.focused_id, None);
}

#[test]
fn the_bar_keeps_the_pointer_until_the_release() {
  let mut d = column_driver();
  let grip = Vec2::new(BAR_X, TRACK_TOP + THUMB * 0.5);
  d.mouse_down(grip, Default::default());
  // Far left of the bar, and outside the window altogether: the thumb
  // still follows the pointer's height.
  d.mouse_move(Vec2::new(-400.0, grip.y + 50.0));
  assert!(close(offset(&d, "col").y, 50.0 * MAX / ROOM));
  d.mouse_move(Vec2::new(5000.0, -30.0));
  assert_eq!(offset(&d, "col").y, 0.0);
  d.mouse_move(Vec2::new(900.0, grip.y + 20.0));
  assert!(close(offset(&d, "col").y, 20.0 * MAX / ROOM));
  // Released outside the window: the drag is over.
  d.mouse_up(Vec2::new(900.0, grip.y + 20.0));
  let after = offset(&d, "col").y;
  d.mouse_move(Vec2::new(BAR_X, 190.0));
  assert_eq!(offset(&d, "col").y, after);
  assert_eq!(d.interaction.active_action, None);
}

#[test]
fn the_bar_is_on_top_of_the_content_under_it() {
  let d = column_driver();
  let hit =
    |p: Vec2| hit_test(&d.root, p, Some(&d.interaction)).map(|h| h.action);
  assert_eq!(hit(Vec2::new(BAR_X, 100.0)).as_deref(), Some("scrollbar:v:col"));
  assert_eq!(hit(Vec2::new(285.0, 100.0)), None);
}

#[test]
fn the_wheel_stops_where_the_thumb_does() {
  let mut d = column_driver();
  let inside = Vec2::new(100.0, 100.0);
  scroll_at(&mut d.root, &mut d.interaction, inside, Vec2::new(0.0, 5000.0));
  assert_eq!(offset(&d, "col").y, MAX);
  // The thumb is at the end of the track now, and dragging it from
  // there works.
  let grip = Vec2::new(BAR_X, 196.0 - THUMB * 0.5);
  d.drag(grip, grip - Vec2::new(0.0, ROOM * 0.5));
  assert!(close(offset(&d, "col").y, MAX * 0.5));
  // No sideways scrolling where nothing is wider than the column.
  scroll_at(&mut d.root, &mut d.interaction, inside, Vec2::new(300.0, 0.0));
  assert_eq!(offset(&d, "col").x, 0.0);
}

#[test]
fn a_wide_row_gets_a_horizontal_bar() {
  // 300 wide, 20 blocks of 50: 1000 wide, 700 to scroll.
  let blocks = (0..20).map(|_| block(Some(50.0), None)).collect();
  let row = scroller("row", Vec2::new(300.0, 100.0), Direction::Row, blocks);
  let mut d = GloomyDriver::new(root(vec![row]), 600.0, 400.0);
  // Track x 4..296 (292 long), thumb 292 * 300 / 1000 = 87.6.
  let thumb = 292.0 * 0.3;
  let grip = Vec2::new(4.0 + thumb * 0.5, 95.0);
  d.drag(grip, grip + Vec2::new(40.0, 0.0));
  let x = offset(&d, "row").x;
  assert!(close(x, 40.0 * 700.0 / (292.0 - thumb)), "offset {x}");
  assert_eq!(offset(&d, "row").y, 0.0);
}

/// A 300 x 400 list of `n` rows 20 high.
fn list_driver(n: usize) -> GloomyDriver {
  let rows = (0..n).map(|_| block(None, Some(20.0))).collect();
  let mut list = Widget::virtual_list("log", rows);
  if let Widget::VirtualList { width, height, .. } = &mut list {
    *width = Some(300.0);
    *height = Some(400.0);
  }
  GloomyDriver::new(root(vec![list]), 600.0, 400.0)
}

#[test]
fn a_list_of_thousands_has_a_small_thumb_at_the_right_place() {
  let mut d = list_driver(5000);
  let state = d.list_state("log").expect("list");
  let max = state.max_scroll();
  assert!(state.content_height() > 100_000.0, "the whole list counts");
  // The list follows its end, so the thumb sits at the bottom of the
  // track (y 4..396): a thumb of the minimum 24, from 372 to 396. Its
  // middle drags to the middle of the track: half way down the list.
  let grip = Vec2::new(295.0, 396.0 - 12.0);
  d.drag(grip, Vec2::new(295.0, 200.0));
  let state = d.list_state("log").unwrap();
  let half = max * (200.0 - 12.0 - 4.0) / (392.0 - 24.0);
  assert!((state.scroll_y - half).abs() < 2.0, "{} vs {half}", state.scroll_y);
  assert!(!state.stuck, "dragging up leaves the end");
  // The thumb is only 24 long: a press 20 below its middle is on the
  // track and pages, instead of dragging.
  let before = state.scroll_y;
  d.click_at(Vec2::new(295.0, 200.0 + 20.0));
  let after = d.list_state("log").unwrap().scroll_y;
  assert!((after - before - 360.0).abs() < 1.0, "paged {}", after - before);
  // Dragged to the end, the list follows its end again.
  d.drag(Vec2::new(295.0, 205.0), Vec2::new(295.0, 900.0));
  let state = d.list_state("log").unwrap();
  assert_eq!(state.scroll_y, max);
  assert!(state.stuck);
}

#[test]
fn a_list_thumb_at_the_top_drags_by_the_whole_list() {
  let mut d = list_driver(5000);
  let max = d.list_state("log").unwrap().max_scroll();
  d.scroll_at(Vec2::new(100.0, 100.0), -1.0e9);
  assert_eq!(d.list_state("log").unwrap().scroll_y, 0.0);
  let grip = Vec2::new(295.0, 4.0 + 12.0);
  d.drag(grip, grip + Vec2::new(0.0, 10.0));
  let y = d.list_state("log").unwrap().scroll_y;
  let expected = 10.0 * max / (392.0 - 24.0);
  assert!((y - expected).abs() < 1.0, "{y} vs {expected}");
}

#[test]
fn a_text_area_scrolls_with_its_thumb() {
  use gloomy_core::scrollbar::{find_bar, Axis};
  let mut area = Widget::text_area("ed");
  if let Widget::TextArea { value, max_lines, width, .. } = &mut area {
    *value = (0..200).map(|i| format!("line {i}\n")).collect();
    *max_lines = 6;
    *width = Some(300.0);
  }
  let mut d = GloomyDriver::new(root(vec![area]), 600.0, 400.0);
  let bar = find_bar(&d.root, &d.interaction, "ed", Axis::Vertical)
    .expect("a long text has a scrollbar");
  let x = bar.track_pos.x + bar.track_size.x - 4.0;
  let grip = Vec2::new(x, bar.thumb_start() + bar.thumb_len() * 0.5);
  d.drag(grip, grip + Vec2::new(0.0, 30.0));
  let room = bar.track_len() - bar.thumb_len();
  let expected = 30.0 * bar.max_offset() / room;
  let y = d.interaction.text_edit("ed").expect("state").scroll_y;
  assert!((y - expected).abs() < 0.5, "{y} vs {expected}");
  // Pressing the bar neither focuses the field nor moves its caret.
  assert_ne!(d.interaction.focused_id.as_deref(), Some("ed"));
}

#[test]
fn hit_testing_matches_the_zoomed_window() {
  // A window of 900 x 600 physical pixels at 150 % zoom lays out 600 x
  // 400 logical pixels; the pointer arrives in physical pixels.
  let zoom = 1.5;
  let mut d = column_driver();
  let to_ui =
    |x: f64, y: f64| gloomy_app::physical_to_logical(x, y, 1.0, zoom);
  let hit = |d: &GloomyDriver, p: Vec2| {
    hit_test(&d.root, p, Some(&d.interaction)).map(|h| h.action)
  };
  // The bar is drawn at 435..450 physical (290..300 logical). Physical
  // x 295 is logical 196.7, over the content: the pointer finds the
  // bar where it is drawn, not where its logical numbers would be.
  assert_eq!(hit(&d, to_ui(295.0, 150.0)), None);
  assert_eq!(hit(&d, to_ui(449.0, 150.0)).as_deref(), Some("scrollbar:v:col"));
  let grip_y = (TRACK_TOP + THUMB * 0.5) as f64 * 1.5;
  let grip = to_ui(442.0, grip_y);
  assert_eq!(hit(&d, grip).as_deref(), Some("scrollbar:v:col"));
  // 75 physical pixels down is 50 logical ones.
  d.mouse_down(grip, Default::default());
  d.mouse_move(to_ui(442.0, grip_y + 75.0));
  d.mouse_up(to_ui(442.0, grip_y + 75.0));
  let y = offset(&d, "col").y;
  assert!(close(y, 50.0 * MAX / ROOM), "offset {y}");
}

/// Pixels of `img` in the bar's strip (x 290..300, y 4..196) that
/// differ from the empty background.
fn bar_pixels(img: &image::RgbaImage) -> Vec<(u32, u32, [u8; 4])> {
  let bg = img.get_pixel(100, 100).0;
  let mut out = Vec::new();
  for y in 4..196 {
    for x in 288..300 {
      let p = img.get_pixel(x, y).0;
      let far = p.iter().zip(bg).any(|(a, b)| a.abs_diff(b) > 8);
      if far {
        out.push((x, y, p));
      }
    }
  }
  out
}

/// One renderer at a time (see animation_icons.rs).
fn gpu() -> std::sync::MutexGuard<'static, ()> {
  static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
  LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

#[test]
fn a_bar_shows_being_pointed_at_and_held() {
  let _gpu = gpu();
  let mut d = column_driver();
  if let Err(e) = d.init_renderer(true) {
    eprintln!("skipping: no adapter: {e}");
    return;
  }
  let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR"));
  let shot = |d: &mut GloomyDriver, name: &str| {
    let img = d.render_to_image(None).expect("render");
    img.save(dir.join(format!("scrollbar_{name}.png"))).expect("save");
    img
  };
  let rest = bar_pixels(&shot(&mut d, "rest"));
  // At rest: only the thin thumb, 4 wide and 38 long.
  assert!((100..=220).contains(&rest.len()), "rest: {}", rest.len());
  // Pointed at (the application sets the hovered action from
  // `hit_test`): a wider thumb on a faint track along the whole bar.
  d.interaction.hovered_action = Some("scrollbar:v:col".into());
  let hover = bar_pixels(&shot(&mut d, "hover"));
  assert!(hover.len() > 1000, "hover: {}", hover.len());
  // Held: the thumb is drawn stronger than when only pointed at.
  let grip = Vec2::new(BAR_X, TRACK_TOP + THUMB * 0.5);
  d.mouse_down(grip, Default::default());
  let held = shot(&mut d, "held");
  let thumb_at = |img: &image::RgbaImage| img.get_pixel(295, 20).0;
  let hover_img = {
    d.mouse_up(grip);
    shot(&mut d, "hover_again")
  };
  assert_ne!(thumb_at(&held), thumb_at(&hover_img));
}

#[test]
fn a_held_track_asks_for_the_pointer_again() {
  let _gpu = gpu();
  let mut d = column_driver();
  if let Err(e) = d.init_renderer(true) {
    eprintln!("skipping: no adapter: {e}");
    return;
  }
  d.render_to_image(None).expect("render");
  assert_eq!(d.renderer_mut().unwrap().scroll_repeat_at(), None);
  let before = std::time::Instant::now();
  d.mouse_down(Vec2::new(BAR_X, 150.0), Default::default());
  let after = std::time::Instant::now();
  d.render_to_image(None).expect("render");
  let at = d.renderer_mut().unwrap().scroll_repeat_at().expect("a time");
  // The first repeat comes the delay after the press.
  let delay = gloomy_core::scrollbar::REPEAT_DELAY;
  assert!(at >= before + delay && at <= after + delay);
  d.mouse_up(Vec2::new(BAR_X, 150.0));
  d.render_to_image(None).expect("render");
  assert_eq!(d.renderer_mut().unwrap().scroll_repeat_at(), None);
}
