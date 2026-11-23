# ScreenSense v0.3.0

ScreenSense is an opt-in local screen context tool for coding workflows. It records
a privacy-filtered history of the foreground window and its text locally, and hands
a short digest to AI coding agents through a prompt hook or a seven-tool stdio MCP
server. Recording, agent setup, autostart and shell-command capture are separate
steps the user takes explicitly.

v0.2.0 gave the project a small Slint window. v0.3.0 turns that window into the
front end, without changing a single privacy rule: the daemon, digest, MCP server
and shell integration behave as they did.

**Not yet published.** Publishing is the owner's decision; see
[ROADMAP-PRO.md](ROADMAP-PRO.md). Everything below is built and verified locally.

## What changed

- **First-run guide.** Six steps: welcome, what is recorded and what never is, a
  per-program choice, a text-recognition check, connecting your AI tools, and a
  summary. Any step can be skipped and the guide can be run again from Settings. It
  writes nothing until you confirm, and its answers only ever *add* protection:
  choosing "Full" writes no rule at all, and a program the configuration already
  restricts is shown with that restriction.
- **History page.** Search over already-masked text, a program filter, a time range
  and a virtualised list with "load more". Open the masked image of a row, delete
  one record, delete everything from one program, or export to JSON or Markdown.
  Rows the current rules no longer allow are not shown.
- **Privacy page.** A rule editor (four rule kinds, a replacement, a "drop the whole
  frame" switch) with a live preview of what a sample text would be stored as, the
  configured rules with a remove button, scheduled pauses, and retention limits.
  The raw TOML editor moved to Settings.
- **Scheduled pauses.** `[privacy] schedule` holds `HH:MM`–`HH:MM` windows with
  optional weekdays, including windows across midnight. A schedule only pauses: it
  never writes `control.paused_until`, so it cannot shorten a manual pause, and it
  is outside the rules hash, so adding one purges no history.
- **Agents page.** Claude Code, Codex CLI, Gemini CLI and OpenCode with their state,
  the exact entry previewed before writing, a backup first, restore of the newest
  backup, disconnect, and a connection test that starts a real `screensense mcp`.
- **Summary page.** Time in front, windows visited, errors seen, the busiest hour,
  and time per program for today, yesterday or the last seven days. Hidden windows
  are counted together and never named.
- **Settings page.** Theme (light, dark, follow the system), sign-in behaviour, the
  raw TOML file, and an update check that asks GitHub Releases for the newest tag
  and never downloads or runs anything.
- **`screensense forgive`** and "Forget the marks…" on the Data page: forget the
  persistent "this window was sensitive" marks, which before could only be removed
  by deleting the data directory. It asks first, it is the only action that widens
  what is recorded, and the history those marks already deleted is not restored.
- **Portable copy.** `ScreenSense-<version>-windows-x64-portable.zip` holds both
  programs and a `portable` marker; while the marker is there, the database, masked
  images, logs and configuration stay in the extracted folder instead of your
  profile. It does not start at sign-in and makes no Start Menu entry.
- **One string table.** Every interface string lives in
  `crates/core/src/strings.rs`, in both languages. The Slint file has no text of its
  own; the build generates the bridge, and the verification run compares every
  drawn slot against the table.
- **A local error log** (`<data>/crash.log`) that cannot carry screen content: fixed
  event names plus a detail with its values removed, rotating at 256 KiB.
- **Installer:** uninstall now asks whether to keep your history, configuration and
  logs, defaulting to keep.
- Measured cost, with the script that produced it, in
  [PERFORMANCE.md](PERFORMANCE.md): away 0.00 % of one core and 24.9 MB, steady
  1.0 % and 43.8 MB, worst case 35 % and 44.4 MB.

## Fixed

- **`daemon start` could hang its caller on Windows.** The detached daemon inherited
  every inheritable handle of the process that started it, including a pipe a shell
  or agent had opened to read its output, so the caller never saw end-of-file.
- `max_images_mb` was written as a float, which made the whole configuration
  unreadable.
- Removing a text rule matched a differently rendered string than the list showed.
- An action that changed several settings at once failed on its second write.
- A purge that changed nothing filled the log with zeroes; it is now quiet.
- A window that once showed a secret was title-only forever with no way out.

## Verification

Workspace format, clippy and tests on Windows 11 x64 at 144 DPI (103 CLI unit, 40
CLI integration, 391 core, 75 GUI and 32 platform tests), both opt-in native
Windows fixtures (synthetic `PrintWindow` capture plus Windows OCR, and memory-only
OCR), `doctor --capture` and a full sensor run against owned fixture windows, the
GUI's isolated `--verify-ui` run (27 rendered screenshots, every page in both
languages, all six guide steps), the portable ZIP extraction check, and the
performance measurement. Linux/X11 coverage is the Xvfb end-to-end suite described
in [GUI.md](GUI.md) and [WINDOWS-VERIFICATION.md](WINDOWS-VERIFICATION.md).

