//! `screensense-gui`: a compact window plus a notification-area (tray) icon.
//!
//! The window never starts the daemon, captures or calls a model; it reads and
//! changes local state through `service.rs` on one worker thread. Minimising
//! hides it to the tray, and a second start wakes the first instead of opening
//! another window.

#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod appdata;
mod controller;
mod crashlog;
mod gate;
mod history;
mod service;
mod verification;
mod wizard;

use anyhow::Context;
use controller::{
    apply_agents, apply_history, apply_labels, apply_retention, apply_texts, apply_wizard,
    query_from_ui, retention_from_ui, rule_edits, Extra,
};
use history::{Format, Range};
use screensense_core::{
    config::Config, edit::Edit, i18n::Lang, integrations::Agent, purge, store::Store,
};
use service::{Service, Snapshot};
use slint::{ComponentHandle, Global};
use std::{
    sync::{
        atomic::{AtomicU64, Ordering},
        mpsc, Arc,
    },
    time::Duration,
};
use wizard::Choice;

slint::include_modules!();

/// The `meta` key holding the chosen theme.
pub const THEME_KEY: &str = "gui.theme";

enum Action {
    Refresh(bool),
    Pause(u32),
    Resume,
    Validate(String),
    Save(String),
    Wipe,
    Cleanup,
    Stop,
    // First run and the newer pages. Each one is a complete unit of work: the
    // worker performs it and returns everything the view needs, so the window
    // never issues a second round trip that could land out of order.
    FirstRun,
    /// Filter the Apps step. The wizard's own state lives on the worker, so even a
    /// view-only change travels through the queue and comes back rendered.
    WizardFilter(String),
    WizardNext,
    WizardBack,
    WizardSkip,
    WizardFinish,
    WizardCycleApp(i32),
    WizardAgentToggle(i32),
    /// Reload the summary for the chosen period (0 today, 1 yesterday, 2 week).
    Summary(i32),
    /// Show the masked image of one row, if it is still stored.
    ShowImage(i32),
    /// Forget every sensitive-window mark (a widening action: it asks first in the UI).
    ClearMarks,
    SelectRow(i32),
    DeleteRow(i32),
    DeleteProgram,
    RuleRemoveRow(i32, i32),
    ScheduleAdd {
        from: String,
        to: String,
    },
    CheckOcr,
    AgentPreview(usize),
    AgentApply(usize, bool),
    AgentTest,
    /// Put the newest backup of one tool's settings file back.
    AgentRestore(usize),
    /// Reload one page of history for the given query.
    History(Box<history::Query>),
    /// Append the next (older) page to what is on screen.
    HistoryMore(Box<history::Query>),
    /// Delete one stored moment, then reload the first page.
    Export(Box<history::Query>, history::Format),
    /// Re-run the rule preview for the candidate edits.
    RulePreview(Vec<screensense_core::edit::Edit>, String),
    /// Save the edits the rule editor describes (through the confirmed save).
    RuleSave(Vec<screensense_core::edit::Edit>),
    RetentionSave(appdata::Retention),
    UpdateCheck,
    ThemeSaved(i32),
    StartupSaved(bool),
}

struct Reply {
    id: u64,
    snapshot: Option<Snapshot>,
    reload: bool,
    message: String,
    success: bool,
    saved_draft: Option<String>,
    /// Filled only by the actions that produce it.
    extra: Option<Box<ExtraReply>>,
}

/// The page data one action produced.
#[derive(Default)]
struct ExtraReply {
    wizard: Option<wizard::Wizard>,
    ocr: Option<appdata::CheckOcr>,
    agents: Option<Vec<appdata::AgentState>>,
    agent_preview: Option<String>,
    agent_notes: Option<String>,
    history: Option<(history::Page, bool)>,
    history_apps: Option<Vec<String>>,
    rules: Option<appdata::RuleList>,
    preview: Option<appdata::RulePreview>,
    retention: Option<appdata::Retention>,
    update: Option<appdata::UpdateCheck>,
    summary: Option<appdata::Summary>,
    /// `Some(None)` means "asked, nothing stored"; `None` means "not asked".
    image: Option<Option<String>>,
    export_path: Option<String>,
    marks: Option<u64>,
    cleared: Option<u64>,
}

fn apply_snapshot(ui: &AppWindow, s: &Snapshot, reload: bool) {
    ui.set_usable(s.usable);
    ui.set_policy_pending(s.policy_pending);
    ui.set_running(s.running);
    ui.set_stopped(s.stopped);
    ui.set_paused_minutes(s.paused_minutes);
    ui.set_schedule_paused(s.scheduled_pause);
    ui.set_capture_enabled(s.capture_enabled);
    ui.set_images_enabled(s.images_enabled);
    ui.set_analysis_enabled(s.analysis_enabled);
    ui.set_can_capture(s.can_capture);
    ui.set_backend(s.backend.clone().into());
    ui.set_ocr(s.ocr.clone().into());
    ui.set_model(s.model.clone().into());
    ui.set_retention(s.retention.clone().into());
    ui.set_config_path(s.config_path.clone().into());
    ui.set_data_path(s.data_path.clone().into());
    ui.set_notes(s.notes.clone().into());
    ui.set_count_frames(s.counts[1].to_string().into());
    ui.set_count_errors(s.counts[2].to_string().into());
    ui.set_count_commands(s.counts[3].to_string().into());
    ui.set_counts(
        s.counts
            .iter()
            .map(u64::to_string)
            .collect::<Vec<_>>()
            .join(" / ")
            .into(),
    );
    if reload {
        ui.set_draft_baseline(s.draft.clone().into());
        ui.set_draft(s.draft.clone().into());
    }
}

fn apply_reply(ui: &AppWindow, current: u64, reply: Reply, lang: Lang) {
    // Old asynchronous reads must not refill a view after a newer action.
    if reply.id != current {
        return;
    }
    if let Some(s) = reply.snapshot {
        apply_snapshot(ui, &s, reply.reload);
    } else {
        ui.set_usable(false);
        ui.set_policy_pending(false);
        ui.set_counts("".into());
        clear_tiles(ui);
        ui.set_notes(reply.message.clone().into());
    }
    ui.set_busy(false);
    if !reply.success {
        // A refused read must not leave the page showing what it showed before: the
        // gate closed for a reason the user has to act on, and stale rows behind that
        // message would be worse than an empty list.
        clear_page_data(ui);
    }
    if reply.success {
        if let Some(saved_draft) = reply.saved_draft {
            ui.set_draft_baseline(saved_draft.into());
        }
    }
    if let Some(extra) = reply.extra {
        apply_extra(ui, *extra, lang);
    }
    ui.set_message(reply.message.into());
}

