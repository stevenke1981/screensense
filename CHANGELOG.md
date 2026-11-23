# Changelog

All notable changes to this project are documented in this file. The format
follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and the
project uses [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## 0.3.0

Release version: `0.3.0` (tag target: `v0.3.0`). Not yet published: publishing is
the owner's decision (see [docs/ROADMAP-PRO.md](docs/ROADMAP-PRO.md)).

ScreenSense 0.3.0 turns the optional control window into the front end of the
program: a first-run guide, a browsable history, a privacy rule editor, agent
connection and settings, all with the privacy rules of 0.2.0 unchanged.

### Added

- **First-run guide** (`crates/gui/src/wizard.rs`, six steps): welcome, what is
  recorded and what never is, a per-program choice, a text-recognition check, an
  agent connection step and a summary. Skippable at any point, re-openable from
  Settings. It writes nothing itself: the answers become `edit::Edit` values saved
  through the same validated, atomic, confirmed path as the Privacy page.
  "Full" writes no rule; "Title only" and "Not at all" add to the additive lists.
  A program the configuration already restricts is shown with that restriction.
- **History page**: search over already-redacted text, a program filter, a time
  range, `(ts, id)` paging through a virtualised list, "load more", delete one
  record, delete everything from one program, and export to JSON or Markdown. Each
  row is re-checked against the current rules before it is shown.
- **Privacy rule editor** with a live preview of what a sample text would be
  stored as, four rule kinds, a "drop the whole frame" switch, and removal that
  removes what the list showed.
- **Scheduled pauses** (`[privacy] schedule`): `HH:MM`–`HH:MM` windows with
  optional weekdays, including windows across midnight. A schedule only pauses: it
  never writes `control.paused_until`, cannot shorten a manual pause, and is
  outside `rules_hash`, so adding one purges no history.
- **Retention settings** in the window, applied with an immediate sweep.
- **Agents page**: Claude Code, Codex CLI, Gemini CLI and OpenCode with their
  state, the exact entry previewed before writing, a backup before writing,
  restore of the newest backup (itself reversible), disconnect, and a connection
  test that starts a real `screensense mcp` and counts its tools.
- **Settings page**: theme, sign-in behaviour, the update check and a way to run
  the guide again. The update check asks GitHub Releases for the newest tag only;
  it never downloads or runs anything, and it is the only network call in the
  workspace.
- **A local error log** (`<data>/crash.log`) for the window: fixed event names
  plus a detail that has had its values removed (quoted strings, whole paths, long
  tokens and all non-ASCII text), rotating at 256 KiB. It cannot carry screen
  content by construction.
- `docs/PERFORMANCE.md` with measured cost: away 0.00 % of one core and 24.9 MB,
  steady 1.0 % and 43.8 MB, worst case 35 % and 44.4 MB, with the script that
  produced the numbers.
- `platform::running_apps()`: the programs with a window right now
  (`EnumWindows` on Windows, `_NET_CLIENT_LIST` on X11), names only.
- `store::frames_page_filtered`, `frames_count`, `frames_apps`, `forget_app`,
  `errors_count_for_app`.
- **`screensense forgive`** and a "Forget the marks…" action on the Data page:
  forget the persistent "this window was sensitive" marks, which until now could
  only be removed by deleting the data directory. It asks first, it is the only
  action that widens what is recorded, and the history the marks already deleted
  is not restored.
- **Masked image viewer** on the History page: the stored JPEG opens in the window
  (the copy whose masked words are blacked out in the picture), with a refusal to
  follow a path outside the data directory and an explanation when retention has
  already removed the file.
- **Summary page**: total time in front, windows visited, errors seen, the busiest
  hour and time per program as a labelled bar list, for today, yesterday or the
  last seven days. Hidden windows are counted together and never named.
- **Theme**: light, dark or follow the system, stored as `gui.theme`.
- **Portable copy**: a `portable` (or `portable.txt`) marker next to the
  executable keeps the database, images, logs and configuration in that directory
  instead of the user's profile. `scripts/package-portable.ps1` builds the
  `ScreenSense-<version>-windows-x64-portable.zip` release asset and verifies the
  marker before writing it.
- `edit` (comment-preserving configuration edits: apps, title patterns, text
  rules, schedules, retention, language, images) and `strings` (the interface
  string table) in `screensense-core`; `store::usage_by_app` and
  `spans_ended_between` for the summary.

### Changed

- The window has nine pages: Summary, Overview, History, Capture, Privacy,
  Agents, Settings, Diagnose and Data. The raw TOML editor moved to Settings; the rule
  editor, schedule and retention are on Privacy.
- Every interface string comes from `crates/core/src/strings.rs`. The GUI's build
  script generates the Slint bridge from that table, so the Slint file contains no
  user-visible text and a translation is a one-file change.
- `screensense-gui --verify-ui` / `--verify-native` render 21 screenshots
  (both languages, every page, all six guide steps) and check the string table
  against the window, history paging/search/deletion/export, the privacy editor
  and schedule, agent install/restore/removal and the live MCP connection test.
  The update check runs only with `SCREENSENSE_VERIFY_NETWORK=1`.

### Changed

- A purge that changes nothing is quiet: the daemon skips the log line and
  `screensense purge` answers in one sentence instead of printing a column of
  zeroes. A purge that removes something still logs every count.

### Fixed

- **Six defects an independent acceptance review found (P1-01…06), each with a
  regression test:**
  - the release build's daemon could not start (`0x80070057`) because the handle
    list was registered with a pointer into a temporary array; and the test that
    "covered" it never checked that it spawned anything.
  - `status` reported a stopped sensor as `running (pid 0)`.
  - the Inno Setup script did not compile: INI-style `;` comments inside the
    Pascal `[Code]` block. Silent uninstall no longer prompts, and a failed data
    deletion is reported instead of claimed.
  - the GUI's History, masked image, export and Summary read the store directly,
    bypassing the privacy-cleanup gate; they now share one `gate::Gate`.
  - a scheduled pause still let the shell integration store commands, and nothing
    reported the schedule; `App::paused_now` now answers for both, and the
    heartbeat, `status`, digest and window all say "paused by your schedule".
  - `privacy.unknown_browser = "full"` could widen a browser with an unknown
    private state to Full; the value is now a configuration error, and
    `doctor --capture` asks for the OCR engine before capturing.
  - history delete never ran (the confirmation had no branch), "load more"
    re-read page one, the program filter missed older rows, and the export held
    only the visible page.

- **`screensense-gui --lang en --help` was rejected as an unknown argument.** The
  help and version flags were only recognised in the first position, and
  `--verify-ui` only checked the argument right after it. Options are now accepted
  in any order, an unknown option still fails, and the usage text lists everything.
- **The language button did nothing and the default was inverted.** Clicking the
  globe only flipped a flag nobody read, and `--lang en` selected Traditional
  Chinese while `--lang zh` selected English. The window now starts in Traditional
  Chinese (or in English with `--lang en` / `language = "en"`) and the globe
  re-renders every string immediately; the verification run asserts both
  directions through the same function the button calls.

- **`daemon start` could hang its caller on Windows.** The detached daemon
  inherited every inheritable handle of the process that started it, including a
  pipe a shell or agent had opened to read its output, so the caller never saw
  end-of-file. It is now created with `CreateProcessW` and an explicit
  `PROC_THREAD_ATTRIBUTE_HANDLE_LIST` naming only its three standard handles.
  `crates/platform/tests/detached_stdio.rs` fails on the old behaviour and passes
  in about 14 ms on the new one.
- `max_images_mb` was written as a float by the settings editor, which made the
  whole configuration unreadable; it is an integer setting and is written as one.
- Removing a text rule matched a differently rendered string than the list showed.
- An action that changed several settings at once failed on its second write
  because the editor's baseline was stale.
- `cargo clippy` on clippy 1.99 flagged a `const` thread-local initialiser as
  "not const"; the workspace documents the allowance.

### Verification

Linux X11 end-to-end, the Windows fixture tests and the GUI verification keep the
coverage described in [docs/GUI.md](docs/GUI.md) and
[docs/WINDOWS-VERIFICATION.md](docs/WINDOWS-VERIFICATION.md). New in 0.3.0:

- Windows 11 x64, 144 DPI: `cargo test --workspace` (103 CLI unit, 40 CLI
  integration, 391 core, 75 GUI and 32 platform tests), both opt-in native Windows
  fixtures, `doctor --capture` against an owned fixture window, a full sensor run
  against an owned fixture window (`scripts/verify-daemon.ps1`), the installer
  script's uninstall question, and the measured performance above.
- The Windows capture/OCR checks still cover only synthetic, process-owned
  windows. Real applications, private-browser UI Automation, toast notifications
  and a live agent session remain unverified (see `docs/WINDOWS-VERIFICATION.md`).

## 0.2.0

Release version: `0.2.0` (tag target: `v0.2.0`).

### Added

- `screensense-gui` (GPL-3.0-only): compact Slint window with a custom title
  bar, SVG icon set, light/dark themes, status card with pause controls,
  stored-history tiles and five tabbed pages (overview, capture, settings,
  diagnostics, stored data).
- Notification-area icon (Slint `SystemTrayIcon`): minimise to tray, restore
  by clicking the icon, tray menu with show, pause, clear pause (confirmed in
  the window) and quit; `--minimized` starts in the tray.
- Single instance per session: named mutex
  `ScreenSenseGui-917fbe92-1d22-4f87-af47-e143e7eca3dd`; a second start wakes
  the running window. New `screensense_platform::acquire_instance` and
  `post_to_other_instance`.
- Windows Inno Setup installer attached to the GitHub release, with an
  optional "start in the notification area at sign-in" task (GUI only, never
  the daemon), a launch checkbox and `AppMutex`.

### Changed

- GUI upgraded from Slint 1.15.1 to 1.18.1; the GUI crate needs Rust 1.92
  (the rest of the workspace keeps 1.89; CI checks both).
- Release GUI builds use the Windows GUI subsystem (no console window).
- Upstream dependency notices re-collected for the new dependency graph.

## 0.1.0

Release version: `0.1.0` (tag target: `v0.1.0`).

Verification on runtime-review candidate `b0b01e715cb9e07b64c6f1f85ade40242f574e45` included 100 CLI unit tests, 38 CLI integration tests, 342 core tests and 30 platform tests. Two opt-in native Windows tests also passed separately: owned synthetic-window capture plus OCR, and memory-only OCR. Windows CI passed its clippy, test and smoke jobs; Linux format, clippy, tests and Xvfb backend/daemon/doctor capture end-to-end passed; the Rust 1.89 MSRV job passed. This is candidate evidence; the final release commit and its CI/archive checks are identified by the SHA in `BUILD-INFO.txt`.

The Windows archive is unsigned. The optimized Windows ZIP passed fresh-extraction CLI/MCP smoke checks on the build host, including no-screen doctor, synthetic record/commands, MCP initialize/list/call, pause extension, purge retention and invalid-regex diagnostics; this was not a clean-OS test. Windows fixture results demonstrate only those synthetic test paths. They do not verify real applications, private-browser UI Automation, toast notifications, shell profile execution or live agent integration. PowerShell shell-init parsing was checked under Windows PowerShell 5.1 and PowerShell 7; hooks were not installed or exercised. macOS and Wayland screen observation are unsupported.

### Added

- One binary, `screensense`, in a three-crate workspace: `screensense-core`
  (policy and storage, no OS code), `screensense-platform` (OS backends) and
  the `screensense` CLI.
- Background daemon (`daemon run`, `start`, `stop`, `restart`, `status`) with a
  sensor, a capture and a housekeeping thread. It tracks the foreground window,
  looks at it with an adaptive interval (3 s backing off to 30 s while nothing
  changes), runs OCR and stores redacted text and an optional pixel-redacted
  JPEG. A user with no keyboard or mouse input for 2 minutes counts as idle.
  Without an OCR engine nothing is captured.
- The daemon re-reads the config file about every 2 seconds and applies new
  settings and privacy rules without a restart (a new OCR engine setting needs
  `daemon restart`). `daemon start` writes `daemon.log` in the data directory;
  the log holds no screen text.
- Command line: `status` (exit code 3 when the sensor is not running), `now`,
  `recent`, `errors`, `commands`, `search`, `text`, `shot`, `stream`, `hook`,
  `mcp`, `setup`, `shell-init`, `pause`, `resume`, `purge`, `sweep`, `analyze`,
  `insights`, `config path|show|init|check`, `autostart on|off|status`,
  `doctor [--capture]`, and the hidden `record` command that the shell snippet
  calls after each command. Global options: `--data-dir`, `--config`, `--lang`.
- `doctor --capture` captures the foreground window once and reports how the
  privacy rules classify it and what the OCR read, without storing anything. It
  prints the window title only for windows recorded in full.
- Platform backends: Windows (window capture, `Windows.Media.Ocr`, UI
  Automation private-browsing probe, toast notifications, sign-in autostart),
  Linux/X11 (pure-Rust X11 connection, the `tesseract` command for OCR,
  `notify-send`, XDG autostart) and a null backend for everything else,
  including Wayland sessions without XWayland.
- SQLite storage in WAL mode with FTS5 trigram search over recognised text,
  and retention for images, frame text, timeline and insights.
- Privacy rules: three tiers (full, title only, hidden); built-in app and
  title lists; content checks that drop a frame (API keys and tokens, private
  keys, JWTs, card numbers with Luhn, ROC national IDs with checksum,
  sensitive keywords); soft redaction of e-mail addresses, phone numbers,
  database URLs and secret command-line flags in both text and pixels;
  additive user rules; unknown browser private-mode state means title only.
- Retroactive purge: when the rule set changes (at daemon start, after config changes (checked about every 2 seconds), or on `screensense purge`), stored history is
  re-checked and what would no longer be recorded is deleted, image files
  included. A window found sensitive from its content is remembered across
  restarts; `purge --all` keeps those marks.
- Error detection from screen text and from shell exit codes, deduplicated and
  scored.
- Digest for AI agents inside a random per-call fence, with sanitised content,
  an estimated-token budget and per-conversation delta mode (after the first
  full block only what changed is sent, nothing when nothing changed).
- Stdio MCP server (`screensense mcp`) with the tools `screen_now`,
  `screen_timeline`, `screen_errors`, `screen_search`, `screen_text`,
  `screen_commands`, `screen_pause` (there is no MCP resume tool).
- `screensense setup` for Claude Code (prompt hook and `/screen` skill), Codex
  CLI and Gemini CLI (prompt hooks) and OpenCode (MCP entry), with backups and
  atomic writes.
- Opt-in shell integration for bash, zsh, fish and PowerShell that records
  each command with exit code, directory and duration.
- Optional analyzer that sends recent context to a model server on the same
  machine (Ollama or OpenAI-compatible). Off by default; loopback only unless
  `analyzer.allow_remote` is set.
- English and Traditional Chinese output.
- A CI workflow (Linux: format, clippy, tests and Xvfb end-to-end; Windows:
  clippy, tests and smoke steps; a minimum-Rust-version check), a release
  workflow that builds archives with a `SHA256SUMS` file, and `install.sh` /
  `install.ps1`. CI for the runtime-review candidate passed. The optimized Windows ZIP also
  passed fresh-extraction CLI/MCP smoke checks on the build host, not a clean OS.
