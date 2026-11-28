//! Animation: tweens and springs keyed by id, driven by a clock the
//! application advances once per frame.
//!
//! An [`Animator`] lives in application state next to the
//! [`InteractionState`](crate::InteractionState). Each frame the
//! application advances it by the frame's time ([`Animator::tick`]),
//! then builds its widgets and asks it for the values to draw with:
//!
//! ```
//! use gloomy_core::animation::{Animator, Easing, Effect};
//! use gloomy_core::InteractionState;
//!
//! let mut anim = Animator::new();
//! let mut interaction = InteractionState::new();
//! let busy = true;
//! // Each frame:
//! anim.tick(1.0 / 60.0);
//! // 0 while idle, 1 while busy, eased in between.
//! let stop = anim.tween("send-button", busy as u8 as f32, 0.25, Easing::OutCubic);
//! // A card that fades and slides in the first time it is shown.
//! let shown = anim.tween_from("card", 0.0, 1.0, 0.3, Easing::OutCubic);
//! interaction.effects.insert(
//!   "card".into(),
//!   Effect::fade(shown).shifted(0.0, (1.0 - shown) * 12.0),
//! );
//! // Ask for the next frame only while something moves.
//! let next_frame = anim.is_animating();
//! # let _ = (stop, next_frame);
//! ```
//!
//! Values move only when [`tick`](Animator::tick) advances the clock, so
//! a fixed time step gives the same frames every run (snapshots, demo
//! recordings); [`settle`](Animator::settle) jumps every animation to
//! its end. A window that redraws on demand asks for the next frame
//! while [`is_animating`](Animator::is_animating) is true, and for
//! stepped animations (a sprite with a few poses) sets a timer for
//! [`next_change`](Animator::next_change) instead.
//!
//! Reduced motion: with `GLOOMY_REDUCED_MOTION=1` in the environment,
//! or [`Animator::set_reduced_motion`], every animation jumps straight
//! to its end and loops stand still, so nothing moves on screen.
//!
//! An [`Effect`] in `InteractionState::effects` fades and moves a
//! container with that id, with everything in it, while it is drawn
//! and hit-tested.

use std::collections::{HashMap, HashSet};

use glam::Vec2;

/// How a tween moves from its start to its end.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Easing {
  /// Constant speed.
  Linear,
  /// Starts slowly.
  InQuad,
  /// Ends slowly.
  OutQuad,
  /// Starts and ends slowly.
  InOutQuad,
  /// Starts slowly, more strongly than `InQuad`.
  InCubic,
  /// Ends slowly, more strongly than `OutQuad`. Good for things that
  /// appear.
  #[default]
  OutCubic,
  /// Starts and ends slowly, more strongly than `InOutQuad`.
  InOutCubic,
  /// Overshoots the end a little and comes back: a playful "pop".
  OutBack,
}

impl Easing {
  /// The eased progress for linear progress `t` (clamped to 0..1).
  /// Every curve starts at 0 and ends at 1; `OutBack` overshoots 1 on
  /// the way.
  pub fn apply(self, t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    match self {
      Easing::Linear => t,
      Easing::InQuad => t * t,
      Easing::OutQuad => 1.0 - (1.0 - t) * (1.0 - t),
      Easing::InOutQuad => {
        if t < 0.5 {
          2.0 * t * t
        } else {
          1.0 - (-2.0 * t + 2.0).powi(2) / 2.0
        }
      }
      Easing::InCubic => t * t * t,
      Easing::OutCubic => 1.0 - (1.0 - t).powi(3),
      Easing::InOutCubic => {
        if t < 0.5 {
          4.0 * t * t * t
        } else {
          1.0 - (-2.0 * t + 2.0).powi(3) / 2.0
        }
      }
      Easing::OutBack => {
        let c1 = 1.70158;
        let c3 = c1 + 1.0;
        1.0 + c3 * (t - 1.0).powi(3) + c1 * (t - 1.0).powi(2)
      }
    }
  }
}

