//! Fonts shared by the renderer and CPU-side text layout.
//!
//! Gloomy embeds the Liberation Sans and Liberation Mono families (SIL Open
//! Font License 1.1, see `fonts/LICENSE-Liberation.txt`), and Fira Code
//! Regular and Bold as a second monospace family for code and editors
//! ([`FIRA_CODE`], SIL Open Font License 1.1, see
//! `fonts/LICENSE-FiraCode.txt`). Text layout code
//! measures with the same fonts the renderer draws with, which is what lets
//! widgets such as `TextArea` and `Markdown` wrap text during layout
//! without a GPU.
//!
//! All fonts live in one process-wide table: the six embedded faces first
//! (in [`FontFace::ALL`] order), then the icon font ([`crate::icons`]),
//! then fonts the application registers
//! ([`register_font`], [`add_fallback_font`]) and fonts found on the
//! system. A font's position in the table is its *index*.
//!
//! # Fallback
//!
//! Liberation covers Latin, Greek and Cyrillic. A character it lacks (an
//! emoji, a Chinese or Japanese character, many symbols) is drawn and
//! measured with the first font that has it:
//!
//! 1. the icon font, which has only the icons' private use characters;
//! 2. fonts added with [`add_fallback_font`], in order;
//! 3. system fonts, found at runtime with `fontdb` (fontconfig
//!    directories on Linux, the font folders on macOS and Windows), from a
//!    preference list: color emoji fonts first for emoji, then Noto Sans
//!    CJK, Source Han Sans, the platform CJK fonts, Droid Sans Fallback,
//!    DejaVu Sans and symbol fonts.
//!
//! System fonts are memory-mapped and loaded only when a character needs
//! them. Set the environment variable `GLOOMY_SYSTEM_FONTS=0`, or call
//! [`set_system_fallback`]`(false)`, to use only embedded and registered
//! fonts (tests do this so screenshots do not depend on the machine).
//!
//! Color emoji fonts with bitmap glyphs (Noto Color Emoji, Apple Color
//! Emoji) are drawn in color; outline emoji fonts (Noto Emoji, Symbola)
//! in the text color.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, AtomicU8, Ordering};
use std::sync::{Mutex, OnceLock, RwLock};
use wgpu_text::glyph_brush::ab_glyph::{
  Font, FontArc, FontRef, GlyphId, PxScale, ScaleFont,
};

const SANS_REGULAR: &[u8] = include_bytes!("fonts/LiberationSans-Regular.ttf");
const SANS_BOLD: &[u8] = include_bytes!("fonts/LiberationSans-Bold.ttf");
const SANS_ITALIC: &[u8] = include_bytes!("fonts/LiberationSans-Italic.ttf");
const SANS_BOLD_ITALIC: &[u8] =
  include_bytes!("fonts/LiberationSans-BoldItalic.ttf");
const MONO_REGULAR: &[u8] = include_bytes!("fonts/LiberationMono-Regular.ttf");
const MONO_BOLD: &[u8] = include_bytes!("fonts/LiberationMono-Bold.ttf");
const FIRA_CODE_REGULAR: &[u8] = include_bytes!("fonts/FiraCode-Regular.ttf");
const FIRA_CODE_BOLD_DATA: &[u8] = include_bytes!("fonts/FiraCode-Bold.ttf");

/// Name of the bundled Fira Code Regular face. Use it wherever a font
/// name goes (a widget's `font`, `TextInputStyle::font`, rich text's
/// `font_family`) or get the face with [`fira_code`]. Gloomy draws Fira
/// Code without its ligatures: it has no text shaping, so `->` or `!=`
/// show as their separate characters.
pub const FIRA_CODE: &str = "fira-code";
/// Name of the bundled Fira Code Bold face (see [`FIRA_CODE`]).
pub const FIRA_CODE_BOLD: &str = "fira-code-bold";

/// Table indices of Fira Code Regular and Bold, once registered.
static FIRA: OnceLock<(u16, u16)> = OnceLock::new();

