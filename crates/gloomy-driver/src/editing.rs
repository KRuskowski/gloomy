//! Driver methods for text fields, pointer input and scrolling.
//!
//! These go through the same entry points a windowed application uses
//! (`handle_input_event`, `handle_pointer_event`, `scroll_at`), so a test
//! that types, selects or scrolls here exercises the real code paths.

use crate::GloomyDriver;
use gloomy_core::input::{InputEvent, Key, Modifiers};
use gloomy_core::text_area::{
  absolute_bounds, handle_input_event, handle_pointer_event, scroll_at,
  PointerEvent, TextEvent,
};
use gloomy_core::widget::WidgetBounds;
use gloomy_core::Vec2;

impl GloomyDriver {
  /// Gives keyboard focus to the widget with `id`.
  pub fn focus(&mut self, id: &str) {
    self.interaction.focused_id = Some(id.to_string());
  }

  /// Sends one input event to the focused widget and re-lays out.
  /// Returns whether a widget used it.
  pub fn send_input(&mut self, event: InputEvent) -> bool {
    let used = handle_input_event(
      &mut self.root,
      &mut self.interaction,
      &event,
      &mut self.clipboard,
    );
    self.relayout();
    used
  }

  /// Focuses text field `id` and types `text` key by key. A `\n` is
  /// inserted as a newline (as pasted text would be), whatever the
  /// field's submit key is.
  pub fn type_text(&mut self, id: &str, text: &str) {
    self.focus(id);
    for c in text.chars() {
      let ev = if c == '\n' {
        InputEvent::Text("\n".into())
      } else {
        InputEvent::typed(c)
      };
      self.send_input(ev);
    }
  }

  /// Presses `key` with `mods` on the focused widget.
  pub fn press(&mut self, key: Key, mods: Modifiers) -> bool {
    self.send_input(InputEvent::key(key, mods))
  }

  /// Presses a chord written as text, such as `"ctrl+a"` or
  /// `"shift+enter"`. Panics on an unparsable chord.
  pub fn press_chord(&mut self, chord: &str) -> bool {
    let c = gloomy_core::input::Chord::parse(chord)
      .unwrap_or_else(|| panic!("bad chord {chord}"));
    self.press(c.key, c.mods)
  }

  /// Takes the text field events queued since the last call.
  pub fn text_events(&mut self) -> Vec<TextEvent> {
    self.interaction.drain_text_events()
  }

  /// The texts submitted since the last call to `text_events` or this.
  pub fn submitted(&mut self) -> Vec<String> {
    self
      .text_events()
      .into_iter()
      .filter_map(|e| match e {
        TextEvent::Submitted { text, .. } => Some(text),
        _ => None,
      })
      .collect()
  }

  /// The selected text of field `id`, if any.
  pub fn selection(&self, id: &str) -> Option<String> {
    self
      .interaction
      .text_edit(id)
      .and_then(|s| s.editor.selected_text().map(str::to_string))
  }

  /// The cursor offset (bytes) of field `id`.
  pub fn cursor(&self, id: &str) -> Option<usize> {
    self.interaction.text_edit(id).map(|s| s.editor.cursor())
  }

  /// Window-space bounds of the widget `id`, including container
  /// offsets and scrolling.
  pub fn absolute_bounds(&self, id: &str) -> Option<WidgetBounds> {
    absolute_bounds(&self.root, &self.interaction, id)
  }

  /// Presses the primary button at `pos`. The simulated clock advances
  /// one second first, so separate calls are separate clicks.
  pub fn mouse_down(&mut self, pos: Vec2, mods: Modifiers) -> bool {
    self.clock_ms += 1000;
    self.pointer(PointerEvent::Down { pos, mods, time_ms: self.clock_ms })
  }

  /// Moves the pointer (dragging if a button is down).
  pub fn mouse_move(&mut self, pos: Vec2) -> bool {
    self.interaction.update_mouse(pos);
    self.pointer(PointerEvent::Move { pos })
  }

  /// Releases the primary button.
  pub fn mouse_up(&mut self, pos: Vec2) -> bool {
    self.pointer(PointerEvent::Up { pos })
  }