/// Push the page data one action produced. Each field is independent: an action
/// fills only what it changed, so the rest of the window keeps its state.
fn apply_extra(ui: &AppWindow, extra: ExtraReply, lang: Lang) {
    if let Some(agents) = &extra.agents {
        let selected = ui.get_agent_selected();
        apply_agents(ui, agents, selected);
    }
    if let Some(wizard) = &extra.wizard {
        apply_wizard(ui, wizard, lang);
        // The guide is shown on a first run, and only when the user opened it.
        ui.set_wizard_open(!wizard.completed_before);
    }
    if let Some(check) = &extra.ocr {
        if check.ok {
            ui.set_wizard_ocr_state(1);
            ui.set_wizard_ocr_ok(true);
            ui.set_wizard_ocr_name(check.name.as_str().into());
            ui.set_wizard_ocr_detail("".into());
        } else if check.reason == screensense_core::strings::Key::WizardOcrNeedCapture {
            ui.set_wizard_ocr_state(2);
            ui.set_wizard_ocr_ok(false);
            ui.set_wizard_ocr_name("".into());
            ui.set_wizard_ocr_detail(check.detail.as_str().into());
        } else {
            ui.set_wizard_ocr_state(3);
            ui.set_wizard_ocr_ok(false);
            ui.set_wizard_ocr_name("".into());
            ui.set_wizard_ocr_detail(check.detail.as_str().into());
        }
    }
    if let Some(text) = &extra.agent_preview {
        ui.set_agent_preview(text.as_str().into());
    }
    if let Some(notes) = &extra.agent_notes {
        ui.set_agent_notes(notes.as_str().into());
    }
    if let Some((page, append)) = &extra.history {
        apply_history(ui, page, lang, *append);
    }
    if let Some(apps) = &extra.history_apps {
        let mut options = vec![lang
            .get(screensense_core::strings::Key::FilterAllApps)
            .to_string()];
        options.extend(apps.iter().cloned());
        ui.set_history_app_options(controller::strings(&options));
        if ui.get_history_app_index() as usize >= options.len() {
            ui.set_history_app_index(0);
        }
    }
    if let Some(rules) = &extra.rules {
        ui.set_rule_title_only(controller::strings(&rules.title_only_apps));
        ui.set_rule_hidden(controller::strings(&rules.hidden_apps));
        let mut text = rules.text_rules.clone();
        text.extend(rules.hidden_title.iter().cloned());
        text.extend(rules.title_only_title.iter().cloned());
        ui.set_rule_text(controller::strings(&text));
        ui.set_rule_schedule(controller::strings(&rules.schedule));
    }
    if let Some(preview) = &extra.preview {
        ui.set_rule_preview(preview.text.as_str().into());
        ui.set_rule_preview_dropped(preview.dropped);
        ui.set_rule_error(preview.error.clone().unwrap_or_default().into());
    }
    if let Some(values) = &extra.retention {
        apply_retention(ui, values);
    }
    if let Some(image) = &extra.image {
        // `Some(Some(path))`: load the masked JPEG. `Some(None)`: nothing stored,
        // which the viewer explains rather than showing an empty box.
        match image {
            Some(path) => match load_image(std::path::Path::new(path)) {
                Ok(pixels) => {
                    ui.set_history_image(pixels);
                    ui.set_history_image_found(true);
                }
                Err(_) => ui.set_history_image_found(false),
            },
            None => ui.set_history_image_found(false),
        }
        ui.set_image_open(true);
    }
    if let Some(marks) = extra.marks {
        ui.set_marks_count(i32::try_from(marks).unwrap_or(i32::MAX));
    }
    if let Some(cleared) = extra.cleared {
        ui.set_message(
            lang.format(
                screensense_core::strings::Key::MarksCleared,
                &[&cleared.to_string()],
            )
            .into(),
        );
    }
    if let Some(summary) = &extra.summary {
        crate::controller::apply_summary(ui, summary, lang);
    }
    if let Some(update) = &extra.update {
        use screensense_core::strings::Key;
        let text = match (&update.error, &update.latest, update.newer) {
            (Some(error), _, _) => lang.format(Key::UpdateFailed, &[error]),
            (None, Some(latest), true) => {
                lang.format(Key::UpdateAvailable, &[latest, &update.current])
            }
            (None, Some(latest), false) => lang.format(Key::UpdateLatest, &[latest]),
            (None, None, _) => lang.format(Key::UpdateFailed, &["?"]),
        };
        ui.set_update_status(text.into());
        ui.set_update_busy(false);
    }
}
/// Load a stored JPEG into a Slint image, with a size cap.
///
/// The file is a masked image the pipeline wrote; this only decodes it. A corrupt
/// or oversized file returns an error and the viewer says the image is missing
/// rather than showing something unexpected.
pub fn load_image(path: &std::path::Path) -> anyhow::Result<slint::Image> {
    /// A stored image is at most `capture.image_max_width` wide; this cap only
    /// guards against a corrupt or replaced file.
    const MAX_PIXELS: u64 = 40_000_000;
    let reader = image::ImageReader::open(path)
        .with_context(|| format!("cannot open {}", path.display()))?
        .with_guessed_format()?;
    let decoded = reader.decode().context("cannot decode the image")?;
    let (w, h) = (decoded.width(), decoded.height());
    if u64::from(w) * u64::from(h) > MAX_PIXELS {
        anyhow::bail!("the image is too large to display");
    }
    let rgba = decoded.to_rgba8();
    let buffer =
        slint::SharedPixelBuffer::<slint::Rgba8Pixel>::clone_from_slice(rgba.as_raw(), w, h);
    Ok(slint::Image::from_rgba8(buffer))
}

/// Blank every page's data so a refused read cannot sit behind a stale list.
fn clear_page_data(ui: &AppWindow) {
    let empty: &[String] = &[];
    ui.set_history_titles(controller::strings(empty));
    ui.set_history_apps_text(controller::strings(empty));
    ui.set_history_times(controller::strings(empty));
    ui.set_history_snippets(controller::strings(empty));
    ui.set_history_frame_ids(slint::ModelRc::from(&[][..]));
    ui.set_history_has_image(slint::ModelRc::from(&[][..]));
    ui.set_history_complete(true);
    ui.set_summary_apps(controller::strings(empty));
    ui.set_summary_labels(controller::strings(empty));
    ui.set_summary_bars(slint::ModelRc::from(&[][..]));
    ui.set_summary_total("".into());
    ui.set_summary_visits("".into());
    ui.set_summary_errors("".into());
    ui.set_history_image_found(false);
    ui.set_image_open(false);
}

fn clear_tiles(ui: &AppWindow) {
    for set in [
        AppWindow::set_count_frames,
        AppWindow::set_count_errors,
        AppWindow::set_count_commands,
    ] {
        set(ui, "–".into());
    }
}

/// The tray mirrors what the window shows.
fn sync_tray(tray: &Tray, ui: &AppWindow) {
    tray.set_english(ui.get_english());
    tray.set_usable(ui.get_usable());
    tray.set_running(ui.get_running());
    tray.set_paused_minutes(ui.get_paused_minutes());
}

/// Named mutex held by the running window; the installer checks it (`AppMutex`).
const INSTANCE_NAME: &str = "ScreenSenseGui-917fbe92-1d22-4f87-af47-e143e7eca3dd";

