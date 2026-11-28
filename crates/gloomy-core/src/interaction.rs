//! Interaction state management for UI.

use crate::widget::Widget;
use chrono::{Datelike, Local};
use glam::Vec2;
use std::time::{Duration, Instant};

/// Blinking of the text caret.
///
/// The caret is solid while the user types and for `interval` after the
/// last key press, then blinks with that period. After `timeout`
/// without input it stays solid, so an idle window with a focused text
/// field stops redrawing. Text fields restart the blink on every edit,
/// caret move and click ([`InteractionState::reset_caret_blink`]); the
/// application asks [`InteractionState::next_caret_change`] when to draw
/// the next frame.
#[derive(Debug, Clone, PartialEq)]
pub struct CaretBlink {
  /// Blink at all. Off, the caret is always drawn.
  pub enabled: bool,
  /// How long the caret stays on (and off) per blink.
  pub interval: Duration,
  /// Stop blinking (caret solid) this long after the last input.
  pub timeout: Duration,
  /// Last restart, and the text field it was for.
  reset: Option<(Instant, String)>,
}

impl Default for CaretBlink {
  fn default() -> Self {
    Self {
      enabled: true,
      interval: Duration::from_millis(500),
      timeout: Duration::from_secs(10),
      reset: None,
    }
  }
}

/// Tracks the state of user interaction (mouse, hover, active).
#[derive(Debug, Default, Clone)]
pub struct InteractionState {
  /// Current mouse position.
  pub mouse_pos: Vec2,
  /// Is the mouse button currently pressed?
  pub is_pressed: bool,
  /// ID Action of the widget currently being hovered.
  pub hovered_action: Option<String>,
  /// ID Action of the widget actively being pressed.
  pub active_action: Option<String>,
  /// Action triggered in the current frame (clicked).
  pub triggered_action: Option<String>,
  /// ID Action of the widget currently focused (e.g. for text input).
  pub focused_id: Option<String>,
  /// ID of the widget clicked this frame (down-press).
  pub clicked_id: Option<String>,
  /// Scroll offsets for scrollable containers (ID -> Offset).
  pub scroll_offsets: std::collections::HashMap<String, Vec2>,
  /// Validation errors for widgets (ID -> List of errors).
  pub validation_errors: std::collections::HashMap<String, Vec<String>>,
  /// Calendar view state for DatePicker widgets (ID -> (Month, Year)).
  pub calendar_view_state: std::collections::HashMap<String, (u32, i32)>,
  /// Last click time (for double-click detection) - milliseconds since epoch.
  pub last_click_time: u64,
  /// Last click target action (for double-click detection).
  pub last_click_target: Option<String>,
  /// Currently editing cell in DataGrid: (grid_id, row, col).
  pub editing_grid_cell: Option<(String, usize, usize)>,
  /// Edit buffer for DataGrid cell editing.
  pub grid_edit_buffer: String,
  /// Set of dirty/modified cells: (grid_id, row, col).
  pub dirty_cells: std::collections::HashSet<(String, usize, usize)>,
  /// Cursor, selection, undo history and scroll of text fields
  /// (`TextArea`, `TextInput`), by widget id.
  pub text_edits:
    std::collections::HashMap<String, crate::text_area::TextEditState>,
  /// Changes and submits of text fields since the last
  /// [`drain_text_events`](Self::drain_text_events).
  pub text_events: Vec<crate::text_area::TextEvent>,
  /// Text selections in read-only rich text (`Markdown` widgets), by
  /// widget id.
  pub text_selections:
    std::collections::HashMap<String, crate::markdown::DocSelection>,
  /// Caret blinking of the focused text field.
  pub caret: CaretBlink,
  /// Text selections spanning the messages of a `VirtualList`, by list
  /// id.
  pub list_selections:
    std::collections::HashMap<String, crate::virtual_list::ListSelection>,
  /// Fades and moves of containers, by container id (see
  /// [`animation`](crate::animation)): the renderer and hit testing
  /// apply them. The application sets them, usually every frame from
  /// an [`Animator`](crate::animation::Animator).
  pub effects: std::collections::HashMap<String, crate::animation::Effect>,
}

