# Changelog

All notable changes to Gloomy are listed here, newest first. Gloomy is in early development and has no releases yet, so everything is under "Unreleased". Entries marked **Breaking** need changes in programs that use Gloomy.

## Unreleased

### Added

- Keyboard shortcuts for applications: bind key combinations such as `ctrl+k` or `shift+tab` to named actions with `Shortcuts` and look up which action a key press means.
- Copy and paste can use the system clipboard on Linux (X11 and Wayland), Windows and macOS when Gloomy is built with the `clipboard` feature. Without it, an in-memory clipboard keeps copy and paste working inside the application.
- A new built-in color theme, "Psychotropic": a near-black dark theme with warm khaki accents that matches the psychotropic.nvim editor colorscheme. It is available in code and as `themes/psychotropic.ron`.
- Colors can be written as the usual hex codes (`#f9cb52`) with `srgb_hex`, which converts them so they appear exactly as in design tools and editors.
- Bold, italic and monospace text. Gloomy now ships the complete Liberation Sans family and Liberation Mono, so `<b>`, `<i>` and the new `<code>` tag in rich text really change the font. The new `<strike>` tag crosses text out.
- Screenshots can be pinned to a specific graphics adapter with the `WGPU_ADAPTER_NAME` environment variable (for example `llvmpipe`), so they look identical on every machine.

### Changed

- The built-in font was always Liberation Sans, although the file was named "Inter". The file now carries its real name and its license is included.
- Text inside scrolling areas whose size changes often (such as a growing text box) no longer uses more and more graphics memory.

### Fixed

- Email fields with the `Email` validation rule now accept valid addresses. Before, the rule's pattern was itself invalid, so every email address was reported as an error.