fn fira_indices() -> (u16, u16) {
  *FIRA.get_or_init(|| {
    let add = |name: &str, data: &'static [u8]| {
      // A font the application registered under the name first wins,
      // as with `register_font`.
      let known =
        table().read().expect("font table").by_name.get(name).copied();
      let index = known.unwrap_or_else(|| {
        let font =
          FontArc::try_from_slice(data).expect("embedded font is valid");
        push_named(font, name)
      });
      index as u16
    };
    (
      add(FIRA_CODE, FIRA_CODE_REGULAR),
      add(FIRA_CODE_BOLD, FIRA_CODE_BOLD_DATA),
    )
  })
}

/// The bundled Fira Code Regular face. It joins the font table the
/// first time it is asked for (renderers pick it up then), so programs
/// that never use it pay nothing at run time.
pub fn fira_code() -> FontFace {
  FontFace::Custom(fira_indices().0)
}

/// The bundled Fira Code Bold face (see [`fira_code`]).
pub fn fira_code_bold() -> FontFace {
  FontFace::Custom(fira_indices().1)
}

/// The family of monospace text: what rich text `<code>`, Markdown
/// code, `monospace` styles and text areas with `monospace` are set in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MonoFamily {
  /// Liberation Mono, the default.
  #[default]
  Liberation,
  /// The bundled Fira Code ([`FIRA_CODE`]).
  FiraCode,
}

/// 0: Liberation Mono, 1: Fira Code.
static MONO_FAMILY: AtomicU8 = AtomicU8::new(0);

/// Sets the family of all monospace text for the whole process. Call it
/// at startup, before text is laid out: layouts made before keep their
/// old measurements. `FontFace::Mono` itself stays Liberation Mono.
pub fn set_mono_family(family: MonoFamily) {
  if family == MonoFamily::FiraCode {
    // Register the faces now, so the renderer has them from the start.
    fira_indices();
  }
  let v = match family {
    MonoFamily::Liberation => 0,
    MonoFamily::FiraCode => 1,
  };
  MONO_FAMILY.store(v, Ordering::SeqCst);
}

/// The family set with [`set_mono_family`].
pub fn mono_family() -> MonoFamily {
  match MONO_FAMILY.load(Ordering::SeqCst) {
    1 => MonoFamily::FiraCode,
    _ => MonoFamily::Liberation,
  }
}

/// Whether `face` is Fira Code, regular or bold, without registering it.
fn fira_role(face: FontFace) -> Option<bool> {
  let FontFace::Custom(i) = face else { return None };
  let (regular, bold) = *FIRA.get()?;
  if i == regular {
    Some(false)
  } else if i == bold {
    Some(true)
  } else {
    None
  }
}

/// A font face: one of the embedded faces, or a font registered with
/// [`register_font`].
#[derive(
  Debug,
  Clone,
  Copy,
  PartialEq,
  Eq,
  Hash,
  Default,
  serde::Serialize,
  serde::Deserialize,
)]
pub enum FontFace {
  /// Liberation Sans Regular, the default UI face.
  #[default]
  Sans,
  /// Liberation Sans Bold.
  SansBold,
  /// Liberation Sans Italic.
  SansItalic,
  /// Liberation Sans Bold Italic.
  SansBoldItalic,
  /// Liberation Mono Regular, for code.
  Mono,
  /// Liberation Mono Bold.
  MonoBold,
  /// A font registered with [`register_font`], by table index.
  Custom(u16),
}

impl FontFace {
  /// Every embedded face, in table order.
  pub const ALL: [FontFace; 6] = [
    FontFace::Sans,
    FontFace::SansBold,
    FontFace::SansItalic,
    FontFace::SansBoldItalic,
    FontFace::Mono,
    FontFace::MonoBold,
  ];

  /// Picks a face from style flags. Monospace text uses the family set
  /// with [`set_mono_family`] (Liberation Mono unless changed); neither
  /// has an italic face, so italic monospace text is upright.
  pub fn from_flags(mono: bool, bold: bool, italic: bool) -> Self {
    let fira = mono_family() == MonoFamily::FiraCode;
    match (mono, bold, italic) {
      (true, true, _) if fira => fira_code_bold(),
      (true, false, _) if fira => fira_code(),
      (true, true, _) => FontFace::MonoBold,
      (true, false, _) => FontFace::Mono,
      (false, true, true) => FontFace::SansBoldItalic,
      (false, true, false) => FontFace::SansBold,
      (false, false, true) => FontFace::SansItalic,
      (false, false, false) => FontFace::Sans,
    }
  }

