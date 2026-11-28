use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// Style attributes for a text span.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TextStyle {
  pub color: (f32, f32, f32, f32),
  pub font_size: Option<f32>,
  pub font_family: Option<String>,
  pub bold: bool,
  pub italic: bool,
  pub underline: bool,
  /// Draw a line through the text.
  #[serde(default)]
  pub strikethrough: bool,
  /// Use the monospace face (also selected by `font_family: "mono"`).
  #[serde(default)]
  pub monospace: bool,
  /// Background behind the text, as for inline code.
  #[serde(default)]
  pub background: Option<(f32, f32, f32, f32)>,
  /// Link target; widgets that support links report it on click.
  #[serde(default)]
  pub link: Option<String>,
  /// Draw the text as a keycap: a small bordered box around a key's
  /// name (`<kbd>` in markup and Markdown, see [`crate::kbd`]).
  #[serde(default)]
  pub kbd: bool,
}

impl TextStyle {
  /// The font face for this style's family and flags: a font registered
  /// under `font_family` (`fonts::register_font`, `add_font`), otherwise
  /// the embedded face matching the flags.
  pub fn face(&self) -> crate::fonts::FontFace {
    use crate::fonts::FontFace;
    // An embedded face named as the family (`bold`, as a button's font)
    // adds its weight and slant to the flags.
    let (mut mono, mut bold, mut italic) =
      (self.monospace, self.bold, self.italic);
    if let Some(family) = self.font_family.as_deref() {
      match FontFace::from_name(Some(family)) {
        custom @ FontFace::Custom(_) => return custom,
        FontFace::SansBold => bold = true,
        FontFace::SansItalic => italic = true,
        FontFace::SansBoldItalic => (bold, italic) = (true, true),
        FontFace::Mono => mono = true,
        FontFace::MonoBold => (mono, bold) = (true, true),
        FontFace::Sans => {}
      }
    }
    crate::fonts::FontFace::from_flags(mono, bold, italic)
  }

  /// A style with the given color and defaults otherwise.
  pub fn colored(color: (f32, f32, f32, f32)) -> Self {
    Self { color, ..Default::default() }
  }

  /// This style in bold.
  pub fn bold(mut self) -> Self {
    self.bold = true;
    self
  }

  /// This style in italic.
  pub fn italic(mut self) -> Self {
    self.italic = true;
    self
  }

  /// This style in the monospace face.
  pub fn mono(mut self) -> Self {
    self.monospace = true;
    self
  }

  /// This style at a font size.
  pub fn sized(mut self, size: f32) -> Self {
    self.font_size = Some(size);
    self
  }
}

impl Default for TextStyle {
  fn default() -> Self {
    Self {
      color: (1.0, 1.0, 1.0, 1.0),
      font_size: None,
      font_family: None,
      bold: false,
      italic: false,
      underline: false,
      strikethrough: false,
      monospace: false,
      background: None,
      link: None,
      kbd: false,
    }
  }
}

/// A span of text with consistent styling.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TextSpan {
  pub text: String,
  pub style: TextStyle,
}

/// Parsed rich text with formatting spans.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RichText {
  pub spans: Vec<TextSpan>,
  pub is_plain: bool,
}

impl RichText {
  /// Parse text that may contain HTML-like markup.
  /// Returns plain text rendering if no markup detected.
  pub fn parse(text: &str, default_style: TextStyle) -> Self {
    if !Self::has_markup(text) {
      return Self::plain(text, default_style);
    }

    match MarkupParser::parse(text, default_style.clone()) {
      Ok(spans) => Self { spans, is_plain: false },
      Err(e) => {
        eprintln!(
          "Rich text parse error: {}. \
                          Rendering as plain text.",
          e
        );
        Self::plain(text, default_style)
      }
    }
  }

  /// Create plain text (no markup).
  pub fn plain(text: &str, style: TextStyle) -> Self {
    Self {
      spans: vec![TextSpan { text: text.to_string(), style }],
      is_plain: true,
    }
  }

