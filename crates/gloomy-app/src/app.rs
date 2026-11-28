//! Application struct managing the event loop and windows.

use crate::GloomyWindow;
use std::collections::HashMap;
use std::sync::Arc;
use winit::event::{ElementState, Event, MouseButton, WindowEvent};
use winit::event_loop::EventLoop;
use winit::window::{Icon, WindowBuilder, WindowId};

/// Context passed to the draw callback with GPU resources.
pub struct DrawContext<'a> {
  pub device: &'a wgpu::Device,
  pub queue: &'a wgpu::Queue,
}

/// Callback for drawing a window frame.
pub type DrawFn = Box<dyn FnMut(&mut GloomyWindow, &DrawContext)>;

/// Callback for mouse move events.
pub type CursorMoveFn = Box<dyn FnMut(&mut GloomyWindow, f32, f32)>;

/// Callback for mouse clicks.
pub type MouseInputFn =
  Box<dyn FnMut(&mut GloomyWindow, ElementState, MouseButton)>;

/// Callback for keyboard input.
pub type KeyboardInputFn =
  Box<dyn FnMut(&mut GloomyWindow, winit::event::KeyEvent)>;

/// Callback for mouse wheel (scroll).
pub type ScrollFn = Box<
  dyn FnMut(
    &mut GloomyWindow,
    winit::event::MouseScrollDelta,
    winit::event::TouchPhase,
  ),
>;

/// Callback for modifiers changed.
pub type ModifiersChangedFn =
  Box<dyn FnMut(&mut GloomyWindow, winit::event::Modifiers)>;

/// Callback for input method (IME) events: composition and committed
/// text. Convert with `gloomy_core::input::InputEvent::from_winit_ime`.
pub type ImeFn = Box<dyn FnMut(&mut GloomyWindow, winit::event::Ime)>;

/// A gloomy application managing multiple windows.
pub struct GloomyApp {
  draw_fn: Option<DrawFn>,
  cursor_move_fn: Option<CursorMoveFn>,
  mouse_input_fn: Option<MouseInputFn>,
  keyboard_input_fn: Option<KeyboardInputFn>,
  scroll_fn: Option<ScrollFn>,
  modifiers_changed_fn: Option<ModifiersChangedFn>,
  ime_fn: Option<ImeFn>,
  width: u32,
  height: u32,
  title: String,
  icon: Option<WindowIcon>,
  app_id: Option<String>,
}

/// A window icon as RGBA pixels.
#[derive(Debug, Clone)]
struct WindowIcon {
  rgba: Vec<u8>,
  width: u32,
  height: u32,
}

/// Runtime state during event loop.
struct AppState {
  _instance: wgpu::Instance,
  _adapter: wgpu::Adapter,
  device: wgpu::Device,
  queue: wgpu::Queue,
  windows: HashMap<winit::window::WindowId, GloomyWindow>,
}

impl GloomyApp {
  /// Creates a new application.
  pub fn new() -> Self {
    Self {
      draw_fn: None,
      cursor_move_fn: None,
      mouse_input_fn: None,
      keyboard_input_fn: None,
      scroll_fn: None,
      modifiers_changed_fn: None,
      ime_fn: None,
      width: 800,
      height: 600,
      title: "Gloomy".to_string(),
      icon: None,
      app_id: None,
    }
  }

  /// Sets the window icon from RGBA pixels (`width * height * 4` bytes),
  /// shown in the title bar and task bar on Windows and X11. Wayland
  /// compositors take the icon from the desktop file named by
  /// [`with_app_id`](Self::with_app_id) instead.
  pub fn with_window_icon(
    mut self,
    rgba: Vec<u8>,
    width: u32,
    height: u32,
  ) -> Self {
    self.icon = Some(WindowIcon { rgba, width, height });
    self
  }

  /// Sets the application id: the Wayland `app_id` and the X11
  /// `WM_CLASS`, which desktops use to find the app's desktop file and
  /// icon. Ignored on other systems.
  pub fn with_app_id(mut self, id: impl Into<String>) -> Self {
    self.app_id = Some(id.into());
    self
  }