impl InteractionState {
  /// Create a new interaction state.
  pub fn new() -> Self {
    Self::default()
  }

  /// The effect on the container with `id`, if one is set.
  pub fn effect(&self, id: &str) -> Option<crate::animation::Effect> {
    self.effects.get(id).copied()
  }

  /// Takes the queued text field events (changes and submits).
  pub fn drain_text_events(&mut self) -> Vec<crate::text_area::TextEvent> {
    std::mem::take(&mut self.text_events)
  }

  /// The editing state of text field `id`, if it has been used.
  pub fn text_edit(
    &self,
    id: &str,
  ) -> Option<&crate::text_area::TextEditState> {
    self.text_edits.get(id)
  }

  /// Restarts the caret blink of the focused field at `now`: the caret
  /// is shown solid for a full interval. Text fields call this on every
  /// edit, caret move and click.
  pub fn reset_caret_blink_at(&mut self, now: Instant) {
    if let Some(id) = self.focused_id.clone() {
      self.caret.reset = Some((now, id));
    }
  }

  /// [`reset_caret_blink_at`](Self::reset_caret_blink_at) the current
  /// time.
  pub fn reset_caret_blink(&mut self) {
    self.reset_caret_blink_at(Instant::now());
  }

  /// When the blink was last restarted, if it belongs to the focused
  /// field.
  fn caret_reset(&self) -> Option<Instant> {
    match (&self.caret.reset, &self.focused_id) {
      (Some((t, id)), Some(f)) if self.caret.enabled && id == f => Some(*t),
      _ => None,
    }
  }

  /// Whether the caret of the focused text field is drawn at `now`.
  pub fn caret_visible_at(&self, now: Instant) -> bool {
    let Some(reset) = self.caret_reset() else { return true };
    let elapsed = now.saturating_duration_since(reset);
    let interval = self.caret.interval.max(Duration::from_millis(1));
    if elapsed >= self.caret.timeout {
      return true;
    }
    (elapsed.as_nanos() / interval.as_nanos()).is_multiple_of(2)
  }

  /// When the caret next turns on or off, so the application can draw a
  /// frame exactly then (`GloomyWindow::redraw_at`). `None` when it is
  /// not blinking: no focused field, blinking off, or idle for longer
  /// than the timeout.
  pub fn next_caret_change(&self, now: Instant) -> Option<Instant> {
    let reset = self.caret_reset()?;
    let elapsed = now.saturating_duration_since(reset);
    if elapsed >= self.caret.timeout {
      return None;
    }
    let interval = self.caret.interval.max(Duration::from_millis(1));
    let k = (elapsed.as_nanos() / interval.as_nanos()) as u32 + 1;
    let next = reset + interval * k;
    // One last frame at the timeout turns the caret back on for good.
    Some(next.min(reset + self.caret.timeout))
  }

  /// Update state with new mouse position.
  pub fn update_mouse(&mut self, pos: Vec2) {
    self.mouse_pos = pos;
  }

  /// Update state with mouse press/release.
  pub fn set_pressed(&mut self, pressed: bool) {
    self.is_pressed = pressed;
    if !pressed {
      // release
      self.active_action = None;
    }
  }

  /// Update state with clicked ID.
  pub fn set_clicked(&mut self, id: Option<String>) {
    self.clicked_id = id;
  }

  /// Update state with active ID (dragging).
  pub fn set_active(&mut self, id: Option<String>) {
    self.active_action = id;
  }

  /// Check if a specific action is currently hovered.
  pub fn is_hovered(&self, action: &str) -> bool {
    self.hovered_action.as_deref() == Some(action)
  }

  /// Check if a specific action is currently active (pressed).
  pub fn is_active(&self, action: &str) -> bool {
    self.active_action.as_deref() == Some(action)
  }

  /// Cycles focus to the next element in the list.
  pub fn focus_next(&mut self, focusable_ids: &[String]) {
    if focusable_ids.is_empty() {
      self.focused_id = None;
      return;
    }

    if let Some(current) = &self.focused_id {
      if let Some(idx) = focusable_ids.iter().position(|id| id == current) {
        let next_idx = (idx + 1) % focusable_ids.len();
        self.focused_id = Some(focusable_ids[next_idx].clone());
      } else {
        self.focused_id = Some(focusable_ids[0].clone());
      }
    } else {
      self.focused_id = Some(focusable_ids[0].clone());
    }
  }

