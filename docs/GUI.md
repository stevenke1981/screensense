# Desktop GUI

ScreenSense includes a Slint desktop window in `crates/gui`. It is the front end of the program — status, a browsable history, the privacy rules, agent connection and settings — while the existing CLI and MCP workflows keep working unchanged. It does not replace the daemon: the window reads the same local database and writes the same configuration file, and the sensor is still started with `screensense daemon start` or the sign-in switch.

## Build and launch

Use Rust 1.92 or newer (the GUI's own minimum; the other crates keep 1.89) and the locked dependency graph:

```sh
cargo run --locked -j1 -p screensense-gui
cargo run --locked -j1 -p screensense-gui -- --lang en
```

Traditional Chinese is the default. The second command selects English for that launch; the globe button in the title bar switches at any time. Options may be given in any order, and `--help` or `--version` anywhere on the command line answers and exits. `--minimized` starts with only the notification-area icon. The GUI uses Slint 1.18.1, whose built-in system tray needs Rust 1.92; the rest of the workspace keeps Rust 1.89. On Debian/Ubuntu, install the GUI build, X11 window-system, and CJK font dependencies with `sudo apt-get install libfontconfig1-dev libxkbcommon-x11-0 fonts-noto-cjk`. `libfontconfig1-dev` supplies the fontconfig development metadata needed by the build; `libxkbcommon-x11-0` is needed by the Linux GUI runtime; `fonts-noto-cjk` provides Traditional Chinese glyph fallback.

When the window opens, the service reads the local config, opens the local store, reads control/heartbeat state, and queries platform capability flags. It does not start a daemon, inspect the foreground window, capture pixels, request OCR, call an analyzer/model, or manage a network connection. A configured analyzer endpoint is shown as configuration only. The GUI itself is subject to ScreenSense's self-application title-only privacy rule.

The GUI never starts a daemon and never adds shell hooks. From 0.3.0 it *can* configure an AI tool (the Agents page, after previewing the change and backing the file up) and switch the sign-in entry on or off (Settings, which writes the same registry value as `screensense autostart`), but only when you press those buttons. Saving configuration or clearing the sensitive-window marks can affect an already-running daemon; resuming can allow it to continue according to the saved configuration.

## Window, tray and single instance

The window is compact (400×660 by default, at least 360×560) and draws its own title bar: logo (its colour follows the sensor state), language, refresh, keep-on-top, minimise and close. Drag the title bar to move it. **Minimise** hides the window to the notification area; clicking the tray icon brings it back. The tray menu offers *Show*, *Pause 5 / 60 minutes*, *Clear pause…* (which opens the window's confirmation) and *Quit*. **Close** (or Alt+F4) quits the window; it never stops a running sensor. Light and dark follow the system colour scheme.

Only one window runs per user session. It holds the named mutex `ScreenSenseGui-917fbe92-1d22-4f87-af47-e143e7eca3dd` (the installer's `AppMutex`); a second start wakes the first window and exits. On Windows the wake-up posts a tray click to Slint's tray message window (Slint 1.18.1 internals; checked again when Slint is upgraded). On other systems there is no instance check.

The icons are SVG files in `crates/gui/ui/icons`; the installer icon `packaging/windows/screensense.ico` is rendered from `logo.svg`.

Every label comes from `crates/core/src/strings.rs`. The GUI's `build.rs` reads
that table and generates `strings.slint` (one `out property <int>` per key) and
`string_keys.rs`; Rust fills `AppWindow.texts` with the text in the chosen
language, and the Slint file only refers to `Str.<key>`. The Slint file therefore
contains no English or Chinese of its own, a translation is a one-file change, and
`--verify-ui` compares every drawn slot against the table.

The window writes a local error log to `<data>/crash.log`: fixed event names plus
a detail whose values have been removed (quoted strings, whole paths, long tokens
and all non-ASCII text), rotating at 256 KiB. It is designed to be attachable to a
bug report without carrying anything from the screen.

## The first-run guide

![The first-run guide](images/wizard-welcome.png)

On a fresh profile the window opens the first-run guide: welcome, what is
recorded and what never is, a per-program choice (the programs with a window right
now, names only), a text-recognition check, the AI tools found on the machine, and
a summary. Any step can be skipped; the guide writes nothing itself and puts its
answers through the same validated, atomic, confirmed save as the Privacy page.
"Full" adds no rule at all, and a program the configuration already restricts is
shown with that restriction, because rules are additive. The guide can be run
again from Settings.

## The nine pages

| | |
|---|---|
| ![Overview, Traditional Chinese](images/overview-zh.png) | ![Overview, English](images/overview-en.png) |
| ![History](images/history-en.png) | ![Privacy rules](images/privacy-zh.png) |
| ![Agents](images/agents-en.png) | ![Settings](images/settings-en.png) |
| ![Summary](images/summary-en.png) | ![Dark theme](images/overview-dark-en.png) |
| ![The masked image viewer](images/image-viewer-en.png) | |

These are the PNGs the verification run renders (`screensense-gui --verify-ui`),
so they are the real window rather than drawings of it.

0. **Summary** answers "what did I spend the day on": total time in front,
   windows visited, errors seen, the busiest hour, and time per program for today,
   yesterday or the last seven days. Hidden windows are counted together and never
   named.
1. **Overview** shows whether privacy settings are usable, daemon/stop/pause state, capture and analysis configuration, backend capability, and real history counts. It has explicit Pause and Clear pause controls. It never displays captured text or image content; that is what the History page is for, and only there (already masked) does any screen-derived content appear. Invalid config/privacy rules block capture and analysis and hide counts. If stored history has a different privacy-rule hash, the snapshot reports `policy_pending`, hides history counts and cached heartbeat notes, but still reports daemon state accurately. Refresh does not purge this data.
2. **History** shows what was on screen: a search box (over already-redacted text
   only), a program filter, a time range and a virtualised list with "load more".
   A row with a stored image has a button that opens it; the viewer shows the
   masked JPEG, refuses any path that would leave the data directory, and says the
   image is no longer stored when retention has removed it. Each row can be
   deleted, each program's records can be deleted as a group, and
   the current filter can be exported to JSON or Markdown. Rows the current rules
   no longer allow are not shown; unusable rules show nothing.
3. **Capture & analysis** displays backend and capture capability, the OCR engine reported by the sensor, image-retention configuration, and analyzer model configuration. It is a configuration/status view, not a capture test, and does not show screen contents.
4. **Privacy** holds the rule editor (four rule kinds, a replacement, a
   "drop the whole frame" switch and a live preview of what a sample text would be
   stored as), the configured rules with a remove button, the scheduled pauses, the
   retention limits, and a link to the TOML file. The raw TOML editor itself is on
   the Settings page. Validate checks the draft without writing it; Save opens a consequence/activation confirmation and writes only a valid, usable configuration. The editor keeps invalid source text editable. It detects unreadable or externally changed config, refuses to overwrite a symlink, and requires reload before saving after an external change. A language-only or other non-privacy save does not purge history or insights. The save compares the edited privacy policy with the current config policy; only a confirmed privacy-policy change triggers cleanup, and only after atomic config replacement succeeds. If the previous TOML cannot be parsed, save does not infer a policy change or automatically delete data; pending cleanup remains a separate, confirmed action.
5. **Agents** lists Claude Code, Codex CLI, Gemini CLI and OpenCode with their
   state, previews the exact entry before writing it, backs the file up first,
   restores the newest backup, disconnects, and tests the connection by starting a
   real `screensense mcp` process.
6. **Settings** edits the theme, the sign-in behaviour and the raw TOML file,
   checks for a newer release, and re-opens the guide. The update check asks GitHub
   Releases for the newest tag and nothing else.
7. **Diagnostics** reports version, sensor heartbeat/process status, stop request, configuration validity, local paths, and known errors. Its checks do not inspect the foreground window, capture a screen, or probe an analyzer.
8. **Stored data** shows aggregate counts and a confirmed **Clear all history** action. When `policy_pending` is true, it also offers **Review cleanup**. That confirmation names conflicting history and all stored analysis results for permanent deletion; explicit confirmation is required. The cleanup preserves pause and stop controls. **Clear all history** remains a separate action that also retains configuration and sensitive-window marks. Neither action promises forensic erasure from backups or storage media.

The overview is refreshed every two seconds while the window is idle. Snapshot reads compare the current privacy rules with the stored rules hash; they never run cleanup. When cleanup is pending, history counts and cached heartbeat notes are withheld while daemon, pause, and stop state remain independently visible. Cleanup requires the explicit **Review cleanup** confirmation. Database and filesystem operations run on one worker thread. Each user action receives a monotonically increasing epoch; a reply from an older request is discarded so it cannot overwrite newer UI state. Failed or unusable snapshots clear displayed counts rather than leaving older counts visible. Save uses a SQLite immediate-transaction privacy fence to advance the work generation without deleting rows; a failed config-file replacement rolls back the fence and preserves the previous history. A successful privacy-changing save replaces the config first, then performs the confirmed cleanup. If cleanup fails, views remain hidden until cleanup succeeds.

## License scope

`crates/gui` is GPL-3.0-only, with its license text in [`crates/gui/LICENSE`](../crates/gui/LICENSE). The existing `crates/cli`, `crates/core`, and `crates/platform` packages remain MIT licensed. The GUI pins Slint and `slint-build` to 1.18.1 and uses Slint under GPL-3.0-only. Upstream metadata offers GPL-3.0-only, royalty-free, and commercial license paths; this GUI selects GPL-3.0-only and does not accept Slint royalty-free or commercial license terms. See [THIRD-PARTY-NOTICES.md](../THIRD-PARTY-NOTICES.md), [Slint 1.18.1 package metadata](https://raw.githubusercontent.com/slint-ui/slint/v1.18.1/Cargo.toml), and [Slint licensing options](https://slint.dev/pricing).

## CI verification steps

The [CI workflow](../.github/workflows/ci.yml) defines these checks for the GUI:

- **Linux GUI job:** installs `tesseract-ocr`, `xvfb`, `fonts-noto-cjk`, `libfontconfig1-dev`, and `libxkbcommon-x11-0`; runs formatting, workspace clippy/tests, builds `screensense-gui`, then runs `--verify-native` under Xvfb with `SCREENSENSE_NO_SCREEN=1`. It uploads the generated PNGs and `verification.json`.
- **Windows job:** runs workspace clippy/tests, builds `screensense-gui`, then runs `--verify-ui` with `SCREENSENSE_NO_SCREEN=1` and uploads its rendered PNGs and `verification.json`.
- **MSRV job:** checks everything except the GUI with Rust 1.89 and the GUI with Rust 1.92 (`--locked -j1`).

Earlier runs [38162265291](https://github.com/stevenke1981/screensense/actions/runs/38162265291) and [38163982183](https://github.com/stevenke1981/screensense/actions/runs/38163982183) exposed a missing Linux `libxkbcommon-x11-0` dependency and GUI privacy/focus regressions. Candidate `747cc1525108a8fa744ac29f5765ff24de56de49` passed [CI run 38272721986](https://github.com/stevenke1981/screensense/actions/runs/38272721986): Windows, Linux, and Rust 1.89 MSRV jobs all succeeded. Linux Xvfb verification included the GUI plus backend, daemon, and doctor end-to-end checks. The downloaded `windows-gui-tested` artifact's `BUILD-INFO` and `SHA256SUMS` were verified; its executable SHA-256 was `2268f4e7993a3b668cfc2c1f44cab8eaa1edf0b7967a8ff098b7ceab564cf6dd`.

Follow-up commits `420a24c` (draft-baseline tracking and header layout) and `bbdae58` (accessible editor value binding) passed CI. Commit `970d229`'s one-time Cancel-focus restoration passed [CI run 38281939681](https://github.com/stevenke1981/screensense/actions/runs/38281939681). A controlled native UI Automation fixture, restricted to ScreenSense's own PID/HWND, passed pause 60 minutes followed by a 5-minute request, language-only Save preserving config and insight, read-only modal behavior, confirmed cleanup and wipe, and clean worker exit. A separate real-OS foreground-focus check could not be confirmed because Windows denied foreground activation; no focus bypass was used.

For commit `911f0cd`, [CI run 38288020182](https://github.com/stevenke1981/screensense/actions/runs/38288020182) passed the Linux GUI/backend/daemon/doctor checks, the Confirm-save regression in Linux Xvfb, and Rust 1.89 MSRV. Windows clippy/tests, debug software GUI verification, and the static-CRT release CLI/GUI build plus GUI verification passed. The Windows job then failed only in dependency license collection because the `accesskit` package notice was missing; the Inno installer compile and isolated install/upgrade/uninstall checks did not run.

The license collector has since been changed to follow target-filtered dependency reachability. Local collection against the locked Windows metadata succeeded for 395 dependency packages. Missing upstream notices are supplied from exact Git revisions with immutable source URLs and SHA-256 checks. For `simd_helpers 0.1`, the original manifest declares MIT but the upstream package has no full license file; the bundle includes that manifest and clearly labeled canonical SPDX MIT terms without inventing copyright. See [THIRD-PARTY-NOTICES.md](../THIRD-PARTY-NOTICES.md) and its installer index notes. Use the matching candidate CI run and installer verification report to confirm this packaging correction and isolated install/upgrade/uninstall acceptance; do not infer installer acceptance from the successful executable build or GUI verification.

## Verification workflow

Verification is isolated and synthetic. Both verification commands require `SCREENSENSE_NO_SCREEN=1` and a brand-new output directory; the program refuses an existing output directory. They never open the user's normal data store. The verification fixture inserts synthetic data, exercises the same internal action dispatcher and UI result sink, drives Slint key events, and writes rendered PNGs plus `verification.json`. This is internal UI input, not physical mouse or keyboard automation.

On PowerShell:

```powershell
$env:SCREENSENSE_NO_SCREEN = "1"
cargo run --locked -j1 -p screensense-gui -- --verify-ui .\gui-fixture
```

For a native Winit operating-system window, still using Slint software rendering:

```powershell
$env:SCREENSENSE_NO_SCREEN = "1"
cargo run --locked -j1 -p screensense-gui -- --verify-native .\gui-native-fixture
```

The output directory must not exist yet. `--verify-ui` uses Slint's software renderer without a native OS window; `--verify-native` opens the app in a native Winit window and still uses the software renderer. It displays the app's own GUI window only and does not capture the desktop. On shells other than PowerShell, set `SCREENSENSE_NO_SCREEN=1` using that shell's environment-variable syntax before running the same Cargo arguments.

Candidate `747cc15`'s scripted `--verify-native` checks exited 0. They exercised Chinese and English rendering, synthetic status, pause extension behavior, stale-response rejection, pending cleanup without deletion, confirmed cleanup, invalid-regex count clearing, non-privacy save preservation, config replacement failure rollback, wipe preserving pause and stop, modal Tab/Shift+Tab and Escape behavior, focus return after Cancel, and a 1024×600 render (since v0.2.0's compact window: 360×560). The later Confirm-save regression also passed Windows software/release GUI verification and Linux Xvfb in run 38288020182. These checks use the internal dispatcher and Slint key events, not physical input or general desktop UI Automation. Real-OS foreground focus remains unverified as described above.
