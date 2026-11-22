# Roadmap: ScreenSense as a desktop app for ordinary users

This file tracks the work of turning ScreenSense from a CLI-first tool with an
optional control window into a desktop application someone can install and use
without reading a manual. It is written as the work happens: each phase records
what was finished, the verification that was run, and what is still open.

Rules that hold for every phase (from [DESIGN.md](DESIGN.md) and
[../CLAUDE.md](../CLAUDE.md)):

- Raw OCR text and raw pixels exist only in memory inside the capture pipeline.
- Nothing screen-derived is logged, and nothing screen-derived appears outside
  the `<<<DATA …>>>` fence of anything handed to a model.
- Unknown means "do not record".
- User privacy rules are additive; no config file can switch a built-in rule off.
- `hook` and `record` always exit 0 and print nothing but the hook's JSON line.
- No verification runs against the user's real desktop: a capture or daemon test
  only ever looks at a window this repository creates.

## Status

| Phase | State |
|---|---|
| 1. Inventory and Windows verification | done |
| 2. First-run experience | planned |
| 3. History browsing and search | planned |
| 4. One-click agent integration | planned |
| 5. Privacy and security hardening | planned |
| 6. Professional quality | planned |
| 7. Release quality | planned |
| 8. Optional extras | planned |

## Decisions the user has to make

Nothing here blocks the work; these are the items that belong to the owner of
the project rather than to the code.

| Item | Why it needs a decision |
|---|---|
| Signing certificate for the Windows binaries and installer | Buying a certificate (or not) is a purchase. Unsigned binaries keep the "unknown publisher" warning. |
| Publishing a release, pushing tags, uploading to GitHub Releases | Outward-facing and irreversible. The work here stays local; see [RELEASE-NOTES.md](RELEASE-NOTES.md) for the steps. |
| Optional database encryption at rest (DPAPI / SQLCipher) | It changes the file format and needs a recovery story. Phase 5 documents the trade-off and implements the reversible part (see below); choosing full database encryption is the owner's call. |
| Deleting a real user's existing history to test a destructive path | Never done here. Destructive paths are only tested on temporary data directories created by the tests themselves. |
| Paid model backend for the analyzer | The analyzer stays local-only. A cloud backend is a purchase and a privacy change. |

## Phase 1 — Inventory and Windows verification

### What was verified on this machine

Windows 11 x64, 1920x1080 at 144 DPI (scale 1.5), Rust 1.99.

- `cargo build --workspace --locked`, `cargo test --workspace --locked`:
  100 CLI unit tests, 38 CLI integration tests, 344 core tests, 13 GUI tests and
  32 platform tests pass (2 platform tests are opt-in native fixtures).
- The two opt-in native Windows tests pass locally:
  `windows_fixture_capture_and_ocr` (PrintWindow on this process's own
  non-activating window, 885x205, Windows OCR, 7 words) and
  `windows_synthetic_ocr` (GDI bitmap in memory, no screen read).
- `screensense-gui --verify-native` renders its own window and passes all its
  scripted checks on Windows.
- `screensense doctor --capture` against a fixture window created by
  `scripts/verify-fixture.ps1`: captured 1328x439 in 63 ms, OCR found the
  fixture's own lines in 160 ms.
- A full sensor run against `scripts/verify-daemon.ps1`: daemon start, heartbeat,
  foreground-window tracking, capture, OCR, redacted JPEG, `status`, `recent` and
  `daemon stop` all work. The recorded title was the fixture's, and only the
  fixture appeared.
- Autostart registry write, read-back and removal (`autostart on|status|off`).
- `setup` for all four agents against a temporary home directory; the generated
  PowerShell shell snippet parses under PowerShell 5.1.
- Privacy: Chrome is classified "title only" because this machine's private-mode
  state cannot be determined, which is the documented fail-closed behaviour.

### Defects found and fixed