## Requirements and limits

- **Windows 10/11 x64:** the ZIP's CLI needs the Microsoft Visual C++ v14 x64
  runtime (`VCRUNTIME140.dll`); if missing, install the
  [official x64 Redistributable](https://aka.ms/vc14/vc_redist.x64.exe) (see
  Microsoft's [supported versions](https://learn.microsoft.com/en-us/cpp/windows/latest-supported-vc-redist?view=msvc-170)).
  The installer's binaries use a static CRT and need no runtime. Windows OCR needs
  an installed OCR language. Archives and installer are unsigned.
- **Linux x86_64 / X11:** needs a compatible glibc, an X11 session with `DISPLAY`,
  and `tesseract` with the language data you want. Wayland screen observation is
  unsupported; the window still runs.
- macOS screen observation is unsupported. Linux/X11 private-browsing state is
  unknown, so browsers are title-only there by default.
- Each release archive includes `LICENSES/index.json` and the collected upstream
  licence texts for that archive's dependency set, including build and development
  dependencies. It is not an exact runtime-linked inventory.
- **Not verified:** capture and OCR in real applications (Chrome, Edge, VS Code,
  Windows Terminal, UWP), covered or minimised windows, other DPI scales and 4K,
  the browser private-mode UI Automation probe against a real browser, toast
  notifications, PowerShell hooks in a live profile, a live agent session, and the
  installer's uninstall question clicked through by hand. Every capture measurement
  used a window the test created itself.
- SQLite and JPEG data are not encrypted; regex and OCR filters are best effort, not
  security guarantees; SQLite/FTS/WAL cleanup is not forensic erasure from SSDs or
  backups. Sensitive-window marks do not expire, but they can now be cleared
  explicitly. Quoted executable paths remain a PowerShell hook syntax limitation.

Before publication the release workflow requires same-commit CI and Windows/Linux
archive smoke checks. The final commit SHA is recorded in `BUILD-INFO.txt`; review
the release body and evidence against that commit.

## Windows packaging

The release attaches three unsigned Windows assets:

- `ScreenSense-<version>-<commit>-windows-x64-setup.exe` — per-user Inno Setup
  installer with the CLI and the GUI, plus its `.sha256` and `.build.json`
  provenance. Optional wizard items: a desktop shortcut and starting the GUI in the
  notification area at sign-in (tray only, never starts recording). Setup and
  uninstall ask you to close a running GUI and never force-close anything. Uninstall
  asks whether to keep your data and defaults to keeping it.
- `ScreenSense-<version>-windows-x64-portable.zip` — both programs plus the
  `portable` marker, with a `.sha256`.
- `screensense-x86_64-pc-windows-msvc.zip` — the CLI archive.

Windows SmartScreen will warn about an unknown publisher; verify the SHA-256 first.
See [WINDOWS-INSTALLER.md](WINDOWS-INSTALLER.md) and `PORTABLE-README.txt` in the
archive.
