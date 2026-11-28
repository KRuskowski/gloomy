//! Effects (fades and moves of containers) and icons, drawn on a
//! software adapter (lavapipe/llvmpipe via `force_fallback_adapter`).
//! Without an adapter the tests print a note and pass.

use gloomy_core::animation::Effect;
use gloomy_core::icons::{icon_label, Icon};
use gloomy_core::layout::{Align, Direction, Layout};
use gloomy_core::style::{BoxStyle, ButtonStyle};
use gloomy_core::widget::Color;
use gloomy_core::{hit_test, Vec2, Widget};
use gloomy_driver::GloomyDriver;

const RED: Color = (1.0, 0.0, 0.0, 1.0);
const GREEN: Color = (0.0, 1.0, 0.0, 1.0);
const BLACK: Color = (0.0, 0.0, 0.0, 1.0);

fn container(
  id: Option<&str>,
  style: BoxStyle,
  size: Option<(f32, f32)>,
  children: Vec<Widget>,
) -> Widget {
  let mut w = Widget::container();
  if let Widget::Container {
    id: i,
    style: s,
    children: c,
    layout,
    width,
    height,
    padding,
    ..
  } = &mut w
  {
    *i = id.map(String::from);
    *s = style;
    *c = children;
    *layout = Layout {
      direction: Direction::Column,
      spacing: 0.0,
      align_items: Align::Start,
      ..Layout::default()
    };
    *padding = 10.0;
    if let Some((w, h)) = size {
      *width = Some(w);
      *height = Some(h);
    }
  }
  w
}

/// A black window with `child` in its top-left corner.
fn scene(child: Widget) -> Widget {
  let mut root = container(None, BoxStyle::fill(BLACK), None, vec![child]);
  if let Widget::Container { padding, .. } = &mut root {
    *padding = 0.0;
  }
  root
}

/// A red square of 100 px with a red label and a button in it.
fn red_card() -> Widget {
  let mut label = Widget::label("MWMWMW");
  if let Widget::Label { color, size, .. } = &mut label {
    *color = RED;
    *size = 30.0;
  }
  let button = Widget::Button {
    text: String::new(),
    action: "inside".into(),
    bounds: Default::default(),
    style: ButtonStyle::default(),
    width: Some(20.0),
    height: Some(20.0),
    disabled: false,
    layout: Layout::default(),
    flex: 0.0,
    grid_col: None,
    grid_row: None,
    col_span: 1,
    row_span: 1,
    font: None,
  };
  container(
    Some("card"),
    BoxStyle::fill(RED),
    Some((100.0, 100.0)),
    vec![label, button],
  )
}

/// One renderer at a time: Vulkan's validation layer (on in debug
/// builds) has crashed when several tests created their devices at
/// once.
fn gpu() -> std::sync::MutexGuard<'static, ()> {
  static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
  LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

fn driver(root: Widget, w: f32, h: f32) -> Option<GloomyDriver> {
  let mut d = GloomyDriver::new(root, w, h);
  match d.init_renderer(true) {
    Ok(()) => Some(d),
    Err(e) => {
      eprintln!("skipping: no adapter ({e})");
      None
    }
  }
}

fn count(
  img: &image::RgbaImage,
  r: (u32, u32, u32, u32),
  pred: impl Fn(&image::Rgba<u8>) -> bool,
) -> usize {
  let mut n = 0;
  for y in r.1..(r.1 + r.3).min(img.height()) {
    for x in r.0..(r.0 + r.2).min(img.width()) {
      if pred(img.get_pixel(x, y)) {
        n += 1;
      }
    }
  }
  n
}

fn red_at(img: &image::RgbaImage, x: u32, y: u32) -> u8 {
  img.get_pixel(x, y)[0]
}

#[test]
fn an_effect_fades_a_container_with_everything_in_it() {
  let _gpu = gpu();
  let Some(mut d) = driver(scene(red_card()), 300.0, 200.0) else { return };
  let full = d.render_to_image(None).expect("render");
  // A spot of the card without text.
  assert!(red_at(&full, 50, 90) > 240);

  d.interaction.effects.insert("card".into(), Effect::fade(0.5));
  let half = d.render_to_image(None).expect("render");
  let r = red_at(&half, 50, 90);
  assert!(r > 60 && r < 230, "half faded: {r}");

  d.interaction.effects.insert("card".into(), Effect::fade(0.0));
  let gone = d.render_to_image(None).expect("render");
  let reds = count(&gone, (0, 0, 300, 200), |p| p[0] > 30);
  assert_eq!(reds, 0, "a container faded to 0 is not drawn");
}

