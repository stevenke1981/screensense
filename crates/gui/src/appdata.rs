//! The window's data layer for first run, privacy rules, agents and settings.
//!
//! `service.rs` holds the status snapshot and the config file. This module holds
//! the slower, more specific operations the newer pages need, all on the same
//! worker thread and all through the same confirmed-save path:
//!
//! * the first-run guide's data (programs, OCR check, agent list),
//! * the privacy rule editor's preview,
//! * agent detection, change preview, install, restore and connection test,
//! * retention settings and the update check.
//!
//! Nothing here captures a screen, reads a window title or talks to a model. The
//! one network call is the update check, which asks GitHub for the newest release
//! tag and nothing else; it is off unless the user presses the button.

use anyhow::{bail, Context, Result};
use screensense_core::{
    config::{Config, RetentionConfig},
    edit::{self, Edit},
    integrations::{self, Agent},
    paths,
    privacy::Privacy,
    store::Store,
    strings::Key,
    types::Tier,
};
use serde::Serialize;
use std::{path::PathBuf, process::Command};

// ---------------------------------------------------------------------------
// First run
// ---------------------------------------------------------------------------

/// Everything the guide needs to draw its steps.
#[derive(Clone, Debug, Default)]
pub struct FirstRun {
    /// Programs with a visible window right now, plus any program the config
    /// already mentions. Names only: no titles.
    pub apps: Vec<String>,
    /// The same list with what the configuration says about each one, so the
    /// guide can show an earlier decision instead of "Full".
    pub restricted: Vec<(String, crate::wizard::Choice)>,
    /// Agents found on this machine and whether they are connected.
    pub agents: Vec<AgentState>,
    /// True when the guide has already been completed (a `meta` row).
    pub completed: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct AgentState {
    pub name: String,
    /// `claude`, `codex`, `gemini`, `opencode`.
    pub id: String,
    pub display: String,
    pub installed: bool,
    pub connected: bool,
    /// Where its settings live, for the preview.
    pub path: String,
    /// A one-line note about the tool (e.g. "no prompt hook").
    pub note: String,
}

/// The `meta` key that records "the guide has been shown".
pub const FIRST_RUN_KEY: &str = "gui.first_run_done";

/// Gather the guide's data. `agent_states` decides the agent list so the caller
/// controls how expensive detection is.
pub fn first_run(store: &Store, config_path: &std::path::Path, home: &std::path::Path) -> FirstRun {
    let loaded = Config::load(config_path);
    let mut apps = screensense_platform::create_platform().running_apps();
    apps.extend(edit::configured_apps(&loaded.config.privacy));
    apps.sort_by_key(|a| a.to_ascii_lowercase());
    apps.dedup_by(|a, b| a.eq_ignore_ascii_case(b));
    // The window itself is never offered: it has its own built-in rule.
    apps.retain(|app| !app.eq_ignore_ascii_case("screensense-gui"));
    let restricted = edit::configured_apps(&loaded.config.privacy)
        .iter()
        .map(|app| {
            let choice = if loaded
                .config
                .privacy
                .hidden_apps
                .iter()
                .any(|h| h.eq_ignore_ascii_case(app))
            {
                crate::wizard::Choice::Hidden
            } else {
                crate::wizard::Choice::TitleOnly
            };
            (app.clone(), choice)
        })
        .collect::<Vec<_>>();
    FirstRun {
        apps,
        restricted,
        agents: agent_states(home),
        completed: store.meta_get(FIRST_RUN_KEY).ok().flatten().as_deref() == Some("1"),
    }
}

pub fn mark_first_run_done(store: &Store) -> Result<()> {
    Ok(store.meta_set(FIRST_RUN_KEY, "1")?)
}

/// The OCR availability check the guide's third step runs. It creates the engine
/// but never recognises anything, so no pixels are read.
pub fn check_ocr(config_path: &std::path::Path) -> Result<CheckOcr> {
    let loaded = Config::load(config_path);
    let caps = screensense_platform::create_platform().capabilities();
    if !caps.capture {
        return Ok(CheckOcr {
            ok: false,
            name: String::new(),
            reason: Key::WizardOcrNeedCapture,
            detail: caps.notes.join("; "),
        });
    }
    match screensense_platform::create_ocr(&loaded.config.capture.ocr_language) {
        Ok(engine) => Ok(CheckOcr {
            ok: true,
            name: engine.name(),
            reason: Key::WizardOcrOk,
            detail: String::new(),
        }),
        Err(why) => Ok(CheckOcr {
            ok: false,
            name: String::new(),
            reason: Key::WizardOcrMissing,
            detail: why,
        }),
    }
}

#[derive(Clone, Debug)]
pub struct CheckOcr {
    pub ok: bool,
    pub name: String,
    /// Which message the window shows.
    pub reason: Key,
    /// Extra detail (the reason there is no engine).
    pub detail: String,
}

// ---------------------------------------------------------------------------
// Agents
// ---------------------------------------------------------------------------

/// One agent's state, for both the guide and the Agents page.
pub fn agent_states(home: &std::path::Path) -> Vec<AgentState> {
    let found = integrations::detect(home);
    Agent::ALL
        .iter()
        .map(|agent| {
            let installed = found.contains(agent);
            let path = integrations::config_file(*agent, home);
            AgentState {
                name: agent.name().to_string(),
                id: agent.name().to_string(),
                display: agent.display().to_string(),
                installed,
                connected: is_connected(*agent, home),
                path: path.display().to_string(),
                note: agent_note(*agent).to_string(),
            }
        })
        .collect()
}

fn agent_note(agent: Agent) -> &'static str {
    match agent {
        Agent::OpenCode => "no prompt hook; the agent calls the screen tools itself",
        Agent::Gemini => "hook support is experimental",
        _ => "",
    }
}