  /// Clicks at `pos`.
  pub fn click_at(&mut self, pos: Vec2) -> bool {
    let used = self.mouse_down(pos, Modifiers::NONE);
    self.mouse_up(pos);
    used
  }

  /// Clicks `count` times at `pos` in quick succession (2 for a
  /// double-click, 3 for a triple-click).
  pub fn multi_click_at(&mut self, pos: Vec2, count: u8) -> bool {
    self.clock_ms += 1000;
    let mut used = false;
    for _ in 0..count {
      self.clock_ms += 100;
      used |= self.pointer(PointerEvent::Down {
        pos,
        mods: Modifiers::NONE,
        time_ms: self.clock_ms,
      });
      self.pointer(PointerEvent::Up { pos });
    }
    used
  }

  /// Drags with the primary button from `from` to `to`.
  pub fn drag(&mut self, from: Vec2, to: Vec2) {
    self.mouse_down(from, Modifiers::NONE);
    self.mouse_move((from + to) * 0.5);
    self.mouse_move(to);
    self.mouse_up(to);
  }

  /// Scrolls whatever is under `pos` by `dy` pixels (positive moves
  /// towards the end of the content).
  pub fn scroll_at(&mut self, pos: Vec2, dy: f32) -> bool {
    let used = scroll_at(
      &mut self.root,
      &mut self.interaction,
      pos,
      Vec2::new(0.0, dy),
    );
    self.relayout();
    used
  }

  /// The scroll and height-cache state of `VirtualList` `id`.
  pub fn list_state(
    &self,
    id: &str,
  ) -> Option<&gloomy_core::virtual_list::VirtualListState> {
    match self.find(id)? {
      gloomy_core::Widget::VirtualList { state, .. } => Some(state),
      _ => None,
    }
  }

  /// Clicks the "jump to latest" pill of list `id` through hit testing
  /// and `handle_interactions`, as a windowed app would. Returns
  /// whether the pill was there to click.
  pub fn click_jump_to_latest(&mut self, id: &str) -> bool {
    let Some(b) = self.absolute_bounds(id) else { return false };
    let label = match self.find(id) {
      Some(gloomy_core::Widget::VirtualList { style, .. }) => {
        style.jump_label.clone()
      }
      _ => return false,
    };
    let (p, s) = gloomy_core::virtual_list::jump_pill_rect(&b, &label);
    let pos = Vec2::new(b.x + p.x + s.x * 0.5, b.y + p.y + s.y * 0.5);
    let hit = gloomy_core::hit_test(&self.root, pos, Some(&self.interaction))
      .map(|h| h.action);
    let expected = gloomy_core::virtual_list::jump_action(id);
    if hit.as_deref() != Some(expected.as_str()) {
      return false;
    }
    self.interaction.set_clicked(hit);
    gloomy_core::ui::handle_interactions(
      &mut self.root,
      &self.interaction,
      Vec2::ZERO,
    );
    self.interaction.set_clicked(None);
    self.relayout();
    true
  }

  /// Advances eased scrolling by `dt` seconds (see
  /// `gloomy_core::virtual_list::tick`) and re-lays out.
  pub fn tick(&mut self, dt: f32) -> bool {
    let moving = gloomy_core::tick(&mut self.root, dt);
    self.relayout();
    moving
  }

  /// Renders the tree with an overlay layer (see
  /// `gloomy_core::overlay`) drawn on top. Requires `init_renderer`.
  pub fn render_with_overlay(
    &mut self,
    overlay: &mut gloomy_core::Widget,
  ) -> anyhow::Result<image::RgbaImage> {
    let r = self.headless.as_mut().ok_or_else(|| {
      anyhow::anyhow!("Call init_renderer() or with_rendering() first")
    })?;
    r.render_with_overlay(
      &mut self.root,
      Some(overlay),
      Some(&self.interaction),
      None,
    )
  }

  fn pointer(&mut self, ev: PointerEvent) -> bool {
    let used = handle_pointer_event(&self.root, &mut self.interaction, ev);
    self.relayout();
    used
  }
}