/// A spring's physics: it pulls a value towards its target and lets it
/// overshoot as much as its damping allows.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Spring {
  /// Pull per unit of distance.
  pub stiffness: f32,
  /// Braking per unit of speed.
  pub damping: f32,
  pub mass: f32,
}

impl Spring {
  /// Settles quickly without overshooting.
  pub const SNAPPY: Spring =
    Spring { stiffness: 400.0, damping: 40.0, mass: 1.0 };
  /// Slow and soft, without overshooting.
  pub const GENTLE: Spring =
    Spring { stiffness: 120.0, damping: 22.0, mass: 1.0 };
  /// Overshoots and bounces back a few times.
  pub const BOUNCY: Spring =
    Spring { stiffness: 320.0, damping: 14.0, mass: 1.0 };
}

impl Default for Spring {
  fn default() -> Spring {
    Spring::SNAPPY
  }
}

/// Springs are integrated in steps of this many seconds, whatever the
/// frame time, so the same frames come out at any frame rate.
const SPRING_STEP: f32 = 1.0 / 240.0;
/// At most this many seconds of spring motion per tick.
const SPRING_MAX_DT: f32 = 10.0;
/// A spring this close to its target and this slow has settled.
const SPRING_REST: f32 = 0.001;

#[derive(Debug, Clone, PartialEq)]
enum Track {
  Tween { from: f32, to: f32, start: f64, duration: f32, easing: Easing },
  Spring { value: f32, velocity: f32, target: f32, spring: Spring },
}

impl Track {
  fn at_rest(value: f32) -> Track {
    Track::Tween {
      from: value,
      to: value,
      start: 0.0,
      duration: 0.0,
      easing: Easing::Linear,
    }
  }

  fn value(&self, now: f64) -> f32 {
    match self {
      Track::Tween { from, to, start, duration, easing } => {
        if *duration <= 0.0 {
          return *to;
        }
        let t = ((now - start) / *duration as f64) as f32;
        from + (to - from) * easing.apply(t)
      }
      Track::Spring { value, .. } => *value,
    }
  }

  fn target(&self) -> f32 {
    match self {
      Track::Tween { to, .. } => *to,
      Track::Spring { target, .. } => *target,
    }
  }

  fn settled(&self, now: f64) -> bool {
    match self {
      Track::Tween { start, duration, .. } => now >= start + *duration as f64,
      Track::Spring { value, velocity, target, .. } => {
        value == target && *velocity == 0.0
      }
    }
  }

  fn step_spring(&mut self, dt: f32) {
    let Track::Spring { value, velocity, target, spring } = self else {
      return;
    };
    let mut left = dt.min(SPRING_MAX_DT);
    while left > 0.0 {
      let h = left.min(SPRING_STEP);
      let force =
        -spring.stiffness * (*value - *target) - spring.damping * *velocity;
      // Semi-implicit Euler: speed first, then position.
      *velocity += force / spring.mass.max(1e-3) * h;
      *value += *velocity * h;
      left -= h;
      if (*value - *target).abs() < SPRING_REST
        && velocity.abs() < SPRING_REST * 10.0
      {
        *value = *target;
        *velocity = 0.0;
        break;
      }
    }
  }
}

/// Tweens and springs keyed by id on a clock of its own. See the module
/// documentation.
#[derive(Debug, Clone)]
pub struct Animator {
  now: f64,
  tracks: HashMap<String, Track>,
  /// Ids read since the last tick; the others are dropped at the next
  /// one, once they have settled.
  touched: HashSet<String>,
  reduced_motion: bool,
  /// A loop was read since the last tick: the next frame is needed.
  looping: bool,
  /// When the soonest stepped animation read since the last tick shows
  /// its next pose.
  next_step: Option<f64>,
}

impl Default for Animator {
  fn default() -> Animator {
    Animator::new()
  }
}

