//! A chat client UI: agent tabs, a Markdown transcript in a virtual
//! list, a growing composer, toasts and a confirmation dialog, all in
//! the Psychotropic theme.
//!
//! Usage:
//!   cargo run --example chat_demo                  # opens a window
//!   cargo run --example chat_demo -- --png out.png # renders headlessly
//!   cargo run --example chat_demo -- --png out.png --modal
//!
//! The headless render uses a software adapter (lavapipe/llvmpipe) when
//! one is available, so it looks the same on every machine.
//!
//! In the window: type and press Enter to send (Shift+Enter for a new
//! line); a canned assistant reply streams in. Ctrl+K shows a toast,
//! Ctrl+W asks to close the current agent tab, Ctrl+Tab and
//! Ctrl+Shift+Tab switch tabs, the mouse wheel scrolls the transcript.

use gloomy_core::clipboard::Clipboard;
use gloomy_core::input::{InputEvent, Modifiers, Shortcuts};
use gloomy_core::layout::{Align, Direction, Layout};
use gloomy_core::markdown::CodeHighlighter;
use gloomy_core::overlay::{self, ModalStyle, ToastKind, ToastQueue};
use gloomy_core::rich_text::{TextSpan, TextStyle};
use gloomy_core::style::{BoxStyle, ButtonStyle};
use gloomy_core::tab_bar::{
  self, TabBarAction, TabBarItem, TabBarStyle, TabStatus,
};
use gloomy_core::text_area::{
  handle_input_event, handle_pointer_event, scroll_at, PointerEvent,
  TextAreaStyle, TextEvent,
};
use gloomy_core::virtual_list::find_list_mut;
use gloomy_core::widget::Color;
use gloomy_core::{
  compute_layout, hit_test, Highlighter, InteractionState, MarkdownStyle,
  PsychotropicPalette, Theme, Vec2, VirtualListStyle, Widget,
};

const LIST_ID: &str = "transcript";
const COMPOSER_ID: &str = "composer";
const TABS_ID: &str = "agents";
const SEND_ACTION: &str = "send";

// ── Syntax highlighting ────────────────────────────────────────────────

/// A small keyword highlighter in the psychotropic.nvim colors, standing
/// in for syntect: keywords lime, strings khaki, comments grey, numbers
/// coral, types turquoise, calls sand.
struct Psyntax {
  p: PsychotropicPalette,
}

impl Psyntax {
  fn span(
    &self,
    text: &str,
    color: Color,
    bold: bool,
    italic: bool,
  ) -> TextSpan {
    TextSpan {
      text: text.to_string(),
      style: TextStyle { color, bold, italic, ..Default::default() },
    }
  }

  fn line(
    &self,
    line: &str,
    keywords: &[&str],
    comment: &str,
  ) -> Vec<TextSpan> {
    let p = &self.p;
    let (code, rest) = match line.find(comment) {
      Some(i) => (&line[..i], Some(&line[i..])),
      None => (line, None),
    };
    let mut out = Vec::new();
    let chars: Vec<char> = code.chars().collect();
    let mut i = 0;
    while i < chars.len() {
      let c = chars[i];
      if c == '"' {
        let start = i;
        i += 1;
        while i < chars.len() && chars[i] != '"' {
          i += 1;
        }
        i = (i + 1).min(chars.len());
        out.push(self.span(
          &chars[start..i].iter().collect::<String>(),
          p.khaki,
          false,
          false,
        ));
      } else if c.is_alphanumeric() || c == '_' {
        let start = i;
        while i < chars.len()
          && (chars[i].is_alphanumeric() || chars[i] == '_')
        {
          i += 1;
        }
        let word: String = chars[start..i].iter().collect();
        let next = chars.get(i).copied();
        let span = if keywords.contains(&word.as_str()) {
          self.span(&word, p.lime, true, false)
        } else if word.chars().all(|c| c.is_ascii_digit()) {
          self.span(&word, p.coral, false, false)
        } else if word.chars().next().is_some_and(char::is_uppercase) {
          self.span(&word, p.turquoise, false, false)
        } else if next == Some('(') || next == Some('!') {
          self.span(&word, p.sand, false, false)
        } else {
          self.span(&word, p.white, false, false)
        };
        out.push(span);
      } else {
        out.push(self.span(&c.to_string(), p.grey70, false, false));
        i += 1;
      }
    }
    if let Some(r) = rest {
      out.push(self.span(r, p.grey62, false, true));
    }
    out
  }
}