  /// The name the renderer registers this face under; pass it as the
  /// `font` of a widget or to `TextRenderer::draw`.
  pub fn name(self) -> &'static str {
    match self {
      FontFace::Sans => "regular",
      FontFace::SansBold => "bold",
      FontFace::SansItalic => "italic",
      FontFace::SansBoldItalic => "bold-italic",
      FontFace::Mono => "mono",
      FontFace::MonoBold => "mono-bold",
      FontFace::Custom(i) => {
        let t = table().read().expect("font table");
        t.entries.get(i as usize).map(|e| e.name).unwrap_or("regular")
      }
    }
  }

  /// Looks a face up by renderer name, including fonts registered with
  /// [`register_font`]. `None` and unknown names map to
  /// [`FontFace::Sans`], matching how the renderer falls back.
  pub fn from_name(name: Option<&str>) -> Self {
    match name {
      None => FontFace::Sans,
      Some("bold") => FontFace::SansBold,
      Some("italic") => FontFace::SansItalic,
      Some("bold-italic") => FontFace::SansBoldItalic,
      Some("mono") | Some("monospace") => FontFace::Mono,
      Some("mono-bold") => FontFace::MonoBold,
      Some(FIRA_CODE) => fira_code(),
      Some(FIRA_CODE_BOLD) => fira_code_bold(),
      Some(other) => {
        let t = table().read().expect("font table");
        match t.by_name.get(other) {
          Some(&i) => FontFace::Custom(i as u16),
          None => FontFace::Sans,
        }
      }
    }
  }

  /// Index of this face in the font table (and the renderer).
  pub fn index(self) -> usize {
    match self {
      FontFace::Sans => 0,
      FontFace::SansBold => 1,
      FontFace::SansItalic => 2,
      FontFace::SansBoldItalic => 3,
      FontFace::Mono => 4,
      FontFace::MonoBold => 5,
      FontFace::Custom(i) => i as usize,
    }
  }

  /// Whether this is a monospace face: Liberation Mono or the bundled
  /// Fira Code.
  pub fn is_mono(self) -> bool {
    matches!(self, FontFace::Mono | FontFace::MonoBold)
      || fira_role(self).is_some()
  }

  /// The same face with bold switched on.
  pub fn bolder(self) -> Self {
    match self {
      FontFace::Sans => FontFace::SansBold,
      FontFace::SansItalic => FontFace::SansBoldItalic,
      FontFace::Mono => FontFace::MonoBold,
      other if fira_role(other) == Some(false) => fira_code_bold(),
      other => other,
    }
  }

  /// The same face with italic switched on (monospace stays upright).
  pub fn italicized(self) -> Self {
    match self {
      FontFace::Sans => FontFace::SansItalic,
      FontFace::SansBold => FontFace::SansBoldItalic,
      other => other,
    }
  }

  /// The loaded font for this face.
  pub fn font(self) -> &'static FontArc {
    font_at(self.index())
  }

  fn bytes(self) -> &'static [u8] {
    match self {
      FontFace::Sans => SANS_REGULAR,
      FontFace::SansBold => SANS_BOLD,
      FontFace::SansItalic => SANS_ITALIC,
      FontFace::SansBoldItalic => SANS_BOLD_ITALIC,
      FontFace::Mono => MONO_REGULAR,
      FontFace::MonoBold => MONO_BOLD,
      FontFace::Custom(_) => SANS_REGULAR,
    }
  }
}

/// All embedded faces as loaded fonts, in [`FontFace::ALL`] order.
pub fn faces() -> &'static [FontArc] {
  static FACES: OnceLock<Vec<FontArc>> = OnceLock::new();
  FACES.get_or_init(|| {
    FontFace::ALL
      .iter()
      .map(|f| {
        FontArc::try_from_slice(f.bytes()).expect("embedded font is valid")
      })
      .collect()
  })
}

// ── The font table ───────────────────────────────────────────────────

/// Where a font in the table came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FontSource {
  /// One of the embedded Liberation faces.
  Embedded,
  /// Registered by the application.
  Registered,
  /// Found on the system as a fallback.
  System,
}

struct Entry {
  font: &'static FontArc,
  name: &'static str,
  source: FontSource,
  /// Has color bitmap glyphs (an emoji font such as Noto Color Emoji).
  color: bool,
}

