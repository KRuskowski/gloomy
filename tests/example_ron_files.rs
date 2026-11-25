//! Checks that the RON layouts used by the examples load with the current
//! widget API.
//!
//! Serde ignores unknown fields, so a layout written for an older API can
//! still parse while silently losing its styling. Besides parsing every
//! file, these tests pin a few styles that the examples rely on.

use gloomy_core::{load_ui, Widget};
use std::path::{Path, PathBuf};

/// Returns every `.ron` file in the given example directory.
fn ron_files(dir: &str) -> Vec<PathBuf> {
  let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join(dir);
  let mut files: Vec<PathBuf> = std::fs::read_dir(&dir)
    .unwrap_or_else(|e| panic!("read {}: {}", dir.display(), e))
    .map(|entry| entry.unwrap().path())
    .filter(|path| path.extension().is_some_and(|ext| ext == "ron"))
    .collect();
  files.sort();
  files
}

/// Loads an example layout by path relative to the crate root.
fn load(path: &str) -> Widget {
  load_ui(Path::new(env!("CARGO_MANIFEST_DIR")).join(path))
    .unwrap_or_else(|e| panic!("load {}: {}", path, e))
}

/// Returns the children of a container widget.
fn children(widget: &Widget) -> &[Widget] {
  match widget {
    Widget::Container { children, .. } => children,
    other => panic!("expected a container, got {:?}", other),
  }
}

#[test]
fn all_example_layouts_parse() {
  let files: Vec<PathBuf> = ["examples/ui", "examples/assets"]
    .iter()
    .flat_map(|dir| ron_files(dir))
    .collect();
  assert!(!files.is_empty());
  for path in files {
    if let Err(e) = load_ui(&path) {
      panic!("{} failed to load: {}", path.display(), e);
    }
  }
}

#[test]
fn style_demo_keeps_container_and_button_styles() {
  let root = load("examples/ui/style_demo.ron");
  match &root {
    Widget::Container { style, padding, .. } => {
      assert_eq!(style.background, Some((0.15, 0.15, 0.18, 1.0)));
      assert_eq!(*padding, 40.0);
    }
    other => panic!("unexpected root {:?}", other),
  }
  // The "Mixed Corners" container keeps its gold border and radii.
  match &children(&root)[2] {
    Widget::Container { style, width, .. } => {
      let border = style.border.expect("border");
      assert_eq!(border.color, (1.0, 0.8, 0.0, 1.0));
      assert_eq!(style.corner_radii, [12.0, 4.0, 12.0, 4.0]);
      assert_eq!(*width, Some(400.0));
    }
    other => panic!("unexpected widget {:?}", other),
  }
  // Buttons keep their fill and a visible text color.
  match &children(&children(&root)[4])[0] {
    Widget::Button { style, .. } => {
      assert_eq!(style.idle.background, Some((0.3, 0.3, 0.8, 1.0)));
      assert!(style.text_color.3 > 0.0);
    }
    other => panic!("unexpected widget {:?}", other),
  }
}

#[test]
fn grid_demo_places_buttons_in_grid_cells() {
  let root = load("examples/ui/grid_demo.ron");
  let cells: Vec<(Option<usize>, Option<usize>)> = children(&root)
    .iter()
    .filter_map(|w| match w {
      Widget::Button { grid_col, grid_row, .. } => {
        Some((*grid_col, *grid_row))
      }
      _ => None,
    })
    .collect();
  assert_eq!(cells.first(), Some(&(Some(0), Some(0))));
  assert!(cells.contains(&(Some(3), Some(4))));
}