impl CodeHighlighter for Psyntax {
  fn highlight(
    &self,
    lang: Option<&str>,
    code: &str,
  ) -> Option<Vec<Vec<TextSpan>>> {
    let (keywords, comment): (&[&str], &str) = match lang? {
      "rust" | "rs" => (
        &[
          "fn", "let", "mut", "pub", "use", "struct", "impl", "for", "in",
          "if", "else", "match", "return", "self", "Self", "async", "await",
          "move",
        ],
        "//",
      ),
      "python" | "py" => (
        &[
          "def", "return", "import", "from", "for", "in", "if", "else",
          "class", "with", "as", "None", "True", "False",
        ],
        "#",
      ),
      "sh" | "bash" | "shell" => {
        (&["if", "then", "fi", "for", "do", "done", "export", "cd"], "#")
      }
      _ => return None,
    };
    Some(code.split('\n').map(|l| self.line(l, keywords, comment)).collect())
  }
}

// ── Model ──────────────────────────────────────────────────────────────

#[derive(Clone, Copy, PartialEq)]
enum Role {
  User,
  Assistant,
}

struct Message {
  role: Role,
  text: String,
  streaming: bool,
}

const INTRO: &str = r#"Yes. It has the four pieces a chat window needs:

- a **multi-line composer** with selection, undo and clipboard
- a **virtualized transcript** that sticks to the newest message
- **Markdown** replies with code highlighting
- **tabs** for agents, plus *toasts* and *dialogs*

| Widget | Job |
|:--|:--|
| `TextArea` | compose |
| `VirtualList` | transcript |
| `Markdown` | replies |
| `TabBar` | agents |"#;

const REPLY: &str = r#"Here is how the pieces fit together:

1. The **composer** is a `TextArea`: it wraps, grows to ten lines and then
   scrolls. *Enter* sends, *Shift+Enter* starts a new line.
2. The **transcript** is a `VirtualList` of message cards. Only the cards on
   screen are laid out and drawn.
3. Each reply is a `Markdown` widget. While it streams, only the last block
   is parsed again.

```rust
// Append a chunk and let the list follow it.
fn on_chunk(list: &mut Widget, chunk: &str) {
    if let Some(Widget::Markdown { source, .. }) = last_body(list) {
        source.push_str(chunk);
    }
}
```

> Scroll up while this streams: the view stays put and a *Jump to latest*
> button appears.
"#;

struct Chat {
  theme: Theme,
  ui: Widget,
  interaction: InteractionState,
  shortcuts: Shortcuts,
  toasts: ToastQueue,
  confirm_close: Option<usize>,
  messages: Vec<Message>,
  stream_pos: usize,
  size: Vec2,
}

fn highlighter() -> Highlighter {
  Highlighter::new(Psyntax { p: PsychotropicPalette::new() })
}