struct Table {
  entries: Vec<Entry>,
  by_name: HashMap<String, usize>,
  /// Indices tried, in order, for characters a face lacks.
  fallbacks: Vec<usize>,
  /// Fallback decisions per character.
  cache: HashMap<char, Option<usize>>,
}

/// Bumped whenever fonts are added, so renderers know to reload.
static GENERATION: AtomicU64 = AtomicU64::new(0);

fn table() -> &'static RwLock<Table> {
  static TABLE: OnceLock<RwLock<Table>> = OnceLock::new();
  TABLE.get_or_init(|| {
    let mut entries: Vec<Entry> = FontFace::ALL
      .iter()
      .zip(faces())
      .map(|(face, font)| Entry {
        font,
        name: face.name(),
        source: FontSource::Embedded,
        color: false,
      })
      .collect();
    // The icon font comes right after the text faces: by name for icon
    // labels, and first in the fallback chain, so icon characters (in
    // the private use area) draw in any text.
    let icons = crate::icons::FONT_INDEX;
    debug_assert_eq!(entries.len(), icons);
    entries.push(Entry {
      font: leak_font(
        FontArc::try_from_slice(crate::icons::FONT_DATA)
          .expect("embedded icon font is valid"),
      ),
      name: crate::icons::FONT_NAME,
      source: FontSource::Embedded,
      color: false,
    });
    let mut by_name = HashMap::new();
    by_name.insert(crate::icons::FONT_NAME.to_string(), icons);
    RwLock::new(Table {
      entries,
      by_name,
      fallbacks: vec![icons],
      cache: HashMap::new(),
    })
  })
}

fn leak_font(font: FontArc) -> &'static FontArc {
  Box::leak(Box::new(font))
}

/// Whether `font` has color bitmap glyphs (tested on 😀).
fn has_color_glyphs(font: &FontArc) -> bool {
  let id = font.glyph_id('\u{1F600}');
  id.0 != 0
    && font.outline(id).is_none()
    && font.glyph_raster_image2(id, 64).is_some()
}

fn push_entry(font: FontArc, name: &str, source: FontSource) -> usize {
  let color = has_color_glyphs(&font);
  let mut t = table().write().expect("font table");
  let index = t.entries.len();
  let name: &'static str = Box::leak(name.to_string().into_boxed_str());
  t.entries.push(Entry { font: leak_font(font), name, source, color });
  if source != FontSource::Registered {
    t.fallbacks.push(index);
  }
  // Characters that had no font may have one now.
  t.cache.retain(|_, v| v.is_some());
  GENERATION.fetch_add(1, Ordering::SeqCst);
  index
}

/// Error from loading font data.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InvalidFont;

impl std::fmt::Display for InvalidFont {
  fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
    write!(f, "the data is not a font gloomy can read")
  }
}

impl std::error::Error for InvalidFont {}

/// Registers a font (TrueType or OpenType data) under `name`, so widgets
/// and rich text can use it by name. Text in it is measured with its own
/// metrics, so it wraps correctly. Registering a name again returns the
/// face registered first.
pub fn register_font(
  name: &str,
  data: &[u8],
) -> Result<FontFace, InvalidFont> {
  if let Some(&i) = table().read().expect("font table").by_name.get(name) {
    return Ok(FontFace::Custom(i as u16));
  }
  let font = FontArc::try_from_vec(data.to_vec()).map_err(|_| InvalidFont)?;
  Ok(FontFace::Custom(push_named(font, name) as u16))
}

/// Adds `font` to the table under `name` and returns its index.
fn push_named(font: FontArc, name: &str) -> usize {
  let index = push_entry(font, name, FontSource::Registered);
  table().write().expect("font table").by_name.insert(name.to_string(), index);
  index
}

/// Adds a font to the fallback chain, ahead of system fonts. Use it to
/// ship an emoji or CJK font with the application, so text looks the
/// same on every machine. Returns the font's index.
pub fn add_fallback_font(
  name: &str,
  data: &[u8],
) -> Result<usize, InvalidFont> {
  let font = FontArc::try_from_vec(data.to_vec()).map_err(|_| InvalidFont)?;
  let index = push_entry(font, name, FontSource::Registered);
  let mut t = table().write().expect("font table");
  // Application fallbacks go before system ones.
  t.fallbacks.retain(|&i| i != index);
  let pos = t
    .fallbacks
    .iter()
    .position(|&i| t.entries[i].source == FontSource::System)
    .unwrap_or(t.fallbacks.len());
  t.fallbacks.insert(pos, index);
  t.cache.clear();
  Ok(index)
}

