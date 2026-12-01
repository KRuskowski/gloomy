//! Deciding when a window needs a new frame.
//!
//! `GloomyApp` used to draw every window on every pass of the event loop,
//! which keeps a CPU core and the GPU busy even when nothing changes. A
//! [`FrameScheduler`] per window collects the reasons for a new frame
//! instead:
//!
//! - input arrived (the application loop calls
//!   [`request_redraw`](FrameScheduler::request_redraw) for it),
//! - the application asked for the next frame because something is
//!   animating ([`request_redraw`](FrameScheduler::request_redraw)),
//! - a timer is due: a blinking caret, a toast that expires, eased
//!   scrolling that continues ([`redraw_at`](FrameScheduler::redraw_at)),
//! - another thread woke the loop through a [`Waker`],
//! - a scrollbar's track is held and paging repeats
//!   ([`resend_pointer_at`](FrameScheduler::resend_pointer_at)): at that
//!   time the pointer position goes to the application again, then the
//!   frame is drawn,
//! - the last frame drew a spinner that turns
//!   ([`spinner_drawn`](FrameScheduler::spinner_drawn)): the next frame
//!   follows a sixtieth of a second later (the spinner style's `fps`),
//!   until no spinner is shown.
//!
//! When the loop is about to sleep it asks [`poll`](FrameScheduler::poll)
//! whether to draw now and when to wake up next. With no reason to draw,
//! the loop sleeps until the next event and the process uses no CPU.
//!
//! The scheduler is plain state with an explicit clock, so its behaviour
//! is unit tested without a window or an event loop.

use std::sync::Arc;
use std::time::{Duration, Instant};

/// What the event loop should do for one window before it sleeps.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Wake {
  /// Draw a frame now.
  pub redraw: bool,
  /// Wake up at this time even without events (the next timer).
  pub wake_at: Option<Instant>,
}

/// The reasons one window has for drawing its next frame.
#[derive(Debug, Clone, Default)]
pub struct FrameScheduler {
  /// A frame is wanted as soon as possible.
  requested: bool,
  /// A frame is wanted at this time.
  deadline: Option<Instant>,
  /// A redraw was handed to the window system and not drawn yet.
  in_flight: bool,
  frames: u64,
  /// The pointer position is due to be sent again at this time.
  pointer_at: Option<Instant>,
}

impl FrameScheduler {
  /// A scheduler that wants the first frame.
  pub fn new() -> Self {
    Self { requested: true, ..Self::default() }
  }

  /// Asks for a frame as soon as possible (input arrived, or something
  /// is animating and needs the next frame).
  pub fn request_redraw(&mut self) {
    self.requested = true;
  }

  /// Asks for a frame at `at`. Of several requests the earliest wins.
  pub fn redraw_at(&mut self, at: Instant) {
    self.deadline = Some(match self.deadline {
      Some(d) => d.min(at),
      None => at,
    });
  }

  /// Asks for a frame `delay` after `now`.
  pub fn redraw_after(&mut self, now: Instant, delay: Duration) {
    self.redraw_at(now + delay);
  }

  /// Called after a frame that started at `now` was drawn: when it drew
  /// a spinner that turns (`spinning`, see `GloomyRenderer::spinning`),
  /// asks for the next frame `fps` times a second
  /// ([`spinner::FPS`](gloomy_core::spinner::FPS) by default). A frame
  /// without one asks for nothing, so the window goes back to sleep.
  pub fn spinner_drawn(&mut self, now: Instant, spinning: bool, fps: f32) {
    if spinning {
      let fps = fps.clamp(1.0, 240.0);
      self.redraw_after(now, Duration::from_secs_f32(1.0 / fps));
    }
  }

  /// Asks for the pointer position to be sent to the application again
  /// at `at`, and for a frame then: a scrollbar's track is held, and
  /// paging repeats at that time (`GloomyRenderer::scroll_repeat_at`).
  pub fn resend_pointer_at(&mut self, at: Instant) {
    self.pointer_at = Some(self.pointer_at.map_or(at, |p| p.min(at)));
    self.redraw_at(at);
  }

