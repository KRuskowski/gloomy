use crate::layout::{Align, Direction, Justify, Layout};
use crate::layout_engine::compute_layout;
use crate::style::BoxStyle;
use crate::widget::{Widget, WidgetBounds};
use std::cell::RefCell;

fn test_layout(mut root: Widget, w: f32, h: f32) -> Widget {
  if let Widget::Container { bounds, .. } = &mut root {
    bounds.width = w;
    bounds.height = h;
  }
  compute_layout(&mut root, 0.0, 0.0, w, h);
  root
}

#[test]
fn test_container_fixed_size() {
  let child = Widget::Container {
    id: Some("child".into()),
    style: BoxStyle::default(),
    width: Some(100.0),  // Direct field
    height: Some(200.0), // Direct field
    layout: Layout::default(),
    children: vec![],
    bounds: Default::default(),
    padding: 0.0,
    scrollable: false,
    layout_cache: None,
    render_cache: RefCell::new(None),
    flex: 0.0,
    grid_col: None,
    grid_row: None,
    col_span: 1,
    row_span: 1,
  };

  let root = Widget::Container {
    id: Some("root".into()),
    style: BoxStyle::default(),
    width: None,
    height: None,
    layout: Layout {
      direction: Direction::Column, // Stack it
      ..Default::default()
    },
    children: vec![child],
    bounds: Default::default(),
    padding: 0.0,
    scrollable: false,
    layout_cache: None,
    render_cache: RefCell::new(None),
    flex: 0.0,
    grid_col: None,
    grid_row: None,
    col_span: 1,
    row_span: 1,
  };

  let result = test_layout(root, 800.0, 600.0);

  if let Widget::Container { children, .. } = result {
    let child_res = &children[0];
    if let Widget::Container { bounds, .. } = child_res {
      assert_eq!(bounds.width, 100.0);
      assert_eq!(bounds.height, 200.0);
    } else {
      panic!("Child is not a container");
    }
  } else {
    panic!("Root is not a container");
  }
}

#[test]
fn test_flex_row_distribution() {
  let child1 = Widget::Container {
    id: Some("c1".into()),
    style: BoxStyle::default(),
    width: None,
    height: Some(50.0),
    flex: 1.0, // Direct field
    layout: Layout::default(),
    children: vec![],
    bounds: Default::default(),
    padding: 0.0,
    scrollable: false,
    layout_cache: None,
    render_cache: RefCell::new(None),
    grid_col: None,
    grid_row: None,
    col_span: 1,
    row_span: 1,
  };

  let child2 = Widget::Container {
    id: Some("c2".into()),
    style: BoxStyle::default(),
    width: None,
    height: Some(50.0),
    flex: 1.0, // Direct field
    layout: Layout::default(),
    children: vec![],
    bounds: Default::default(),
    padding: 0.0,
    scrollable: false,
    layout_cache: None,
    render_cache: RefCell::new(None),
    grid_col: None,
    grid_row: None,
    col_span: 1,
    row_span: 1,
  };

  let root = Widget::Container {
    id: Some("root".into()),
    style: BoxStyle::default(),
    width: None,
    height: None,
    flex: 0.0,
    layout: Layout { direction: Direction::Row, ..Default::default() },
    children: vec![child1, child2],
    bounds: Default::default(),
    padding: 0.0,
    scrollable: false,
    layout_cache: None,
    render_cache: RefCell::new(None),
    grid_col: None,
    grid_row: None,
    col_span: 1,
    row_span: 1,
  };

  // Layout in 200x100 box
  let result = test_layout(root, 200.0, 100.0);

  if let Widget::Container { children, .. } = result {
    assert_eq!(children.len(), 2);

    // Child 1
    let c1 = &children[0];
    let b1 = get_bounds(c1);
    assert_eq!(b1.width, 100.0, "Child 1 should have half width (flex=1)");
    assert_eq!(b1.x, 0.0);

    // Child 2
    let c2 = &children[1];
    let b2 = get_bounds(c2);
    assert_eq!(b2.width, 100.0, "Child 2 should have half width (flex=1)");
    assert_eq!(b2.x, 100.0);
  } else {
    panic!("Root is not a container");
  }
}

fn get_bounds(w: &Widget) -> WidgetBounds {
  match w {
    Widget::Container { bounds, .. } => *bounds,
    _ => panic!("Not a container"),
  }
}

fn make_grid_cell(w: f32, h: f32) -> Widget {
  Widget::Container {
    id: None,
    style: BoxStyle::default(),
    width: Some(w),
    height: Some(h),
    layout: Layout::default(),
    children: vec![],
    bounds: Default::default(),
    padding: 0.0,
    scrollable: false,
    layout_cache: None,
    render_cache: RefCell::new(None),
    flex: 0.0,
    grid_col: None,
    grid_row: None,
    col_span: 1,
    row_span: 1,
  }
}