#[test]
fn an_effect_moves_a_container_and_its_clicks() {
  let _gpu = gpu();
  let Some(mut d) = driver(scene(red_card()), 300.0, 200.0) else { return };
  let button = Vec2::new(20.0, 60.0);
  let before = d.render_to_image(None).expect("render");
  assert!(red_at(&before, 50, 90) > 240);
  assert_eq!(
    hit_test(&d.root, button, Some(&d.interaction)).map(|h| h.action),
    Some("inside".into())
  );

  d.interaction.effects.insert("card".into(), Effect::shift(150.0, 0.0));
  let after = d.render_to_image(None).expect("render");
  assert!(red_at(&after, 50, 90) < 10, "the old place is empty");
  assert!(red_at(&after, 200, 90) > 240, "the card is at its new place");
  // The button moved with it.
  assert!(hit_test(&d.root, button, Some(&d.interaction)).is_none());
  let moved = button + Vec2::new(150.0, 0.0);
  assert_eq!(
    hit_test(&d.root, moved, Some(&d.interaction)).map(|h| h.action),
    Some("inside".into())
  );
}

#[test]
fn a_faded_out_container_takes_no_clicks() {
  let d = GloomyDriver::new(scene(red_card()), 300.0, 200.0);
  let mut interaction = d.interaction.clone();
  let button = Vec2::new(20.0, 60.0);
  assert!(hit_test(&d.root, button, Some(&interaction)).is_some());
  interaction.effects.insert("card".into(), Effect::fade(0.0));
  assert!(hit_test(&d.root, button, Some(&interaction)).is_none());
}

/// Green pixels of a 48 px icon drawn alone.
fn icon_image(icon: Icon) -> Option<image::RgbaImage> {
  let card = container(
    None,
    BoxStyle::default(),
    None,
    vec![icon_label(icon, 48.0, GREEN)],
  );
  let mut d = driver(scene(card), 100.0, 100.0)?;
  Some(d.render_to_image(None).expect("render"))
}

fn green(p: &image::Rgba<u8>) -> bool {
  p[1] > 128 && p[0] < 100
}

#[test]
fn icons_are_drawn_in_the_color_of_their_text() {
  let _gpu = gpu();
  let Some(check) = icon_image(Icon::Check) else { return };
  let x = icon_image(Icon::X).unwrap();
  let square = (10, 10, 48, 48);
  let check_px = count(&check, square, green);
  let x_px = count(&x, square, green);
  assert!(check_px > 100, "the check is drawn: {check_px}");
  assert!(x_px > 100, "the x is drawn: {x_px}");
  // Different icons have different shapes: not the same missing-glyph
  // box twice.
  let differ = (0..check.height())
    .flat_map(|y| (0..check.width()).map(move |x| (x, y)))
    .filter(|&(x0, y0)| {
      green(check.get_pixel(x0, y0)) != green(x.get_pixel(x0, y0))
    })
    .count();
  assert!(differ > 150, "check and x look alike: {differ}");
  // Lucide's check leaves the top-left corner empty.
  assert_eq!(count(&check, (10, 10, 14, 14), green), 0);
}

#[test]
fn an_icon_works_inside_ordinary_text() {
  let _gpu = gpu();
  let line = |icon: Icon| {
    let mut l = Widget::label(format!("{icon} OK"));
    if let Widget::Label { color, size, width, .. } = &mut l {
      *color = GREEN;
      *size = 40.0;
      *width = 200.0;
    }
    let card = container(None, BoxStyle::default(), None, vec![l]);
    let mut d = driver(scene(card), 220.0, 80.0)?;
    Some(d.render_to_image(None).expect("render"))
  };
  let Some(check) = line(Icon::Check) else { return };
  let minus = line(Icon::Minus).unwrap();
  // The icon is the first 40 px of the line.
  let icon = (10, 10, 40, 50);
  let check_px = count(&check, icon, green);
  let minus_px = count(&minus, icon, green);
  assert!(check_px > 80, "{check_px}");
  assert!(minus_px > 20, "{minus_px}");
  assert!(check_px > minus_px + 30, "{check_px} vs {minus_px}");
}

const SNAPSHOTS: &str =
  concat!(env!("CARGO_MANIFEST_DIR"), "/tests/snapshots");

/// Compares `actual` with the golden `name` in `tests/snapshots`,
/// writing the golden if it is missing.
fn check_image(name: &str, actual: &image::RgbaImage) {
  use gloomy_driver::diff::{compare_images, DiffConfig};
  let dir = std::path::Path::new(SNAPSHOTS);
  let golden_path = dir.join(format!("{name}.png"));
  if !golden_path.exists() {
    actual.save(&golden_path).expect("save golden");
    eprintln!("wrote new golden {}", golden_path.display());
    return;
  }
  let golden = image::open(&golden_path).expect("read golden").to_rgba8();
  let config = DiffConfig { threshold: 24, ..Default::default() };
  let diff = compare_images(&golden, actual, &config, None);
  if diff.diff_ratio > 0.004 {
    actual.save(dir.join(format!("{name}_actual.png"))).expect("save");
    panic!("{name}: {:.2}% of pixels differ", diff.diff_ratio * 100.0);
  }
}

