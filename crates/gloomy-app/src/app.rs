//! Application struct managing the event loop and windows.

use crate::schedule::Waker;
use crate::GloomyWindow;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Instant;
use winit::event::{ElementState, Event, MouseButton, WindowEvent};
use winit::event_loop::{ControlFlow, EventLoop, EventLoopBuilder};
use winit::window::{Icon, WindowBuilder, WindowId};

/// Events sent to the event loop from other threads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppEvent {
  /// A [`Waker`] was woken: redraw every window.
  Wake,
}

/// Context passed to the draw callback with GPU resources.
pub struct DrawContext<'a> {
  pub device: &'a wgpu::Device,
  pub queue: &'a wgpu::Queue,
  /// When this frame started.
  pub now: Instant,
  /// Seconds since this window's previous frame (0 for the first one).
  /// Frames are only drawn when something changed, so this can be
  /// long; clamp it before feeding animations.
  pub dt: f32,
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

/// Files dragged over or dropped onto a window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FileDrop {
  /// A file is dragged over the window (one event per file).
  Hovered(std::path::PathBuf),
  /// The drag left the window, or was cancelled.
  Cancelled,
  /// A file was dropped (one event per file).
  Dropped(std::path::PathBuf),
}

impl FileDrop {
  /// The drag-and-drop part of a window event, if it is one.
  pub fn of(event: &WindowEvent) -> Option<FileDrop> {
    match event {
      WindowEvent::HoveredFile(p) => Some(FileDrop::Hovered(p.clone())),
      WindowEvent::HoveredFileCancelled => Some(FileDrop::Cancelled),
      WindowEvent::DroppedFile(p) => Some(FileDrop::Dropped(p.clone())),
      _ => None,
    }
  }
}

/// Callback for files dragged onto a window. Windows and X11 report
/// them; winit 0.29 has no drag and drop on Wayland.
pub type FileDropFn = Box<dyn FnMut(&mut GloomyWindow, FileDrop)>;

/// Callback run on the event loop thread, once per window, after a
/// [`Waker`] woke the loop.
pub type WakeFn = Box<dyn FnMut(&mut GloomyWindow)>;

/// A gloomy application managing multiple windows.
pub struct GloomyApp {
  draw_fn: Option<DrawFn>,
  cursor_move_fn: Option<CursorMoveFn>,
  mouse_input_fn: Option<MouseInputFn>,
  keyboard_input_fn: Option<KeyboardInputFn>,
  scroll_fn: Option<ScrollFn>,
  modifiers_changed_fn: Option<ModifiersChangedFn>,
  ime_fn: Option<ImeFn>,
  file_drop_fn: Option<FileDropFn>,
  wake_fn: Option<WakeFn>,
  width: u32,
  height: u32,
  title: String,
  icon: Option<WindowIcon>,
  app_id: Option<String>,
  event_loop: Option<EventLoop<AppEvent>>,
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
  last_frame: HashMap<winit::window::WindowId, Instant>,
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
      file_drop_fn: None,
      wake_fn: None,
      width: 800,
      height: 600,
      title: "Gloomy".to_string(),
      icon: None,
      app_id: None,
      event_loop: None,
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

  /// Returns a [`Waker`] that wakes this application's event loop from
  /// any thread and redraws its windows, for example when a message
  /// arrives over a socket:
  ///
  /// ```no_run
  /// # fn main() -> anyhow::Result<()> {
  /// let mut app = gloomy_app::GloomyApp::new();
  /// let waker = app.waker()?;
  /// std::thread::spawn(move || {
  ///   // ... receive a message, store it where the draw callback
  ///   // finds it ...
  ///   waker.wake();
  /// });
  /// app.on_draw(|_win, _ctx| { /* show new messages */ }).run()
  /// # }
  /// ```
  ///
  /// Windows only redraw when something happens (input, a wakeup, a
  /// timer set with `GloomyWindow::redraw_at`, or
  /// `GloomyWindow::request_redraw`), so a waker is how background work
  /// gets on screen. Creates the event loop if needed; call it on the
  /// main thread.
  pub fn waker(&mut self) -> anyhow::Result<Waker> {
    let proxy = self.event_loop()?.create_proxy();
    let proxy = std::sync::Mutex::new(proxy);
    Ok(Waker::from_fn(move || {
      if let Ok(p) = proxy.lock() {
        let _ = p.send_event(AppEvent::Wake);
      }
    }))
  }

  /// Sets a callback run on the event loop thread, once per window,
  /// when a [`Waker`] woke the loop (before the windows redraw).
  pub fn on_wake<F>(mut self, f: F) -> Self
  where
    F: FnMut(&mut GloomyWindow) + 'static,
  {
    self.wake_fn = Some(Box::new(f));
    self
  }

