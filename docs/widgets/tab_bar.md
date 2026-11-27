# TabBar

`Widget::TabBar` is a row of tabs for switching between sessions, documents or agents. Each tab has a title (shortened with an ellipsis when space is short), an optional status dot, an optional badge and an optional close button. Unlike `Tab`, it holds no content: the application shows whatever belongs to the selected tab.

![TabBar with toasts](../../tests/snapshots/tab_bar_toasts.png)

## Usage

```rust
use gloomy_core::{TabBarItem, TabBarStyle, TabStatus, Theme, Widget};

let mut bar = Widget::tab_bar("agents", vec![
  TabBarItem::new("planner").with_status(TabStatus::Running),
  TabBarItem::new("reviewer").with_badge("3").with_status(TabStatus::Attention),
  TabBarItem::new("shell").closable(false),
]);
if let Widget::TabBar { style, .. } = &mut bar {
  *style = TabBarStyle::from_theme(&Theme::psychotropic());
}
```

In RON: `TabBar(id: "agents", tabs: [(title: "planner", status: Running), (title: "shell", closable: false)])`.

Status dots: `Running` (a ring, in the theme's info color), `Attention` (warning), `Error` (error), `Done` (success), `None`.

Tabs take their natural width up to `max_tab_width` and shrink evenly down to `min_tab_width` when the bar is too narrow; past that they overflow and are clipped. The bar is 38 px high unless `height` is set.

## Interaction

`hit_test` reports `"{id}:select:{i}"` for a tab and `"{id}:close:{i}"` for its close button; `tab_bar::parse_action` turns them into `(id, TabBarAction::Select(i) | Close(i))`. `handle_interactions` applies selects itself. Closing is up to the application: remove the tab from `tabs` (perhaps after a confirmation dialog, see [overlays](../overlays.md)). The close button shows on the selected and the hovered tab.

Keyboard switching is an application shortcut, for example with `Shortcuts` binding `ctrl+tab` and `ctrl+shift+tab` (see [input](../input.md)).

`GloomyDriver::select_tab` and `get_selected` work on tab bars.
