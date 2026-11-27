//! Theme system for Gloomy UI.
//!
//! Provides a flexible theming mechanism with:
//! - Predefined color palettes
//! - Semantic color naming
//! - Runtime theme switching
//! - RON configuration support

use crate::widget::Color;
use serde::{Deserialize, Serialize};

/// A complete UI theme with named color palette.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Theme {
  /// Theme name for identification
  pub name: String,
  /// Color palette for this theme
  pub colors: ColorPalette,
}

/// Semantic color palette for UI theming.
///
/// All colors follow a consistent naming scheme:
/// - Base colors: background, surface, primary, secondary, accent
/// - Text colors: text, text_secondary, text_disabled
/// - Interactive: hover, active, focus
/// - Semantic: success, warning, error, info
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ColorPalette {
  // Base colors
  /// Main background color
  pub background: Color,
  /// Surface color (containers, cards)
  pub surface: Color,
  /// Primary brand color
  pub primary: Color,
  /// Secondary brand color
  pub secondary: Color,
  /// Accent color for highlights
  pub accent: Color,

  // Text colors
  /// Primary text color
  pub text: Color,
  /// Secondary/muted text color
  pub text_secondary: Color,
  /// Disabled text color
  pub text_disabled: Color,

  // Interactive states
  /// Hover state color
  pub hover: Color,
  /// Active/pressed state color
  pub active: Color,
  /// Focus indicator color
  pub focus: Color,

  // Semantic colors
  /// Success state color (green)
  pub success: Color,
  /// Warning state color (yellow/orange)
  pub warning: Color,
  /// Error state color (red)
  pub error: Color,
  /// Info state color (blue)
  pub info: Color,

  // Borders and dividers
  /// Border color
  pub border: Color,
  /// Divider line color
  pub divider: Color,
}

impl Theme {
  /// Creates a new theme with the given name and colors.
  pub fn new(name: String, colors: ColorPalette) -> Self {
    Self { name, colors }
  }

  /// Gets a color by semantic name.
  ///
  /// Returns None if the color name is not recognized.
  pub fn get_color(&self, name: &str) -> Option<Color> {
    match name {
      "background" => Some(self.colors.background),
      "surface" => Some(self.colors.surface),
      "primary" => Some(self.colors.primary),
      "secondary" => Some(self.colors.secondary),
      "accent" => Some(self.colors.accent),
      "text" => Some(self.colors.text),
      "text_secondary" => Some(self.colors.text_secondary),
      "text_disabled" => Some(self.colors.text_disabled),
      "hover" => Some(self.colors.hover),
      "active" => Some(self.colors.active),
      "focus" => Some(self.colors.focus),
      "success" => Some(self.colors.success),
      "warning" => Some(self.colors.warning),
      "error" => Some(self.colors.error),
      "info" => Some(self.colors.info),
      "border" => Some(self.colors.border),
      "divider" => Some(self.colors.divider),
      _ => None,
    }
  }
}

impl Default for Theme {
  /// Returns the default "Dark" theme.
  fn default() -> Self {
    Self::dark()
  }
}

impl Theme {
  /// Creates a dark theme (default).
  pub fn dark() -> Self {
    Self {
      name: "Dark".to_string(),
      colors: ColorPalette {
        background: (0.12, 0.12, 0.12, 1.0),
        surface: (0.18, 0.18, 0.18, 1.0),
        primary: (0.4, 0.6, 1.0, 1.0),
        secondary: (0.6, 0.4, 1.0, 1.0),
        accent: (1.0, 0.6, 0.2, 1.0),

        text: (0.95, 0.95, 0.95, 1.0),
        text_secondary: (0.7, 0.7, 0.7, 1.0),
        text_disabled: (0.5, 0.5, 0.5, 1.0),

        hover: (0.25, 0.25, 0.25, 1.0),
        active: (0.35, 0.35, 0.35, 1.0),
        focus: (0.4, 0.6, 1.0, 0.5),

        success: (0.2, 0.8, 0.3, 1.0),
        warning: (1.0, 0.7, 0.2, 1.0),
        error: (0.9, 0.2, 0.2, 1.0),
        info: (0.3, 0.7, 1.0, 1.0),

        border: (0.3, 0.3, 0.3, 1.0),
        divider: (0.25, 0.25, 0.25, 1.0),
      },
    }
  }