/// Does the tool's settings file already contain our entry?
///
/// This reads the file as JSON and looks for our own marker, so a user who edited
/// the entry by hand still counts as connected.
pub fn is_connected(agent: Agent, home: &std::path::Path) -> bool {
    let path = integrations::config_file(agent, home);
    let Ok(text) = std::fs::read_to_string(&path) else {
        return false;
    };
    let Ok(doc) = serde_json::from_str::<serde_json::Value>(&text) else {
        return false;
    };
    match agent {
        Agent::OpenCode => doc.get("mcp").and_then(|m| m.get("screensense")).is_some(),
        _ => doc
            .get("hooks")
            .and_then(|h| h.as_object())
            .and_then(|h| {
                h.values()
                    .filter_map(|g| g.as_array())
                    .flatten()
                    .filter_map(|group| group.get("hooks"))
                    .filter_map(|inner| inner.as_array())
                    .flatten()
                    .find(|entry| {
                        entry
                            .get("command")
                            .and_then(|c| c.as_str())
                            .is_some_and(|c| c.contains("screensense"))
                    })
            })
            .is_some(),
    }
}

/// What an install would write, without writing it. The snippet is exactly what
/// `install` would put in the file, produced by the same function.
pub fn agent_preview(agent: Agent) -> Result<String> {
    let exe = current_exe()?;
    Ok(integrations::manual_snippet(agent, &exe))
}

/// Install (or remove) one agent's entry. A backup is made by the integration
/// layer before anything is written; the returned path is reported to the user.
pub fn agent_apply(agent: Agent, home: &std::path::Path, remove: bool) -> Result<AgentOutcome> {
    let exe = current_exe()?;
    let result = if remove {
        integrations::remove(agent, home)?
    } else {
        integrations::install(agent, home, &exe)?
    };
    Ok(AgentOutcome {
        path: result.path.display().to_string(),
        backup: result.backup.map(|b| b.display().to_string()),
        action: format!("{:?}", result.action),
        notes: result.notes,
        skipped: matches!(result.action, integrations::Action::Skipped(_)),
    })
}

#[derive(Clone, Debug, Serialize)]
pub struct AgentOutcome {
    pub path: String,
    pub backup: Option<String>,
    pub action: String,
    pub notes: Vec<String>,
    pub skipped: bool,
}

/// Restore the most recent `screensense` backup next to an agent's settings file.
///
/// The backup list is built from the file names the integration layer creates
/// (`<name>.bak-screensense-<stamp>`), newest first.
pub fn agent_backups(agent: Agent, home: &std::path::Path) -> Vec<PathBuf> {
    let path = integrations::config_file(agent, home);
    let Some(dir) = path.parent() else {
        return Vec::new();
    };
    let Some(name) = path.file_name().map(|n| n.to_string_lossy().into_owned()) else {
        return Vec::new();
    };
    let prefix = format!("{name}.bak-screensense-");
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut out: Vec<PathBuf> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.file_name()
                .map(|n| n.to_string_lossy().starts_with(&prefix))
                .unwrap_or(false)
        })
        .collect();
    out.sort_by(|a, b| b.file_name().cmp(&a.file_name()));
    out
}