#[cfg(test)]
mod tests {
  use super::*;
  use gloomy_core::layout::{Direction, Layout};
  use gloomy_core::text_area::SubmitMode;
  use gloomy_core::Widget;

  fn chat_ui(submit: SubmitMode) -> Widget {
    let mut area = Widget::text_area("input");
    if let Widget::TextArea { submit: s, placeholder, max_lines, .. } =
      &mut area
    {
      *s = submit;
      *placeholder = "Message".into();
      *max_lines = 4;
    }
    let mut root = Widget::container();
    if let Widget::Container { children, layout, padding, .. } = &mut root {
      *layout = Layout { direction: Direction::Column, ..Layout::default() };
      *padding = 20.0;
      children.push(Widget::label("Chat"));
      children.push(area);
    }
    root
  }

  fn driver(submit: SubmitMode) -> GloomyDriver {
    GloomyDriver::new(chat_ui(submit), 500.0, 400.0)
  }

  #[test]
  fn typing_updates_value_and_queues_changes() {
    let mut d = driver(SubmitMode::Enter);
    d.type_text("input", "hello");
    assert_eq!(d.get_text("input").as_deref(), Some("hello"));
    let events = d.text_events();
    assert_eq!(events.len(), 5);
    assert_eq!(
      events.last(),
      Some(&TextEvent::Changed { id: "input".into(), text: "hello".into() })
    );
  }

  #[test]
  fn enter_submits_and_clears_shift_enter_adds_line() {
    let mut d = driver(SubmitMode::Enter);
    d.type_text("input", "line one");
    d.press(Key::Enter, Modifiers::SHIFT);
    d.type_text("input", "two");
    assert_eq!(d.get_text("input").as_deref(), Some("line one\ntwo"));
    d.text_events();
    d.press(Key::Enter, Modifiers::NONE);
    assert_eq!(d.submitted(), vec!["line one\ntwo".to_string()]);
    assert_eq!(d.get_text("input").as_deref(), Some(""));
  }

  #[test]
  fn ctrl_enter_mode() {
    let mut d = driver(SubmitMode::CtrlEnter);
    d.type_text("input", "a");
    d.press(Key::Enter, Modifiers::NONE);
    assert_eq!(d.get_text("input").as_deref(), Some("a\n"));
    d.text_events();
    d.press_chord("cmd+enter");
    assert_eq!(d.submitted(), vec!["a\n".to_string()]);
  }

  #[test]
  fn text_area_grows_then_caps() {
    let mut d = driver(SubmitMode::Never);
    let h1 = d.find_bounds("input").unwrap().height;
    d.type_text("input", "1\n2\n3");
    let h3 = d.find_bounds("input").unwrap().height;
    let line = (h3 - h1) / 2.0;
    assert!(line > 14.0, "{h1} -> {h3}");
    d.type_text("input", "\n4\n5\n6\n7");
    let h7 = d.find_bounds("input").unwrap().height;
    assert!((h7 - (h1 + 3.0 * line)).abs() < 0.5, "capped at 4 lines");
    // The caret stays visible: the area scrolled.
    assert!(d.interaction.text_edit("input").unwrap().scroll_y > 0.0);
  }

  #[test]
  fn clipboard_round_trip_through_keys() {
    let mut d = driver(SubmitMode::Enter);
    d.type_text("input", "copy this");
    d.press_chord("ctrl+a");
    assert_eq!(d.selection("input").as_deref(), Some("copy this"));
    d.press_chord("ctrl+x");
    assert_eq!(d.get_text("input").as_deref(), Some(""));
    assert_eq!(d.clipboard.text.as_deref(), Some("copy this"));
    d.press_chord("ctrl+v");
    d.press_chord("ctrl+v");
    assert_eq!(d.get_text("input").as_deref(), Some("copy thiscopy this"));
    d.press_chord("ctrl+z");
    assert_eq!(d.get_text("input").as_deref(), Some("copy this"));
  }