  /// Called at the start of a frame: whether the pointer position is
  /// due to be sent again now. Clears the request when it is.
  pub fn take_pointer_resend(&mut self, now: Instant) -> bool {
    if self.pointer_at.is_some_and(|p| p <= now) {
      self.pointer_at = None;
      return true;
    }
    false
  }

  /// Whether a frame is wanted now or later.
  pub fn is_idle(&self) -> bool {
    !self.requested && self.deadline.is_none() && !self.in_flight
  }

  /// The pending timer, if any.
  pub fn deadline(&self) -> Option<Instant> {
    self.deadline
  }

  /// Frames drawn so far.
  pub fn frames(&self) -> u64 {
    self.frames
  }

  /// Called when the event loop is about to sleep. Says whether to draw
  /// now and when to wake up for the next timer. A redraw that was
  /// already handed to the window system is not requested twice.
  pub fn poll(&mut self, now: Instant) -> Wake {
    let due = self.requested || self.deadline.is_some_and(|d| d <= now);
    let redraw = due && !self.in_flight;
    if redraw {
      self.in_flight = true;
    }
    let wake_at = if due { None } else { self.deadline };
    Wake { redraw, wake_at }
  }

  /// Called when a frame starts drawing. Clears the request and any
  /// timer that is due; timers further out stay. The draw callback then
  /// asks again for whatever it still needs (the next caret blink,
  /// another animation frame).
  pub fn begin_frame(&mut self, now: Instant) {
    self.requested = false;
    self.in_flight = false;
    if self.deadline.is_some_and(|d| d <= now) {
      self.deadline = None;
    }
    self.frames += 1;
  }
}

/// Wakes a [`GloomyApp`](crate::GloomyApp) event loop from any thread
/// and makes it draw a new frame, for example when a message arrives
/// from a server connection. Cheap to clone; waking a loop that has
/// already exited does nothing.
#[derive(Clone)]
pub struct Waker {
  wake: Arc<dyn Fn() + Send + Sync>,
}

impl Waker {
  /// A waker that calls `f`. `GloomyApp::waker` builds one around the
  /// event loop; tests and custom loops can supply their own.
  pub fn from_fn(f: impl Fn() + Send + Sync + 'static) -> Self {
    Self { wake: Arc::new(f) }
  }

  /// Wakes the loop and redraws every window.
  pub fn wake(&self) {
    (self.wake)();
  }

  /// Same as [`wake`](Self::wake).
  pub fn request_redraw(&self) {
    self.wake();
  }
}

impl std::fmt::Debug for Waker {
  fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
    f.debug_struct("Waker").finish_non_exhaustive()
  }
}

#[cfg(test)]
mod tests {
  use super::*;
  use std::sync::atomic::{AtomicUsize, Ordering};

  /// Something that happens to the simulated loop.
  enum Ev {
    /// User input (a key press, the mouse moving).
    Input,
    /// Another thread called `Waker::wake`.
    Wake,
  }

  /// What the draw callback asks for after each frame.
  #[derive(Clone, Copy)]
  enum Draw {
    /// Nothing: a static screen.
    Nothing,
    /// A caret blinking every 500 ms that stops 10 s after the last
    /// input, like `InteractionState::next_caret_change`.
    Caret,
    /// An animation that wants frames for `n` more frames.
    Animate(u32),
    /// A spinner on screen until this long after the start.
    Spinner(Duration),
  }