  /// Creates a light theme.
  pub fn light() -> Self {
    Self {
      name: "Light".to_string(),
      colors: ColorPalette {
        background: (0.98, 0.98, 0.98, 1.0),
        surface: (1.0, 1.0, 1.0, 1.0),
        primary: (0.2, 0.4, 0.9, 1.0),
        secondary: (0.4, 0.2, 0.9, 1.0),
        accent: (0.9, 0.4, 0.1, 1.0),

        text: (0.1, 0.1, 0.1, 1.0),
        text_secondary: (0.4, 0.4, 0.4, 1.0),
        text_disabled: (0.6, 0.6, 0.6, 1.0),

        hover: (0.95, 0.95, 0.95, 1.0),
        active: (0.9, 0.9, 0.9, 1.0),
        focus: (0.2, 0.4, 0.9, 0.3),

        success: (0.1, 0.6, 0.2, 1.0),
        warning: (0.9, 0.5, 0.1, 1.0),
        error: (0.8, 0.1, 0.1, 1.0),
        info: (0.1, 0.5, 0.9, 1.0),

        border: (0.8, 0.8, 0.8, 1.0),
        divider: (0.85, 0.85, 0.85, 1.0),
      },
    }
  }

  /// Creates a high contrast theme for accessibility.
  pub fn high_contrast() -> Self {
    Self {
      name: "High Contrast".to_string(),
      colors: ColorPalette {
        background: (0.0, 0.0, 0.0, 1.0),
        surface: (0.1, 0.1, 0.1, 1.0),
        primary: (0.0, 0.8, 1.0, 1.0),
        secondary: (1.0, 0.8, 0.0, 1.0),
        accent: (1.0, 0.4, 0.0, 1.0),

        text: (1.0, 1.0, 1.0, 1.0),
        text_secondary: (0.9, 0.9, 0.9, 1.0),
        text_disabled: (0.6, 0.6, 0.6, 1.0),

        hover: (0.3, 0.3, 0.3, 1.0),
        active: (0.5, 0.5, 0.5, 1.0),
        focus: (0.0, 0.8, 1.0, 0.8),

        success: (0.0, 1.0, 0.3, 1.0),
        warning: (1.0, 0.8, 0.0, 1.0),
        error: (1.0, 0.0, 0.0, 1.0),
        info: (0.0, 0.8, 1.0, 1.0),

        border: (0.5, 0.5, 0.5, 1.0),
        divider: (0.4, 0.4, 0.4, 1.0),
      },
    }
  }

  /// Creates the "Psychotropic" theme: a near-black dark theme matching
  /// the psychotropic.nvim colorscheme.
  ///
  /// The palette's sRGB hex colors are converted to the linear values
  /// Gloomy works in (see [`srgb_hex`]), so they render exactly as in the
  /// editor. [`PsychotropicPalette`] has the full named palette for
  /// syntax highlighting and accents.
  pub fn psychotropic() -> Self {
    let p = PsychotropicPalette::new();
    Self {
      name: "Psychotropic".to_string(),
      colors: ColorPalette {
        background: p.bg,
        surface: p.grey11,
        primary: p.khaki,
        secondary: p.lavender,
        accent: p.orchid,

        text: p.white,
        text_secondary: p.grey62,
        text_disabled: p.grey39,

        hover: p.grey15,
        active: p.grey18,
        focus: with_alpha(p.khaki, 0.6),

        success: p.green,
        warning: p.yellow,
        error: p.red,
        info: p.lightblue,

        border: p.grey23,
        divider: p.grey18,
      },
    }
  }

  /// Returns the built-in theme with the given name (case-insensitive):
  /// `dark`, `light`, `high contrast` or `psychotropic`.
  pub fn builtin(name: &str) -> Option<Self> {
    match name.to_lowercase().replace(['-', '_'], " ").as_str() {
      "dark" => Some(Self::dark()),
      "light" => Some(Self::light()),
      "high contrast" => Some(Self::high_contrast()),
      "psychotropic" => Some(Self::psychotropic()),
      _ => None,
    }
  }

