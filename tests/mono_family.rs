//! `fonts::set_mono_family` switches all monospace text to Fira Code.
//! It changes process-wide state, so it has a test binary of its own.

use gloomy_core::fonts::{self, FontFace, MonoFamily};
use gloomy_core::rich_text::TextStyle;
use gloomy_core::text_area::measure_text_area;
use gloomy_core::Widget;

#[test]
fn monospace_text_follows_the_chosen_family() {
  let code = TextStyle { monospace: true, ..Default::default() };
  let bold = TextStyle { monospace: true, bold: true, ..Default::default() };
  assert_eq!(fonts::mono_family(), MonoFamily::Liberation);
  assert_eq!(code.face(), FontFace::Mono);
  let mut area = Widget::text_area("a");
  if let Widget::TextArea { value, monospace, max_lines, .. } = &mut area {
    *value = "x".repeat(300);
    *monospace = true;
    *max_lines = 100;
  }
  let liberation = measure_text_area(&area, 300.0);

  fonts::set_mono_family(MonoFamily::FiraCode);
  assert_eq!(fonts::mono_family(), MonoFamily::FiraCode);
  assert_eq!(code.face(), fonts::fira_code());
  assert_eq!(bold.face(), fonts::fira_code_bold());
  assert_eq!(FontFace::from_flags(true, false, true), fonts::fira_code());
  // Sans text and the Liberation Mono face itself stay as they were.
  assert_eq!(TextStyle::default().face(), FontFace::Sans);
  assert_eq!(FontFace::from_name(Some("mono")), FontFace::Mono);
  // A monospace text area is measured in Fira Code now: at the same
  // size its characters are narrower, so the text takes fewer lines.
  let fira = measure_text_area(&area, 300.0);
  assert!(fira < liberation, "{fira} vs {liberation}");

  fonts::set_mono_family(MonoFamily::Liberation);
  assert_eq!(code.face(), FontFace::Mono);
}