  #[test]
  fn click_places_caret_and_double_click_selects_word() {
    let mut d = driver(SubmitMode::Enter);
    d.type_text("input", "alpha beta gamma");
    let b = d.absolute_bounds("input").unwrap();
    // Click at the far left of the text: caret to the start.
    d.click_at(Vec2::new(b.x + 11.0, b.y + b.height * 0.5));
    assert_eq!(d.cursor("input"), Some(0));
    // Double-click in the middle of the text area selects a word.
    let x = b.x
      + 10.0
      + gloomy_core::fonts::measure(
        gloomy_core::fonts::FontFace::Sans,
        14.0,
        "alpha be",
      );
    d.multi_click_at(Vec2::new(x, b.y + b.height * 0.5), 2);
    assert_eq!(d.selection("input").as_deref(), Some("beta"));
    d.multi_click_at(Vec2::new(x, b.y + b.height * 0.5), 3);
    assert_eq!(d.selection("input").as_deref(), Some("alpha beta gamma"));
  }

  #[test]
  fn drag_selects_text() {
    let mut d = driver(SubmitMode::Enter);
    d.type_text("input", "drag across words");
    let b = d.absolute_bounds("input").unwrap();
    let y = b.y + b.height * 0.5;
    let x_end = b.x
      + 10.0
      + gloomy_core::fonts::measure(
        gloomy_core::fonts::FontFace::Sans,
        14.0,
        "drag across",
      );
    d.drag(Vec2::new(b.x + 10.5, y), Vec2::new(x_end, y));
    assert_eq!(d.selection("input").as_deref(), Some("drag across"));
  }

  #[test]
  fn clicking_a_field_focuses_it_and_outside_does_not() {
    let mut d = driver(SubmitMode::Enter);
    assert!(!d.click_at(Vec2::new(490.0, 390.0)));
    assert_eq!(d.interaction.focused_id, None);
    let b = d.absolute_bounds("input").unwrap();
    assert!(d.click_at(Vec2::new(b.x + 20.0, b.y + 10.0)));
    assert_eq!(d.interaction.focused_id.as_deref(), Some("input"));
  }

  #[test]
  fn read_only_allows_select_and_copy_only() {
    let mut ui = chat_ui(SubmitMode::Never);
    if let Widget::Container { children, .. } = &mut ui {
      if let Widget::TextArea { read_only, value, .. } = &mut children[1] {
        *read_only = true;
        *value = "fixed".into();
      }
    }
    let mut d = GloomyDriver::new(ui, 500.0, 400.0);
    d.type_text("input", "xyz");
    assert_eq!(d.get_text("input").as_deref(), Some("fixed"));
    d.press_chord("ctrl+a");
    d.press_chord("ctrl+c");
    assert_eq!(d.clipboard.text.as_deref(), Some("fixed"));
  }

  #[test]
  fn external_value_change_resyncs_editor() {
    let mut d = driver(SubmitMode::Enter);
    d.type_text("input", "old");
    d.set_text("input", "brand new").unwrap();
    d.type_text("input", "!");
    assert_eq!(d.get_text("input").as_deref(), Some("brand new!"));
  }

  #[test]
  fn text_input_gets_cursor_editing_and_submit() {
    let mut root = Widget::container();
    if let Widget::Container { children, .. } = &mut root {
      children.push(Widget::TextInput {
        value: String::new(),
        placeholder: String::new(),
        id: "name".into(),
        font_size: 0.0,
        text_align: Default::default(),
        bounds: WidgetBounds::default(),
        validation: None,
        style: Default::default(),
        width: 200.0,
        height: 32.0,
        flex: 0.0,
        grid_col: None,
        grid_row: None,
        col_span: 1,
        row_span: 1,
      });
    }
    let mut d = GloomyDriver::new(root, 400.0, 100.0);
    d.type_text("name", "helo");
    d.press(Key::Left, Modifiers::NONE);
    d.type_text("name", "l");
    assert_eq!(d.get_text("name").as_deref(), Some("hello"));
    d.press(Key::Enter, Modifiers::NONE);
    assert_eq!(d.submitted(), vec!["hello".to_string()]);
    // Single-line fields do not clear on submit.
    assert_eq!(d.get_text("name").as_deref(), Some("hello"));
  }
}