/// The font at table `index` (the default face for an unknown index).
pub fn font_at(index: usize) -> &'static FontArc {
  if index < FontFace::ALL.len() {
    return &faces()[index];
  }
  let t = table().read().expect("font table");
  t.entries.get(index).map(|e| e.font).unwrap_or(&faces()[0])
}

/// Whether the font at `index` has color bitmap glyphs (an emoji font).
pub fn is_color_font(index: usize) -> bool {
  let t = table().read().expect("font table");
  t.entries.get(index).is_some_and(|e| e.color)
}

/// Name and source of the font at `index`.
pub fn font_info(index: usize) -> Option<(&'static str, FontSource)> {
  let t = table().read().expect("font table");
  t.entries.get(index).map(|e| (e.name, e.source))
}

/// Every font in the table, in index order, and the table generation.
/// Renderers load these into their glyph brush and reload when the
/// generation changes.
pub fn all_fonts() -> (Vec<FontArc>, u64) {
  let t = table().read().expect("font table");
  let gen = GENERATION.load(Ordering::SeqCst);
  (t.entries.iter().map(|e| e.font.clone()).collect(), gen)
}

/// The current table generation (see [`all_fonts`]).
pub fn generation() -> u64 {
  GENERATION.load(Ordering::SeqCst)
}

// ── Fallback lookup ──────────────────────────────────────────────────

/// 0: not decided yet (read the environment), 1: on, 2: off.
static SYSTEM_FALLBACK: AtomicU8 = AtomicU8::new(0);

/// Whether system fonts are searched for characters the embedded and
/// registered fonts lack. On unless `GLOOMY_SYSTEM_FONTS=0` is set or
/// [`set_system_fallback`] turned it off.
pub fn system_fallback_enabled() -> bool {
  match SYSTEM_FALLBACK.load(Ordering::SeqCst) {
    1 => true,
    2 => false,
    _ => {
      let off = std::env::var("GLOOMY_SYSTEM_FONTS")
        .map(|v| v == "0" || v.eq_ignore_ascii_case("off"))
        .unwrap_or(false);
      SYSTEM_FALLBACK.store(if off { 2 } else { 1 }, Ordering::SeqCst);
      !off
    }
  }
}

/// Turns the search of system fonts on or off for the whole process.
/// System fonts already loaded stop being used while it is off.
pub fn set_system_fallback(enabled: bool) {
  SYSTEM_FALLBACK.store(if enabled { 1 } else { 2 }, Ordering::SeqCst);
  table().write().expect("font table").cache.clear();
}

/// Whether `c` is usually shown as an emoji, so color emoji fonts are
/// preferred for it.
pub fn is_emoji(c: char) -> bool {
  matches!(c as u32,
    0x1F000..=0x1FAFF | 0x2600..=0x27BF | 0x2B00..=0x2BFF | 0x2300..=0x23FF
    | 0xFE0F | 0x200D)
}

/// Index of the font used for `c` when a face lacks it, or `None` when no
/// font has it (it is then drawn as a box).
pub fn fallback_for(c: char) -> Option<usize> {
  let system = system_fallback_enabled();
  {
    let t = table().read().expect("font table");
    if let Some(r) = t.cache.get(&c) {
      return *r;
    }
  }
  let emoji = is_emoji(c);
  let registered = |color: Option<bool>| -> Option<usize> {
    let t = table().read().expect("font table");
    t.fallbacks.iter().copied().find(|&i| {
      let e = &t.entries[i];
      (system || e.source != FontSource::System)
        && color.is_none_or(|want| e.color == want)
        && e.font.glyph_id(c).0 != 0
    })
  };
  let found = if emoji {
    // Color fonts first, then whatever has the character.
    registered(Some(true))
      .or_else(|| system.then(|| system_font_for(c, true)).flatten())
      .or_else(|| registered(None))
      .or_else(|| system.then(|| system_font_for(c, false)).flatten())
  } else {
    registered(None)
      .or_else(|| system.then(|| system_font_for(c, false)).flatten())
  };
  table().write().expect("font table").cache.insert(c, found);
  found
}