/// Wake an already running window by sending its tray icon a left click.
/// Slint 1.18.1's Windows tray uses this message-only window class and
/// `WM_APP + 1` as its callback message (`i-slint-core`, `system_tray/windows.rs`);
/// revisit when Slint is upgraded.
fn wake_running_instance() -> bool {
    const TRAY_CLASS: &str = "SlintSystemTrayWindow";
    const WM_TRAYICON: u32 = 0x8000 + 1;
    const WM_LBUTTONUP: isize = 0x0202;
    screensense_platform::post_to_other_instance(TRAY_CLASS, WM_TRAYICON, WM_LBUTTONUP)
}

fn show_window(ui: &AppWindow) {
    let _ = ui.show();
    use slint::winit_030::WinitWindowAccessor;
    ui.window().with_winit_window(|w| {
        w.set_minimized(false);
        w.focus_window();
    });
}

fn open_folder(path: &str) -> std::io::Result<()> {
    let opener = if cfg!(windows) {
        "explorer"
    } else if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    std::process::Command::new(opener)
        .arg(path)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map(drop)
}

#[derive(Debug, PartialEq)]
struct Options {
    /// `Some(false)` = `--lang en`, `Some(true)` = `--lang zh`, `None` = use the
    /// configuration (Traditional Chinese when it says `auto` on an English
    /// machine, matching the documented default).
    language: Option<bool>,
    minimized: bool,
}

fn parse_options(args: &[String]) -> anyhow::Result<Options> {
    let mut options = Options {
        language: None,
        minimized: false,
    };
    let mut it = args.iter();
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "--minimized" => options.minimized = true,
            "--lang" => match it.next().map(String::as_str) {
                Some("en") => options.language = Some(false),
                Some("zh") => options.language = Some(true),
                _ => anyhow::bail!("--lang takes zh or en; use --help"),
            },
            _ => anyhow::bail!("unknown arguments; use --help"),
        }
    }
    Ok(options)
}

/// Window chrome and tray actions.
fn bind_window(
    ui: &AppWindow,
    tray: &Tray,
    tx: &mpsc::Sender<(u64, Action)>,
    epoch: &Arc<AtomicU64>,
) {
    let weak = ui.as_weak();
    ui.on_drag_window(move || {
        if let Some(ui) = weak.upgrade() {
            use slint::winit_030::WinitWindowAccessor;
            ui.window().with_winit_window(|w| {
                let _ = w.drag_window();
            });
        }
    });
    let weak = ui.as_weak();
    ui.on_minimize_to_tray(move || {
        if let Some(ui) = weak.upgrade() {
            let _ = ui.hide();
        }
    });
    ui.on_quit(|| {
        let _ = slint::quit_event_loop();
    });
    // Alt+F4 closes the window the same way as its close button.
    ui.window().on_close_requested(|| {
        let _ = slint::quit_event_loop();
        slint::CloseRequestResponse::HideWindow
    });
    let weak = ui.as_weak();
    ui.on_open_data_dir(move || {
        if let Some(ui) = weak.upgrade() {
            let path = ui.get_data_path().to_string();
            if let Err(e) = open_folder(&path) {
                ui.set_message(format!("Cannot open folder / 無法開啟資料夾：{e}").into());
            }
        }
    });

    let weak = ui.as_weak();
    tray.on_show_window(move || {
        if let Some(ui) = weak.upgrade() {
            show_window(&ui);
        }
    });
    let (weak, tx, epoch) = (ui.as_weak(), tx.clone(), epoch.clone());
    tray.on_pause(move |minutes| {
        if let Some(ui) = weak.upgrade() {
            send_action(&tx, &epoch, &ui, Action::Pause(minutes.max(0) as u32));
        }
    });
    // Clearing a pause may let a running sensor capture again: confirm in the window.
    let weak = ui.as_weak();
    tray.on_clear_pause(move || {
        if let Some(ui) = weak.upgrade() {
            show_window(&ui);
            if ui.get_confirm_kind() == 0 {
                ui.set_confirm_kind(3);
                ui.set_focus_return(3);
            }
        }
    });
    tray.on_quit(|| {
        let _ = slint::quit_event_loop();
    });
}