  /// Runs an event loop the way winit does (sleep until an event or the
  /// next timer, then `poll` before sleeping again) on a fake clock for
  /// `span`, feeding `events` at their times. Returns the frame times
  /// relative to the start.
  fn simulate(
    span: Duration,
    events: &[(Duration, Ev)],
    mut draw: Draw,
  ) -> Vec<Duration> {
    let t0 = Instant::now();
    let end = t0 + span;
    let mut s = FrameScheduler::new();
    let mut now = t0;
    let mut frames = Vec::new();
    let mut next_event = 0;
    let mut last_input = t0;
    // A frame takes 16 ms of wall time (vsync).
    let frame_time = Duration::from_millis(16);
    let mut guard = 0;
    while now < end {
      guard += 1;
      assert!(guard < 1_000_000, "loop does not terminate");
      let wake = s.poll(now);
      if wake.redraw {
        // RedrawRequested arrives right away.
        s.begin_frame(now);
        frames.push(now - t0);
        match draw {
          Draw::Nothing => {}
          Draw::Caret => {
            let elapsed = now - last_input;
            let interval = Duration::from_millis(500);
            if elapsed < Duration::from_secs(10) {
              let k = (elapsed.as_millis() / 500) as u32 + 1;
              s.redraw_at(last_input + interval * k);
            }
          }
          Draw::Animate(ref mut n) => {
            if *n > 0 {
              *n -= 1;
              s.request_redraw();
            }
          }
          Draw::Spinner(until) => {
            s.spinner_drawn(now, now - t0 < until, 60.0);
          }
        }
        now += frame_time;
        continue;
      }
      // Sleep until the next event or timer (ControlFlow::Wait or
      // WaitUntil).
      let event_at = events.get(next_event).map(|(t, _)| t0 + *t);
      let wake_at = match (event_at, wake.wake_at) {
        (Some(a), Some(b)) => Some(a.min(b)),
        (a, b) => a.or(b),
      };
      let Some(at) = wake_at else { break };
      now = now.max(at);
      if event_at.is_some_and(|e| e <= now) {
        match events[next_event].1 {
          Ev::Input => {
            last_input = now;
            s.request_redraw();
          }
          Ev::Wake => s.request_redraw(),
        }
        next_event += 1;
      }
    }
    frames
  }

  #[test]
  fn a_held_scrollbar_track_gets_the_pointer_again_at_its_time() {
    let t0 = Instant::now();
    let ms = |m: u64| t0 + Duration::from_millis(m);
    let mut s = FrameScheduler::new();
    s.begin_frame(t0);
    assert!(!s.take_pointer_resend(t0), "nothing asked for");
    s.resend_pointer_at(ms(400));
    // The loop sleeps until then, and a frame comes at that time.
    assert_eq!(s.poll(ms(10)), Wake { redraw: false, wake_at: Some(ms(400)) });
    assert!(s.poll(ms(400)).redraw);
    s.begin_frame(ms(400));
    assert!(s.take_pointer_resend(ms(400)));
    // Once only.
    assert!(!s.take_pointer_resend(ms(401)));
    // A frame drawn earlier for another reason does not send it early.
    s.resend_pointer_at(ms(450));
    s.request_redraw();
    s.poll(ms(420));
    s.begin_frame(ms(420));
    assert!(!s.take_pointer_resend(ms(420)));
    assert_eq!(s.poll(ms(421)).wake_at, Some(ms(450)));
  }

  #[test]
  fn an_idle_window_draws_once_and_then_sleeps() {
    let frames = simulate(Duration::from_secs(60), &[], Draw::Nothing);
    assert_eq!(frames.len(), 1, "frames: {frames:?}");
  }

  #[test]
  fn each_input_draws_one_frame() {
    let events = [
      (Duration::from_secs(1), Ev::Input),
      (Duration::from_secs(2), Ev::Input),
      (Duration::from_millis(2005), Ev::Input),
    ];
    let frames = simulate(Duration::from_secs(30), &events, Draw::Nothing);
    // The first frame, then one per input.
    assert_eq!(frames.len(), 4, "frames: {frames:?}");
  }

  #[test]
  fn a_wakeup_from_another_thread_draws_a_frame() {
    let events = [(Duration::from_secs(5), Ev::Wake)];
    let frames = simulate(Duration::from_secs(30), &events, Draw::Nothing);
    assert_eq!(frames, vec![Duration::ZERO, Duration::from_secs(5)]);
  }