/// Size factor that gives `fallback` the same em size as `primary` at
/// the same nominal size. Font sizes here are heights from descent to
/// ascent, which differ between fonts (CJK fonts are taller), so
/// without it fallback text would look smaller than the text around it.
pub fn fallback_scale(primary: &FontArc, fallback: &FontArc) -> f32 {
  let ratio =
    |f: &FontArc| f.height_unscaled() / f.units_per_em().unwrap_or(1000.0);
  let (p, f) = (ratio(primary), ratio(fallback));
  if p > 0.0 && f > 0.0 {
    f / p
  } else {
    1.0
  }
}

/// The font that draws `c` in `face`: the face itself if it has the
/// character, otherwise the fallback font.
pub fn font_for_char(face: FontFace, c: char) -> &'static FontArc {
  let primary = face.font();
  if c.is_control() || primary.glyph_id(c).0 != 0 {
    return primary;
  }
  match fallback_for(c) {
    Some(i) => font_at(i),
    None => primary,
  }
}

// ── System fonts ─────────────────────────────────────────────────────

/// Families searched for fallbacks, in order, and whether each is an
/// emoji font.
const PREFERRED: &[(&str, bool)] = &[
  ("Noto Color Emoji", true),
  ("Apple Color Emoji", true),
  ("Segoe UI Emoji", true),
  ("Twemoji", true),
  ("Twitter Color Emoji", true),
  ("JoyPixels", true),
  ("Noto Emoji", true),
  ("Noto Sans CJK SC", false),
  ("Noto Sans CJK JP", false),
  ("Noto Sans CJK TC", false),
  ("Noto Sans CJK KR", false),
  ("Source Han Sans SC", false),
  ("Source Han Sans", false),
  ("PingFang SC", false),
  ("Hiragino Sans", false),
  ("Hiragino Kaku Gothic ProN", false),
  ("Microsoft YaHei", false),
  ("Yu Gothic UI", false),
  ("Meiryo", false),
  ("Malgun Gothic", false),
  ("Apple SD Gothic Neo", false),
  ("WenQuanYi Zen Hei", false),
  ("WenQuanYi Micro Hei", false),
  ("Droid Sans Fallback", false),
  ("Noto Sans", false),
  ("DejaVu Sans", false),
  ("Segoe UI Symbol", false),
  ("Segoe UI", false),
  ("Noto Sans Symbols", false),
  ("Noto Sans Symbols 2", false),
  ("Noto Sans Math", false),
  ("Symbola", false),
  ("Arial Unicode MS", false),
];

enum Load {
  NotYet,
  Failed,
  Loaded(&'static FontArc),
}

struct Candidate {
  family: &'static str,
  emoji: bool,
  id: fontdb::ID,
  load: Load,
  /// Table index once used.
  index: Option<usize>,
}

struct SystemFonts {
  db: fontdb::Database,
  candidates: Vec<Candidate>,
}

fn system_fonts() -> &'static Mutex<SystemFonts> {
  static SYSTEM: OnceLock<Mutex<SystemFonts>> = OnceLock::new();
  SYSTEM.get_or_init(|| Mutex::new(scan_system_fonts()))
}

fn scan_system_fonts() -> SystemFonts {
  let started = std::time::Instant::now();
  let mut db = fontdb::Database::new();
  db.load_system_fonts();
  let mut candidates = Vec::new();
  for &(family, emoji) in PREFERRED {
    let query = fontdb::Query {
      families: &[fontdb::Family::Name(family)],
      ..Default::default()
    };
    if let Some(id) = db.query(&query) {
      // Only exact family matches; `query` does not substitute.
      candidates.push(Candidate {
        family,
        emoji,
        id,
        load: Load::NotYet,
        index: None,
      });
    }
  }
  log::debug!(
    "scanned {} system fonts in {:?}; fallbacks: {:?}",
    db.len(),
    started.elapsed(),
    candidates.iter().map(|c| c.family).collect::<Vec<_>>()
  );
  SystemFonts { db, candidates }
}