  /// Cycles focus to the previous element in the list.
  pub fn focus_prev(&mut self, focusable_ids: &[String]) {
    if focusable_ids.is_empty() {
      self.focused_id = None;
      return;
    }

    if let Some(current) = &self.focused_id {
      if let Some(idx) = focusable_ids.iter().position(|id| id == current) {
        let prev_idx =
          if idx == 0 { focusable_ids.len() - 1 } else { idx - 1 };
        self.focused_id = Some(focusable_ids[prev_idx].clone());
      } else {
        self.focused_id = Some(focusable_ids.last().unwrap().clone());
      }
    } else {
      self.focused_id = Some(focusable_ids.last().unwrap().clone());
    }
  }

  /// Update state based on hit test result.
  pub fn handle_hit(&mut self, action_id: Option<String>) {
    if let Some(act) = action_id {
      self.hovered_action = Some(act);
      if self.is_pressed {
        self.active_action = self.hovered_action.clone();
        self.focused_id = self.hovered_action.clone();
      }
    } else {
      self.hovered_action = None;
      if self.is_pressed {
        self.focused_id = None;
      }
    }
  }

  /// Handle scroll event for a specific widget ID.
  pub fn handle_scroll(&mut self, id: &str, delta: Vec2) {
    let entry =
      self.scroll_offsets.entry(id.to_string()).or_insert(Vec2::ZERO);
    entry.x -= delta.x;
    entry.y -= delta.y;
  }

  /// Handle DatePicker navigation (prev/next month).
  /// Returns true if an action was handled.
  pub fn handle_datepicker_action(&mut self, action: &str) -> bool {
    let mut id_val = None;
    let mut is_next = false;

    if let Some(id) = action.strip_suffix(":prev") {
      id_val = Some(id.to_string());
    } else if let Some(id) = action.strip_suffix(":next") {
      id_val = Some(id.to_string());
      is_next = true;
    }

    if let Some(id) = id_val {
      let entry = self.calendar_view_state.entry(id).or_insert_with(|| {
        let now = Local::now().naive_local().date();
        (now.month(), now.year())
      });

      let (mut m, mut y) = *entry;
      if is_next {
        if m == 12 {
          m = 1;
          y += 1;
        } else {
          m += 1;
        }
      } else {
        if m == 1 {
          m = 12;
          y -= 1;
        } else {
          m -= 1;
        }
      }
      *entry = (m, y);
      return true;
    }
    false
  }

  /// Checks if current click is a double-click on the same target.
  /// Returns true if double-click detected (within 400ms).
  pub fn check_double_click(&mut self, target: &str, now_ms: u64) -> bool {
    let threshold_ms = 400;
    let is_double = self.last_click_target.as_deref() == Some(target)
      && now_ms.saturating_sub(self.last_click_time) < threshold_ms;

    self.last_click_time = now_ms;
    self.last_click_target = Some(target.to_string());
    is_double
  }

  /// Starts editing a DataGrid cell.
  pub fn start_grid_edit(
    &mut self,
    grid_id: &str,
    row: usize,
    col: usize,
    initial_value: &str,
  ) {
    self.editing_grid_cell = Some((grid_id.to_string(), row, col));
    self.grid_edit_buffer = initial_value.to_string();
  }

  /// Commits the current grid cell edit.
  /// Returns the (grid_id, row, col, new_value) if there was an edit in progress.
  pub fn commit_grid_edit(
    &mut self,
  ) -> Option<(String, usize, usize, String)> {
    if let Some((grid_id, row, col)) = self.editing_grid_cell.take() {
      let value = std::mem::take(&mut self.grid_edit_buffer);
      Some((grid_id, row, col, value))
    } else {
      None
    }
  }

  /// Cancels the current grid cell edit without committing.
  pub fn cancel_grid_edit(&mut self) {
    self.editing_grid_cell = None;
    self.grid_edit_buffer.clear();
  }