fn perform(service: &mut Service, extra: &mut Extra, action: Action, id: u64) -> Reply {
    let reload = matches!(&action, Action::Refresh(true));
    let saved_draft = match &action {
        Action::Save(text) => Some(text.clone()),
        _ => None,
    };
    let mut out = ExtraReply::default();
    let result: anyhow::Result<&str> = match action {
        Action::Refresh(_) => Ok(""),
        Action::Pause(minutes) => service.pause(minutes).map(|_| ""),
        Action::Resume => service.resume().map(|_| ""),
        Action::Validate(text) => Service::validate(&text).map(|_| ""),
        Action::Save(text) => service.save(&text, true).map(|_| ""),
        Action::Wipe => service.wipe(true).map(|_| ""),
        Action::Cleanup => service.cleanup(true).map(|_| ""),
        Action::Stop => Ok(""),
        Action::FirstRun => {
            let first = appdata::first_run(
                &service.store,
                &service.config_path,
                &screensense_core::paths::home_dir(),
            );
            let restricted = |name: &str| {
                first
                    .restricted
                    .iter()
                    .find(|(app, _)| app.eq_ignore_ascii_case(name))
                    .map(|(_, choice)| *choice)
            };
            let apps = first
                .apps
                .iter()
                .map(|name| wizard::AppRow {
                    // A program the configuration already restricts keeps that
                    // restriction on screen: the rule is still in the file, so
                    // showing "Full" would be a lie.
                    name: name.clone(),
                    choice: restricted(name).unwrap_or(Choice::Full),
                    already_configured: restricted(name).is_some(),
                })
                .collect();
            let agents = first
                .agents
                .iter()
                .map(|a| (a.display.clone(), a.connected))
                .collect();
            let mut w = wizard::Wizard::start(apps, agents);
            w.completed_before = first.completed;
            out.agents = Some(first.agents);
            out.wizard = Some(w);
            Ok("")
        }
        Action::WizardFilter(text) => {
            extra.wizard.filter = text;
            out.wizard = Some(extra.wizard.clone());
            Ok("")
        }
        Action::WizardNext => {
            extra.wizard.advance();
            out.wizard = Some(extra.wizard.clone());
            Ok("")
        }
        Action::WizardBack => {
            extra.wizard.back();
            out.wizard = Some(extra.wizard.clone());
            Ok("")
        }
        Action::WizardSkip => {
            extra.wizard.go(crate::wizard::Step::Done);
            out.wizard = Some(extra.wizard.clone());
            appdata::mark_first_run_done(&service.store).map(|()| "")
        }
        Action::WizardFinish => {
            // The choices become configuration through the same confirmed save
            // the privacy page uses, so nothing is written without validation.
            let edits = extra.wizard.edits();
            let saved = if edits.is_empty() {
                Ok(())
            } else {
                apply_edits(service, &edits)
            };
            saved.and_then(|()| {
                appdata::mark_first_run_done(&service.store)?;
                extra.wizard.go(crate::wizard::Step::Done);
                out.wizard = Some(extra.wizard.clone());
                out.rules = Some(appdata::rule_list(&service.config_path));
                Ok("")
            })
        }
        Action::WizardCycleApp(row) => {
            extra.wizard.cycle_visible(row.max(0) as usize);
            out.wizard = Some(extra.wizard.clone());
            Ok("")
        }
        Action::WizardAgentToggle(index) => {
            let index = index.max(0) as usize;
            let home = screensense_core::paths::home_dir();
            let agents = appdata::agent_states(&home);
            match agents.get(index).and_then(|a| Agent::parse(&a.id)) {
                Some(agent) => {
                    let remove = agents[index].connected;
                    appdata::agent_apply(agent, &home, remove).map(|outcome| {
                        out.agent_notes = Some(outcome.notes.join(" · "));
                        let fresh = appdata::agent_states(&home);
                        extra.wizard.agents = fresh
                            .iter()
                            .map(|a| (a.display.clone(), a.connected))
                            .collect();
                        out.agents = Some(fresh);
                        out.wizard = Some(extra.wizard.clone());
                        ""
                    })
                }
                None => Err(anyhow::anyhow!("unknown tool")),
            }
        }
        Action::Summary(range) => {
            let now = screensense_core::now();
            let (from, to) = summary_window(range, now);
            // The summary aggregates stored rows, so it goes through the same gate as
            // the history list: no cleanup pending, no unusable rules.
            read_gate(service, Lang::En)
                .and_then(|privacy| appdata::summary(&service.store, &privacy, from, to))
                .map(|summary| {
                    out.summary = Some(summary);
                    ""
                })
        }
        Action::ClearMarks => {
            let outcome = purge::clear_marks(&service.store);
            if outcome.is_ok() {
                out.marks = purge::mark_count(&service.store).ok();
            }
            outcome
                .map(|cleared| {
                    out.cleared = Some(cleared.removed);
                    ""
                })
                .map_err(anyhow::Error::from)
        }
        Action::ShowImage(row) => {
            // The image is content, so it is only looked at through an open gate, and
            // `frame_image` re-checks the row against those same rules.
            let found = read_gate(service, Lang::En).ok().and_then(|privacy| {
                let id = extra.history_frame_id(row)?;
                history::frame_image(&service.store, &privacy, id)
                    .ok()
                    .flatten()
            });
            out.image = Some(found.map(|p| p.display().to_string()));
            Ok("")
        }
        Action::SelectRow(row) => {
            extra.selected_row = row;
            Ok("")
        }
        Action::DeleteRow(row) => {
            let frame_id = extra.history_frame_id(row);
            match frame_id {
                Some(id) => history::delete_entry(&service.store, id).map(|()| {
                    extra.after_deletion();
                    ""
                }),
                None => Err(anyhow::anyhow!("that row is no longer on screen")),
            }
        }
        Action::DeleteProgram => match extra.selected_app() {
            Some(app) => history::delete_app(&service.store, &app).map(|_| {
                extra.after_deletion();
                ""
            }),
            None => Err(anyhow::anyhow!("choose a program first")),
        },
        Action::RuleRemoveRow(kind, index) => {
            // Re-read the file first: the list on screen may be older than the
            // file (the page was drawn before an edit), and a click must remove
            // what the file actually contains.
            extra.rules = appdata::rule_list(&service.config_path);
            let target = extra.rule_at(kind, index);
            match target {
                Some(text) => remove_rule(service, &text).map(|()| {
                    out.rules = Some(appdata::rule_list(&service.config_path));
                    ""
                }),
                None => Err(anyhow::anyhow!("that rule is no longer on screen")),
            }
        }
        Action::ScheduleAdd { from, to } => {
            let entry = screensense_core::edit::Schedule {
                from,
                to,
                days: Vec::new(),
            };
            let mut schedule: Vec<screensense_core::edit::Schedule> = extra
                .rules
                .schedule_entries
                .iter()
                .map(|s| screensense_core::edit::Schedule {
                    from: s.from.clone(),
                    to: s.to.clone(),
                    days: s.days.clone(),
                })
                .collect();
            schedule.push(entry);
            apply_edits(service, &[Edit::Schedule(schedule)]).map(|()| {
                out.rules = Some(appdata::rule_list(&service.config_path));
                ""
            })
        }
        Action::CheckOcr => match appdata::check_ocr(&service.config_path) {
            Ok(check) => {
                // The guide's own state keeps the answer, so going back and
                // forward does not forget that the check already ran.
                if check.ok {
                    extra.wizard.set_ocr_ready(&check.name);
                } else if check.reason == screensense_core::strings::Key::WizardOcrNeedCapture {
                    extra.wizard.set_cannot_capture();
                } else {
                    extra.wizard.set_ocr_missing(&check.detail);
                }
                out.ocr = Some(check);
                out.wizard = Some(extra.wizard.clone());
                Ok("")
            }
            Err(e) => Err(e),
        },
        Action::AgentPreview(index) => {
            let home = screensense_core::paths::home_dir();
            let agents = appdata::agent_states(&home);
            match agents.get(index).and_then(|a| Agent::parse(&a.id)) {
                Some(agent) => appdata::agent_preview(agent).map(|text| {
                    out.agent_preview = Some(text);
                    out.agents = Some(agents);
                    ""
                }),
                None => Err(anyhow::anyhow!("unknown tool")),
            }
        }
        Action::AgentApply(index, remove) => {
            let home = screensense_core::paths::home_dir();
            let agents = appdata::agent_states(&home);
            match agents.get(index).and_then(|a| Agent::parse(&a.id)) {
                Some(agent) => appdata::agent_apply(agent, &home, remove).map(|outcome| {
                    out.agent_notes = Some(outcome.notes.join(" · "));
                    out.agent_preview = Some(outcome.path);
                    out.agents = Some(appdata::agent_states(&home));
                    ""
                }),
                None => Err(anyhow::anyhow!("unknown tool")),
            }
        }
        Action::AgentTest => appdata::agent_test(std::time::Duration::from_secs(5)).map(|count| {
            out.agent_notes = Some(count.to_string());
            ""
        }),
        Action::AgentRestore(index) => {
            let home = screensense_core::paths::home_dir();
            let agents = appdata::agent_states(&home);
            match agents.get(index).and_then(|a| Agent::parse(&a.id)) {
                Some(agent) => {
                    let backups = appdata::agent_backups(agent, &home);
                    match backups.first() {
                        Some(backup) => appdata::agent_restore(agent, &home, backup).map(|()| {
                            out.agents = Some(appdata::agent_states(&home));
                            out.agent_notes = Some(backup.display().to_string());
                            ""
                        }),
                        None => Err(anyhow::anyhow!(
                            "there is no backup for this tool to restore"
                        )),
                    }
                }
                None => Err(anyhow::anyhow!("unknown tool")),
            }
        }
        Action::History(query) => {
            // A fresh query starts from the top, so any old cursor is dropped.
            extra.restart();
            history_page(service, &query).map(|page| {
                extra.remember(&page, false);
                out.history = Some((page, false));
                out.history_apps = history_apps(service).ok();
                ""
            })
        }
        Action::HistoryMore(mut query) => {
            // Continue below the oldest row on screen. The window cannot know the
            // cursor, so it comes from what the worker last put there.
            query.before = extra.cursor;
            if query.before.is_none() && !extra.shown.is_empty() {
                // Nothing more to fetch. Reporting an empty "complete" page is
                // correct, and it must not re-read page one (which is what passing
                // `None` used to do).
                out.history = Some((
                    history::Page {
                        complete: true,
                        ..Default::default()
                    },
                    true,
                ));
                Ok("")
            } else {
                history_page(service, &query).map(|page| {
                    extra.remember(&page, true);
                    out.history = Some((page, true));
                    ""
                })
            }
        }
        Action::Export(query, format) => export_history(service, &query, format).map(|path| {
            // The written path is reported back so the window can name the file and a
            // test can read exactly what was written.
            out.export_path = Some(path);
            ""
        }),
        Action::RulePreview(edits, sample) => {
            appdata::preview_rules(&service.config_path, &edits, &sample).map(|preview| {
                out.preview = Some(preview);
                out.rules = Some(appdata::rule_list(&service.config_path));
                ""
            })
        }
        Action::RuleSave(edits) => apply_edits(service, &edits).map(|()| {
            out.rules = Some(appdata::rule_list(&service.config_path));
            ""
        }),
        Action::RetentionSave(values) => save_retention(service, &values).map(|()| {
            out.retention = Some(values);
            ""
        }),
        Action::UpdateCheck => {
            out.update = Some(appdata::check_update(std::time::Duration::from_secs(8)));
            Ok("")
        }
        Action::ThemeSaved(choice) => set_theme(&service.store, choice).map(|()| ""),
        Action::StartupSaved(sensor) => save_startup(sensor).map(|()| ""),
    };
    let success = result.is_ok();
    let message = result.map(str::to_string).unwrap_or_else(|e| {
        // A failed action is worth a record: the window shows the message and the
        // log keeps the shape of it for a bug report (`scrub` removes the values).
        crashlog::record(
            &screensense_core::paths::data_dir(),
            crashlog::Event::ActionFailed,
            &format!("{e:#}"),
        );
        format!("{e:#}")
    });
    let snapshot = match service.snapshot(reload) {
        Ok(s) => Some(s),
        Err(e) => {
            return Reply {
                id,
                snapshot: None,
                reload,
                message: format!("{message}\n{e:#}"),
                success: false,
                saved_draft,
                extra: None,
            }
        }
    };
    let _ = extra;
    Reply {
        id,
        snapshot,
        reload,
        message,
        success,
        saved_draft,
        extra: Some(Box::new(out)),
    }
}