impl Chat {
  fn new(size: Vec2) -> Self {
    let theme = Theme::psychotropic();
    let messages = vec![
      Message {
        role: Role::User,
        text: "Can gloomy carry a chat UI now?".into(),
        streaming: false,
      },
      Message { role: Role::Assistant, text: INTRO.into(), streaming: false },
      Message {
        role: Role::User,
        text: "Show me how a reply streams in.".into(),
        streaming: false,
      },
    ];
    let mut shortcuts = Shortcuts::new();
    shortcuts.bind("ctrl+k", "toast").unwrap();
    shortcuts.bind("ctrl+w", "close_tab").unwrap();
    shortcuts.bind("ctrl+tab", "next_tab").unwrap();
    shortcuts.bind("ctrl+shift+tab", "prev_tab").unwrap();
    shortcuts.bind("escape", "dismiss").unwrap();
    let mut chat = Self {
      ui: Widget::container(),
      theme,
      interaction: InteractionState::default(),
      shortcuts,
      toasts: ToastQueue::new(),
      confirm_close: None,
      messages,
      stream_pos: 0,
      size,
    };
    // Keep toasts clear of the composer.
    chat.toasts.margin = Vec2::new(20.0, 112.0);
    chat.ui = chat.build_ui();
    chat.interaction.focused_id = Some(COMPOSER_ID.into());
    chat
  }

  fn build_ui(&self) -> Widget {
    let c = &self.theme.colors;
    let tabs = vec![
      TabBarItem::new("planner").with_status(TabStatus::Running),
      TabBarItem::new("reviewer")
        .with_badge("3")
        .with_status(TabStatus::Attention),
      TabBarItem::new("docs writer").with_status(TabStatus::Done),
      TabBarItem::new("shell").closable(false),
    ];
    let mut bar = Widget::tab_bar(TABS_ID, tabs);
    if let Widget::TabBar { style, .. } = &mut bar {
      *style = TabBarStyle::from_theme(&self.theme);
    }

    let items = self
      .messages
      .iter()
      .enumerate()
      .map(|(i, m)| self.message_widget(i, m))
      .collect();
    let mut list = Widget::virtual_list(LIST_ID, items);
    if let Widget::VirtualList { flex, padding, spacing, style, .. } =
      &mut list
    {
      *flex = 1.0;
      *padding = 2.0;
      *spacing = 12.0;
      *style = VirtualListStyle::from_theme(&self.theme);
    }

    let mut composer = Widget::text_area(COMPOSER_ID);
    if let Widget::TextArea { placeholder, max_lines, style, flex, .. } =
      &mut composer
    {
      *placeholder = "Message planner…".into();
      *max_lines = 10;
      *style = TextAreaStyle::from_theme(&self.theme);
      style.padding = 11.0;
      *flex = 1.0;
    }
    let send = Widget::Button {
      text: "Send".into(),
      action: SEND_ACTION.into(),
      bounds: Default::default(),
      style: ButtonStyle {
        idle: BoxStyle::fill(c.primary).with_radius(8.0),
        hover: BoxStyle::fill(gloomy_core::theme::mix(
          c.primary, c.text, 0.25,
        ))
        .with_radius(8.0),
        active: BoxStyle::fill(c.primary).with_radius(8.0),
        disabled: BoxStyle::fill(c.hover).with_radius(8.0),
        text_color: c.background,
      },
      width: Some(76.0),
      height: Some(41.6),
      disabled: false,
      layout: Layout::default(),
      flex: 0.0,
      grid_col: None,
      grid_row: None,
      col_span: 1,
      row_span: 1,
      font: Some("bold".into()),
    };
    let composer_row = container(
      Layout {
        direction: Direction::Row,
        spacing: 10.0,
        align_items: Align::End,
        ..Layout::default()
      },
      0.0,
      BoxStyle::default(),
      vec![composer, send],
    );
    let mut hint = Widget::label(
      "Enter sends  ·  Shift+Enter new line  ·  Ctrl+K toast  ·  \
       Ctrl+W close tab",
    );
    if let Widget::Label { size, color, .. } = &mut hint {
      *size = 12.0;
      *color = c.text_disabled;
    }

    let mut body = container(
      Layout {
        direction: Direction::Column,
        spacing: 12.0,
        align_items: Align::Stretch,
        ..Layout::default()
      },
      16.0,
      BoxStyle::default(),
      vec![list, composer_row, hint],
    );
    if let Widget::Container { flex, .. } = &mut body {
      *flex = 1.0;
    }
    let mut root = container(
      Layout {
        direction: Direction::Column,
        align_items: Align::Stretch,
        ..Layout::default()
      },
      0.0,
      BoxStyle::fill(c.background),
      vec![bar, body],
    );
    if let Widget::Container { bounds, .. } = &mut root {
      bounds.width = self.size.x;
      bounds.height = self.size.y;
    }
    root
  }