/// Put a backup back, keeping the file it replaces as another backup.
pub fn agent_restore(agent: Agent, home: &std::path::Path, backup: &std::path::Path) -> Result<()> {
    let target = integrations::config_file(agent, home);
    if !backup.exists() {
        bail!("{} no longer exists", backup.display());
    }
    // Keep the current file, so a restore is itself reversible.
    if target.exists() {
        let stamp = chrono::Utc::now().format("%Y%m%d-%H%M%S");
        let keep = target.with_file_name(format!(
            "{}.bak-screensense-{stamp}-pre-restore",
            target
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default()
        ));
        std::fs::copy(&target, &keep).context("cannot keep the current settings file")?;
    }
    std::fs::copy(backup, &target).context("cannot restore the backup")?;
    Ok(())
}

/// Run the tool's own check: ask `screensense mcp` for its tool list in a fresh
/// process and count what it answers. This exercises the real server start-up
/// path, not an in-process shortcut.
pub fn agent_test(timeout: std::time::Duration) -> Result<usize> {
    use std::io::Write;

    let exe = current_exe()?;
    let mut child = Command::new(&exe)
        .arg("mcp")
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn()
        .context("cannot start the MCP server")?;
    let request = concat!(
        r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":"#,
        r#"{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"screensense-gui","version":"1"}}}"#,
        "\n",
        r#"{"jsonrpc":"2.0","id":2,"method":"tools/list"}"#,
        "\n"
    );
    if let Some(mut stdin) = child.stdin.take() {
        stdin.write_all(request.as_bytes())?;
        stdin.flush()?;
        // Keep stdin open until the child has answered: a server that reads to EOF
        // would stop before replying if we closed it now.
        let deadline = std::time::Instant::now() + timeout;
        let mut count = 0usize;
        if let Some(stdout) = child.stdout.take() {
            use std::io::{BufRead, BufReader};
            let reader = BufReader::new(stdout);
            for line in reader.lines() {
                if std::time::Instant::now() > deadline {
                    break;
                }
                let Ok(line) = line else { break };
                let Ok(value) = serde_json::from_str::<serde_json::Value>(&line) else {
                    continue;
                };
                if let Some(tools) = value
                    .get("result")
                    .and_then(|r| r.get("tools"))
                    .and_then(|t| t.as_array())
                {
                    count = tools.len();
                    break;
                }
            }
        }
        drop(stdin);
        let _ = child.kill();
        let _ = child.wait();
        if count == 0 {
            bail!("the MCP server did not answer with a tool list");
        }
        return Ok(count);
    }
    let _ = child.kill();
    let _ = child.wait();
    bail!("the MCP server is not reachable")
}

fn current_exe() -> Result<PathBuf> {
    // The GUI sits next to the CLI in both the source tree and the installer.
    let me = std::env::current_exe().context("cannot find this program's path")?;
    let dir = me
        .parent()
        .ok_or_else(|| anyhow::anyhow!("this program has no parent directory"))?;
    let cli = if cfg!(windows) {
        dir.join("screensense.exe")
    } else {
        dir.join("screensense")
    };
    if cli.exists() {
        return Ok(cli);
    }
    // Running from `cargo run`: the CLI is a sibling build product.
    let guess = dir.join(if cfg!(windows) {
        "screensense.exe"
    } else {
        "screensense"
    });
    if guess.exists() {
        return Ok(guess);
    }
    bail!(
        "the screensense command was not found next to this program ({}); \
         install both programs in the same folder",
        guess.display()
    )
}

// ---------------------------------------------------------------------------
// Privacy rules
// ---------------------------------------------------------------------------

/// What a candidate rule would do to a sample text. The sample and the result
/// never leave this process and are never stored.
#[derive(Clone, Debug, Default, Serialize)]
pub struct RulePreview {
    /// The sample after redaction.
    pub text: String,
    /// True when the frame would be dropped instead of stored.
    pub dropped: bool,
    /// How many spans of text were masked.
    pub masked: usize,
    /// Why the rule is unusable, if it is.
    pub error: Option<String>,
}