  fn event_loop(&mut self) -> anyhow::Result<&EventLoop<AppEvent>> {
    if self.event_loop.is_none() {
      self.event_loop =
        Some(EventLoopBuilder::<AppEvent>::with_user_event().build()?);
    }
    Ok(self.event_loop.as_ref().expect("event loop"))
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

  /// Sets the callback for files dragged over and dropped onto the
  /// window (Windows, X11; not on Wayland with winit 0.29).
  pub fn on_file_drop<F>(mut self, f: F) -> Self
  where
    F: FnMut(&mut GloomyWindow, FileDrop) + 'static,
  {
    self.file_drop_fn = Some(Box::new(f));
    self
  }

  /// Runs the application event loop.
  ///
  /// A window draws a frame only when there is a reason: input, a
  /// wakeup from a [`Waker`], a timer (`GloomyWindow::redraw_at`), or
  /// a request for the next frame (`GloomyWindow::request_redraw`).
  /// Otherwise the loop sleeps.
  pub fn run(mut self) -> anyhow::Result<()> {
    self.event_loop()?;
    let event_loop = self.event_loop.take().expect("event loop");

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
      last_frame: HashMap::new(),
    };

    let window_id = gloomy_window.id();
    state.windows.insert(window_id, gloomy_window);

    #[allow(deprecated)]
    event_loop.run(move |event, elwt| match event {
      Event::WindowEvent { window_id, event } => {
        self.handle_window_event(&mut state, window_id, event, elwt);
      }
      Event::UserEvent(AppEvent::Wake) => {
        for win in state.windows.values_mut() {
          if let Some(cb) = self.wake_fn.as_mut() {
            cb(win);
          }
          win.scheduler.request_redraw();
        }
      }
      Event::AboutToWait => {
        let now = Instant::now();
        let mut wake_at: Option<Instant> = None;
        for win in state.windows.values_mut() {
          let wake = win.scheduler.poll(now);
          if wake.redraw {
            win.window.request_redraw();
          }
          if let Some(t) = wake.wake_at {
            wake_at = Some(wake_at.map_or(t, |w| w.min(t)));
          }
        }
        elwt.set_control_flow(match wake_at {
          Some(t) => ControlFlow::WaitUntil(t),
          None => ControlFlow::Wait,
        });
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
    elwt: &winit::event_loop::EventLoopWindowTarget<AppEvent>,
  ) {
    // Anything but a redraw can change what the window shows.
    if !matches!(event, WindowEvent::RedrawRequested) {
      if let Some(win) = state.windows.get_mut(&window_id) {
        win.scheduler.request_redraw();
      }
    }
    if let Some(drop) = FileDrop::of(&event) {
      if let (Some(win), Some(cb)) =
        (state.windows.get_mut(&window_id), self.file_drop_fn.as_mut())
      {
        cb(win, drop);
      }
      return;
    }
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
          win.cursor = Some(position);
          if let Some(cb) = self.cursor_move_fn.as_mut() {
            // In the UI's logical pixels: the system's scale and the
            // window's zoom divided out.
            let p = crate::window::physical_to_logical(
              position.x,
              position.y,
              win.window.scale_factor(),
              win.zoom(),
            );
            cb(win, p.x, p.y);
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
          let now = Instant::now();
          win.scheduler.begin_frame(now);
          let dt = state
            .last_frame
            .insert(window_id, now)
            .map(|t| now.duration_since(t).as_secs_f32())
            .unwrap_or(0.0);
          // Spinners turn on the window's clock unless the draw
          // callback sets another (an `Animator`'s).
          let clock = now.duration_since(win.started).as_secs_f64();
          win.renderer.set_animation_time(clock);
          // A held scrollbar track pages again: the pointer, where it
          // is, goes to the application once more before the frame.
          if win.scheduler.take_pointer_resend(now) {
            if let (Some(cb), Some(p)) =
              (self.cursor_move_fn.as_mut(), win.cursor)
            {
              let p = crate::window::physical_to_logical(
                p.x,
                p.y,
                win.window.scale_factor(),
                win.zoom(),
              );
              cb(win, p.x, p.y);
            }
          }
          if let Some(draw_fn) = self.draw_fn.as_mut() {
            let ctx = DrawContext {
              device: &state.device,
              queue: &state.queue,
              now,
              dt,
            };
            draw_fn(win, &ctx);
          }

          if let Err(e) = win.render(&state.device, &state.queue) {
            log::error!("Render error: {:?}", e);
          }
          // A spinner on screen turns: draw again in a moment.
          let spinning = win.renderer.spinning();
          let fps = win.renderer.spinner_style().fps;
          win.scheduler.spinner_drawn(now, spinning, fps);
          if let Some(at) = win.renderer.scroll_repeat_at() {
            win.scheduler.resend_pointer_at(at);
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
  fn drag_and_drop_events_are_told_apart() {
    let path = std::path::PathBuf::from("/tmp/plot.png");
    assert_eq!(
      FileDrop::of(&WindowEvent::DroppedFile(path.clone())),
      Some(FileDrop::Dropped(path.clone()))
    );
    assert_eq!(
      FileDrop::of(&WindowEvent::HoveredFile(path.clone())),
      Some(FileDrop::Hovered(path))
    );
    assert_eq!(
      FileDrop::of(&WindowEvent::HoveredFileCancelled),
      Some(FileDrop::Cancelled)
    );
    assert_eq!(FileDrop::of(&WindowEvent::Focused(true)), None);
  }

  #[test]
  fn an_icon_of_the_wrong_size_is_left_out() {
    let app = GloomyApp::new().with_window_icon(vec![0; 3], 4, 4);
    assert!(app.window_builder().window_attributes().window_icon.is_none());
  }
}