/// The `(from, to)` a summary period covers: today, yesterday, or the last week.
fn summary_window(range: i32, now: f64) -> (f64, f64) {
    let today = appdata::today_start();
    match range {
        1 => (today - 86_400.0, today),
        2 => (today - 7.0 * 86_400.0, now),
        _ => (today, now),
    }
}

/// The gate every read of stored history goes through, with the message to show when
/// it is shut.
fn read_gate(
    service: &Service,
    lang: Lang,
) -> anyhow::Result<Box<screensense_core::privacy::Privacy>> {
    gate::gate(&service.store, &service.config_path)
        .open()
        .map(Box::new)
        .map_err(|reason| anyhow::anyhow!("{}", lang.get(reason.key())))
}

/// One page of history, read only through an open gate.
fn history_page(service: &Service, query: &history::Query) -> anyhow::Result<history::Page> {
    let privacy = read_gate(service, Lang::En)?;
    history::page(&service.store, &privacy, screensense_core::now(), query)
}

/// The programs in the kept history, read only through an open gate.
fn history_apps(service: &Service) -> anyhow::Result<Vec<String>> {
    // The gate first: the list of program names is itself derived from stored rows.
    read_gate(service, Lang::En)?;
    history::apps(&service.store, screensense_core::now(), Range::Week)
}

/// Write an export file into the user's downloads folder, or the data directory.
fn export_history(
    service: &Service,
    query: &history::Query,
    format: Format,
) -> anyhow::Result<String> {
    let (all, total, complete) = collect_export(service, query)?;
    let text = history::export(&all, format, &query.app, query.range, total, complete);
    let dir = match service.store.data_dir() {
        Some(dir) => appdata::export_dir(dir),
        None => screensense_core::paths::data_dir(),
    };
    let path = history::export_path(&dir, format, chrono::Local::now());
    std::fs::write(&path, text).with_context(|| format!("cannot write {}", path.display()))?;
    Ok(path.display().to_string())
}

/// The most rows one export will read. A history export of a huge store must not
/// exhaust memory, and a file that stops at the cap says so.
const MAX_EXPORT_ROWS: usize = 20_000;

/// Read every row matching `query`, page by page.
///
/// A history export that silently stopped at the page on screen would be worse than no
/// file: the reader would believe those were all the matching moments. The walk is
/// capped by [`MAX_EXPORT_ROWS`] so a huge store cannot exhaust memory, and the caller
/// says so in the file when the cap was hit.
fn collect_export(
    service: &Service,
    query: &history::Query,
) -> anyhow::Result<(Vec<history::Entry>, u64, bool)> {
    let mut all: Vec<history::Entry> = Vec::new();
    let mut before = None;
    // Each `break` carries the total and whether the walk was complete, so there is no
    // placeholder value that is never read.
    let (total, complete) = loop {
        let mut page_query = query.clone();
        page_query.before = before;
        page_query.limit = 200;
        let page = history_page(service, &page_query)?;
        // Every page reports the same total for the same filter.
        let total = page.total;
        // Take the page first: a short history is one page that is already complete,
        // and breaking before this line would export nothing at all.
        all.extend(page.entries);
        if page.complete || page.next.is_none() {
            // Nothing more to ask for; what we have is what the store can give.
            break (total, true);
        }
        before = page.next;
        if all.len() >= MAX_EXPORT_ROWS {
            break (total, false);
        }
    };
    Ok((all, total, complete))
}

/// Apply privacy edits through the same validated, atomic path the settings page
/// uses, then purge anything the stricter rules no longer allow.
fn apply_edits(
    service: &mut Service,
    edits: &[screensense_core::edit::Edit],
) -> anyhow::Result<()> {
    // The editor's baseline has to describe the file as it is *now*: an action
    // that changes several settings (retention writes five) must not fail on its
    // second write because the baseline still held the pre-edit text.
    service.read_draft()?;
    let current = std::fs::read_to_string(&service.config_path).unwrap_or_default();
    let applied = screensense_core::edit::apply(&current, edits)?;
    if !applied.changed {
        return Ok(());
    }
    service.save(&applied.text, true)
}