/// Starts finding system fonts on a background thread, so the first
/// emoji or CJK character does not wait for the scan. Renderers call
/// this when they are created; calling it again does nothing.
pub fn prefetch_system_fonts() {
  static STARTED: std::sync::Once = std::sync::Once::new();
  if !system_fallback_enabled() {
    return;
  }
  STARTED.call_once(|| {
    let _ =
      std::thread::Builder::new().name("gloomy-fonts".into()).spawn(|| {
        let _ = system_fonts();
      });
  });
}

fn load_candidate(
  db: &mut fontdb::Database,
  id: fontdb::ID,
) -> Option<FontArc> {
  // SAFETY: the font file is memory-mapped instead of read, so a large
  // CJK or emoji font costs only the pages actually used. The mapping is
  // only unsound if the file is changed or truncated while mapped;
  // installed system fonts are not, and fontdb's own scan relies on the
  // same assumption. The face data stays mapped for the rest of the
  // process.
  let (data, index) = unsafe { db.make_shared_face_data(id) }?;
  let data: &'static std::sync::Arc<dyn AsRef<[u8]> + Send + Sync> =
    Box::leak(Box::new(data));
  let bytes: &'static [u8] = (**data).as_ref();
  let font = FontRef::try_from_slice_and_index(bytes, index).ok()?;
  Some(FontArc::new(font))
}

/// Finds a system font with `c` among the emoji (or the other)
/// candidates, loading candidates as needed, and returns its table
/// index.
fn system_font_for(c: char, emoji: bool) -> Option<usize> {
  let mut sys = system_fonts().lock().ok()?;
  let SystemFonts { db, candidates } = &mut *sys;
  for cand in candidates.iter_mut().filter(|cand| cand.emoji == emoji) {
    if let Load::NotYet = cand.load {
      cand.load = match load_candidate(db, cand.id) {
        Some(f) => Load::Loaded(leak_font(f)),
        None => Load::Failed,
      };
    }
    let Load::Loaded(font) = cand.load else { continue };
    if font.glyph_id(c).0 == 0 {
      continue;
    }
    if cand.index.is_none() {
      cand.index =
        Some(push_entry(font.clone(), cand.family, FontSource::System));
    }
    return cand.index;
  }
  None
}

/// The system fonts found for fallback, by family, in search order.
/// Scans the system the first time it is called.
pub fn system_fallback_families() -> Vec<&'static str> {
  match system_fonts().lock() {
    Ok(s) => s.candidates.iter().map(|c| c.family).collect(),
    Err(_) => Vec::new(),
  }
}

// ── Measuring ────────────────────────────────────────────────────────

/// Vertical metrics of a face at a pixel size.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LineMetrics {
  /// Distance from the line top to the baseline.
  pub ascent: f32,
  /// Distance from the baseline down to the lowest descender (positive).
  pub descent: f32,
  /// The font's recommended extra gap between lines.
  pub line_gap: f32,
}

impl LineMetrics {
  /// Natural line height: ascent + descent + line gap.
  pub fn height(&self) -> f32 {
    self.ascent + self.descent + self.line_gap
  }
}

/// Returns the vertical metrics of `face` at `size` pixels.
pub fn line_metrics(face: FontFace, size: f32) -> LineMetrics {
  let scaled = face.font().as_scaled(PxScale::from(size));
  LineMetrics {
    ascent: scaled.ascent(),
    descent: -scaled.descent(),
    line_gap: scaled.line_gap(),
  }
}

/// Walks `text` the way the glyph brush positions it: each character in
/// its own font (the face, or a fallback), advances plus kerning, no
/// wrapping. Calls `f` with the pen position after each character.
fn walk_advances(
  face: FontFace,
  size: f32,
  text: &str,
  mut f: impl FnMut(f32),
) {
  let scale = PxScale::from(size);
  let primary = face.font();
  let mut x = 0.0;
  let mut last: Option<GlyphId> = None;
  for c in text.chars() {
    let (font, scale) = if c.is_control() || primary.glyph_id(c).0 != 0 {
      (primary, scale)
    } else {
      let font = font_for_char(face, c);
      (font, PxScale::from(size * fallback_scale(primary, font)))
    };
    let scaled = font.as_scaled(scale);
    let id = scaled.glyph_id(c);
    if let Some(prev) = last {
      // Like the glyph brush, kern with the current character's font.
      x += scaled.kern(prev, id);
    }
    x += scaled.h_advance(id);
    last = Some(id);
    f(x);
  }
}