// Regression: get_fixed_size for Grid must sum row heights, not take max.
// A 2-column grid with 4 cells of height=50 has 2 rows; intrinsic
// height must be 100, not 50.
#[test]
fn test_grid_intrinsic_height_sums_rows() {
  let grid = Widget::Container {
    id: Some("grid".into()),
    style: BoxStyle::default(),
    width: None,
    height: None,
    layout: Layout {
      direction: Direction::Grid { columns: 2 },
      spacing: 0.0,
      ..Default::default()
    },
    children: vec![
      make_grid_cell(100.0, 50.0),
      make_grid_cell(100.0, 50.0),
      make_grid_cell(100.0, 50.0),
      make_grid_cell(100.0, 50.0),
    ],
    bounds: Default::default(),
    padding: 0.0,
    scrollable: false,
    layout_cache: None,
    render_cache: RefCell::new(None),
    flex: 0.0,
    grid_col: None,
    grid_row: None,
    col_span: 1,
    row_span: 1,
  };
  let root = Widget::Container {
    id: Some("root".into()),
    style: BoxStyle::default(),
    width: None,
    height: None,
    layout: Layout {
      direction: Direction::Column,
      align_items: Align::Start,
      ..Default::default()
    },
    children: vec![grid],
    bounds: Default::default(),
    padding: 0.0,
    scrollable: false,
    layout_cache: None,
    render_cache: RefCell::new(None),
    flex: 0.0,
    grid_col: None,
    grid_row: None,
    col_span: 1,
    row_span: 1,
  };

  let result = test_layout(root, 800.0, 600.0);
  if let Widget::Container { children, .. } = result {
    if let Widget::Container { bounds, .. } = &children[0] {
      assert_eq!(
        bounds.height, 100.0,
        "Grid height must sum row heights (2 rows × 50 = 100)"
      );
    } else {
      panic!("grid child is not a container");
    }
  } else {
    panic!("root is not a container");
  }
}

// Regression: Spacer set_size must not overwrite declared size with
// cross-axis value when parent uses Align::Stretch.
#[test]
fn test_spacer_size_preserved_with_stretch_align() {
  let spacer = Widget::Spacer {
    size: 20.0,
    flex: 0.0,
    grid_col: None,
    grid_row: None,
    col_span: 1,
    row_span: 1,
  };
  let root = Widget::Container {
    id: Some("root".into()),
    style: BoxStyle::default(),
    width: None,
    height: None,
    layout: Layout {
      direction: Direction::Column,
      align_items: Align::Stretch,
      ..Default::default()
    },
    children: vec![spacer],
    bounds: Default::default(),
    padding: 0.0,
    scrollable: false,
    layout_cache: None,
    render_cache: RefCell::new(None),
    flex: 0.0,
    grid_col: None,
    grid_row: None,
    col_span: 1,
    row_span: 1,
  };

  let result = test_layout(root, 500.0, 300.0);
  if let Widget::Container { children, .. } = result {
    if let Widget::Spacer { size, .. } = &children[0] {
      assert_eq!(
        *size, 20.0,
        "Spacer declared size must not be corrupted by Stretch cross-axis"
      );
    } else {
      panic!("expected a Spacer widget");
    }
  } else {
    panic!("root is not a container");
  }
}

fn column_of(children: Vec<Widget>) -> Widget {
  let mut c = Widget::container();
  if let Widget::Container { layout, children: ch, .. } = &mut c {
    *layout = Layout {
      direction: Direction::Column,
      align_items: Align::Stretch,
      ..Default::default()
    };
    *ch = children;
  }
  c
}

fn sized(h: f32) -> Widget {
  let mut c = Widget::container();
  if let Widget::Container { height, .. } = &mut c {
    *height = Some(h);
  }
  c
}

#[test]
fn content_changes_relayout_without_mark_dirty() {
  // A nested column whose content grows between two layouts, as when a
  // message is appended. Nothing calls `mark_dirty`.
  let inner = column_of(vec![sized(30.0)]);
  let footer = sized(20.0);
  let mut root = column_of(vec![inner, footer]);
  if let Widget::Container { bounds, .. } = &mut root {
    bounds.width = 400.0;
    bounds.height = 300.0;
  }
  compute_layout(&mut root, 0.0, 0.0, 400.0, 300.0);
  let Widget::Container { children, .. } = &mut root else { panic!() };
  assert_eq!(children[1].bounds().y, 30.0);
  // Grow the nested column by a second block.
  if let Widget::Container { children: inner, .. } = &mut children[0] {
    inner.push(sized(50.0));
  }
  compute_layout(&mut root, 0.0, 0.0, 400.0, 300.0);
  let Widget::Container { children, .. } = &root else { panic!() };
  let Widget::Container { children: inner, .. } = &children[0] else {
    panic!()
  };
  assert_eq!(inner[1].bounds().y, 30.0, "new child is laid out");
  assert_eq!(inner[1].bounds().width, 400.0);
  // A child that changes size moves its siblings.
  let mut root = root;
  if let Widget::Container { children, .. } = &mut root {
    if let Widget::Container { children: inner, .. } = &mut children[0] {
      if let Widget::Container { height, .. } = &mut inner[0] {
        *height = Some(60.0);
      }
    }
  }
  compute_layout(&mut root, 0.0, 0.0, 400.0, 300.0);
  let Widget::Container { children, .. } = &root else { panic!() };
  let Widget::Container { children: inner, .. } = &children[0] else {
    panic!()
  };
  assert_eq!(inner[1].bounds().y, 60.0, "sibling follows the resize");
}