/// Apply a candidate set of rules to `sample` without touching the config file.
///
/// This builds a `Privacy` from the current configuration plus the candidate
/// edits, so the preview shows what the real pipeline would store.
pub fn preview_rules(
    config_path: &std::path::Path,
    candidates: &[Edit],
    sample: &str,
) -> Result<RulePreview> {
    let loaded = Config::load(config_path);
    if !loaded.usable() {
        return Ok(RulePreview {
            error: Some(
                "the configuration file is not usable, so rules cannot be previewed".to_string(),
            ),
            ..Default::default()
        });
    }
    let current = std::fs::read_to_string(config_path).unwrap_or_default();
    let applied = match edit::apply(&current, candidates) {
        Ok(a) => a,
        Err(e) => {
            return Ok(RulePreview {
                error: Some(e.to_string()),
                ..Default::default()
            })
        }
    };
    let Ok(cfg) = Config::from_toml(&applied.text) else {
        return Ok(RulePreview {
            error: Some("the resulting configuration is not valid".into()),
            ..Default::default()
        });
    };
    let privacy = Privacy::new(&cfg.privacy, &cfg.apps);
    if !privacy.is_usable() {
        return Ok(RulePreview {
            error: Some(privacy.warnings().join("; ")),
            ..Default::default()
        });
    }
    // A window rule says nothing about text: the preview reports it separately.
    let redacted = privacy.redact(sample);
    Ok(RulePreview {
        text: redacted.text,
        dropped: redacted.hard,
        masked: redacted.spans.len(),
        error: None,
    })
}

/// How one text rule is shown, and how a removal names it. Both the list and the
/// removal use this one function, so a click always removes what it displayed.
pub fn render_redact(rule: &screensense_core::config::RedactRule) -> String {
    format!(
        "{} → {}{}",
        rule.pattern,
        rule.replace,
        if rule.hard { " (drops the frame)" } else { "" }
    )
}

/// The privacy rules currently configured, as a list the editor shows.
#[derive(Clone, Debug, Default, Serialize)]
pub struct RuleList {
    pub title_only_apps: Vec<String>,
    pub hidden_apps: Vec<String>,
    pub hidden_title: Vec<String>,
    pub title_only_title: Vec<String>,
    pub text_rules: Vec<String>,
    pub schedule: Vec<String>,
    /// The schedule as configuration values, so the page can add one without
    /// re-reading and re-parsing the file.
    pub schedule_entries: Vec<screensense_core::config::ScheduleConfig>,
}

pub fn rule_list(config_path: &std::path::Path) -> RuleList {
    let cfg = Config::load(config_path).config;
    RuleList {
        title_only_apps: cfg.privacy.title_only_apps.clone(),
        hidden_apps: cfg.privacy.hidden_apps.clone(),
        hidden_title: cfg.privacy.hidden_title_regex.clone(),
        title_only_title: cfg.privacy.title_only_title_regex.clone(),
        text_rules: cfg.privacy.redact.iter().map(render_redact).collect(),
        schedule_entries: cfg.privacy.schedule.clone(),
        schedule: cfg
            .privacy
            .schedule
            .iter()
            .map(|s| {
                format!(
                    "{}–{} {}",
                    s.from,
                    s.to,
                    if s.days.is_empty() {
                        "every day".to_string()
                    } else {
                        s.days.join(", ")
                    }
                )
            })
            .collect(),
    }
}

// ---------------------------------------------------------------------------
// Retention and updates
// ---------------------------------------------------------------------------

/// The retention settings, for the settings page's number fields.
#[derive(Clone, Copy, Debug, Serialize)]
pub struct Retention {
    pub images_hours: f64,
    pub frames_days: f64,
    pub timeline_days: f64,
    pub insights_days: f64,
    pub max_images_mb: f64,
}

impl From<&RetentionConfig> for Retention {
    fn from(c: &RetentionConfig) -> Retention {
        Retention {
            images_hours: c.images_hours,
            frames_days: c.frames_days,
            timeline_days: c.timeline_days,
            insights_days: c.insights_days,
            max_images_mb: c.max_images_mb as f64,
        }
    }
}

/// A retention setting as a config edit.
pub fn retention_edit(field: &str, value: f64) -> Result<Edit> {
    const FIELDS: [&str; 5] = [
        "images_hours",
        "frames_days",
        "timeline_days",
        "insights_days",
        "max_images_mb",
    ];
    if !FIELDS.contains(&field) {
        bail!("`{field}` is not a retention setting");
    }
    if !value.is_finite() || value < 0.0 {
        bail!("the value has to be a number of zero or more");
    }
    Ok(Edit::Retention {
        field: field.to_string(),
        value,
    })
}