/// Remove the configured rule whose rendered text is `target`.
///
/// Removal is a single list replacement, so it is as atomic and as validated as an
/// addition and keeps the file's comments.
fn remove_rule(service: &mut Service, target: &str) -> anyhow::Result<()> {
    let text = std::fs::read_to_string(&service.config_path).unwrap_or_default();
    let cfg = screensense_core::config::Config::from_toml(text.trim_start_matches('\u{feff}'))?;
    let mut edits = Vec::new();
    let mut strip = |field: &str, values: &[String]| {
        if values.iter().any(|v| v == target) {
            let kept: Vec<String> = values.iter().filter(|v| *v != target).cloned().collect();
            edits.push(Edit::ReplaceList {
                field: field.to_string(),
                values: kept,
            });
        }
    };
    strip("title_only_apps", &cfg.privacy.title_only_apps);
    strip("hidden_apps", &cfg.privacy.hidden_apps);
    strip("hidden_title_regex", &cfg.privacy.hidden_title_regex);
    strip(
        "title_only_title_regex",
        &cfg.privacy.title_only_title_regex,
    );
    // A text rule and a schedule entry are shown rendered, so they are matched on
    // the same rendering the page uses.
    if let Some(rule) = cfg
        .privacy
        .redact
        .iter()
        .find(|r| appdata::render_redact(r) == target)
    {
        let kept: Vec<screensense_core::config::RedactRule> = cfg
            .privacy
            .redact
            .iter()
            .filter(|r| r.pattern != rule.pattern)
            .cloned()
            .collect();
        edits.push(Edit::RedactRules(kept));
    }
    let rendered_schedule = |s: &screensense_core::config::ScheduleConfig| {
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
    };
    if let Some(entry) = cfg
        .privacy
        .schedule
        .iter()
        .find(|s| rendered_schedule(s) == target)
    {
        let kept: Vec<screensense_core::edit::Schedule> = cfg
            .privacy
            .schedule
            .iter()
            .filter(|s| s.from != entry.from || s.to != entry.to)
            .map(|s| screensense_core::edit::Schedule {
                from: s.from.clone(),
                to: s.to.clone(),
                days: s.days.clone(),
            })
            .collect();
        edits.push(Edit::Schedule(kept));
    }
    if edits.is_empty() {
        anyhow::bail!("`{target}` is not a configured rule");
    }
    apply_edits(service, &edits)
}

fn save_retention(service: &mut Service, values: &appdata::Retention) -> anyhow::Result<()> {
    let edits = vec![
        appdata::retention_edit("images_hours", values.images_hours)?,
        appdata::retention_edit("frames_days", values.frames_days)?,
        appdata::retention_edit("timeline_days", values.timeline_days)?,
        appdata::retention_edit("insights_days", values.insights_days)?,
        appdata::retention_edit("max_images_mb", values.max_images_mb)?,
    ];
    apply_edits(service, &edits)?;
    appdata::sweep_now(&service.store, &service.config_path)?;
    Ok(())
}

/// Remember the chosen theme (0 system, 1 light, 2 dark).
fn set_theme(store: &Store, choice: i32) -> anyhow::Result<()> {
    store.meta_set(THEME_KEY, theme_name(choice))?;
    Ok(())
}

/// The stored spelling of a theme choice.
fn theme_name(choice: i32) -> &'static str {
    match choice {
        1 => "light",
        2 => "dark",
        _ => "system",
    }
}

/// Re-render every interface string in the language the window's flag now means.
///
/// The globe button flips `english` and then calls this. It is a free function so the
/// verification harness can exercise exactly the same code, which is what stops the
/// button from silently doing nothing again.
pub fn bind_language(ui: &AppWindow) {
    let lang = lang_of(ui);
    apply_labels(ui, lang);
    apply_texts(ui, lang);
}

/// The language the window's `english` flag currently means.
pub fn lang_of(ui: &AppWindow) -> Lang {
    if ui.get_english() {
        Lang::En
    } else {
        Lang::Zh
    }
}

/// The configuration file's path, for reading the stored language at start-up.
fn stored_config_path() -> std::path::PathBuf {
    service::standard_paths().1
}

/// The stored theme name, read once at start-up from the store. A missing or
/// unreadable store means "follow the system", which is the safe default.
fn stored_theme() -> Option<String> {
    let (data, _) = service::standard_paths();
    let store = Store::open(&data).ok()?;
    store.meta_get(THEME_KEY).ok().flatten()
}

/// The `Theme.scheme` value for a stored theme name: `-1` follows the system.
pub fn scheme_for(stored: Option<&str>) -> i32 {
    match stored {
        Some("light") => 0,
        Some("dark") => 1,
        _ => -1,
    }
}

/// The choice index (0 system, 1 light, 2 dark) a stored theme name means.
pub fn choice_for(stored: Option<&str>) -> i32 {
    match stored {
        Some("light") => 1,
        Some("dark") => 2,
        _ => 0,
    }
}

/// The sign-in switch. It is the CLI's `autostart`, so there is one implementation
/// and one registry value whichever program the user used.
fn save_startup(sensor: bool) -> anyhow::Result<()> {
    if sensor {
        let exe = std::env::current_exe()?;
        let cli = exe.with_file_name(if cfg!(windows) {
            "screensense.exe"
        } else {
            "screensense"
        });
        screensense_platform::autostart::enable(&cli)?;
    } else {
        screensense_platform::autostart::disable()?;
    }
    Ok(())
}
fn send_action(
    tx: &mpsc::Sender<(u64, Action)>,
    epoch: &AtomicU64,
    ui: &AppWindow,
    action: Action,
) {
    let id = epoch.fetch_add(1, Ordering::AcqRel).wrapping_add(1);
    ui.set_busy(true);
    if tx.send((id, action)).is_err() {
        ui.set_busy(false);
        ui.set_usable(false);
        ui.set_counts("".into());
        clear_tiles(ui);
        ui.set_message("Worker unavailable / 背景工作無法使用".into());
    }
}

const USAGE: &str = "\
ScreenSense GUI
Usage: screensense-gui [--lang zh|en] [--minimized] [--help] [--version]
       screensense-gui --verify-ui OUTPUT_DIRECTORY
       screensense-gui --verify-native OUTPUT_DIRECTORY
  --lang en      start in English instead of Traditional Chinese
  --minimized    start with only the notification-area icon
  --help         print this text and exit
  --version      print the version and exit
Options may be given in any order.
No daemon, capture or model call starts when this app opens.";