1. **`daemon start` could hang its caller forever (Windows).** The detached
   daemon inherited every inheritable handle of the process that started it,
   including a pipe a shell, script or agent had opened to read `daemon start`'s
   output. The daemon kept that pipe open, so the caller never saw end-of-file
   and waited until it was killed. Fixed in
   `crates/platform/src/win_misc.rs` by creating the daemon with
   `CreateProcessW`, an explicit `PROC_THREAD_ATTRIBUTE_HANDLE_LIST` of exactly
   the three standard handles, and its own inheritable log handle. Verified with
   `daemon start | cat`, `daemon start | head -1`, and from PowerShell.
2. **`cargo clippy` failed on clippy 1.99** for a `const` thread-local initialiser
   that the lint called "not const". Documented as a workspace-level allowance.

### Professional gaps found

These are the items the rest of this roadmap works through.

- No first-run experience: nothing explains the privacy model, nothing offers to
  pick apps, nothing checks OCR, and connecting an agent means typing
  `screensense setup`.
- The window shows counts only. There is no timeline, no search, no filtering,
  no export, and no way to delete one record.
- Agent integration is CLI-only and the GUI cannot show what would be written.
- Privacy rules can only be edited as raw TOML; there is no rule editor, no
  preview of what a rule would mask, no scheduled pause and no retention UI.
- Interface strings live inside the Slint file and Rust code as `english ? … : …`
  expressions, which does not scale and cannot be reviewed.
- No update check, no version comparison, no "what is new".
- No performance figures for idle CPU or memory.
- Notifications, multi-monitor behaviour and a real-app capture remain unproven;
  the app says so, but there is no way to re-run those checks from the UI.

## Phase 2 — First-run experience

Planned work:

- A guided first-run wizard (welcome, privacy explanation, app selection, OCR
  check, agent connection) that runs once, is skippable, and can be re-opened
  from the window at any time.
- App selection writes real, additive privacy rules: a chosen app becomes
  `title_only` or hidden, and the wizard says what each choice costs.
- The OCR step performs a capability check (engine present, language, window
  capture possible) without capturing anything.
- The agent step offers the same integration as `screensense setup` and shows the
  exact change before writing it.

## Phase 3 — History browsing and search

Planned work:

- A timeline page with pagination, per-app filtering, a time range and
  full-text search over already-redacted text only.
- One-record deletion, rule-based clearing and a confirmation for both.
- Export to JSON and Markdown.
- Virtualised lists so a large history stays responsive.

## Phase 4 — One-click agent integration

Planned work:

- The settings page detects Claude Code, Codex CLI, Gemini CLI, OpenCode and
  sigma, shows the exact JSON that would be written, backs up the file first,
  writes it, can restore the backup, and has a connection test.

## Phase 5 — Privacy and security hardening

Planned work:

- A privacy rule editor with a preview of what a sample text would look like
  after redaction, and rules that can only tighten what is recorded.
- Scheduled pauses (a meeting window, for example) that are separate from the
  manual pause and never shorten it.
- Retention settings in the UI, and one confirmed "delete everything".
- Documented encryption trade-off, plus the reversible option that does not
  change the database format.

## Phase 6 — Professional quality

Planned work:

- All interface strings in one place, switchable at any time, with CJK font
  fallback.
- High-DPI handling, multiple monitors, keyboard operation, screen-reader roles
  and labels, and actionable error messages.
- A local crash log that cannot contain screen content.
- Measured idle CPU and memory, recorded in [PERFORMANCE.md](PERFORMANCE.md).

## Phase 7 — Release quality

Planned work:

- Inno Setup installer with upgrade/uninstall data choices and start-at-sign-in.
- Update check against GitHub Releases that never downloads or runs anything.
- README and manual screenshots, CHANGELOG 0.3.0, and CI kept green.

## Phase 8 — Optional extras

Planned work:

- A daily summary page, per-app usage charts, theme choice and a portable
  (no-install) ZIP.