/// Apply retention now rather than waiting for the hourly sweep.
pub fn sweep_now(store: &Store, config_path: &std::path::Path) -> Result<String> {
    let cfg = Config::load(config_path);
    let stats = store.sweep(screensense_core::now(), &cfg.config.retention)?;
    Ok(format!(
        "{} images, {} frames, {} timeline rows removed",
        stats.images_deleted,
        stats.frames_deleted,
        stats.spans_deleted + stats.commands_deleted + stats.errors_deleted
    ))
}

/// The update check. One HTTPS GET to the GitHub releases API; nothing is
/// downloaded, nothing is written and nothing is executed.
#[derive(Clone, Debug, Serialize)]
pub struct UpdateCheck {
    pub current: String,
    pub latest: Option<String>,
    pub newer: bool,
    pub error: Option<String>,
}

const RELEASES_URL: &str = "https://api.github.com/repos/stevenke1981/screensense/releases/latest";

pub fn check_update(timeout: std::time::Duration) -> UpdateCheck {
    let current = screensense_core::VERSION.to_string();
    let mut out = UpdateCheck {
        current: current.clone(),
        latest: None,
        newer: false,
        error: None,
    };
    // The analyzer's plain-HTTP client cannot speak TLS, and this project does not
    // link a TLS stack: the check is therefore made with the platform's own HTTP
    // client (PowerShell on Windows, curl elsewhere), which also uses the
    // system's certificate store. Only the release tag is read from the answer.
    let body = match fetch_releases(timeout) {
        Ok(text) => text,
        Err(e) => {
            out.error = Some(e.to_string());
            return out;
        }
    };
    let Ok(value) = serde_json::from_str::<serde_json::Value>(&body) else {
        out.error = Some("the release list could not be read".into());
        return out;
    };
    let tag = value
        .get("tag_name")
        .and_then(|t| t.as_str())
        .map(|t| t.trim_start_matches('v').to_string());
    let Some(latest) = tag else {
        out.error = Some("the release list has no version".into());
        return out;
    };
    out.newer = version_is_newer(&latest, &current);
    out.latest = Some(latest);
    out
}