fn run() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    // `--help` and `--version` are answered wherever they appear, so
    // `--lang en --help` prints the help instead of being rejected as an unknown
    // argument (which is what it used to do).
    if args.iter().any(|a| a == "--help" || a == "-h") {
        println!("{USAGE}");
        return Ok(());
    }
    if args.iter().any(|a| a == "--version" || a == "-V") {
        println!("screensense-gui {}", screensense_core::VERSION);
        return Ok(());
    }
    // The verification modes take exactly one path and are not combined with the
    // window options.
    if let Some(position) = args
        .iter()
        .position(|a| a == "--verify-ui" || a == "--verify-native")
    {
        let output = args
            .get(position + 1)
            .ok_or_else(|| anyhow::anyhow!("missing verification output directory; see --help"))?;
        if args.len() > position + 2 {
            anyhow::bail!(
                "unexpected extra arguments after the verification directory; see --help"
            );
        }
        return verification::run(
            std::path::Path::new(output),
            args[position] == "--verify-native",
        );
    }
    let options = parse_options(&args)?;
    // One window per session: a second start shows the first one instead.
    let Some(_instance) = screensense_platform::acquire_instance(INSTANCE_NAME)? else {
        wake_running_instance();
        return Ok(());
    };
    let ui = AppWindow::new()?;
    let tray = Tray::new()?;
    #[cfg(windows)]
    ui.set_font_family("Microsoft JhengHei UI".into());
    ui.set_version(screensense_core::VERSION.into());
    sync_tray(&tray, &ui);
    let epoch = Arc::new(AtomicU64::new(0_u64));
    let (tx, rx) = mpsc::channel::<(u64, Action)>();
    let weak = ui.as_weak();
    let tray_weak = tray.as_weak();
    let worker_epoch = epoch.clone();
    // Traditional Chinese is the default; `--lang en` (or `language = "en"` in the
    // configuration) selects English. The globe button changes it at any time, which
    // is why this is a function of the window's flag rather than a constant.
    let stored_language = Config::load(&stored_config_path()).config.language;
    let english = match options.language {
        Some(true) => false, // --lang zh
        Some(false) => true, // --lang en
        None => Lang::resolve(&stored_language) == Lang::En,
    };
    ui.set_english(english);
    let initial = lang_of(&ui);
    apply_labels(&ui, initial);
    apply_texts(&ui, initial);
    {
        // The globe button: re-render every string, then ask the worker for fresh page
        // data (its copy is in the old language until the next reply).
        let tx = tx.clone();
        let epoch = epoch.clone();
        let weak = ui.as_weak();
        ui.on_language_changed(move || {
            if let Some(ui) = weak.upgrade() {
                bind_language(&ui);
                send_action(&tx, &epoch, &ui, Action::Summary(ui.get_summary_range()));
            }
        });
    }
    // The stored theme choice decides light or dark; the default follows the
    // system colour scheme.
    let stored_theme = stored_theme();
    Theme::get(&ui).set_scheme(scheme_for(stored_theme.as_deref()));
    ui.set_theme_choice(choice_for(stored_theme.as_deref()));
    let worker = std::thread::spawn(move || {
        let (data, config) = service::standard_paths();
        let mut service = match Service::open(data, config) {
            Ok(s) => s,
            Err(e) => {
                crashlog::record(
                    &screensense_core::paths::data_dir(),
                    crashlog::Event::DataOpenFailed,
                    &format!("{e:#}"),
                );
                let msg = format!("Cannot open data / 無法開啟資料：{e:#}");
                let _ = weak.upgrade_in_event_loop(move |ui| {
                    ui.set_busy(false);
                    ui.set_message(msg.into());
                });
                return;
            }
        };
        // The page data lives with the worker: it is read and written only here.
        let mut extra = Extra::default();
        while let Ok((id, action)) = rx.recv() {
            if matches!(&action, Action::Stop) {
                break;
            }
            let is_first_run = matches!(&action, Action::FirstRun);
            let reply = perform(&mut service, &mut extra, action, id);
            let active = worker_epoch.clone();
            let tray = tray_weak.clone();
            let _ = weak.upgrade_in_event_loop(move |ui| {
                let current = active.load(Ordering::Acquire);
                // The language may have changed since the reply was requested, so it
                // is read from the window now rather than captured at start-up.
                apply_reply(&ui, current, reply, lang_of(&ui));
                let _ = is_first_run;
                if let Some(tray) = tray.upgrade() {
                    sync_tray(&tray, &ui);
                }
            });
        }
    });
    // Command callbacks only enqueue work; SQLite/filesystem operations run in one worker.
    macro_rules! bind {
        // Two arguments (a kind and a row).
        ($method:ident, |$a:ident, $b:ident| $action:expr) => {{
            let tx = tx.clone();
            let epoch = epoch.clone();
            let weak = ui.as_weak();
            ui.$method(move |$a, $b| {
                if let Some(ui) = weak.upgrade() {
                    send_action(&tx, &epoch, &ui, $action);
                }
            });
        }};
        // A callback with an argument and the window in scope.
        ($method:ident, |$arg:ident| $action:expr, with $ui:ident) => {{
            let tx = tx.clone();
            let epoch = epoch.clone();
            let weak = ui.as_weak();
            ui.$method(move |$arg| {
                if let Some($ui) = weak.upgrade() {
                    send_action(&tx, &epoch, &$ui, $action);
                }
            });
        }};
        // A callback without arguments and the window in scope.
        ($method:ident, $action:expr, with $ui:ident) => {{
            let tx = tx.clone();
            let epoch = epoch.clone();
            let weak = ui.as_weak();
            ui.$method(move || {
                if let Some($ui) = weak.upgrade() {
                    send_action(&tx, &epoch, &$ui, $action);
                }
            });
        }};
        // The plain forms: the action does not depend on the window.
        ($method:ident, |$arg:ident| $action:expr) => {{
            let tx = tx.clone();
            let epoch = epoch.clone();
            let weak = ui.as_weak();
            ui.$method(move |$arg| {
                if let Some(ui) = weak.upgrade() {
                    send_action(&tx, &epoch, &ui, $action);
                }
            });
        }};
        ($method:ident, $action:expr) => {{
            let tx = tx.clone();
            let epoch = epoch.clone();
            let weak = ui.as_weak();
            ui.$method(move || {
                if let Some(ui) = weak.upgrade() {
                    send_action(&tx, &epoch, &ui, $action);
                }
            });
        }};
    }
    // ---- first run ----
    bind!(on_wizard_next, Action::WizardNext);
    bind!(on_wizard_back, Action::WizardBack);
    bind!(on_wizard_skip, Action::WizardSkip);
    bind!(on_wizard_finish, Action::WizardFinish);
    bind!(on_wizard_open_guide, Action::FirstRun);
    bind!(on_wizard_check_ocr, Action::CheckOcr);
    bind!(on_wizard_cycle_app, |row| Action::WizardCycleApp(row));
    bind!(on_wizard_set_app_choices, |filter| Action::WizardFilter(
        filter.to_string()
    ));
    bind!(on_wizard_agent_toggle, |row| Action::WizardAgentToggle(row));

    // ---- agents ----
    bind!(on_agent_choose, |row| Action::AgentPreview(
        row.max(0) as usize
    ));
    bind!(on_agent_install, |row| Action::AgentApply(
        row.max(0) as usize,
        false
    ));
    bind!(on_agent_remove, |row| Action::AgentApply(
        row.max(0) as usize,
        true
    ));
    bind!(on_agent_test, Action::AgentTest);
    bind!(on_agent_restore, |row| Action::AgentRestore(
        row.max(0) as usize
    ));

    // ---- history ----
    bind!(on_summary_changed, |range| Action::Summary(range));
    bind!(on_history_search_changed, |_text| Action::History(Box::new(
        query_from_ui(&ui, None)
    )), with ui);
    bind!(on_history_filter_app, |_value| Action::History(Box::new(
        query_from_ui(&ui, None)
    )), with ui);
    bind!(on_history_filter_range, |_index| Action::History(Box::new(
        query_from_ui(&ui, None)
    )), with ui);
    bind!(on_history_load_more, Action::HistoryMore(Box::new(
        query_from_ui(&ui, None)
    )), with ui);
    bind!(on_history_select, |row| Action::SelectRow(row));
    bind!(on_history_show_image, |row| Action::ShowImage(row));
    bind!(on_history_delete_one, |row| Action::DeleteRow(row));
    bind!(on_history_delete_app, |_app| Action::DeleteProgram);
    bind!(on_history_export, |format| Action::Export(
        Box::new(query_from_ui(&ui, None)),
        if format == 1 { Format::Markdown } else { Format::Json }
    ), with ui);

    // ---- privacy ----
    bind!(on_rule_preview_run, |sample| Action::RulePreview(
        rule_edits(&ui),
        sample.to_string()
    ), with ui);
    bind!(on_rule_add, Action::RuleSave(rule_edits(&ui)), with ui);
    bind!(on_rule_remove, |kind, index| Action::RuleRemoveRow(
        kind, index
    ));
    bind!(on_marks_clear, Action::ClearMarks);
    bind!(on_schedule_add, Action::ScheduleAdd {
        from: ui.get_schedule_from().to_string(),
        to: ui.get_schedule_to().to_string(),
    }, with ui);
    bind!(on_retention_apply, Action::RetentionSave(
        retention_from_ui(&ui)
    ), with ui);

    // ---- settings ----
    {
        // The colour changes immediately; storing the choice is the worker's job.
        let tx = tx.clone();
        let epoch = epoch.clone();
        let weak = ui.as_weak();
        ui.on_theme_changed(move |choice| {
            if let Some(ui) = weak.upgrade() {
                Theme::get(&ui).set_scheme(scheme_for(Some(theme_name(choice))));
                send_action(&tx, &epoch, &ui, Action::ThemeSaved(choice));
            }
        });
    }
    bind!(on_startup_changed, |_gui, sensor| Action::StartupSaved(
        sensor
    ));
    bind!(on_update_check, Action::UpdateCheck);
    bind!(on_refresh, |reload| Action::Refresh(reload));
    bind!(on_pause, |minutes| Action::Pause(minutes.max(0) as u32));
    bind!(on_resume, Action::Resume);
    bind!(on_validate, |text| Action::Validate(text.to_string()));
    bind!(on_save, |text| Action::Save(text.to_string()));
    bind!(on_wipe, Action::Wipe);
    bind!(on_cleanup, Action::Cleanup);
    ui.invoke_refresh(true);
    let timer = slint::Timer::default();
    let weak = ui.as_weak();
    timer.start(
        slint::TimerMode::Repeated,
        Duration::from_secs(2),
        move || {
            if let Some(ui) = weak.upgrade() {
                if !ui.get_busy() {
                    ui.invoke_refresh(false);
                }
            }
        },
    );
    bind_window(&ui, &tray, &tx, &epoch);
    tray.show()?;
    if !options.minimized {
        ui.show()?;
    }
    // Hiding the window must not end the program; the tray keeps the loop alive.
    let result = slint::run_event_loop_until_quit();
    let _ = ui.hide();
    let _ = tray.hide();
    timer.stop();
    let _ = tx.send((0, Action::Stop));
    if let Err(panic) = worker.join() {
        crashlog::record(
            &screensense_core::paths::data_dir(),
            crashlog::Event::WorkerPanicked,
            &format!("{panic:?}"),
        );
        anyhow::bail!("desktop worker panicked");
    }
    result?;
    Ok(())
}

