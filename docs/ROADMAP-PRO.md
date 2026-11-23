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

All eight phases are complete. This section records what was built, what was
verified on real hardware, and what is still open.

| Phase | State |
|---|---|
| 1. Inventory and Windows verification | done |
| 2. First-run experience | done |
| 3. History browsing and search | done |
| 4. One-click agent integration | done |
| 5. Privacy and security hardening | done |
| 6. Professional quality | done |
| 7. Release quality | done |
| 8. Optional extras | done |

## What 0.3.0 added, in one page

ScreenSense 0.2.0 was a CLI-first tool with an optional status window. 0.3.0 makes
that window the front end, without changing a single privacy rule: the daemon, the
digest, the MCP server and the shell integration behave exactly as they did.

**Nine pages.** Summary, Overview, History, Capture, Privacy, Agents, Settings,
Diagnose, Data.

**What a new user meets.** A six-step guide that explains what is recorded and
what never is, lets them choose per program, checks text recognition and connects
their AI tools — writing nothing until they confirm, and only ever adding
protection.

**What they can do afterwards.** Browse and search what was on screen, open the
masked image, delete one record or one program's records, export to JSON or
Markdown, add privacy rules with a live preview, schedule a pause for a meeting,
change retention, theme and sign-in behaviour, and check for updates.

**What holds it together.**

- `crates/core/src/strings.rs` — every interface string, both languages, one file.
  The Slint file has no user-visible text of its own and the build generates the
  bridge.
- `crates/core/src/edit.rs` — comment-preserving, fully validated edits to the
  user's configuration. Every UI change goes through it, so a rule that would break
  the file is refused before it is written.
- `crates/core/src/privacy.rs` — now also parses scheduled pauses. A schedule can
  only pause, is outside the rules hash, and cannot shorten a manual pause.
- `crates/gui/src/{history,appdata,wizard,controller,crashlog}.rs` — the window's
  data layer, the guide's state machine, and an error log that cannot carry screen
  content.

**Defects fixed on the way**, each with a test:

1. `daemon start` hung its caller forever on Windows (handle inheritance).
2. `max_images_mb` was written as a float, making the configuration unreadable.
3. Rule removal matched a different rendering than the list showed.
4. Multi-setting actions failed on their second write (stale baseline).
5. The summary mapped two columns of a three-column query, so it was always empty.
8. A window that once showed a secret was title-only forever with no way out, and
   a purge that changed nothing filled the log with zeroes. Both are now closed;
   see `docs/OPEN-ISSUES.md` items 12 and 14.
6. A mistyped pause time would have blocked recording entirely.
7. `hour_of_day` accepted nonsense timestamps.

**Test totals.** 103 CLI unit, 40 CLI integration, 391 core, 75 GUI, 32 platform
(2 opt-in native Windows fixtures, both passing), plus `detached_stdio` and the two
Windows end-to-end scripts. `--verify-ui` renders 27 screenshots and asserts the
string table, history paging/search/delete/export, the image viewer, the privacy
editor and schedule, agent install/restore/remove, the live MCP connection and the
theme.

## Independent acceptance review (2026-11-23): six P1 defects, all fixed

An independent reviewer ran a clean clone of `a931307` and returned **不可發行**
(not releasable) with 0 P0 and 6 P1 findings. Each item below is the cause, the
fix, and the regression test that stops it coming back. One commit per item.

Several of these had been marked "done" in this file on the strength of tests
that could not fail. That is the more important lesson, and the correction list
below records what is now actually proven versus merely built.

### P1-01 — the release daemon could not start (`0x80070057`)

**Cause.** `handle_list` registered `PROC_THREAD_ATTRIBUTE_HANDLE_LIST` with a
pointer into a **temporary array** (`&[stdin.0, stdout.0, stderr.0]`).
`UpdateProcThreadAttribute` keeps that pointer until
`DeleteProcThreadAttributeList`, so an optimised build reused the slot before
`CreateProcessW` read it and the child received garbage handles. Debug builds
happened to survive, which is why it looked like "release only".

**Fix.** `AttributeList` owns `_handles: Vec<HANDLE>` and the pointer refers to
it, so the values live exactly as long as the list.