  fn message_widget(&self, i: usize, m: &Message) -> Widget {
    let c = &self.theme.colors;
    let p = PsychotropicPalette::new();
    let (who, who_color) = match m.role {
      Role::User => ("you", p.khaki),
      Role::Assistant => ("planner", p.lavender),
    };
    let header_text = if m.streaming {
      format!("{who}  ·  writing…")
    } else {
      who.to_string()
    };
    let mut header = Widget::label(header_text);
    if let Widget::Label { size, color, font, .. } = &mut header {
      *size = 12.0;
      *color = who_color;
      *font = Some("bold".into());
    }
    let mut body = Widget::markdown(&m.text);
    if let Widget::Markdown { style, highlighter: h, id, .. } = &mut body {
      // An id makes the text selectable and links clickable.
      *id = Some(format!("msg-{i}-body"));
      let mut s = MarkdownStyle::from_theme(&self.theme);
      s.code_block_background = gloomy_core::srgb_hex("#121212");
      *style = s;
      *h = highlighter();
    }
    let style = match m.role {
      Role::User => BoxStyle::fill(c.surface).with_radius(10.0),
      Role::Assistant => BoxStyle::default(),
    };
    let mut card = container(
      Layout {
        direction: Direction::Column,
        spacing: 8.0,
        align_items: Align::Stretch,
        ..Layout::default()
      },
      14.0,
      style,
      vec![header, body],
    );
    if let Widget::Container { id, .. } = &mut card {
      *id = Some(format!("msg-{i}"));
    }
    card
  }

  fn list_items(&mut self) -> Option<&mut Vec<Widget>> {
    match find_list_mut(&mut self.ui, LIST_ID) {
      Some(Widget::VirtualList { items, .. }) => Some(items),
      _ => None,
    }
  }

  /// Rebuilds the card of message `i` after its text changed.
  fn refresh_message(&mut self, i: usize) {
    let w = self.message_widget(i, &self.messages[i]);
    if let Some(items) = self.list_items() {
      if i < items.len() {
        items[i] = w;
      } else {
        items.push(w);
      }
    }
  }

  fn send(&mut self, text: String) {
    if text.trim().is_empty() {
      return;
    }
    self.messages.push(Message { role: Role::User, text, streaming: false });
    self.refresh_message(self.messages.len() - 1);
    self.start_reply();
  }

  fn start_reply(&mut self) {
    self.messages.push(Message {
      role: Role::Assistant,
      text: String::new(),
      streaming: true,
    });
    self.stream_pos = 0;
    self.refresh_message(self.messages.len() - 1);
  }

  /// Streams `chars` more characters of the canned reply.
  fn stream(&mut self, chars: usize) {
    let Some(i) = self.messages.iter().rposition(|m| m.streaming) else {
      return;
    };
    let end = REPLY
      .char_indices()
      .nth(self.stream_pos + chars)
      .map(|(b, _)| b)
      .unwrap_or(REPLY.len());
    let start = REPLY
      .char_indices()
      .nth(self.stream_pos)
      .map(|(b, _)| b)
      .unwrap_or(REPLY.len());
    self.messages[i].text.push_str(&REPLY[start..end]);
    self.stream_pos += chars;
    if end >= REPLY.len() {
      self.messages[i].streaming = false;
      self.toasts.push("Reply complete", ToastKind::Success, 2.5);
    }
    // Update the Markdown source in place so its cache keeps working.
    let text = self.messages[i].text.clone();
    let streaming = self.messages[i].streaming;
    if streaming {
      if let Some(Widget::Container { children, .. }) =
        self.list_items().and_then(|it| it.get_mut(i))
      {
        if let Some(Widget::Markdown { source, .. }) = children.get_mut(1) {
          *source = text;
        }
      }
    } else {
      self.refresh_message(i);
    }
  }