/// Whether the environment asks for reduced motion:
/// `GLOOMY_REDUCED_MOTION` set to anything but empty, `0` or `off`.
pub fn reduced_motion_from_env() -> bool {
  asks_for_reduced_motion(std::env::var("GLOOMY_REDUCED_MOTION").ok())
}

fn asks_for_reduced_motion(value: Option<String>) -> bool {
  value.is_some_and(|v| {
    !(v.is_empty() || v == "0" || v.eq_ignore_ascii_case("off"))
  })
}

impl Animator {
  /// An animator at time zero; reduced motion as the environment says
  /// ([`reduced_motion_from_env`]).
  pub fn new() -> Animator {
    Animator {
      now: 0.0,
      tracks: HashMap::new(),
      touched: HashSet::new(),
      reduced_motion: reduced_motion_from_env(),
      looping: false,
      next_step: None,
    }
  }

  /// Whether animations are switched off.
  pub fn reduced_motion(&self) -> bool {
    self.reduced_motion
  }

  /// Switches animations off (every value jumps to its target, loops
  /// stand still) or on again.
  pub fn set_reduced_motion(&mut self, reduced: bool) {
    self.reduced_motion = reduced;
    if reduced {
      self.settle();
    }
  }

  /// Seconds the clock has advanced in total.
  pub fn now(&self) -> f64 {
    self.now
  }

  /// Advances the clock by `dt` seconds. Call it once per frame before
  /// reading values. Animations not read since the previous tick are
  /// forgotten once they have settled.
  pub fn tick(&mut self, dt: f32) {
    let dt = dt.max(0.0);
    self.now += dt as f64;
    for track in self.tracks.values_mut() {
      track.step_spring(dt);
    }
    let now = self.now;
    let touched = std::mem::take(&mut self.touched);
    self.tracks.retain(|id, t| touched.contains(id) || !t.settled(now));
    self.looping = false;
    self.next_step = None;
  }

  /// Animates `id` towards `target` with a tween of `duration` seconds
  /// and returns its value now. When the target changes, a new tween
  /// starts from the current value. The first call for an id starts at
  /// `target` (nothing moves); see [`tween_from`](Self::tween_from).
  pub fn tween(
    &mut self,
    id: &str,
    target: f32,
    duration: f32,
    easing: Easing,
  ) -> f32 {
    self.tween_from(id, target, target, duration, easing)
  }

  /// As [`tween`](Self::tween), but an id seen for the first time
  /// starts at `from`: for things that fade or slide in when they
  /// appear.
  pub fn tween_from(
    &mut self,
    id: &str,
    from: f32,
    target: f32,
    duration: f32,
    easing: Easing,
  ) -> f32 {
    self.touch(id);
    let now = self.now;
    let reduced = self.reduced_motion;
    let track = self
      .tracks
      .entry(id.to_string())
      .or_insert_with(|| Track::at_rest(from));
    if reduced {
      *track = Track::at_rest(target);
      return target;
    }
    if !same(track.target(), target) {
      *track = Track::Tween {
        from: track.value(now),
        to: target,
        start: now,
        duration,
        easing,
      };
    }
    track.value(now)
  }

  /// Animates `id` towards `target` with a spring and returns its value
  /// now. The first call for an id starts at `target`.
  pub fn spring(&mut self, id: &str, target: f32, spring: Spring) -> f32 {
    self.spring_from(id, target, target, spring)
  }

  /// As [`spring`](Self::spring), but an id seen for the first time
  /// starts at `from`.
  pub fn spring_from(
    &mut self,
    id: &str,
    from: f32,
    target: f32,
    spring: Spring,
  ) -> f32 {
    self.touch(id);
    let reduced = self.reduced_motion;
    let now = self.now;
    let track = self.tracks.entry(id.to_string()).or_insert(Track::Spring {
      value: from,
      velocity: 0.0,
      target,
      spring,
    });
    if reduced {
      *track = Track::at_rest(target);
      return target;
    }
    match track {
      Track::Spring { target: t, spring: s, .. } => {
        *t = target;
        *s = spring;
      }
      Track::Tween { .. } => {
        *track = Track::Spring {
          value: track.value(now),
          velocity: 0.0,
          target,
          spring,
        };
      }
    }
    track.value(now)
  }