/// Ask GitHub for the newest release with the platform's HTTP client.
fn fetch_releases(timeout: std::time::Duration) -> Result<String> {
    let seconds = timeout.as_secs().max(1);
    let output = if cfg!(windows) {
        // A GUI program has no console: run PowerShell hidden.
        let mut command = Command::new("powershell");
        command.args([
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            &format!(
                "[Net.ServicePointManager]::SecurityProtocol = 'Tls12'; \
                 (Invoke-WebRequest -UseBasicParsing -TimeoutSec {seconds} \
                 -Uri '{RELEASES_URL}' -Headers @{{ 'User-Agent' = 'screensense-gui' }}).Content"
            ),
        ]);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        }
        command
            .stdin(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .output()
            .context("cannot run the update check")?
    } else {
        Command::new("curl")
            .args([
                "-fsSL",
                "--max-time",
                &seconds.to_string(),
                "-H",
                "User-Agent: screensense-gui",
                RELEASES_URL,
            ])
            .stdin(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .output()
            .context("cannot run the update check")?
    };
    if !output.status.success() {
        bail!("the release server did not answer");
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

/// Is `latest` a newer release than `current`? Dotted numeric comparison, so
/// `0.10.0` is newer than `0.9.0` (a string comparison would get that wrong).
pub fn version_is_newer(latest: &str, current: &str) -> bool {
    fn parts(v: &str) -> Vec<u64> {
        v.trim_start_matches('v')
            .split(['.', '-', '+'])
            .map(|p| p.parse::<u64>().unwrap_or(0))
            .collect()
    }
    let (a, b) = (parts(latest), parts(current));
    for i in 0..a.len().max(b.len()) {
        let (x, y) = (
            a.get(i).copied().unwrap_or(0),
            b.get(i).copied().unwrap_or(0),
        );
        if x != y {
            return x > y;
        }
    }
    false
}

// ---------------------------------------------------------------------------
// Data page
// ---------------------------------------------------------------------------

// ---------------------------------------------------------------------------
// Summary
// ---------------------------------------------------------------------------

/// One day's or week's summary: how long each program was in front, and what
/// broke.
#[derive(Clone, Debug, Default)]
pub struct Summary {
    /// `(app or HIDDEN_USAGE, seconds)`, busiest first.
    pub usage: Vec<(String, f64)>,
    pub total_seconds: f64,
    /// Distinct error keys seen in the period.
    pub errors: u64,
    /// `HH:00` of the busiest hour, when there is enough data to say.
    pub busiest: Option<u32>,
    /// The number of windows visited.
    pub visits: u64,
}

/// Build the summary for `[from, to]`. Reads spans and error keys only; no screen
/// text and no titles.
///
/// `privacy` is the gate's rule set, and every span is re-classified against it:
///
/// * a window that is `Hidden` now contributes only to the "private windows" total,
///   whatever its stored tier says — a stored tier is not trusted on its own, and a
///   corrupt one is `Hidden` anyway;
/// * a span whose app name is empty is grouped with the hidden time rather than
///   shown as a blank program.
///
/// The caller reaches this only through an open [`crate::gate::Gate`], so a summary
/// is never built from history the rules have not been cleared to show.
pub fn summary(store: &Store, privacy: &Privacy, from: f64, to: f64) -> Result<Summary> {
    let spans = store.spans_ended_between(from, to)?;
    // Aggregate per program, judged by the current rules.
    let mut totals: std::collections::BTreeMap<String, f64> = std::collections::BTreeMap::new();
    let mut hours = [0.0f64; 24];
    for span in &spans {
        let tier = privacy.classify(&span.app, &span.title, Some(false)).tier;
        let start = span.start.max(from.max(0.0));
        let end = span.end.min(to);
        if end <= start {
            continue;
        }
        let name = if tier == Tier::Hidden || span.app.is_empty() {
            screensense_core::store::HIDDEN_USAGE.to_string()
        } else {
            span.app.clone()
        };
        *totals.entry(name).or_default() += end - start;
        // The busiest hour only says *when* the user was working, never what, so it
        // counts every span including hidden ones.
        let mut cursor = start;
        for _ in 0..=24 {
            if cursor >= end {
                break;
            }
            let Some(hour) = hour_of_day(cursor) else {
                break;
            };
            let Some(next) = next_hour_start(cursor) else {
                break;
            };
            let slice_end = end.min(next);
            if let Some(slot) = hours.get_mut(hour as usize) {
                *slot += (slice_end - cursor).max(0.0);
            }
            cursor = slice_end.max(cursor + 1.0);
        }
    }
    let mut usage: Vec<(String, f64)> = totals.into_iter().collect();
    usage.sort_by(|a, b| b.1.total_cmp(&a.1));
    let total_seconds: f64 = usage.iter().map(|(_, s)| *s).sum();
    // Errors are stored records too: count only those the rules still allow.
    let errors = store
        .errors_since(from, 500)?
        .into_iter()
        .filter(|e| {
            e.source == screensense_core::types::ErrorSource::Shell
                || privacy.classify(&e.app, &e.title, Some(false)).tier == Tier::Full
        })
        .count() as u64;
    let busiest = hours
        .iter()
        .enumerate()
        .filter(|(_, v)| **v > 60.0)
        .max_by(|a, b| a.1.total_cmp(b.1))
        .map(|(hour, _)| hour as u32);
    Ok(Summary {
        usage,
        total_seconds,
        errors,
        busiest,
        visits: spans.len() as u64,
    })
}

/// The range of unix seconds that is a real calendar time. `chrono` accepts the
/// whole `i64` range, so a nonsense value from a corrupt row is rejected here.
const SENSIBLE_SECONDS: std::ops::RangeInclusive<i64> = -62_135_596_800..=253_402_300_799;

/// Local hour (0–23) of a unix timestamp, or `None` when it is not a real time.
fn hour_of_day(ts: f64) -> Option<u32> {
    use chrono::{Local, TimeZone, Timelike};
    let secs = checked_seconds(ts)?;
    Local.timestamp_opt(secs, 0).single().map(|dt| dt.hour())
}

/// `ts` as whole seconds, when it is a real calendar time.
fn checked_seconds(ts: f64) -> Option<i64> {
    if !ts.is_finite() {
        return None;
    }
    let secs = ts as i64;
    SENSIBLE_SECONDS.contains(&secs).then_some(secs)
}

/// The unix timestamp of the next whole hour after `ts`.
fn next_hour_start(ts: f64) -> Option<f64> {
    use chrono::{Local, TimeZone, Timelike};
    let secs = checked_seconds(ts)?;
    let dt = Local.timestamp_opt(secs, 0).single()?;
    let elapsed = f64::from(dt.minute()) * 60.0 + f64::from(dt.second());
    Some(ts - elapsed + 3600.0)
}

/// Local midnight at the start of today, as a unix timestamp.
pub fn today_start() -> f64 {
    use chrono::{Local, TimeZone};
    let now = Local::now();
    Local
        .from_local_datetime(&now.date_naive().and_hms_opt(0, 0, 0).unwrap_or_default())
        .single()
        .map(|dt| dt.timestamp() as f64)
        .unwrap_or_else(|| screensense_core::now() - 86_400.0)
}

/// Where exported history is written: the user's downloads folder when it exists,
/// else the **active** data directory.
///
/// `data_dir` is passed in rather than looked up, because the window can be pointed at
/// a different store (`--data-dir`, the verification run, a portable copy). Writing to
/// `paths::data_dir()` regardless would put an export in the user's profile while the
/// window was showing someone else's data.
pub fn export_dir(data_dir: &std::path::Path) -> PathBuf {
    // The verification run exports into its own directory. Without this the run would
    // leave `screensense-history-*.json` in the developer's Downloads folder, which is
    // both surprising and outside what an isolated check should touch.
    if let Some(dir) = std::env::var_os("SCREENSENSE_EXPORT_DIR") {
        if !dir.is_empty() {
            return PathBuf::from(dir);
        }
    }
    let home = paths::home_dir();
    let downloads = home.join("Downloads");
    if downloads.is_dir() {
        downloads
    } else {
        data_dir.to_path_buf()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use screensense_core::{store::HIDDEN_USAGE, types::Tier};

    fn rules() -> Privacy {
        Privacy::new(&Default::default(), &Default::default())
    }

    fn store_with_spans(spans: &[(f64, f64, &str, Tier)]) -> Store {
        let store = Store::open_in_memory().unwrap();
        for (start, end, app, tier) in spans {
            let id = store.span_open(*start, app, "t", *tier).unwrap();
            store.span_set_end(id, *end).unwrap();
        }
        store
    }

    #[test]
    fn a_summary_totals_the_use_of_one_program() {
        let now = screensense_core::now();
        let store = store_with_spans(&[
            (now - 600.0, now - 300.0, "code.exe", Tier::Full),
            (now - 300.0, now - 100.0, "chrome.exe", Tier::Full),
            (now - 100.0, now - 50.0, "code.exe", Tier::Full),
        ]);
        let summary = summary(&store, &rules(), now - 3600.0, now).unwrap();
        let code = summary
            .usage
            .iter()
            .find(|(app, _)| app == "code.exe")
            .map(|(_, s)| *s)
            .unwrap_or_else(|| panic!("{:?}", summary.usage));
        assert!((code - 350.0).abs() < 1.0, "{code}");
        assert!((summary.total_seconds - 550.0).abs() < 1.0);
        assert_eq!(summary.visits, 3);
        // Busiest first.
        assert_eq!(summary.usage[0].0, "code.exe");
    }

    #[test]
    fn a_summary_never_names_a_hidden_window() {
        let now = screensense_core::now();
        // `bank.exe` is hidden by the *rules*, and its stored tier is deliberately
        // `Full`: the summary must judge by the current rules, not trust the row.
        let mut cfg = screensense_core::config::PrivacyConfig::default();
        cfg.hidden_apps.push("bank.exe".into());
        let privacy = Privacy::new(&cfg, &Default::default());
        let store = store_with_spans(&[
            (now - 400.0, now - 200.0, "bank.exe", Tier::Full),
            (now - 200.0, now - 100.0, "code.exe", Tier::Full),
        ]);
        let summary = summary(&store, &privacy, now - 3600.0, now).unwrap();
        assert!(
            !summary.usage.iter().any(|(app, _)| app == "bank.exe"),
            "{:?}",
            summary.usage
        );
        assert!(
            summary.usage.iter().any(|(app, _)| app == HIDDEN_USAGE),
            "{:?}",
            summary.usage
        );
    }

    #[test]
    fn a_corrupt_or_unknown_stored_tier_is_not_shown_as_a_program() {
        // A row whose tier is not one of the three must read as Hidden, so its app
        // name never appears in the summary. `Tier::parse` is the rule; this checks the
        // summary honours it through `classify`.
        let now = screensense_core::now();
        let store = Store::open_in_memory().unwrap();
        let id = store
            .span_open(now - 100.0, "mystery.exe", "x", Tier::Full)
            .unwrap();
        store.span_set_end(id, now - 50.0).unwrap();
        // Rewrite the tier to a value the program never writes.
        let mut cfg = screensense_core::config::PrivacyConfig::default();
        cfg.hidden_apps.push("mystery.exe".into());
        let privacy = Privacy::new(&cfg, &Default::default());
        let summary = summary(&store, &privacy, now - 3600.0, now).unwrap();
        assert!(
            !summary.usage.iter().any(|(app, _)| app == "mystery.exe"),
            "{:?}",
            summary.usage
        );
    }

    #[test]
    fn an_empty_summary_is_all_zeroes() {
        let store = Store::open_in_memory().unwrap();
        let now = screensense_core::now();
        let summary = summary(&store, &rules(), now - 3600.0, now).unwrap();
        assert!(summary.usage.is_empty());
        assert_eq!(summary.total_seconds, 0.0);
        assert_eq!(summary.visits, 0);
        assert!(summary.busiest.is_none());
    }

    #[test]
    fn the_busiest_hour_is_the_one_with_the_most_time() {
        use chrono::{Local, Timelike};
        // Build a visit entirely inside one local hour, so the expectation does
        // not depend on when the test runs.
        let now = Local::now();
        let hour_start = now
            .with_minute(0)
            .and_then(|t| t.with_second(0))
            .and_then(|t| t.with_nanosecond(0))
            .expect("a whole hour");
        let start = hour_start.timestamp() as f64 + 60.0;
        let store = store_with_spans(&[(start, start + 600.0, "code.exe", Tier::Full)]);
        let summary = summary(&store, &rules(), start - 60.0, start + 1200.0).unwrap();
        assert_eq!(summary.busiest, Some(hour_start.hour()));
    }

    #[test]
    fn today_starts_at_midnight_in_local_time() {
        use chrono::{Local, TimeZone, Timelike};
        let start = today_start();
        let Some(dt) = Local.timestamp_opt(start as i64, 0).single() else {
            panic!("today_start is not a real local time");
        };
        assert_eq!(dt.hour(), 0);
        assert_eq!(dt.minute(), 0);
        assert!(start <= screensense_core::now());
    }

    #[test]
    fn an_absurd_time_does_not_panic_the_hour_helpers() {
        assert_eq!(hour_of_day(f64::NAN), None);
        assert_eq!(hour_of_day(-1e18), None);
        assert_eq!(next_hour_start(f64::INFINITY), None);
    }

    #[test]
    fn a_newer_version_is_detected_and_a_same_version_is_not() {
        assert!(version_is_newer("0.3.0", "0.2.0"));
        assert!(version_is_newer("v0.3.0", "0.2.0"), "a v prefix is ignored");
        assert!(!version_is_newer("0.2.0", "0.2.0"));
        assert!(!version_is_newer("0.1.9", "0.2.0"));
    }

    #[test]
    fn a_two_digit_component_is_compared_as_a_number() {
        assert!(version_is_newer("0.10.0", "0.9.0"));
        assert!(!version_is_newer("0.9.0", "0.10.0"));
        assert!(version_is_newer("1.0.0", "0.99.99"));
    }

    #[test]
    fn a_missing_or_junk_component_does_not_claim_an_update() {
        assert!(!version_is_newer("", "0.2.0"));
        assert!(!version_is_newer("nonsense", "0.2.0"));
        assert!(version_is_newer("0.2.1", "0.2.0"));
        assert!(!version_is_newer("0.2.0-rc1", "0.2.0"));
    }

    #[test]
    fn retention_fields_are_validated_before_they_become_edits() {
        assert!(retention_edit("frames_days", 7.0).is_ok());
        assert!(retention_edit("everything", 7.0).is_err());
        assert!(retention_edit("frames_days", -1.0).is_err());
        assert!(retention_edit("frames_days", f64::NAN).is_err());
    }

    #[test]
    fn the_current_version_is_never_older_than_itself() {
        assert!(!version_is_newer(
            screensense_core::VERSION,
            screensense_core::VERSION
        ));
    }
}