**Why the old test was green.** `detached_stdio` killed the helper *before*
reading its status and never checked that the helper had succeeded, so a helper
that spawned nothing still produced an "end-of-file" pass.

**Test now.** Four requirements: the helper exits 0; the caller's stdout reaches
end-of-file; the grandchild's pid was recorded; and the grandchild **wrote a line
through the log handle it was given**. The last is what fails when the handle list
is broken. It runs in debug and in release.

**Product-level proof.** `scripts/verify-release-daemon.ps1` drives the release
binary end to end: start with both streams piped (they must reach EOF), a live
heartbeat, `status`, `stop`, and `status` again. Measured: start in 158 ms,
running, stopped.

**Second defect found while verifying.** After `stop`, `status` reported
`running (pid 0)`: `daemon_alive` only looked at the heartbeat's age, so the
daemon's own stop marker read as a live sensor. `pid == 0` now means "not
running", and `Heartbeat::default()` uses a non-zero pid so a fixture is not
accidentally a stop marker.

### P1-02 — the Inno Setup script did not compile

**Cause.** The `[Code]` section ended with INI-style `;` comment lines inside a
Pascal `begin … end.` block. ISCC stopped with `'BEGIN' expected` (exit 2) and
produced no installer.

**Fix.** Pascal comments (`//`) in `[Code]`. While there: a **silent** uninstall
no longer shows a `MsgBox` (nobody can answer it, so it would hang a scripted
uninstall) and therefore keeps the data; both `DelTree` results are checked, and
a failed deletion is reported with the paths instead of claiming success.

**Test.** `scripts/verify-inno-script.ps1` compiles the script on its own with a
minimal payload and fails unless an installer appears, printing ISCC's error
lines. It runs before the full packaging step in CI. Verified both ways: the
fixed script compiles (10.99 MB installer); putting one `;` back makes it exit 2
and name the line.

### P1-03 — the GUI bypassed the privacy-cleanup gate (most serious)

**Cause.** `Service::snapshot` hid the history counts when the stored rules hash
differed from the configuration's, but History, the masked image, the export and
the Summary each queried the database directly. Rows recorded under looser rules
could be read and exported while the overview said they were hidden. The Summary
also read the store with an unusable configuration, and grouped only on the
literal `hidden` tier, so an unknown tier could show an app name.

**Fix.** `crates/gui/src/gate.rs`: one `Gate` that is `Open` (with the rules) or
`Shut` (with a reason — unusable config, cleanup pending, unreadable store).
History, the program list, the export, the image and the Summary can only obtain
rules through it, and a shut gate returns the message instead of data. A mistyped
*schedule* does not shut it (a pause time is not a privacy rule). The Summary now
re-classifies every span against the current rules rather than trusting the
stored tier.

**Refresh.** A refused action clears that page's data, so a stale list cannot sit
behind the explanation.