  /// The overlay layer: a confirmation dialog or the toasts.
  fn overlay(&self) -> Option<Widget> {
    if let Some(tab) = self.confirm_close {
      let name = self.tab_title(tab);
      let dialog = overlay::message_dialog(
        &format!("Close “{name}”?"),
        "The agent stops and its transcript is discarded. This cannot be \
         undone.",
        &[("Keep", "dialog:keep"), ("Close agent", "dialog:close")],
        &self.theme,
      );
      return Some(overlay::modal_layer(
        dialog,
        self.size,
        &ModalStyle::from_theme(&self.theme),
      ));
    }
    self.toasts.layer(self.size, &self.theme)
  }

  fn tab_title(&self, i: usize) -> String {
    match find_widget(&self.ui, TABS_ID) {
      Some(Widget::TabBar { tabs, .. }) => {
        tabs.get(i).map(|t| t.title.clone()).unwrap_or_default()
      }
      _ => String::new(),
    }
  }

  fn tab_bar_mut(&mut self) -> Option<(&mut Vec<TabBarItem>, &mut usize)> {
    match &mut self.ui {
      Widget::Container { children, .. } => match children.first_mut() {
        Some(Widget::TabBar { tabs, selected, .. }) => Some((tabs, selected)),
        _ => None,
      },
      _ => None,
    }
  }

  /// Applies a clicked action. Returns whether it was handled.
  fn action(&mut self, action: &str) -> bool {
    if self.toasts.handle_action(action) {
      return true;
    }
    match action {
      SEND_ACTION => {
        let text = match find_widget(&self.ui, COMPOSER_ID) {
          Some(Widget::TextArea { value, .. }) => value.clone(),
          _ => String::new(),
        };
        if let Some(Widget::TextArea { value, .. }) =
          find_widget_mut(&mut self.ui, COMPOSER_ID)
        {
          value.clear();
        }
        self.send(text);
        return true;
      }
      "dialog:keep" | overlay::SCRIM_ACTION => {
        self.confirm_close = None;
        return true;
      }
      "dialog:close" => {
        if let Some(i) = self.confirm_close.take() {
          if let Some((tabs, selected)) = self.tab_bar_mut() {
            if i < tabs.len() {
              tabs.remove(i);
              *selected = (*selected).min(tabs.len().saturating_sub(1));
            }
          }
          self.toasts.push("Agent closed", ToastKind::Info, 2.5);
        }
        return true;
      }
      _ => {}
    }
    match tab_bar::parse_action(action) {
      Some((_, TabBarAction::Select(i))) => {
        if let Some((_, selected)) = self.tab_bar_mut() {
          *selected = i;
        }
        true
      }
      Some((_, TabBarAction::Close(i))) => {
        self.confirm_close = Some(i);
        true
      }
      None => {
        if action == gloomy_core::virtual_list::jump_action(LIST_ID) {
          if let Some(Widget::VirtualList { state, .. }) =
            find_list_mut(&mut self.ui, LIST_ID)
          {
            state.jump_to_latest();
          }
          return true;
        }
        false
      }
    }
  }