  /// Checks if currently editing a specific grid cell.
  pub fn is_editing_cell(
    &self,
    grid_id: &str,
    row: usize,
    col: usize,
  ) -> bool {
    self
      .editing_grid_cell
      .as_ref()
      .map(|(g, r, c)| g == grid_id && *r == row && *c == col)
      .unwrap_or(false)
  }

  /// Marks a cell as dirty.
  pub fn mark_dirty(&mut self, grid_id: &str, row: usize, col: usize) {
    self.dirty_cells.insert((grid_id.to_string(), row, col));
  }

  /// Clears dirty state for a cell (or all if None).
  pub fn clear_dirty(&mut self, target: Option<(&str, usize, usize)>) {
    if let Some((grid_id, row, col)) = target {
      self.dirty_cells.remove(&(grid_id.to_string(), row, col));
    } else {
      self.dirty_cells.clear();
    }
  }

  /// Checks if a cell is dirty.
  pub fn is_dirty(&self, grid_id: &str, row: usize, col: usize) -> bool {
    self.dirty_cells.contains(&(grid_id.to_string(), row, col))
  }
}

/// Hit test result.
pub struct HitTestResult<'a> {
  pub widget: &'a Widget,
  pub action: String,
}

#[cfg(test)]
mod tests {
  use super::*;

  fn focused() -> InteractionState {
    let mut s = InteractionState::new();
    s.focused_id = Some("input".into());
    s
  }

  #[test]
  fn caret_is_solid_while_typing_then_blinks_then_stops() {
    let mut s = focused();
    let t0 = Instant::now();
    s.reset_caret_blink_at(t0);
    let ms = |m: u64| t0 + Duration::from_millis(m);
    // Solid for the first interval after the last key press.
    assert!(s.caret_visible_at(ms(0)));
    assert!(s.caret_visible_at(ms(499)));
    // Then it blinks.
    assert!(!s.caret_visible_at(ms(500)));
    assert!(!s.caret_visible_at(ms(999)));
    assert!(s.caret_visible_at(ms(1000)));
    assert!(!s.caret_visible_at(ms(1500)));
    // Typing again restarts the solid phase.
    s.reset_caret_blink_at(ms(1600));
    assert!(s.caret_visible_at(ms(1700)));
    assert!(s.caret_visible_at(ms(2099)));
    assert!(!s.caret_visible_at(ms(2100)));
    // After the timeout it stays on.
    assert!(s.caret_visible_at(ms(1600 + 10_000)));
    assert!(s.caret_visible_at(ms(1600 + 60_000)));
  }

  #[test]
  fn next_caret_change_follows_the_blink_and_ends() {
    let mut s = focused();
    let t0 = Instant::now();
    let ms = |m: u64| t0 + Duration::from_millis(m);
    assert_eq!(s.next_caret_change(t0), None, "no blink before input");
    s.reset_caret_blink_at(t0);
    assert_eq!(s.next_caret_change(ms(0)), Some(ms(500)));
    assert_eq!(s.next_caret_change(ms(500)), Some(ms(1000)));
    assert_eq!(s.next_caret_change(ms(1234)), Some(ms(1500)));
    assert_eq!(s.next_caret_change(ms(9_900)), Some(ms(10_000)));
    assert_eq!(s.next_caret_change(ms(10_000)), None);
    // Counting the frames a whole idle minute needs: about two per
    // second for ten seconds, then none.
    let mut now = t0;
    let mut frames = 0;
    while let Some(next) = s.next_caret_change(now) {
      now = next;
      frames += 1;
      assert!(frames < 100);
    }
    assert_eq!(frames, 20);
  }

  #[test]
  fn blink_belongs_to_the_focused_field() {
    let mut s = focused();
    let t0 = Instant::now();
    s.reset_caret_blink_at(t0);
    s.focused_id = Some("other".into());
    assert_eq!(s.next_caret_change(t0), None);
    assert!(s.caret_visible_at(t0 + Duration::from_millis(700)));
    s.focused_id = Some("input".into());
    s.caret.enabled = false;
    assert_eq!(s.next_caret_change(t0), None);
    assert!(s.caret_visible_at(t0 + Duration::from_millis(700)));
  }
}