  /// Loads a theme from a RON file.
  ///
  /// # Example
  /// ```ignore
  /// let theme = Theme::load("themes/dark.ron")?;
  /// ```
  pub fn load(path: impl AsRef<std::path::Path>) -> anyhow::Result<Self> {
    let content = std::fs::read_to_string(path)?;
    let theme: Theme = ron::from_str(&content)?;
    Ok(theme)
  }

  /// Saves the theme to a RON file.
  ///
  /// # Example
  /// ```ignore
  /// theme.save("themes/my_theme.ron")?;
  /// ```
  pub fn save(&self, path: impl AsRef<std::path::Path>) -> anyhow::Result<()> {
    let ron_string =
      ron::ser::to_string_pretty(self, ron::ser::PrettyConfig::default())?;
    std::fs::write(path, ron_string)?;
    Ok(())
  }
}

/// Converts one sRGB channel (0..=1) to linear light.
pub fn srgb_to_linear(c: f32) -> f32 {
  if c <= 0.04045 {
    c / 12.92
  } else {
    ((c + 0.055) / 1.055).powf(2.4)
  }
}

/// Converts a linear channel (0..=1) back to sRGB.
pub fn linear_to_srgb(c: f32) -> f32 {
  if c <= 0.0031308 {
    c * 12.92
  } else {
    1.055 * c.powf(1.0 / 2.4) - 0.055
  }
}

/// Parses `#rrggbb` or `#rrggbbaa` (sRGB, as in CSS and editor themes)
/// into a linear Gloomy color. Alpha is kept as is. Invalid input gives
/// opaque magenta so mistakes are easy to spot.
pub fn srgb_hex(hex: &str) -> Color {
  let h = hex.trim_start_matches('#');
  let byte =
    |i: usize| h.get(i..i + 2).and_then(|b| u8::from_str_radix(b, 16).ok());
  match (h.len(), byte(0), byte(2), byte(4)) {
    (6 | 8, Some(r), Some(g), Some(b)) => {
      let a = if h.len() == 8 { byte(6).unwrap_or(255) } else { 255 };
      (
        srgb_to_linear(r as f32 / 255.0),
        srgb_to_linear(g as f32 / 255.0),
        srgb_to_linear(b as f32 / 255.0),
        a as f32 / 255.0,
      )
    }
    _ => (1.0, 0.0, 1.0, 1.0),
  }
}

/// Returns `color` with its alpha replaced.
pub fn with_alpha(color: Color, alpha: f32) -> Color {
  (color.0, color.1, color.2, alpha)
}

/// Mixes two colors linearly; `t` = 0 gives `a`, 1 gives `b`.
pub fn mix(a: Color, b: Color, t: f32) -> Color {
  (
    a.0 + (b.0 - a.0) * t,
    a.1 + (b.1 - a.1) * t,
    a.2 + (b.2 - a.2) * t,
    a.3 + (b.3 - a.3) * t,
  )
}

/// The psychotropic.nvim palette as linear Gloomy colors.
///
/// Field names follow the colorscheme's `palette.lua`; greys are named by
/// their xterm grey level (`grey11` is #1c1c1c).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PsychotropicPalette {
  pub bg: Color,
  pub white: Color,
  pub grey7: Color,
  pub grey11: Color,
  pub grey15: Color,
  pub grey18: Color,
  pub grey23: Color,
  pub grey27: Color,
  pub grey30: Color,
  pub grey39: Color,
  pub grey50: Color,
  pub grey62: Color,
  pub grey70: Color,
  pub khaki: Color,
  pub yellow: Color,
  pub sand: Color,
  pub orange: Color,
  pub coral: Color,
  pub orchid: Color,
  pub lime: Color,
  pub green: Color,
  pub emerald: Color,
  pub turquoise: Color,
  pub blue: Color,
  pub lightblue: Color,
  pub sky: Color,
  pub lavender: Color,
  pub violet: Color,
  pub red: Color,
  pub crimson: Color,
}