  fn window_builder(&self) -> WindowBuilder {
    let mut builder = WindowBuilder::new()
      .with_title(&self.title)
      .with_inner_size(winit::dpi::LogicalSize::new(self.width, self.height));
    if let Some(icon) = &self.icon {
      match Icon::from_rgba(icon.rgba.clone(), icon.width, icon.height) {
        Ok(icon) => builder = builder.with_window_icon(Some(icon)),
        Err(e) => log::warn!("window icon not used: {e}"),
      }
    }
    #[cfg(all(
      unix,
      not(any(
        target_os = "macos",
        target_os = "ios",
        target_os = "android"
      ))
    ))]
    if let Some(id) = &self.app_id {
      // Sets the Wayland app_id and the X11 WM_CLASS alike.
      use winit::platform::wayland::WindowBuilderExtWayland;
      builder = WindowBuilderExtWayland::with_name(builder, id, id);
    }
    builder
  }

  /// Sets the initial window title.
  pub fn with_title(mut self, title: impl Into<String>) -> Self {
    self.title = title.into();
    self
  }

  /// Sets the initial window size.
  pub fn with_size(mut self, width: u32, height: u32) -> Self {
    self.width = width;
    self.height = height;
    self
  }

  // ... (existing methods)

  /// Sets the keyboard input callback.
  pub fn on_keyboard_input<F>(mut self, f: F) -> Self
  where
    F: FnMut(&mut GloomyWindow, winit::event::KeyEvent) + 'static,
  {
    self.keyboard_input_fn = Some(Box::new(f));
    self
  }

  /// Sets the scroll callback.
  pub fn on_scroll<F>(mut self, f: F) -> Self
  where
    F: FnMut(
        &mut GloomyWindow,
        winit::event::MouseScrollDelta,
        winit::event::TouchPhase,
      ) + 'static,
  {
    self.scroll_fn = Some(Box::new(f));
    self
  }

  // ... (run loop)

  /// Sets the draw callback for windows.
  pub fn on_draw<F>(mut self, f: F) -> Self
  where
    F: FnMut(&mut GloomyWindow, &DrawContext) + 'static,
  {
    self.draw_fn = Some(Box::new(f));
    self
  }

  /// Sets the cursor move callback.
  pub fn on_cursor_move<F>(mut self, f: F) -> Self
  where
    F: FnMut(&mut GloomyWindow, f32, f32) + 'static,
  {
    self.cursor_move_fn = Some(Box::new(f));
    self
  }

  /// Sets the mouse input callback.
  pub fn on_mouse_input<F>(mut self, f: F) -> Self
  where
    F: FnMut(&mut GloomyWindow, ElementState, MouseButton) + 'static,
  {
    self.mouse_input_fn = Some(Box::new(f));
    self
  }

  /// Sets the modifiers changed callback.
  pub fn on_modifiers_changed<F>(mut self, f: F) -> Self
  where
    F: FnMut(&mut GloomyWindow, winit::event::Modifiers) + 'static,
  {
    self.modifiers_changed_fn = Some(Box::new(f));
    self
  }

  /// Sets the input method callback and enables IME input on the
  /// window, so users can compose text (CJK input, dead keys, emoji
  /// pickers). Committed text arrives as `Ime::Commit`.
  pub fn on_ime<F>(mut self, f: F) -> Self
  where
    F: FnMut(&mut GloomyWindow, winit::event::Ime) + 'static,
  {
    self.ime_fn = Some(Box::new(f));
    self
  }

  /// Runs the application event loop.
  pub fn run(mut self) -> anyhow::Result<()> {
    let event_loop = EventLoop::new()?;

    // Create initial window
    let window = Arc::new(self.window_builder().build(&event_loop)?);

    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
      backends: wgpu::Backends::all(),
      ..Default::default()
    });

    let surface = instance.create_surface(window.clone())?;

    let adapter = pollster::block_on(instance.request_adapter(
      &wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::default(),
        compatible_surface: Some(&surface),
        force_fallback_adapter: false,
      },
    ))
    .ok_or_else(|| anyhow::anyhow!("Failed to find GPU adapter"))?;

    let (device, queue) = pollster::block_on(adapter.request_device(
      &wgpu::DeviceDescriptor {
        label: Some("GloomyDevice"),
        required_features: wgpu::Features::empty(),
        required_limits: wgpu::Limits::default(),
      },
      None,
    ))?;

    if self.ime_fn.is_some() {
      window.set_ime_allowed(true);
    }
    let gloomy_window =
      GloomyWindow::new(window, &instance, &adapter, &device)?;

    let mut state = AppState {
      _instance: instance,
      _adapter: adapter,
      device,
      queue,
      windows: HashMap::new(),
    };

    let window_id = gloomy_window.id();
    state.windows.insert(window_id, gloomy_window);

    #[allow(deprecated)]
    event_loop.run(move |event, elwt| match event {
      Event::WindowEvent { window_id, event } => {
        self.handle_window_event(&mut state, window_id, event, elwt);
      }
      Event::AboutToWait => {
        for win in state.windows.values() {
          win.window.request_redraw();
        }
      }
      _ => {}
    })?;

    Ok(())
  }

  fn handle_window_event(
    &mut self,
    state: &mut AppState,
    window_id: WindowId,
    event: WindowEvent,
    elwt: &winit::event_loop::EventLoopWindowTarget<()>,
  ) {
    match event {
      WindowEvent::CloseRequested => {
        state.windows.remove(&window_id);
        if state.windows.is_empty() {
          elwt.exit();
        }
      }

      WindowEvent::Resized(size) => {
        if let Some(win) = state.windows.get_mut(&window_id) {
          win.resize(&state.device, &state.queue, size.width, size.height);
        }
      }

      WindowEvent::CursorMoved { position, .. } => {
        if let Some(win) = state.windows.get_mut(&window_id) {
          if let Some(cb) = self.cursor_move_fn.as_mut() {
            let scale = win.window.scale_factor();
            let logical_x = position.x / scale;
            let logical_y = position.y / scale;
            if false {
              // Reduced noise, enable if needed
              log::info!(
                "Input: Phys({:?}) -> Log({:?})",
                position,
                (logical_x, logical_y)
              );
            }
            cb(win, logical_x as f32, logical_y as f32);
          }
        }
      }

      WindowEvent::MouseInput { state: element_state, button, .. } => {
        if let Some(win) = state.windows.get_mut(&window_id) {
          if let Some(cb) = self.mouse_input_fn.as_mut() {
            cb(win, element_state, button);
          }
        }
      }

      WindowEvent::MouseWheel { delta, phase, .. } => {
        if let Some(win) = state.windows.get_mut(&window_id) {
          if let Some(cb) = self.scroll_fn.as_mut() {
            cb(win, delta, phase);
          }
        }
      }

      WindowEvent::RedrawRequested => {
        if let Some(win) = state.windows.get_mut(&window_id) {
          if let Some(draw_fn) = self.draw_fn.as_mut() {
            let ctx =
              DrawContext { device: &state.device, queue: &state.queue };
            draw_fn(win, &ctx);
          }

          if let Err(e) = win.render(&state.device, &state.queue) {
            log::error!("Render error: {:?}", e);
          }
        }
      }

      WindowEvent::KeyboardInput { event, .. } => {
        if let Some(win) = state.windows.get_mut(&window_id) {
          if let Some(cb) = self.keyboard_input_fn.as_mut() {
            cb(win, event.clone());
          }
        }

        if event.state.is_pressed() {
          log::debug!("Key pressed: {:?}", event.logical_key);
        }
      }

      WindowEvent::Ime(ime) => {
        if let Some(win) = state.windows.get_mut(&window_id) {
          if let Some(cb) = self.ime_fn.as_mut() {
            cb(win, ime);
          }
        }
      }

      WindowEvent::ModifiersChanged(modifiers) => {
        if let Some(win) = state.windows.get_mut(&window_id) {
          if let Some(cb) = self.modifiers_changed_fn.as_mut() {
            cb(win, modifiers);
          }
        }
      }

      _ => {}
    }
  }
}

impl Default for GloomyApp {
  fn default() -> Self {
    Self::new()
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn the_icon_and_title_reach_the_window_attributes() {
    let app = GloomyApp::new()
      .with_title("chook")
      .with_window_icon(vec![255; 4 * 4 * 4], 4, 4)
      .with_app_id("chook-gui");
    let builder = app.window_builder();
    let attrs = builder.window_attributes();
    assert_eq!(attrs.title, "chook");
    assert!(attrs.window_icon.is_some());
  }

  #[test]
  fn an_icon_of_the_wrong_size_is_left_out() {
    let app = GloomyApp::new().with_window_icon(vec![0; 3], 4, 4);
    assert!(app.window_builder().window_attributes().window_icon.is_none());
  }
}