  /// Starts a tween of `id` from `from` to `to` now, whatever it was
  /// doing: for one-off motions on an event (a button that pops when
  /// pressed, a dot that flashes when a message arrives).
  pub fn start(
    &mut self,
    id: &str,
    from: f32,
    to: f32,
    duration: f32,
    easing: Easing,
  ) {
    self.touch(id);
    let track = if self.reduced_motion {
      Track::at_rest(to)
    } else {
      Track::Tween { from, to, start: self.now, duration, easing }
    };
    self.tracks.insert(id.to_string(), track);
  }

  /// Pushes a spring `id` by `velocity` (units per second), for a kick
  /// that settles back to its target.
  pub fn kick(&mut self, id: &str, velocity: f32, spring: Spring) {
    if self.reduced_motion {
      return;
    }
    self.touch(id);
    let now = self.now;
    let track = self.tracks.entry(id.to_string()).or_insert(Track::Spring {
      value: 0.0,
      velocity: 0.0,
      target: 0.0,
      spring,
    });
    if let Track::Tween { .. } = track {
      let v = track.value(now);
      *track = Track::Spring { value: v, velocity: 0.0, target: v, spring };
    }
    if let Track::Spring { velocity: v, .. } = track {
      *v += velocity;
    }
  }

  /// The value of `id` now, if it is animated.
  pub fn value(&self, id: &str) -> Option<f32> {
    self.tracks.get(id).map(|t| t.value(self.now))
  }

  /// Reads `id` (keeping it alive) and returns its value now, or
  /// `default` when it is not animated.
  pub fn get(&mut self, id: &str, default: f32) -> f32 {
    self.touch(id);
    self.value(id).unwrap_or(default)
  }

  /// Whether `id` is on its way to its target.
  pub fn is_moving(&self, id: &str) -> bool {
    self.tracks.get(id).is_some_and(|t| !t.settled(self.now))
  }

  /// Whether anything moves: a tween or spring on its way, or a loop
  /// read since the last tick. While true, draw the next frame.
  pub fn is_animating(&self) -> bool {
    self.looping || self.tracks.values().any(|t| !t.settled(self.now))
  }

  /// A phase running from 0 to 1 every `period` seconds (a sawtooth),
  /// for loops: a shimmer, a spinner. Reading it asks for the next
  /// frame (see [`is_animating`](Self::is_animating)). Always 0 with
  /// reduced motion.
  pub fn wave(&mut self, period: f32) -> f32 {
    if self.reduced_motion || period <= 0.0 {
      return 0.0;
    }
    self.looping = true;
    (self.now / period as f64).fract() as f32
  }

  /// A value going smoothly from 0 to 1 and back every `period` seconds,
  /// for a pulse. Asks for the next frame like [`wave`](Self::wave).
  /// Always 0 with reduced motion.
  pub fn pulse(&mut self, period: f32) -> f32 {
    let phase = self.wave(period);
    0.5 - 0.5 * (phase * std::f32::consts::TAU).cos()
  }

  /// The pose, from `0` to `poses - 1`, of a stepped loop showing `fps`
  /// poses per second (a sprite). Unlike [`wave`](Self::wave) it does
  /// not ask for every frame, only for the frame of the next pose
  /// ([`next_change`](Self::next_change)). Always 0 with reduced
  /// motion.
  pub fn steps(&mut self, fps: f32, poses: usize) -> usize {
    if self.reduced_motion || fps <= 0.0 || poses == 0 {
      return 0;
    }
    let pos = self.now * fps as f64;
    let next = (pos.floor() + 1.0) / fps as f64;
    self.next_step = Some(self.next_step.map_or(next, |n| n.min(next)));
    (pos.floor() as usize) % poses
  }