  #[test]
  fn a_blinking_caret_draws_twice_a_second_then_stops() {
    let events = [(Duration::from_secs(1), Ev::Input)];
    let frames = simulate(Duration::from_secs(60), &events, Draw::Caret);
    // Two frames per second while blinking, for the 10 s after the
    // input (and the 1 s before it), then nothing for 49 s.
    assert!(frames.len() >= 20 && frames.len() <= 24, "{}", frames.len());
    let last = *frames.last().unwrap();
    assert!(last <= Duration::from_secs(11), "last frame at {last:?}");
    // Frames are timer driven, not continuous: never closer than 400 ms
    // apart except for the input frame.
    let close = frames
      .windows(2)
      .filter(|w| w[1] - w[0] < Duration::from_millis(400))
      .count();
    assert!(close <= 1, "frames: {frames:?}");
  }

  #[test]
  fn animation_frames_run_back_to_back_and_stop() {
    let frames = simulate(Duration::from_secs(10), &[], Draw::Animate(30));
    assert_eq!(frames.len(), 31);
    assert!(frames[30] < Duration::from_secs(1));
  }

  #[test]
  fn a_spinner_draws_sixty_frames_a_second_only_while_shown() {
    let shown = Duration::from_secs(2);
    let frames = simulate(Duration::from_secs(60), &[], Draw::Spinner(shown));
    // About 60 frames a second for the two seconds, then none for 58.
    assert!(frames.len() >= 110 && frames.len() <= 125, "{}", frames.len());
    let last = *frames.last().unwrap();
    assert!(last <= shown + Duration::from_millis(20), "last at {last:?}");
    // Paced by the timer, not back to back.
    let close = frames
      .windows(2)
      .filter(|w| w[1] - w[0] < Duration::from_millis(16))
      .count();
    assert_eq!(close, 0, "frames: {frames:?}");
  }

  #[test]
  fn a_frame_without_a_spinner_asks_for_nothing() {
    let t0 = Instant::now();
    let mut s = FrameScheduler::new();
    assert!(s.poll(t0).redraw);
    s.begin_frame(t0);
    s.spinner_drawn(t0, false, 60.0);
    assert!(s.is_idle());
    s.spinner_drawn(t0, true, 60.0);
    let next = s.deadline().expect("a timer for the next frame");
    let gap = next - t0;
    assert!(
      gap > Duration::from_millis(15) && gap < Duration::from_millis(18)
    );
  }

  #[test]
  fn earliest_deadline_wins_and_future_ones_survive_a_frame() {
    let t0 = Instant::now();
    let mut s = FrameScheduler::new();
    assert!(s.poll(t0).redraw);
    s.begin_frame(t0);
    s.redraw_at(t0 + Duration::from_secs(5));
    s.redraw_after(t0, Duration::from_secs(2));
    assert_eq!(s.deadline(), Some(t0 + Duration::from_secs(2)));
    let w = s.poll(t0);
    assert!(!w.redraw);
    assert_eq!(w.wake_at, Some(t0 + Duration::from_secs(2)));
    // Input before the timer: the timer stays.
    s.request_redraw();
    let t1 = t0 + Duration::from_secs(1);
    assert!(s.poll(t1).redraw);
    s.begin_frame(t1);
    assert_eq!(s.deadline(), Some(t0 + Duration::from_secs(2)));
    // The timer fires.
    let t2 = t0 + Duration::from_secs(2);
    assert!(s.poll(t2).redraw);
    s.begin_frame(t2);
    assert!(s.is_idle());
    assert_eq!(s.frames(), 3);
  }

  #[test]
  fn a_redraw_in_flight_is_not_requested_twice() {
    let t0 = Instant::now();
    let mut s = FrameScheduler::new();
    assert!(s.poll(t0).redraw);
    s.request_redraw();
    assert!(!s.poll(t0).redraw);
    s.begin_frame(t0);
    assert!(s.is_idle());
  }

  #[test]
  fn waker_calls_its_function() {
    let count = Arc::new(AtomicUsize::new(0));
    let c = count.clone();
    let waker = Waker::from_fn(move || {
      c.fetch_add(1, Ordering::SeqCst);
    });
    let w2 = waker.clone();
    std::thread::spawn(move || w2.wake()).join().unwrap();
    waker.request_redraw();
    assert_eq!(count.load(Ordering::SeqCst), 2);
  }
}