  fn shortcut(&mut self, name: &str) {
    match name {
      "toast" => {
        self.toasts.push(
          "Copied the last code block to the clipboard",
          ToastKind::Info,
          3.0,
        );
      }
      "close_tab" => {
        self.confirm_close = self.tab_bar_mut().map(|(_, s)| *s);
      }
      "next_tab" | "prev_tab" => {
        let fwd = name == "next_tab";
        if let Some((tabs, selected)) = self.tab_bar_mut() {
          let n = tabs.len().max(1);
          *selected =
            if fwd { (*selected + 1) % n } else { (*selected + n - 1) % n };
        }
      }
      "dismiss" => self.confirm_close = None,
      _ => {}
    }
  }

  /// Keyboard and IME input: shortcuts first, then the focused field.
  fn input(&mut self, ev: &InputEvent, clipboard: &mut dyn Clipboard) {
    if let Some(name) = self.shortcuts.action_for(ev).map(str::to_string) {
      self.shortcut(&name);
      return;
    }
    if self.confirm_close.is_some() {
      return;
    }
    let used =
      handle_input_event(&mut self.ui, &mut self.interaction, ev, clipboard);
    let typing = match ev {
      InputEvent::Text(_) => true,
      InputEvent::Key { text: Some(_), mods, .. } => {
        !mods.command() && !mods.alt
      }
      _ => false,
    };
    if !used && typing {
      // Typing while a message has focus (after selecting text in it)
      // goes back to the composer.
      self.interaction.focused_id = Some(COMPOSER_ID.into());
      self.interaction.text_selections.clear();
      handle_input_event(&mut self.ui, &mut self.interaction, ev, clipboard);
    }
    for e in self.interaction.drain_text_events() {
      if let TextEvent::Submitted { text, .. } = e {
        self.send(text);
      }
    }
  }

  fn layout(&mut self) {
    if let Widget::Container { bounds, .. } = &mut self.ui {
      bounds.width = self.size.x;
      bounds.height = self.size.y;
    }
    self.ui.mark_dirty();
    compute_layout(&mut self.ui, 0.0, 0.0, self.size.x, self.size.y);
  }
}

// ── Small tree helpers ────────────────────────────────────────────────

fn container(
  layout: Layout,
  padding: f32,
  style: BoxStyle,
  children: Vec<Widget>,
) -> Widget {
  let mut w = Widget::container();
  if let Widget::Container {
    layout: l,
    padding: p,
    style: s,
    children: c,
    ..
  } = &mut w
  {
    *l = layout;
    *p = padding;
    *s = style;
    *c = children;
  }
  w
}

fn find_widget<'a>(w: &'a Widget, id: &str) -> Option<&'a Widget> {
  if w.id() == Some(id) {
    return Some(w);
  }
  match w {
    Widget::Container { children, .. } => {
      children.iter().find_map(|c| find_widget(c, id))
    }
    _ => None,
  }
}

fn find_widget_mut<'a>(w: &'a mut Widget, id: &str) -> Option<&'a mut Widget> {
  if w.id() == Some(id) {
    return Some(w);
  }
  match w {
    Widget::Container { children, .. } => {
      children.iter_mut().find_map(|c| find_widget_mut(c, id))
    }
    _ => None,
  }
}

// ── Headless render ───────────────────────────────────────────────────

fn render_png(path: &str, modal: bool) -> anyhow::Result<()> {
  use gloomy_core::{HeadlessConfig, HeadlessRenderer};
  let (w, h) = (1100u32, 760u32);
  let mut chat = Chat::new(Vec2::new(w as f32, h as f32));
  chat.start_reply();
  chat.stream(640);
  // Type a draft into the composer, select a word.
  let mut clip = gloomy_core::clipboard::MemoryClipboard::new();
  let draft = "Nice. Does the composer grow while I keep typing? This \
               question is long on purpose, so that it wraps onto a second \
               line and the box gets taller. Up to ten lines, then it \
               scrolls inside, with a thin scrollbar on the right.";
  for c in draft.chars() {
    chat.input(&InputEvent::typed(c), &mut clip);
  }
  for _ in 0..3 {
    chat.input(
      &InputEvent::key(gloomy_core::Key::Left, Modifiers::CTRL_SHIFT),
      &mut clip,
    );
  }
  chat.toasts.push("**planner** is writing a reply", ToastKind::Info, 10.0);
  if modal {
    chat.confirm_close = Some(1);
  }
  chat.layout();
  let mut overlay = chat.overlay();
  let mut r = HeadlessRenderer::new(HeadlessConfig {
    width: w,
    height: h,
    force_fallback_adapter: true,
    ..Default::default()
  })?;
  eprintln!("adapter: {}", r.adapter_info().name);
  let image = r.render_with_overlay(
    &mut chat.ui,
    overlay.as_mut(),
    Some(&chat.interaction),
    None,
  )?;
  image.save(path)?;
  println!("{path}");
  Ok(())
}