  /// Get plain text without formatting.
  pub fn to_plain(&self) -> String {
    self.spans.iter().map(|s| s.text.as_str()).collect()
  }

  /// Quick check if text contains markup.
  pub fn has_markup(text: &str) -> bool {
    text.contains('<') && text.contains('>')
  }

  /// The width the text takes on one line, measured with the fonts it
  /// is drawn in (keycaps with their boxes), at `default_size` where a
  /// span sets no size.
  pub fn width(&self, default_size: f32) -> f32 {
    self
      .spans
      .iter()
      .map(|span| {
        let size = span.style.font_size.unwrap_or(default_size);
        let face = span.style.face();
        if span.style.kbd {
          crate::kbd::Keycap::new(&span.text, face, size).advance
        } else {
          crate::fonts::measure(face, size, &span.text)
        }
      })
      .sum()
  }

  /// The largest font size of the spans, `default_size` where a span
  /// sets none.
  pub fn max_size(&self, default_size: f32) -> f32 {
    self
      .spans
      .iter()
      .map(|s| s.style.font_size.unwrap_or(default_size))
      .fold(0.0, f32::max)
  }

  /// Measure total text dimensions (approximate).
  pub fn measure(&self, default_size: f32) -> (f32, f32) {
    let mut total_width = 0.0;
    let mut max_height = default_size;

    for span in &self.spans {
      let size = span.style.font_size.unwrap_or(default_size);
      let char_count = span.text.chars().count();

      // Rough estimate: average char width is 0.6 * font_size
      total_width += char_count as f32 * size * 0.6;
      max_height = max_height.max(size);
    }

    (total_width, max_height)
  }
}

/// HTML-like markup parser.
struct MarkupParser {
  input: Vec<char>,
  pos: usize,
  style_stack: Vec<TextStyle>,
}

impl MarkupParser {
  /// Parse HTML-like markup into text spans.
  pub fn parse(
    text: &str,
    base_style: TextStyle,
  ) -> Result<Vec<TextSpan>, String> {
    let mut parser = Self {
      input: text.chars().collect(),
      pos: 0,
      style_stack: vec![base_style],
    };

    parser.parse_content()
  }

  fn parse_content(&mut self) -> Result<Vec<TextSpan>, String> {
    let mut spans = Vec::new();
    let mut current_text = String::new();

    while self.pos < self.input.len() {
      if self.peek() == Some('<') {
        // Save current text if any
        if !current_text.is_empty() {
          spans.push(TextSpan {
            text: current_text.clone(),
            style: self.current_style().clone(),
          });
          current_text.clear();
        }

        // Parse tag
        let tag = self.parse_tag()?;

        match tag {
          Tag::Open(tag_type, attrs) => {
            let mut new_style = self.current_style().clone();
            self.apply_tag(&tag_type, &attrs, &mut new_style);
            self.style_stack.push(new_style);
          }
          Tag::Close(_) => {
            if self.style_stack.len() > 1 {
              self.style_stack.pop();
            }
          }
        }
      } else {
        current_text.push(self.consume());
      }
    }

    // Save remaining text
    if !current_text.is_empty() {
      spans.push(TextSpan {
        text: current_text,
        style: self.current_style().clone(),
      });
    }

    Ok(spans)
  }

  fn parse_tag(&mut self) -> Result<Tag, String> {
    self.expect('<')?;

    // Check for closing tag
    let is_closing = self.peek() == Some('/');
    if is_closing {
      self.consume(); // consume '/'
    }

    // Parse tag name
    let tag_name = self.parse_identifier()?;

    // Parse attributes (only for opening tags)
    let attrs = if !is_closing {
      self.parse_tag_content(&tag_name)?
    } else {
      HashMap::new()
    };

    self.expect('>')?;

    let tag_type = match tag_name.to_lowercase().as_str() {
      // The short names are the ones docs/rich_text.md lists.
      "color" | "c" => TagType::Color,
      "size" | "s" => TagType::Size,
      "font" | "f" => TagType::Font,
      "bold" | "b" => TagType::Bold,
      "italic" | "i" => TagType::Italic,
      "underline" | "u" => TagType::Underline,
      "strike" | "del" => TagType::Strike,
      "code" | "mono" => TagType::Mono,
      "kbd" => TagType::Kbd,
      "span" => TagType::Span,
      _ => {
        return Err(format!("Unknown tag: {}", tag_name));
      }
    };

    if is_closing {
      Ok(Tag::Close(()))
    } else {
      Ok(Tag::Open(tag_type, attrs))
    }
  }