**Tests.** Six in `gate` (including "tightening the rules shuts it until the
cleanup runs" and "a bad schedule does not"), and a full `--verify-ui` section
that changes the rules without purging and asserts History, the image, the export
and the Summary are all refused — plus an unusable configuration.

### P1-04 — a scheduled pause still stored shell commands

**Cause.** The schedule worked only in the daemon's memory. `record`, which the
shell integration calls after every command, asked only about
`control.paused_until`. The heartbeat did not report the schedule either, so
neither `status` nor the window could say why nothing was being recorded.

**Fix.** `App::paused_now` is the single answer (manual pause *or* schedule).
`Heartbeat.schedule_paused` reports it; `digest::active_pause_now` returns
`Pause::Manual(until)` or `Pause::Scheduled`, and the block, `status` and the
window all use it. A scheduled pause shows "Paused by your schedule" and explains
that the user's own pause is untouched.

**Test.** A window covering the whole day: `record` stores nothing, `status` names
the schedule, `hook` carries no command; removing the schedule makes the same
command store again. Fails on the old code.

### P1-05 — a setting could widen "unknown browser" to Full

**Cause.** `privacy.unknown_browser = "full"` turned a browser whose private state
could not be determined from Title only into Full, so it could reach the pixel and
OCR pipeline. An existing unit test *required* that behaviour.

**Fix.** `classify` no longer reads the setting: an unknown browser is always
Title only. `Config::from_toml` rejects any value other than `title_only`
(`check_privacy_widening`) instead of ignoring it, because a user who wrote
`"full"` believed they had changed something; the file becomes unusable and
recording fails closed.

**Related fix.** `doctor --capture` created the OCR engine *after* grabbing
pixels, against the rule that nothing is captured without an engine. The engine
comes first now, and a source-order test keeps it there.

**Tests.** The widened classify expectation is replaced by one that asserts a
config value cannot widen it and that the value is rejected; the daemon test that
required capturing now asserts the opposite and that the file is unusable; the
hash test uses an allowed rule.

### P1-06 — history deletion, "load more" and export ranges

Four separate defects on one path:

1. **Delete never happened.** The confirmation kinds for "delete one" and "delete
   the program" (6 and 7) had no branch in the confirm button, so confirming ran
   a refresh. Tests called the action directly and skipped the button. The dialog
   now has its own title, body and button text for both, and the button dispatches
   the real callback.
2. **"Load more" re-read page one.** The callback always passed a `None` cursor.
   The worker now keeps the cursor of the oldest row on screen and `HistoryMore`
   continues from it; at the end it reports an empty complete page instead of
   starting over.
3. **The program filter missed older rows.** It filtered *after* a `limit * 2`
   fetch, so an old row of the chosen program was unreachable. New
   `store::frames_page_for` puts the program in SQL before `LIMIT`.
4. **The export held only the visible page.** It now walks every matching page
   (capped by `MAX_EXPORT_ROWS`), and both formats state `matching` and
   `complete`; a partial file says so.

Two further problems found on the way: the export directory used
`paths::data_dir()` regardless of the store actually in use (so `--data-dir` and a
portable copy wrote into the user's profile), and `--verify-ui` left
`screensense-history-*.json` in the developer's Downloads folder. The export now
follows the active store, and the verification run pins
`SCREENSENSE_EXPORT_DIR` to its own output directory.

**Tests.** A history unit test for the SQL-side filter, and a `--verify-ui`
section that pages 60 rows (no repeats, everything covered, no change after the
end) and checks the export's row count against `filter.matching`.

## Final verification (after the P1 fixes)

Run on this machine, in this worktree, on the candidate that fixes P1-01…06:

| Check | Result |
|---|---|
| `cargo fmt --all --check` | clean |
| `cargo clippy --workspace --all-targets -- -D warnings` | clean |
| `cargo test --workspace` | 106 CLI unit, 41 CLI integration, 391 core, 87 GUI, 32 platform (2 ignored, run separately) |
| `cargo test -p screensense-platform -- --ignored` | both native Windows fixtures pass |
| `cargo test -p screensense-platform --test detached_stdio` | passes in **debug and release**, and proves the helper succeeded and the grandchild wrote through its inherited handle |
| `cargo build --workspace --release` | succeeds |
| `scripts/verify-release-daemon.ps1` on the release build | start 158 ms, both pipes EOF, heartbeat, `stop`, then not running |
| `screensense-gui --verify-ui` (release build) | 27 screenshots, all checks pass, no file written outside the output directory |
| `scripts/verify-inno-script.ps1` on the release build | ISCC exit 0, 10.99 MB installer produced |
| language | default Traditional Chinese, `--lang en` English; the globe re-renders every string |

### Correction to earlier entries in this file

These were marked as passing before the review and are corrected here:

- **"`detached_stdio` passes"** was true but meaningless: it never checked that
  the helper spawned anything. It does now, and it fails on the reviewed code.
- **"The Inno script compiles in CI"** had no candidate run behind it, and the
  script did not compile at all. It is now checked on its own by
  `verify-inno-script.ps1`.
- **"Phase 3 done: delete and export"** overstated it — the buttons were not
  wired, paging repeated page one and the export held one page. All four are
  fixed and tested.
- **"Phase 5 done: privacy"** was wrong for three separate reasons (the GUI gate,
  the scheduled pause and the unknown-browser setting). All three are fixed.
- **"Phase 7 done: installer"** was wrong: it could not compile.
- **Test totals** said 75 GUI tests; they were 79. They are 87 now.
- **"No portable ZIP was produced"** contradicted the phase 8 entry; a ZIP is
  produced and was verified by extraction.

### What is still unverified after these fixes

- Capture and OCR in real applications (Chrome, Edge, VS Code, Windows Terminal,
  UWP), covered or minimised windows, other DPI scales and 4K. Everything
  measured used a window the test itself created.
- The browser private-mode UI Automation probe against a real browser.
- Toast notifications, PowerShell hooks installed in a live profile, a live agent
  session.
- The installer's uninstall question clicked through by hand (it compiles, and
  the silent path is written not to prompt, but neither was run on a machine with
  real data).
- High DPI across physical monitors, a screen reader, and idle performance beyond
  the numbers in PERFORMANCE.md.
- **No CI run exists for any commit in this branch.** The reviewer's `actions/runs`
  query for the candidate SHA returned zero runs, so nothing here is backed by a
  green CI run; the evidence is local execution only.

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

### The inheritance defect, and how it is now impossible

`daemon start` hung whenever its output was read through a pipe. The mechanism,
in full:

1. `spawn_detached` used `std::process::Command` with `.stdout(...)`.
2. On Windows, redirecting a standard stream makes Rust's `Command` call
   `CreateProcessW` with `bInheritHandles = TRUE`, and handle inheritance is
   *all-or-nothing*: the child receives every inheritable handle the parent has.
3. A shell, a PowerShell script or an agent that reads `daemon start`'s output
   holds a pipe. That pipe handle was inheritable, so the daemon inherited it and
   kept it open for its whole life.
4. The reader waits for end-of-file, which only arrives when the last handle to
   the pipe closes — that is, when the daemon exits. `daemon start | cat` and
   `Start-Process -RedirectStandardOutput -Wait` therefore hung.

The fix creates the daemon with `CreateProcessW` and an explicit
`PROC_THREAD_ATTRIBUTE_HANDLE_LIST` naming exactly its three standard handles,
each an inheritable duplicate of a file opened for the purpose (the log file, or
`NUL`). Nothing else the caller holds open crosses into the daemon.

`crates/platform/tests/detached_stdio.rs` is the regression test. It has its own
entry point (`harness = false`) so the helper mode can spawn a detached child
before any test harness exists; the parent then asserts its stdout reaches
end-of-file within three seconds. With the old `Command`-based implementation the
test fails with "the detached child inherited the pipe and is holding it open";
with the fix it reports end-of-file after about 14 ms. The Windows CI job runs it
as its own step, because a `harness = false` binary reports pass/fail through its
exit status rather than as a test result.

Two related checks were made at the same time:

* `daemon stop` is bounded. It gives up after 6 s and returns at once when the
  lock is already free, including when a dead daemon left a lock file behind
  (`stop_without_a_daemon_returns_false_and_clears_the_flag`).
* The verification scripts had no timeout of their own, so a hang in a child
  looked the same as a hang in the product. `scripts/verify-daemon.ps1` now runs
  every child with a deadline, drains its pipes on a background task so a full
  pipe cannot block it, bounds the whole run (`-TimeoutSec`, default 120), and
  stops the sensor and closes the fixture window in a `finally` block.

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

Done:

- A guided first-run guide: welcome, privacy explanation, per-program choice,
  text-recognition check, agent connection and a summary. Six steps, skippable at
  any point, and re-openable from the Settings page. The step list, the app rows
  and the choices are data in `crates/gui/src/wizard.rs`, so the walkthrough is
  tested without a window (14 tests).
- The guide writes nothing directly. It produces `edit::Edit` values and saves
  them through the same validated, atomic, confirmed path the Privacy page uses,
  so a broken choice cannot reach the file and a failed replacement changes
  nothing.
- Choosing "Full" writes no rule at all; "Title only" and "Not at all" add to
  `privacy.title_only_apps` and `privacy.hidden_apps`. The guide shows a program
  the configuration already restricts with that restriction preselected, because
  rules are additive and pressing "Full" would otherwise look like it widened
  something. A test asserts that a built-in rule (Microsoft Teams is title-only
  out of the box) still wins over the guide's "Full".
- The per-program list is the programs that have a window right now
  (`Platform::running_apps`: `EnumWindows` on Windows, `_NET_CLIENT_LIST` on
  X11). Only names cross the boundary; the guide is shown before the user has
  chosen what may be recorded, so no title is read.
- The text-recognition step creates the OCR engine and reports whether one exists;
  it recognises nothing, so no pixels are read.
- The agent step reuses `integrations::install` and shows the tool's state
  (not installed / found / connected), with the exact entry previewed before it
  is written and the backup path reported afterwards.
- Every step is bounded: a failed step records its error and leaves the answers
  intact, so the user can go back and try again.

Verification: `screensense-gui --verify-ui` renders all six steps and asserts
that every label the window draws is the string table's text for the chosen
language (`check_strings`), that the guide opens on a fresh profile, and that the
OCR step reports a result.

## Phase 3 — History browsing and search

Done:

- A History page with a search box, a program filter, a time range (hour, day,
  week, everything) and a virtualised list (`ListView`, so only the visible rows
  are realised). "Load more" appends the next page.
- Paging is by `(ts, id)` descending, so a page is "everything older than this
  row". New rows arrive at the top without shifting what the user is reading, and
  no row is shown twice or skipped (`store::frames_page_filtered`).
- Search and the header count use the same matcher (`store::frames_count` runs
  the same FTS/LIKE construction as `frames_search`), so the number always agrees
  with the list. Terms of three or more characters go through the FTS5 trigram
  index (which is what makes CJK search work); shorter terms are `LIKE` filters.
  The count is capped at 100 000 and reported as "showing N of M".
- Only already-redacted text is read, and each row is re-checked against the
  *current* rules before it is shown: a row the rules no longer allow is skipped
  (`history::may_show`), and unusable rules show nothing at all.
- Deleting one record, deleting everything from one program, and export to JSON
  or Markdown. Deletion asks for confirmation; the export states that it holds
  masked text only.
- The verification run inserts synthetic rows, then exercises the real dispatcher:
  three rows appear, a search narrows them to one, a selected row is deleted (and
  the count drops by exactly one), and an export file is written into the
  temporary data directory.

The masked image can be opened from the row: the viewer shows the stored JPEG
(the copy whose masked words are blacked out in the pixels), refuses a path that
would leave the data directory, and says the image is no longer stored when the
retention sweep has already removed it. A corrupt or oversized file shows the same
"no longer stored" message rather than something unexpected.

## Phase 4 — One-click agent integration

Done:

- An Agents page lists Claude Code, Codex CLI, Gemini CLI and OpenCode with three
  states: not installed, found but not connected, connected. The state is read
  from the tool's own settings file, so an entry added by hand still counts.
- The exact entry is previewed before anything is written
  (`integrations::manual_snippet`, the same function the install uses). Installing
  backs the file up first, changes only ScreenSense's own entry and keeps every
  other key: a test asserts an unrelated `"model": "opus"` survives.
- Restore puts the newest backup back, and keeps the file it replaces as another
  backup so the restore is itself reversible. It goes through a confirmation that
  says the tool has to be restarted.
- "Test connection" starts `screensense mcp` as a separate process, sends
  `initialize` and `tools/list`, and reports how many tools answered (7). It is a
  real round trip, not an in-process shortcut.
- Disconnect removes only ScreenSense's entry and leaves plain JSON behind.
- sigma is not supported: it uses its own agent schema, and ScreenSense has no
  verified writer for it. The Agents page does not claim otherwise; the owner has
  to decide whether to add it (see the table at the top of this file).

Verification: the `--verify-ui` run creates a temporary home with all four tool
directories, installs Claude Code, checks the backup and the untouched setting,
restores it, installs and removes Codex, and runs the live MCP connection test.
The user's real `~/.claude/settings.json` and `~/.codex/hooks.json` were checked
afterwards and contain no ScreenSense entry and no backup files.

## Phase 5 — Privacy and security hardening

Done:

- **Rule editor** on the Privacy page: four rule kinds (record only the title,
  record nothing, hide by title pattern, mask screen text), an optional
  replacement, and a "drop the whole frame" switch. Every rule is validated
  exactly as the loader will validate it, so a broken pattern is refused before it
  reaches the file. A live preview shows what the sample text would be stored as,
  or that the frame would be dropped.
- Rules can be removed again, and the removal is one validated list replacement:
  a click removes what the list displayed (both use `appdata::render_redact`, and
  a test caught the case where they disagreed).
- **Scheduled pauses**: `[privacy] schedule` holds `HH:MM`–`HH:MM` windows with
  optional weekdays. Windows across midnight work (Friday 22:00 → Saturday 02:00
  is one window). A schedule only ever pauses: it never writes
  `control.paused_until`, so it cannot shorten a manual pause and ending a
  schedule cannot clear one (`daemon::tests::a_scheduled_pause_never_shortens_a_manual_pause`).
  It is deliberately outside `rules_hash`, so adding a meeting window purges no
  history (`a_schedule_never_changes_the_rules_hash`). A mistyped time is
  reported as a warning and does not block recording, because blocking would also
  stop the privacy rules from being applied to stored history.
- **Retention settings** in the UI: images, screen text, timeline, local analyses
  and the image budget. Applying them writes the file and runs the retention sweep
  immediately. A float-versus-integer bug in the image budget (`300.0` for a `u64`
  field) was found by the verification run and is now covered by a test.
- **Clear all history** stays the confirmed action on the Data page; it keeps the
  configuration, the sensitive-window marks and the pause/stop requests.
- **Encryption trade-off** stated on the Data page: the history is not encrypted,
  what the file permissions do and do not protect, and why encrypting the database
  needs a key that losing loses the history. The reversible half is offered as
  advice (turn off redacted images, keep text only).

Verification: the `--verify-ui` run adds a rule through the dispatcher, checks the
preview masks the sample, checks the saved rule really masks in
`Privacy::redact`, removes it and confirms the file is empty again, adds a
schedule entry and checks it pauses at 09:15 on a Monday and not at 10:00, saves
new retention values and confirms the file has them and the history survived.

## Phase 6 — Professional quality

Done:

- **One string table.** `crates/core/src/strings.rs` holds every interface string
  as a `Key` with its English and Traditional Chinese text. The GUI's `build.rs`
  reads that table and generates a Slint `Str` global plus a Rust key list, so the
  Slint file contains no English or Chinese of its own and the `.slint` and the
  table cannot drift. `--verify-ui` compares every drawn slot against the table
  and fails on any difference; the table's own tests check for duplicates, empty
  strings, missing translations and placeholder-count mismatches.
- **CJK font fallback**: the window sets `Microsoft JhengHei UI` on Windows and
  relies on the system sans-serif elsewhere; `docs/GUI.md` already records the
  `fonts-noto-cjk` requirement for Linux.
- **High DPI and multiple monitors**: the window is sized in logical pixels and
  Slint scales with the monitor. Verified at 144 DPI on the development machine
  (`doctor --capture` reported the real 1328×439 client area of a 900×300 logical
  window, which is what per-monitor DPI awareness produces), and the 360×560
  minimum is asserted by the verification run. The Windows backend sets
  `DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2`, so capture coordinates are
  physical pixels.
- **Keyboard and screen readers**: every action and tab is focusable, Space and
  Return activate, focus rings are visible, the modal confirmation traps
  Tab/Shift+Tab and starts on Cancel, and every control carries an
  `accessible-role` and `accessible-label` from the string table. The lists
  announce their row count and each row's text.
- **Actionable errors**: a failed action keeps its message on screen and says what
  to do next (`Key::ErrorActionableHint`). Rules that cannot be used say which
  pattern failed and why.
- **A local crash log that cannot leak screen content.**
  `crates/gui/src/crashlog.rs` writes fixed event names plus a scrubbed detail to
  `<data>/crash.log`, rotating at 256 KiB. `scrub` removes double-quoted values,
  whole paths, runs longer than 48 characters and all non-ASCII text, keeping only
  the shape of the message. Tests cover a panic message carrying a window title, a
  path, a token and CJK text; the verification run writes a real file and asserts
  none of those values survive.
- **Measured cost**, in [PERFORMANCE.md](PERFORMANCE.md), with the script that
  produced it. Away: 0.00 % of one core, 24.9 MB. Steady: 1.0 % of one core,
  43.8 MB. Busy (worst case, a change every second): 35 % of one core, 44.4 MB.
  Memory did not grow between 20 s and 35 s.

The stored theme choice is applied at start-up and on change; phase 8 added that
(the `Theme` global gained an explicit `scheme` property).

## Phase 7 — Release quality

Done:

- **Installer**: the per-user Inno Setup installer keeps its start-at-sign-in task
  (GUI only, never the daemon). New: on uninstall it asks whether to keep the
  recorded history, configuration and logs, defaulting to *keep* so a reinstall
  does not silently lose data, and naming exactly what the delete choice removes.
  There is still no `[UninstallRun]` and no `[UninstallDelete]`; the only deletion
  is that confirmed question. An upgrade keeps the data because nothing about the
  data paths is touched.
- **Version 0.3.0** across the workspace, the installer defines, the packaging and
  installer-verification scripts, and the install readme.
- **Update check**: `appdata::check_update` asks
  `https://api.github.com/repos/stevenke1981/screensense/releases/latest` for the
  newest tag and compares it numerically (`0.10.0` is newer than `0.9.0`). Nothing
  is downloaded, written or run. It uses the platform's own HTTP client
  (PowerShell on Windows, `curl` elsewhere) because the workspace deliberately
  links no TLS stack; verified against the real API with
  `SCREENSENSE_VERIFY_NETWORK=1`.
- **Docs and screenshots**: `docs/images/` holds seven of the PNGs the
  verification run renders, and they are embedded in `README.md`,
  `README.zh-TW.md` and `docs/GUI.md` — the images are the real window, produced
  by `--verify-ui`, not drawings. `CHANGELOG.md` has the 0.3.0 entry;
  `docs/GUI.md`, `docs/GUI-DESIGN.md` and both READMEs describe the eight pages
  and the guide.
- **CI**: the Windows job gained a step for `detached_stdio` (a `harness = false`
  binary reports through its exit status, so it needs its own step). The GUI
  artifacts already upload every PNG in the fixture directory, so the new pages
  are captured without another step.

Not done, because it needs the owner: signing the binaries, pushing a tag, and
publishing a release. Everything upstream of that is in place — the CI `validate`
job builds the installer and the portable ZIP for the commit, and the release
workflow verifies their checksums and attaches them to a tag.

## Phase 8 — Optional extras

Done:

- **Summary page**: a period picker (today, yesterday, last seven days) with total
  time in front, windows visited, errors seen, the busiest hour, and time per
  program as a labelled bar list. Bars are a share of the busiest program, so
  there is no invented axis. Hidden windows are counted together and never named:
  `store::usage_by_app` groups them under `HIDDEN_USAGE` and the page shows that
  as "Private windows (total)". Time is clipped to the period, so a visit that
  started before it only contributes its overlapping part.
- **Theme**: light, dark, or follow the system, stored under `gui.theme` and applied
  at start-up and on change. The verification run renders the dark and light
  variants.
- **Portable copy**: if a file named `portable` (or `portable.txt`) sits next to
  the executable, the database, images, logs and configuration live under that
  directory instead of the user's profile (`paths::portable_root`). An installed
  copy has no marker and is unaffected, and `SCREENSENSE_DATA` /
  `SCREENSENSE_CONFIG` still win, so a portable copy can be pointed elsewhere.

- **Portable ZIP**: `scripts/package-portable.ps1` builds
  `ScreenSense-<version>-windows-x64-portable.zip` holding both programs, the
  licences, the notices and a `portable` marker. Before writing the archive the
  script runs the freshly built CLI from the staged folder and fails unless the
  configuration and data paths resolve *inside* that folder, so a broken marker
  cannot ship. Verified here by building the release binaries, running the script,
  listing the archive, then extracting it to a new directory and running the real
  binary: `config path` and `doctor` both reported paths inside the extracted
  folder and `%LOCALAPPDATA%\screensense` was not created. The CI `validate` job
  builds it and the release workflow checks its SHA-256 and attaches it.

### Defects found while building phase 8

- `store::usage_by_app` first mapped two columns of a three-column query, so every
  row failed to map and the summary silently showed nothing. The test that expects
  a named program caught it.
- The busiest-hour loop walked per minute and could spin; it now computes the
  overlap per hour boundary.
- `hour_of_day` accepted `i64::MIN` (chrono does), so a corrupt timestamp would
  have produced an hour instead of being rejected.
- The theme preference could only follow the system until `Theme` became a real
  exported global with an explicit `scheme` property.