// ── Window ────────────────────────────────────────────────────────────

fn run_window() -> anyhow::Result<()> {
  use gloomy_app::GloomyApp;
  use std::cell::RefCell;
  use std::rc::Rc;
  use std::time::Instant;
  use winit::event::{ElementState, MouseScrollDelta};

  struct State {
    chat: Chat,
    clipboard: Box<dyn Clipboard>,
    mods: winit::keyboard::ModifiersState,
    started: Instant,
    last_frame: Instant,
  }
  let state = Rc::new(RefCell::new(State {
    chat: Chat::new(Vec2::new(1100.0, 760.0)),
    clipboard: Box::new(gloomy_core::clipboard::SystemClipboard::new()),
    mods: Default::default(),
    started: Instant::now(),
    last_frame: Instant::now(),
  }));
  let (s1, s2, s3, s4, s5, s6, s7) = (
    state.clone(),
    state.clone(),
    state.clone(),
    state.clone(),
    state.clone(),
    state.clone(),
    state.clone(),
  );

  GloomyApp::new()
    .with_title("gloomy chat demo")
    .with_size(1100, 760)
    .on_draw(move |win, ctx| {
      let mut st = s1.borrow_mut();
      let dt = st.last_frame.elapsed().as_secs_f32();
      st.last_frame = Instant::now();
      let size = win.renderer.size();
      let chat = &mut st.chat;
      chat.size = size;
      chat.stream(3);
      chat.toasts.tick(dt);
      gloomy_core::tick(&mut chat.ui, dt);
      chat.layout();
      let bg = chat.theme.colors.background;
      win.renderer.set_clear_color(bg.0 as f64, bg.1 as f64, bg.2 as f64, 1.0);
      gloomy_core::render_ui(
        &chat.ui,
        &mut win.renderer,
        ctx.device,
        ctx.queue,
        Some(&chat.interaction),
        None,
      );
      if let Some(mut layer) = chat.overlay() {
        compute_layout(&mut layer, 0.0, 0.0, size.x, size.y);
        gloomy_core::ui::render_overlay(
          &layer,
          &mut win.renderer,
          ctx.device,
          ctx.queue,
          Some(&chat.interaction),
        );
      }
    })
    .on_modifiers_changed(move |_, m| s2.borrow_mut().mods = m.state())
    .on_keyboard_input(move |win, ev| {
      let mut st = s3.borrow_mut();
      let mods = st.mods;
      if let Some(ev) = InputEvent::from_winit(&ev, mods) {
        let State { chat, clipboard, .. } = &mut *st;
        chat.input(&ev, clipboard.as_mut());
      }
      win.window.request_redraw();
    })
    .on_ime(move |_, ime| {
      let mut st = s4.borrow_mut();
      if let Some(ev) = InputEvent::from_winit_ime(&ime) {
        let State { chat, clipboard, .. } = &mut *st;
        chat.input(&ev, clipboard.as_mut());
      }
    })
    .on_cursor_move(move |_, x, y| {
      let mut st = s5.borrow_mut();
      let pos = Vec2::new(x, y);
      let chat = &mut st.chat;
      chat.interaction.update_mouse(pos);
      let layer = chat.overlay();
      let hit = layer
        .as_ref()
        .and_then(|l| {
          hit_test(l, pos, Some(&chat.interaction)).map(|h| h.action)
        })
        .or_else(|| {
          hit_test(&chat.ui, pos, Some(&chat.interaction)).map(|h| h.action)
        });
      chat.interaction.hovered_action = hit;
      handle_pointer_event(
        &chat.ui,
        &mut chat.interaction,
        PointerEvent::Move { pos },
      );
    })
    .on_mouse_input(move |_, state, _button| {
      let mut st = s6.borrow_mut();
      let now = st.started.elapsed().as_millis() as u64;
      let mods = Modifiers::from_winit(st.mods);
      let chat = &mut st.chat;
      let pos = chat.interaction.mouse_pos;
      if state == ElementState::Pressed {
        chat.interaction.set_pressed(true);
        if let Some(action) = chat.interaction.hovered_action.clone() {
          if chat.action(&action) {
            return;
          }
        }
        if chat.confirm_close.is_none() {
          handle_pointer_event(
            &chat.ui,
            &mut chat.interaction,
            PointerEvent::Down { pos, mods, time_ms: now },
          );
        }
      } else {
        chat.interaction.set_pressed(false);
        handle_pointer_event(
          &chat.ui,
          &mut chat.interaction,
          PointerEvent::Up { pos },
        );
      }
    })
    .on_scroll(move |_, delta, _| {
      let mut st = s7.borrow_mut();
      let chat = &mut st.chat;
      let dy = match delta {
        MouseScrollDelta::LineDelta(_, y) => -y * 48.0,
        MouseScrollDelta::PixelDelta(p) => -p.y as f32,
      };
      let pos = chat.interaction.mouse_pos;
      scroll_at(&mut chat.ui, &mut chat.interaction, pos, Vec2::new(0.0, dy));
    })
    .run()
}

