//! Opening links in the user's browser, when the application asks.
//!
//! Gloomy never opens anything by itself. A click on a link in a
//! `Markdown` widget is reported as the action `"{id}:link:{url}"`
//! (split it with `markdown::parse_link_action`); the application then
//! decides, and may call [`open_url`]. Text in a chat comes from a
//! language model or another person, so `open_url` only accepts web and
//! mail links unless told otherwise.

use std::process::{Command, Stdio};

/// URL schemes [`open_url`] accepts.
pub const DEFAULT_SCHEMES: &[&str] = &["http", "https", "mailto"];

/// Why a link was not opened.
#[derive(Debug)]
pub enum OpenUrlError {
  /// The URL has no scheme, or one that is not allowed.
  SchemeNotAllowed(String),
  /// The URL contains whitespace or control characters.
  Malformed(String),
  /// The system's opener could not be started.
  Spawn(std::io::Error),
}

impl std::fmt::Display for OpenUrlError {
  fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
    match self {
      OpenUrlError::SchemeNotAllowed(u) => {
        write!(f, "links of this kind are not opened: {u}")
      }
      OpenUrlError::Malformed(u) => write!(f, "not a valid link: {u}"),
      OpenUrlError::Spawn(e) => write!(f, "could not start the browser: {e}"),
    }
  }
}

impl std::error::Error for OpenUrlError {}

/// The scheme of `url` (`"https"` for `https://...`), lowercased, if it
/// has a valid one.
pub fn scheme(url: &str) -> Option<String> {
  let (scheme, _) = url.split_once(':')?;
  let mut chars = scheme.chars();
  let first = chars.next()?;
  let valid = first.is_ascii_alphabetic()
    && chars.all(|c| c.is_ascii_alphanumeric() || "+-.".contains(c));
  valid.then(|| scheme.to_ascii_lowercase())
}

/// Checks `url` against `schemes` and for characters that have no place
/// in a link.
pub fn check_url(url: &str, schemes: &[&str]) -> Result<(), OpenUrlError> {
  if url.chars().any(|c| c.is_whitespace() || c.is_control()) {
    return Err(OpenUrlError::Malformed(url.to_string()));
  }
  match scheme(url) {
    Some(s) if schemes.iter().any(|a| a.eq_ignore_ascii_case(&s)) => Ok(()),
    _ => Err(OpenUrlError::SchemeNotAllowed(url.to_string())),
  }
}

/// The command that opens `url` with the system's default handler:
/// `xdg-open` on Linux and the BSDs, `open` on macOS, and the URL
/// protocol handler on Windows (without going through a shell, so
/// characters such as `&` in the URL are passed on unchanged). Returned
/// unstarted, so tests can look at it.
pub fn open_command(url: &str) -> Command {
  let mut cmd = if cfg!(target_os = "windows") {
    let mut c = Command::new("rundll32.exe");
    c.arg("url.dll,FileProtocolHandler");
    c
  } else if cfg!(target_os = "macos") {
    Command::new("open")
  } else {
    Command::new("xdg-open")
  };
  cmd.arg(url);
  cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
  cmd
}

/// Opens `url` in the default browser or mail program, if its scheme is
/// one of [`DEFAULT_SCHEMES`]. Returns once the opener has started; it
/// does not wait for the browser.
pub fn open_url(url: &str) -> Result<(), OpenUrlError> {
  open_url_with_schemes(url, DEFAULT_SCHEMES)
}

/// Like [`open_url`], with an explicit list of allowed schemes.
pub fn open_url_with_schemes(
  url: &str,
  schemes: &[&str],
) -> Result<(), OpenUrlError> {
  check_url(url, schemes)?;
  let mut child = open_command(url).spawn().map_err(OpenUrlError::Spawn)?;
  // Reap the opener when it exits, so it does not linger as a zombie.
  std::thread::spawn(move || {
    let _ = child.wait();
  });
  Ok(())
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn schemes_are_parsed_and_checked() {
    assert_eq!(scheme("https://example.com"), Some("https".into()));
    assert_eq!(scheme("MAILTO:a@b.c"), Some("mailto".into()));
    assert_eq!(scheme("no scheme here"), None);
    assert_eq!(scheme("1http://x"), None);
    assert!(
      check_url("https://example.com/a?b=1&c=2", DEFAULT_SCHEMES).is_ok()
    );
    assert!(check_url("mailto:someone@example.com", DEFAULT_SCHEMES).is_ok());
    for bad in [
      "file:///etc/passwd",
      "javascript:alert(1)",
      "-help",
      "relative/path",
      "ssh://host",
    ] {
      assert!(
        matches!(
          check_url(bad, DEFAULT_SCHEMES),
          Err(OpenUrlError::SchemeNotAllowed(_))
        ),
        "{bad}"
      );
    }
    assert!(matches!(
      check_url("https://a b", DEFAULT_SCHEMES),
      Err(OpenUrlError::Malformed(_))
    ));
    assert!(check_url("ssh://host", &["ssh"]).is_ok());
  }

  #[test]
  fn refused_links_never_start_a_process() {
    // A refused scheme fails before anything is spawned.
    assert!(open_url("file:///tmp/x").is_err());
    assert!(open_url("not a link").is_err());
  }

  #[test]
  fn open_command_passes_the_url_as_one_argument() {
    let url = "https://example.com/?q=a&b=c";
    let cmd = open_command(url);
    let args: Vec<_> = cmd.get_args().map(|a| a.to_owned()).collect();
    assert_eq!(args.last().map(|a| a.to_str().unwrap()), Some(url));
    let program = cmd.get_program().to_str().unwrap().to_string();
    if cfg!(target_os = "linux") {
      assert_eq!(program, "xdg-open");
      assert_eq!(args.len(), 1);
    }
  }
}