  /// Seconds until a stepped loop read since the last tick shows its
  /// next pose: set a redraw timer for it.
  pub fn next_change(&self) -> Option<f32> {
    self.next_step.map(|t| (t - self.now).max(0.0) as f32)
  }

  /// Ends every animation at its target now.
  pub fn settle(&mut self) {
    let now = self.now;
    for track in self.tracks.values_mut() {
      if !track.settled(now) {
        *track = Track::at_rest(track.target());
      }
    }
  }

  /// Forgets `id`; it starts afresh when read again.
  pub fn remove(&mut self, id: &str) {
    self.tracks.remove(id);
  }

  /// The number of animations kept.
  pub fn len(&self) -> usize {
    self.tracks.len()
  }

  pub fn is_empty(&self) -> bool {
    self.tracks.is_empty()
  }

  fn touch(&mut self, id: &str) {
    if !self.touched.contains(id) {
      self.touched.insert(id.to_string());
    }
  }
}

fn same(a: f32, b: f32) -> bool {
  (a - b).abs() <= 1e-6
}

/// How a container is drawn: faded to `opacity` and moved by `offset`,
/// with everything in it. Put one into
/// [`InteractionState::effects`](crate::InteractionState) under the
/// container's id; the renderer and hit testing apply it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Effect {
  /// 1 is fully visible, 0 invisible (and not drawn at all).
  pub opacity: f32,
  /// Pixels to move the container by; clicks follow it.
  pub offset: Vec2,
}

impl Default for Effect {
  fn default() -> Effect {
    Effect { opacity: 1.0, offset: Vec2::ZERO }
  }
}

impl Effect {
  /// Faded to `opacity`, not moved.
  pub fn fade(opacity: f32) -> Effect {
    Effect { opacity: opacity.clamp(0.0, 1.0), offset: Vec2::ZERO }
  }

  /// Moved by `x`, `y` pixels, not faded.
  pub fn shift(x: f32, y: f32) -> Effect {
    Effect { opacity: 1.0, offset: Vec2::new(x, y) }
  }

  /// This effect, moved by `x`, `y` pixels more.
  pub fn shifted(mut self, x: f32, y: f32) -> Effect {
    self.offset += Vec2::new(x, y);
    self
  }