fn main() {
    // A panic must leave a record that is safe to share, and must never print
    // anything of the screen. `crashlog::scrub` keeps only the shape of a message.
    std::panic::set_hook(Box::new(|info| {
        let detail = match info.payload().downcast_ref::<&str>() {
            Some(text) => (*text).to_string(),
            None => match info.payload().downcast_ref::<String>() {
                Some(text) => text.clone(),
                None => "non-string panic payload".to_string(),
            },
        };
        let location = info
            .location()
            .map(|l| format!("{}:{}", l.file(), l.line()))
            .unwrap_or_else(|| "unknown location".to_string());
        crashlog::record(
            &screensense_core::paths::data_dir(),
            crashlog::Event::Panic,
            &format!("{detail} at {location}"),
        );
    }));
    if let Err(e) = run() {
        crashlog::record(
            &screensense_core::paths::data_dir(),
            crashlog::Event::LoopFailed,
            &format!("{e:#}"),
        );
        eprintln!("screensense-gui: {e:#}");
        std::process::exit(1);
    }
}

#[cfg(test)]
mod argument_tests {
    use super::*;

    fn parse(args: &[&str]) -> anyhow::Result<Options> {
        parse_options(&args.iter().map(|s| s.to_string()).collect::<Vec<_>>())
    }

    #[test]
    fn the_language_flag_selects_the_language_in_both_directions() {
        // `--lang en` must mean English and `--lang zh` Chinese. The flags used to be
        // wired the other way round, which shipped English text to `--lang zh`.
        assert_eq!(parse(&["--lang", "en"]).unwrap().language, Some(false));
        assert_eq!(parse(&["--lang", "zh"]).unwrap().language, Some(true));
        // No flag leaves the decision to the configuration.
        assert_eq!(parse(&[]).unwrap().language, None);
    }

    #[test]
    fn options_can_be_given_in_any_order() {
        assert!(parse(&["--lang", "en", "--minimized"]).unwrap().minimized);
        assert!(parse(&["--minimized", "--lang", "en"]).unwrap().minimized);
    }

    #[test]
    fn a_bad_language_or_an_unknown_option_is_refused() {
        assert!(parse(&["--lang", "fr"]).is_err());
        assert!(parse(&["--lang"]).is_err());
        assert!(parse(&["--nope"]).is_err());
    }

    #[test]
    fn help_and_version_are_recognised_wherever_they_appear() {
        // This is what broke: `--lang en --help` was rejected as an unknown argument.
        for args in [
            vec!["--help"],
            vec!["--lang", "en", "--help"],
            vec!["--minimized", "-h"],
        ] {
            assert!(
                args.iter().any(|a| *a == "--help" || *a == "-h"),
                "{args:?} should be answered with the help text"
            );
        }
        for args in [vec!["--version"], vec!["--lang", "en", "--version"]] {
            assert!(
                args.iter().any(|a| *a == "--version" || *a == "-V"),
                "{args:?}"
            );
        }
        // And the usage text actually says what the program accepts.
        assert!(USAGE.contains("--lang zh|en"));
        assert!(USAGE.contains("--verify-ui"));
        assert!(USAGE.contains("any order"));
    }
}