/// Measures the advance width of `text` set in `face` at `size` pixels.
///
/// Matches how the glyph brush positions glyphs: advances plus kerning,
/// with no wrapping, and characters the face lacks in their fallback
/// font. Newlines are measured like any other character.
pub fn measure(face: FontFace, size: f32, text: &str) -> f32 {
  let mut width = 0.0;
  walk_advances(face, size, text, |x| width = x);
  width
}

/// Returns the x position of every char boundary in `text`: entry `i` is
/// the pen position before the `i`-th char, and the last entry is the
/// total width. The result has `text.chars().count() + 1` entries.
pub fn caret_positions(face: FontFace, size: f32, text: &str) -> Vec<f32> {
  let mut out = Vec::with_capacity(text.len() + 1);
  out.push(0.0);
  walk_advances(face, size, text, |x| out.push(x));
  out
}

/// Whether `face` itself has a real glyph for `c` (not the missing-glyph
/// box). See [`font_for_char`] for fallback.
pub fn has_glyph(face: FontFace, c: char) -> bool {
  face.font().glyph_id(c).0 != 0
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn all_faces_load_in_index_order() {
    assert_eq!(faces().len(), FontFace::ALL.len());
    for (i, face) in FontFace::ALL.iter().enumerate() {
      assert_eq!(face.index(), i);
      assert_eq!(FontFace::from_name(Some(face.name())), *face);
      assert!(std::ptr::eq(face.font(), &faces()[i]));
    }
  }

  #[test]
  fn measure_grows_with_text_and_bold_is_wider() {
    let a = measure(FontFace::Sans, 16.0, "hello");
    let b = measure(FontFace::Sans, 16.0, "hello world");
    assert!(a > 0.0 && b > a);
    assert!(measure(FontFace::SansBold, 16.0, "hello") > a);
  }

  #[test]
  fn mono_chars_have_equal_advance() {
    let i = measure(FontFace::Mono, 14.0, "iiii");
    let w = measure(FontFace::Mono, 14.0, "WWWW");
    assert!((i - w).abs() < 0.01);
  }

  #[test]
  fn caret_positions_end_at_measured_width() {
    let text = "Wörld ok";
    let xs = caret_positions(FontFace::Sans, 15.0, text);
    assert_eq!(xs.len(), text.chars().count() + 1);
    assert!(
      (xs.last().unwrap() - measure(FontFace::Sans, 15.0, text)).abs() < 0.001
    );
    assert!(xs.windows(2).all(|w| w[1] >= w[0]));
  }

  #[test]
  fn metrics_are_positive() {
    let m = line_metrics(FontFace::Sans, 16.0);
    assert!(m.ascent > 10.0 && m.descent > 2.0);
    assert!(m.height() >= 16.0);
  }

  #[test]
  fn from_flags_picks_faces() {
    assert_eq!(
      FontFace::from_flags(false, true, true),
      FontFace::SansBoldItalic
    );
    assert_eq!(FontFace::from_flags(true, false, true), FontFace::Mono);
    assert_eq!(FontFace::Sans.bolder().italicized(), FontFace::SansBoldItalic);
  }

  #[test]
  fn registered_fonts_measure_with_their_own_metrics() {
    // Liberation Mono under a new name: as a custom font it must measure
    // like the monospace face, not like Liberation Sans.
    let face = register_font("test-mono", MONO_REGULAR).unwrap();
    assert!(matches!(face, FontFace::Custom(_)));
    assert_eq!(FontFace::from_name(Some("test-mono")), face);
    assert_eq!(face.name(), "test-mono");
    let text = "iiiiiiii";
    let custom = measure(face, 14.0, text);
    let mono = measure(FontFace::Mono, 14.0, text);
    let sans = measure(FontFace::Sans, 14.0, text);
    assert!((custom - mono).abs() < 0.01, "{custom} vs {mono}");
    assert!((custom - sans).abs() > 10.0);
    assert_eq!(register_font("test-mono", SANS_REGULAR).unwrap(), face);
    assert!(register_font("broken", b"not a font").is_err());
  }

  #[test]
  fn emoji_ranges() {
    assert!(is_emoji('😀') && is_emoji('🚀') && is_emoji('☕'));
    assert!(!is_emoji('a') && !is_emoji('中'));
  }
}