  /// Whether the effect changes nothing.
  pub fn is_identity(&self) -> bool {
    self.opacity >= 1.0 && self.offset == Vec2::ZERO
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  fn animator() -> Animator {
    let mut a = Animator::new();
    a.reduced_motion = false;
    a
  }

  #[test]
  fn every_curve_starts_at_zero_and_ends_at_one() {
    for e in [
      Easing::Linear,
      Easing::InQuad,
      Easing::OutQuad,
      Easing::InOutQuad,
      Easing::InCubic,
      Easing::OutCubic,
      Easing::InOutCubic,
      Easing::OutBack,
    ] {
      assert!(e.apply(0.0).abs() < 1e-6, "{e:?}");
      assert!((e.apply(1.0) - 1.0).abs() < 1e-6, "{e:?}");
      assert_eq!(e.apply(-1.0), e.apply(0.0));
      assert_eq!(e.apply(2.0), e.apply(1.0));
    }
    assert!(Easing::OutCubic.apply(0.5) > 0.5);
    assert!(Easing::InCubic.apply(0.5) < 0.5);
    let overshoot = (1..100).map(|i| Easing::OutBack.apply(i as f32 / 100.0));
    assert!(overshoot.fold(0.0, f32::max) > 1.05);
  }

  #[test]
  fn a_tween_starts_where_it_is_and_moves_only_with_the_clock() {
    let mut a = animator();
    assert_eq!(a.tween("x", 0.0, 1.0, Easing::Linear), 0.0);
    assert!(!a.is_animating());
    // The target changes: the value moves from 0 over one second.
    assert_eq!(a.tween("x", 10.0, 1.0, Easing::Linear), 0.0);
    assert!(a.is_animating());
    assert_eq!(a.tween("x", 10.0, 1.0, Easing::Linear), 0.0);
    a.tick(0.25);
    assert!((a.tween("x", 10.0, 1.0, Easing::Linear) - 2.5).abs() < 1e-4);
    a.tick(0.25);
    // Back to 0 from where it is (5), not from 10.
    assert!((a.tween("x", 0.0, 1.0, Easing::Linear) - 5.0).abs() < 1e-4);
    a.tick(0.5);
    assert!((a.tween("x", 0.0, 1.0, Easing::Linear) - 2.5).abs() < 1e-4);
    a.tick(1.0);
    assert_eq!(a.tween("x", 0.0, 1.0, Easing::Linear), 0.0);
    assert!(!a.is_animating());
  }

  #[test]
  fn the_same_steps_give_the_same_values() {
    let run = || {
      let mut a = animator();
      let mut out = Vec::new();
      a.spring_from("s", 0.0, 100.0, Spring::BOUNCY);
      a.tween_from("t", 0.0, 1.0, 0.4, Easing::OutBack);
      for _ in 0..30 {
        a.tick(1.0 / 30.0);
        out.push(a.spring("s", 100.0, Spring::BOUNCY));
        out.push(a.tween("t", 1.0, 0.4, Easing::OutBack));
      }
      out
    };
    assert_eq!(run(), run());
  }

  #[test]
  fn tween_from_enters_from_its_start() {
    let mut a = animator();
    assert_eq!(a.tween_from("card", 0.0, 1.0, 0.2, Easing::Linear), 0.0);
    a.tick(0.1);
    let v = a.tween_from("card", 0.0, 1.0, 0.2, Easing::Linear);
    assert!((v - 0.5).abs() < 1e-4, "{v}");
    a.tick(0.1);
    assert_eq!(a.tween_from("card", 0.0, 1.0, 0.2, Easing::Linear), 1.0);
  }

  #[test]
  fn a_spring_overshoots_and_comes_to_rest() {
    let mut a = animator();
    a.spring_from("s", 0.0, 1.0, Spring::BOUNCY);
    let mut top: f32 = 0.0;
    for _ in 0..240 {
      a.tick(1.0 / 60.0);
      top = top.max(a.spring("s", 1.0, Spring::BOUNCY));
    }
    assert!(top > 1.05, "a bouncy spring overshoots: {top}");
    assert_eq!(a.value("s"), Some(1.0));
    assert!(!a.is_animating());
    // The same at any frame rate: a long frame is integrated in steps.
    let mut b = animator();
    b.spring_from("s", 0.0, 1.0, Spring::BOUNCY);
    b.tick(4.0);
    assert_eq!(b.spring("s", 1.0, Spring::BOUNCY), 1.0);
  }

  #[test]
  fn a_kick_bounces_back() {
    let mut a = animator();
    a.kick("k", 50.0, Spring::BOUNCY);
    a.tick(0.05);
    assert!(a.get("k", 0.0) > 0.5);
    a.tick(3.0);
    assert_eq!(a.get("k", 0.0), 0.0);
  }

  #[test]
  fn reduced_motion_jumps_to_the_end_and_stops_loops() {
    let mut a = animator();
    a.set_reduced_motion(true);
    assert_eq!(a.tween_from("card", 0.0, 1.0, 0.3, Easing::OutCubic), 1.0);
    assert_eq!(a.tween("x", 5.0, 0.3, Easing::OutCubic), 5.0);
    assert_eq!(a.tween("x", 7.0, 0.3, Easing::OutCubic), 7.0);
    assert_eq!(a.spring_from("s", 0.0, 3.0, Spring::BOUNCY), 3.0);
    a.start("pop", 1.3, 1.0, 0.2, Easing::OutBack);
    assert_eq!(a.value("pop"), Some(1.0));
    a.tick(0.5);
    assert_eq!(a.wave(1.0), 0.0);
    assert_eq!(a.pulse(1.0), 0.0);
    assert_eq!(a.steps(10.0, 4), 0);
    assert!(!a.is_animating());
    assert_eq!(a.next_change(), None);
  }

  #[test]
  fn switching_reduced_motion_on_settles_what_moves() {
    let mut a = animator();
    a.tween("x", 0.0, 1.0, Easing::Linear);
    a.tween("x", 4.0, 1.0, Easing::Linear);
    a.tick(0.1);
    a.set_reduced_motion(true);
    assert_eq!(a.value("x"), Some(4.0));
    assert!(!a.is_animating());
  }

  #[test]
  fn loops_ask_for_frames_only_while_read() {
    let mut a = animator();
    a.tick(0.25);
    assert!((a.wave(1.0) - 0.25).abs() < 1e-6);
    assert!(a.is_animating());
    a.tick(0.25);
    // Not read this frame: no more frames needed.
    assert!(!a.is_animating());
    assert!((a.pulse(1.0) - 1.0).abs() < 1e-6);
  }

  #[test]
  fn stepped_loops_say_when_the_next_pose_shows() {
    let mut a = animator();
    a.tick(0.26);
    assert_eq!(a.steps(10.0, 4), 2);
    let next = a.next_change().unwrap();
    assert!((next - 0.04).abs() < 1e-4, "{next}");
    // A stepped loop alone does not ask for every frame.
    assert!(!a.is_animating());
    a.tick(0.1);
    assert_eq!(a.steps(10.0, 4), 3);
    a.tick(0.1);
    assert_eq!(a.steps(10.0, 4), 0);
  }

  #[test]
  fn animations_that_are_not_read_are_forgotten_once_settled() {
    let mut a = animator();
    a.tween("kept", 0.0, 1.0, Easing::Linear);
    a.tween("gone", 0.0, 1.0, Easing::Linear);
    a.tween("moving", 0.0, 1.0, Easing::Linear);
    a.tween("moving", 1.0, 1.0, Easing::Linear);
    a.tick(0.1);
    a.tween("kept", 0.0, 1.0, Easing::Linear);
    a.tick(0.1);
    assert!(a.value("kept").is_some());
    assert!(a.value("gone").is_none());
    // Still on its way: kept until it arrives.
    assert!(a.value("moving").is_some());
    // Arrived and no longer read: gone, as is "kept".
    a.tick(1.0);
    assert!(a.is_empty());
  }

  #[test]
  fn settle_ends_everything() {
    let mut a = animator();
    a.tween_from("t", 0.0, 1.0, 5.0, Easing::Linear);
    a.spring_from("s", 0.0, 2.0, Spring::GENTLE);
    a.settle();
    assert_eq!(a.value("t"), Some(1.0));
    assert_eq!(a.value("s"), Some(2.0));
    assert!(!a.is_animating());
  }

  #[test]
  fn effects_combine() {
    let e = Effect::fade(0.5).shifted(0.0, 8.0).shifted(2.0, 0.0);
    assert_eq!(e.opacity, 0.5);
    assert_eq!(e.offset, Vec2::new(2.0, 8.0));
    assert!(Effect::default().is_identity());
    assert!(!Effect::shift(1.0, 0.0).is_identity());
    assert_eq!(Effect::fade(3.0).opacity, 1.0);
  }

  #[test]
  fn the_environment_turns_motion_off() {
    // The parsing only: the variable itself is process-wide.
    let asks = |v: Option<&str>| asks_for_reduced_motion(v.map(String::from));
    assert!(asks(Some("1")));
    assert!(asks(Some("yes")));
    assert!(!asks(Some("0")));
    assert!(!asks(Some("OFF")));
    assert!(!asks(Some("")));
    assert!(!asks(None));
  }
}