/// Every icon with its name: the picture in docs/icons.md.
#[test]
fn icon_gallery() {
  let _gpu = gpu();
  use gloomy_core::theme::Theme;
  let theme = Theme::psychotropic();
  let c = &theme.colors;
  let tints = [c.text, c.primary, c.info, c.success, c.warning, c.error];
  let cols = 8;
  let mut rows = Vec::new();
  for (r, chunk) in Icon::ALL.chunks(cols).enumerate() {
    let cells = chunk
      .iter()
      .enumerate()
      .map(|(i, icon)| {
        let mut name = Widget::label(icon.name());
        if let Widget::Label { color, size, width, height, .. } = &mut name {
          *color = c.text_secondary;
          *size = 11.0;
          *width = 116.0;
          *height = 15.0;
        }
        let tint = tints[(r * cols + i) % tints.len()];
        let mut cell = container(
          None,
          BoxStyle::default(),
          None,
          vec![icon_label(*icon, 24.0, tint), name],
        );
        if let Widget::Container { width, height, padding, layout, .. } =
          &mut cell
        {
          *width = Some(120.0);
          *height = Some(58.0);
          *padding = 6.0;
          layout.spacing = 5.0;
        }
        cell
      })
      .collect();
    let mut row = container(None, BoxStyle::default(), None, cells);
    if let Widget::Container { layout, padding, .. } = &mut row {
      layout.direction = Direction::Row;
      *padding = 0.0;
    }
    rows.push(row);
  }
  let rows_n = rows.len() as f32;
  let mut root = container(None, BoxStyle::fill(c.background), None, rows);
  if let Widget::Container { padding, .. } = &mut root {
    *padding = 12.0;
  }
  let (w, h) = (cols as f32 * 120.0 + 24.0, rows_n * 58.0 + 24.0);
  let Some(mut d) = driver(root, w, h) else { return };
  let img = d.render_to_image(None).expect("render");
  check_image("icons", &img);
}

/// A tab bar with one running tab, `icon` and `pulse` as given.
fn tab_image(icon: Option<Icon>, pulse: f32) -> Option<image::RgbaImage> {
  use gloomy_core::tab_bar::{TabBarItem, TabBarStyle, TabStatus};
  let mut tab = TabBarItem::new("helper")
    .with_status(TabStatus::Running)
    .with_pulse(pulse)
    .closable(false);
  if let Some(i) = icon {
    tab = tab.with_icon(i);
  }
  let mut bar = Widget::tab_bar("tabs", vec![tab]);
  if let Widget::TabBar { style, .. } = &mut bar {
    *style = TabBarStyle {
      background: BLACK,
      selected_background: BLACK,
      running: GREEN,
      text: RED,
      selected_text: RED,
      indicator: BLACK,
      divider: BLACK,
      ..TabBarStyle::default()
    };
  }
  let mut d = driver(scene(bar), 300.0, 40.0)?;
  Some(d.render_to_image(None).expect("render"))
}

#[test]
fn a_tab_shows_its_icon_and_its_dot_pulses() {
  let _gpu = gpu();
  let Some(plain) = tab_image(None, 0.0) else { return };
  let icon = tab_image(Some(Icon::Bot), 0.0).unwrap();
  let reds =
    |img: &image::RgbaImage| count(img, (0, 0, 300, 40), |p| p[0] > 128);
  // The icon adds red (title colored) pixels.
  assert!(
    reds(&icon) > reds(&plain) + 40,
    "{} vs {}",
    reds(&icon),
    reds(&plain)
  );
  // The halo around the dot: more green with the pulse up.
  let glow = tab_image(None, 1.0).unwrap();
  let dot = (0, 0, 40, 40);
  let greens = |img: &image::RgbaImage| count(img, dot, |p| p[1] > 20);
  assert!(
    greens(&glow) > greens(&plain) + 40,
    "{} vs {}",
    greens(&glow),
    greens(&plain)
  );
}

/// Columns (x) of the pixels matching `pred` in `img`.
fn columns(
  img: &image::RgbaImage,
  pred: impl Fn(&image::Rgba<u8>) -> bool,
) -> Vec<u32> {
  (0..img.width())
    .filter(|&x| (0..img.height()).any(|y| pred(img.get_pixel(x, y))))
    .collect()
}

#[test]
fn text_after_an_icon_in_rich_text_does_not_overlap_it() {
  let _gpu = gpu();
  // Rich text: a green icon, then a red bar right after it.
  let mut l = Widget::label(format!(
    "<color=\"#00ff00\">{}</color><color=\"#ff0000\">I</color>",
    Icon::Square
  ));
  if let Widget::Label { size, width, .. } = &mut l {
    *size = 40.0;
    *width = 200.0;
  }
  let card = container(None, BoxStyle::default(), None, vec![l]);
  let Some(mut d) = driver(scene(card), 220.0, 80.0) else { return };
  let img = d.render_to_image(None).expect("render");
  let icon = columns(&img, |p| p[1] > 128 && p[0] < 100);
  let bar = columns(&img, |p| p[0] > 128 && p[1] < 100);
  assert!(!icon.is_empty() && !bar.is_empty());
  let (icon_end, bar_start) = (*icon.last().unwrap(), bar[0]);
  assert!(
    bar_start > icon_end,
    "the bar at {bar_start} overlaps the icon ending at {icon_end}"
  );
}