fn main() -> anyhow::Result<()> {
  let args: Vec<String> = std::env::args().skip(1).collect();
  if let Some(i) = args.iter().position(|a| a == "--png") {
    let path = args.get(i + 1).map(String::as_str).unwrap_or("chat_demo.png");
    return render_png(path, args.iter().any(|a| a == "--modal"));
  }
  run_window()
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn sending_appends_and_reply_streams_to_completion() {
    let mut chat = Chat::new(Vec2::new(900.0, 700.0));
    let mut clip = gloomy_core::clipboard::MemoryClipboard::new();
    for c in "hello".chars() {
      chat.input(&InputEvent::typed(c), &mut clip);
    }
    chat.input(
      &InputEvent::key(gloomy_core::Key::Enter, Modifiers::NONE),
      &mut clip,
    );
    assert_eq!(chat.messages[3].text, "hello");
    assert!(chat.messages[4].streaming);
    for _ in 0..1000 {
      chat.stream(7);
      chat.layout();
    }
    assert!(!chat.messages[4].streaming);
    assert_eq!(chat.messages[4].text, REPLY);
    assert!(!chat.toasts.is_empty());
  }

  #[test]
  fn shortcuts_switch_tabs_and_open_the_dialog() {
    let mut chat = Chat::new(Vec2::new(900.0, 700.0));
    let mut clip = gloomy_core::clipboard::MemoryClipboard::new();
    chat.input(
      &InputEvent::key(gloomy_core::Key::Tab, Modifiers::CTRL),
      &mut clip,
    );
    assert_eq!(chat.tab_bar_mut().map(|(_, s)| *s), Some(1));
    chat.input(
      &InputEvent::key(gloomy_core::Key::char('w'), Modifiers::CTRL),
      &mut clip,
    );
    assert_eq!(chat.confirm_close, Some(1));
    assert!(chat.action("dialog:close"));
    assert_eq!(chat.tab_bar_mut().map(|(t, _)| t.len()), Some(3));
  }
}