  fn parse_tag_content(
    &mut self,
    tag_name: &str,
  ) -> Result<HashMap<String, String>, String> {
    let mut attrs = HashMap::new();

    self.skip_whitespace();

    // Check for direct value (e.g., <color="#FF0000">)
    if self.peek() == Some('=') {
      self.consume(); // '='
      let value = self.parse_attribute_value()?;
      // Use tag name as implicit attribute key
      attrs.insert(tag_name.to_string(), value);
      self.skip_whitespace();
    }

    // Parse additional attributes
    while self.peek() != Some('>') && self.peek() != Some('/') {
      let key = self.parse_identifier()?;
      self.skip_whitespace();

      if self.peek() == Some('=') {
        self.consume(); // '='
        self.skip_whitespace();

        let value = self.parse_attribute_value()?;
        attrs.insert(key, value);
      } else {
        // Boolean attribute (e.g., bold)
        attrs.insert(key, "true".to_string());
      }

      self.skip_whitespace();
    }

    Ok(attrs)
  }

  fn parse_identifier(&mut self) -> Result<String, String> {
    let mut ident = String::new();

    while let Some(ch) = self.peek() {
      if ch.is_alphanumeric() || ch == '_' || ch == '-' {
        ident.push(self.consume());
      } else {
        break;
      }
    }

    if ident.is_empty() {
      Err("Expected identifier".to_string())
    } else {
      Ok(ident)
    }
  }

  fn parse_attribute_value(&mut self) -> Result<String, String> {
    let quote = self.peek();

    if quote == Some('"') || quote == Some('\'') {
      let quote_char = self.consume();
      let mut value = String::new();

      while self.peek() != Some(quote_char) {
        if self.peek().is_none() {
          return Err("Unterminated string".to_string());
        }
        value.push(self.consume());
      }

      self.consume(); // closing quote
      Ok(value)
    } else {
      // Unquoted attribute value
      let mut value = String::new();
      while let Some(ch) = self.peek() {
        if ch.is_whitespace() || ch == '>' {
          break;
        }
        value.push(self.consume());
      }
      Ok(value)
    }
  }

  fn apply_tag(
    &self,
    tag_type: &TagType,
    attrs: &HashMap<String, String>,
    style: &mut TextStyle,
  ) {
    match tag_type {
      TagType::Color => {
        // Check for "color" key or tag name
        if let Some(color_str) = attrs.get("color").or_else(|| attrs.get("c"))
        {
          if let Ok(color) = parse_hex_color(color_str) {
            style.color = color;
          }
        }
      }
      TagType::Size => {
        // Check for "size" key or tag name
        if let Some(size_str) = attrs.get("size").or_else(|| attrs.get("s")) {
          if let Ok(size) = size_str.parse::<f32>() {
            style.font_size = Some(size);
          }
        }
      }
      TagType::Font => {
        // Check for "font" key or tag name
        if let Some(font) = attrs.get("font").or_else(|| attrs.get("f")) {
          style.font_family = Some(font.clone());
        }
      }
      TagType::Bold => {
        style.bold = true;
      }
      TagType::Italic => {
        style.italic = true;
      }
      TagType::Underline => {
        style.underline = true;
      }
      TagType::Strike => {
        style.strikethrough = true;
      }
      TagType::Mono => {
        style.monospace = true;
      }
      TagType::Kbd => {
        style.kbd = true;
      }
      TagType::Span => {
        // Apply all attributes
        if let Some(color_str) = attrs.get("color") {
          if let Ok(color) = parse_hex_color(color_str) {
            style.color = color;
          }
        }
        if let Some(size_str) = attrs.get("size") {
          if let Ok(size) = size_str.parse::<f32>() {
            style.font_size = Some(size);
          }
        }
        if let Some(font) = attrs.get("font") {
          style.font_family = Some(font.clone());
        }
        if attrs.get("bold").is_some() {
          style.bold = true;
        }
        if attrs.get("italic").is_some() {
          style.italic = true;
        }
        if attrs.get("underline").is_some() {
          style.underline = true;
        }
      }
    }
  }