impl PsychotropicPalette {
  /// Builds the palette.
  pub fn new() -> Self {
    Self {
      bg: srgb_hex("#101010"),
      white: srgb_hex("#F6FAFA"),
      grey7: srgb_hex("#121212"),
      grey11: srgb_hex("#1c1c1c"),
      grey15: srgb_hex("#262626"),
      grey18: srgb_hex("#2e2e2e"),
      grey23: srgb_hex("#3a3a3a"),
      grey27: srgb_hex("#444444"),
      grey30: srgb_hex("#4e4e4e"),
      grey39: srgb_hex("#626262"),
      grey50: srgb_hex("#808080"),
      grey62: srgb_hex("#9e9e9e"),
      grey70: srgb_hex("#b2b2b2"),
      khaki: srgb_hex("#f9cb52"),
      yellow: srgb_hex("#e4ba4e"),
      sand: srgb_hex("#EFDB8A"),
      orange: srgb_hex("#de935f"),
      coral: srgb_hex("#f09479"),
      orchid: srgb_hex("#e196a2"),
      lime: srgb_hex("#99da3d"),
      green: srgb_hex("#6fcf25"),
      emerald: srgb_hex("#36c692"),
      turquoise: srgb_hex("#7fd3a5"),
      blue: srgb_hex("#2188EF"),
      lightblue: srgb_hex("#4DB9F4"),
      sky: srgb_hex("#7FB7EF"),
      lavender: srgb_hex("#adadf3"),
      violet: srgb_hex("#E061F9"),
      red: srgb_hex("#ff5454"),
      crimson: srgb_hex("#ff5189"),
    }
  }
}

impl Default for PsychotropicPalette {
  fn default() -> Self {
    Self::new()
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn test_get_color() {
    let theme = Theme::dark();

    assert_eq!(theme.get_color("primary"), Some(theme.colors.primary));
    assert_eq!(theme.get_color("text"), Some(theme.colors.text));
    assert_eq!(theme.get_color("invalid"), None);
  }

  #[test]
  fn test_default_themes() {
    let dark = Theme::dark();
    let light = Theme::light();
    let hc = Theme::high_contrast();

    assert_eq!(dark.name, "Dark");
    assert_eq!(light.name, "Light");
    assert_eq!(hc.name, "High Contrast");
    assert_eq!(Theme::psychotropic().name, "Psychotropic");
    assert_eq!(Theme::builtin("High-Contrast").unwrap().name, "High Contrast");
    assert!(Theme::builtin("nope").is_none());
  }

  #[test]
  fn srgb_hex_converts_to_linear() {
    assert_eq!(srgb_hex("#000000"), (0.0, 0.0, 0.0, 1.0));
    assert_eq!(srgb_hex("#ffffff"), (1.0, 1.0, 1.0, 1.0));
    // sRGB 50% grey is about 21.4% linear.
    let (r, g, b, _) = srgb_hex("#808080");
    assert!((r - 0.2158).abs() < 0.001 && r == g && g == b);
    assert!((srgb_hex("#00000080").3 - 128.0 / 255.0).abs() < 1e-6);
    assert_eq!(srgb_hex("bogus"), (1.0, 0.0, 1.0, 1.0));
  }

  #[test]
  fn linear_round_trips_to_srgb_bytes() {
    for byte in [0u8, 16, 28, 82, 128, 203, 249, 255] {
      let lin = srgb_to_linear(byte as f32 / 255.0);
      let back = (linear_to_srgb(lin) * 255.0).round() as u8;
      assert_eq!(back, byte);
    }
  }

  #[test]
  fn psychotropic_ron_matches_code() {
    let path =
      concat!(env!("CARGO_MANIFEST_DIR"), "/../../themes/psychotropic.ron");
    let file = Theme::load(path).expect("themes/psychotropic.ron loads");
    let code = Theme::psychotropic();
    assert_eq!(file.name, code.name);
    for name in ["background", "primary", "text", "error", "focus", "divider"]
    {
      let (a, b) =
        (file.get_color(name).unwrap(), code.get_color(name).unwrap());
      for (x, y) in [(a.0, b.0), (a.1, b.1), (a.2, b.2), (a.3, b.3)] {
        assert!((x - y).abs() < 1e-3, "{name}: {a:?} vs {b:?}");
      }
    }
  }

  #[test]
  fn psychotropic_matches_palette() {
    let t = Theme::psychotropic();
    let p = PsychotropicPalette::new();
    assert_eq!(t.colors.background, srgb_hex("#101010"));
    assert_eq!(t.colors.text, srgb_hex("#F6FAFA"));
    assert_eq!(t.colors.primary, p.khaki);
    // #101010 is very dark in linear space.
    assert!(t.colors.background.0 < 0.01);
  }
}
