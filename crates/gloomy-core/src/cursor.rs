//! The mouse cursor shape for what is under the pointer.
//!
//! [`cursor_icon_at`] answers "which cursor should the window show here":
//! an I-beam over text fields and selectable text, a pointing hand over
//! links, buttons and tabs, and the default arrow elsewhere (scrollbars
//! included). Call it on
//! every mouse move and hand the result to the window
//! (`GloomyWindow::set_cursor_icon`, which ignores repeats).

use crate::interaction::InteractionState;
use crate::overlay::{CARD_ACTION, SCRIM_ACTION};
use crate::ui::hit_test;
use crate::widget::Widget;
use glam::Vec2;

pub use winit::window::CursorIcon;

/// Whether a text selection is being dragged in any widget.
fn dragging_selection(interaction: &InteractionState) -> bool {
  interaction.text_edits.values().any(|s| s.dragging)
    || interaction.text_selections.values().any(|s| s.dragging)
    || interaction.list_selections.values().any(|s| s.dragging)
}

fn icon_for(widget: &Widget, action: &str) -> CursorIcon {
  if action == SCRIM_ACTION
    || action == CARD_ACTION
    || crate::scrollbar::parse_action(action).is_some()
  {
    return CursorIcon::Default;
  }
  match widget {
    Widget::TextInput { .. }
    | Widget::TextArea { .. }
    | Widget::Autocomplete { .. } => CursorIcon::Text,
    _ => CursorIcon::Pointer,
  }
}

/// The cursor for the point `pos` (logical window coordinates).
///
/// `overlay` is the overlay layer (dialogs, toasts, menus), if one is
/// shown; it is checked first, as for hit testing. While a text
/// selection is being dragged the I-beam stays, wherever the pointer
/// goes; while a scrollbar is held, the arrow does.
pub fn cursor_icon_at(
  root: &Widget,
  overlay: Option<&Widget>,
  interaction: &InteractionState,
  pos: Vec2,
) -> CursorIcon {
  if crate::scrollbar::is_dragging(interaction) {
    return CursorIcon::Default;
  }
  if dragging_selection(interaction) {
    return CursorIcon::Text;
  }
  if let Some(layer) = overlay {
    if let Some(hit) = hit_test(layer, pos, Some(interaction)) {
      return icon_for(hit.widget, &hit.action);
    }
  }
  if let Some(hit) = hit_test(root, pos, Some(interaction)) {
    return icon_for(hit.widget, &hit.action);
  }
  if crate::text_area::selectable_text_at(root, interaction, pos) {
    return CursorIcon::Text;
  }
  CursorIcon::Default
}