  fn current_style(&self) -> &TextStyle {
    self.style_stack.last().unwrap()
  }

  fn peek(&self) -> Option<char> {
    self.input.get(self.pos).copied()
  }

  fn consume(&mut self) -> char {
    let ch = self.input[self.pos];
    self.pos += 1;
    ch
  }

  fn expect(&mut self, expected: char) -> Result<(), String> {
    if self.peek() == Some(expected) {
      self.consume();
      Ok(())
    } else {
      Err(format!("Expected '{}', found {:?}", expected, self.peek()))
    }
  }

  fn skip_whitespace(&mut self) {
    while let Some(ch) = self.peek() {
      if ch.is_whitespace() {
        self.consume();
      } else {
        break;
      }
    }
  }
}

#[derive(Debug)]
enum Tag {
  Open(TagType, HashMap<String, String>),
  Close(()),
}

#[derive(Debug, Clone, PartialEq)]
enum TagType {
  Color,
  Size,
  Font,
  Bold,
  Italic,
  Underline,
  Strike,
  Mono,
  Kbd,
  Span,
}

/// Parse hex color string to RGBA floats (0.0-1.0).
pub fn parse_hex_color(hex: &str) -> Result<(f32, f32, f32, f32), String> {
  let hex = hex.trim_start_matches('#');

  let (r, g, b, a) = match hex.len() {
    6 => {
      let r = u8::from_str_radix(&hex[0..2], 16)
        .map_err(|_| "Invalid red component")?;
      let g = u8::from_str_radix(&hex[2..4], 16)
        .map_err(|_| "Invalid green component")?;
      let b = u8::from_str_radix(&hex[4..6], 16)
        .map_err(|_| "Invalid blue component")?;
      (r, g, b, 255u8)
    }
    8 => {
      let r = u8::from_str_radix(&hex[0..2], 16)
        .map_err(|_| "Invalid red component")?;
      let g = u8::from_str_radix(&hex[2..4], 16)
        .map_err(|_| "Invalid green component")?;
      let b = u8::from_str_radix(&hex[4..6], 16)
        .map_err(|_| "Invalid blue component")?;
      let a = u8::from_str_radix(&hex[6..8], 16)
        .map_err(|_| "Invalid alpha component")?;
      (r, g, b, a)
    }
    _ => {
      return Err(format!(
        "Invalid hex color: {}. Expected 6 or 8 characters",
        hex
      ));
    }
  };

  Ok((r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0, a as f32 / 255.0))
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn a_kbd_tag_marks_its_text_as_a_keycap_and_measures_its_box() {
    use crate::fonts::FontFace;
    let r = RichText::parse("Press <kbd>Esc</kbd>", TextStyle::default());
    assert_eq!(r.spans.len(), 2);
    assert!(!r.spans[0].style.kbd && r.spans[1].style.kbd);
    let w = r.width(14.0);
    let expect = crate::fonts::measure(FontFace::Sans, 14.0, "Press ")
      + crate::kbd::Keycap::new("Esc", FontFace::Sans, 14.0).advance;
    assert!((w - expect).abs() < 0.01, "{w} vs {expect}");
    // A widget's font named as the family counts: a bold button's label
    // is measured bold.
    let bold =
      TextStyle { font_family: Some("bold".into()), ..Default::default() };
    assert_eq!(bold.face(), FontFace::SansBold);
    let mono_bold = TextStyle {
      font_family: Some("mono-bold".into()),
      ..Default::default()
    };
    assert_eq!(mono_bold.face(), FontFace::MonoBold);
    let sized = RichText::parse("<size=11>a</size>b", TextStyle::default());
    assert_eq!(sized.max_size(16.0), 16.0);
    assert_eq!(
      RichText::parse("<size=11>ab</size>", TextStyle::default())
        .max_size(16.0),
      11.0
    );
  }

  #[test]
  fn test_has_markup() {
    assert!(RichText::has_markup("<color=\"#FF0000\">Text</color>"));
    assert!(!RichText::has_markup("Plain text"));
  }

  #[test]
  fn test_parse_color_tag() {
    let rt =
      RichText::parse("<color=\"#FF0000\">Red</color>", TextStyle::default());
    assert_eq!(rt.spans.len(), 1);
    assert_eq!(rt.spans[0].text, "Red");
    assert_eq!(rt.spans[0].style.color, (1.0, 0.0, 0.0, 1.0));
  }

  #[test]
  fn short_tag_names_work_like_the_long_ones() {
    let rt = RichText::parse(
      "<c=\"#00FF00\">G</c><s=\"20\">big</s>",
      TextStyle::default(),
    );
    assert_eq!(rt.spans.len(), 2, "{:?}", rt.spans);
    assert_eq!(rt.spans[0].style.color, (0.0, 1.0, 0.0, 1.0));
    assert_eq!(rt.spans[1].style.font_size, Some(20.0));
  }

  #[test]
  fn test_parse_bold_tag() {
    let rt = RichText::parse("<bold>Bold</bold>", TextStyle::default());
    assert_eq!(rt.spans.len(), 1);
    assert!(rt.spans[0].style.bold);
  }

  #[test]
  fn test_parse_nested_tags() {
    let rt = RichText::parse(
      "<bold><color=\"#FF0000\">Bold Red</color></bold>",
      TextStyle::default(),
    );
    assert_eq!(rt.spans.len(), 1);
    assert!(rt.spans[0].style.bold);
    assert_eq!(rt.spans[0].style.color, (1.0, 0.0, 0.0, 1.0));
  }

  #[test]
  fn test_parse_span_tag() {
    let rt = RichText::parse(
      "<span color=\"#00FF00\" size=\"24\" bold>Styled</span>",
      TextStyle::default(),
    );
    assert_eq!(rt.spans.len(), 1);
    assert_eq!(rt.spans[0].style.color, (0.0, 1.0, 0.0, 1.0));
    assert_eq!(rt.spans[0].style.font_size, Some(24.0));
    assert!(rt.spans[0].style.bold);
  }

  #[test]
  fn test_mixed_plain_and_markup() {
    let rt =
      RichText::parse("Plain <bold>Bold</bold> Plain", TextStyle::default());
    assert_eq!(rt.spans.len(), 3);
    assert_eq!(rt.spans[0].text, "Plain ");
    assert!(!rt.spans[0].style.bold);
    assert_eq!(rt.spans[1].text, "Bold");
    assert!(rt.spans[1].style.bold);
    assert_eq!(rt.spans[2].text, " Plain");
    assert!(!rt.spans[2].style.bold);
  }

  #[test]
  fn test_strike_and_mono_tags() {
    let rt = RichText::parse(
      "<strike>old</strike> <code>x</code>",
      TextStyle::default(),
    );
    assert!(rt.spans[0].style.strikethrough);
    assert!(rt.spans[2].style.monospace);
    assert_eq!(rt.spans[2].style.face(), crate::fonts::FontFace::Mono);
    assert_eq!(
      TextStyle::default().bold().italic().face(),
      crate::fonts::FontFace::SansBoldItalic
    );
  }

  #[test]
  fn test_parse_hex_color() {
    assert_eq!(parse_hex_color("#FF0000").unwrap(), (1.0, 0.0, 0.0, 1.0));
    assert_eq!(parse_hex_color("#00FF00FF").unwrap(), (0.0, 1.0, 0.0, 1.0));
    assert_eq!(parse_hex_color("0000FF").unwrap(), (0.0, 0.0, 1.0, 1.0));
  }
}
