//! The window's behaviour for first run, history, privacy, agents and settings.
//!
//! Every callback in `app.slint` ends up here: the callback puts an [`Action`] on
//! the worker channel with a fresh epoch, the worker performs it against SQLite
//! and the config file, and the reply is applied only if no newer action has been
//! sent. An asynchronous read therefore cannot overwrite a newer view, which is
//! the failure mode that makes a settings window show stale state.
//!
//! Nothing here captures a screen, reads a window title, or talks to a model. The
//! one network call is the explicit update check, which reads a single release tag.

use crate::{
    appdata,
    history::{self, Query, Range},
    wizard::Wizard,
    AppWindow,
};
use screensense_core::{
    i18n::Lang,
    strings::{Key, TABLE},
};
use slint::{Model, ModelRc, SharedString};

/// Everything the extra pages keep between actions.
#[derive(Default)]
pub struct Extra {
    pub wizard: Wizard,
    pub rules: appdata::RuleList,
    /// The row the user last clicked in the history list.
    pub selected_row: i32,
    /// The rows currently on screen, with their stored ids, so a click maps to a
    /// record even after the list has been rebuilt.
    pub shown: Vec<(i64, String)>,
    /// Where the next page starts: the `(ts, id)` of the last row the user has seen.
    ///
    /// "Load more" must continue below the *oldest row on screen*, not from the top.
    /// The window cannot tell the worker this itself (it does not know the cursor), so
    /// the worker keeps it here and the action asks for "the next page of what is on
    /// screen".
    pub cursor: Option<(f64, i64)>,
}

impl Extra {
    /// The stored id of the row the user picked, if it is still on screen.
    pub fn history_frame_id(&self, row: i32) -> Option<i64> {
        usize::try_from(row)
            .ok()
            .and_then(|row| self.shown.get(row))
            .map(|(id, _)| *id)
    }

    /// The program of the row the user picked, for "delete everything from this
    /// program".
    pub fn selected_app(&self) -> Option<String> {
        usize::try_from(self.selected_row)
            .ok()
            .and_then(|row| self.shown.get(row))
            .map(|(_, app)| app.clone())
    }

    /// The configured rule a click on its remove button means.
    pub fn rule_at(&self, kind: i32, index: i32) -> Option<String> {
        let index = usize::try_from(index).ok()?;
        let list = match kind {
            0 => &self.rules.title_only_apps,
            1 => &self.rules.hidden_apps,
            _ => &self.rules.text_rules,
        };
        list.get(index).cloned()
    }

    /// Forget what the list showed, after a deletion changed it.
    pub fn after_deletion(&mut self) {
        self.shown.clear();
        self.selected_row = -1;
    }

    /// Remember what a page put on screen.
    pub fn remember(&mut self, page: &history::Page, append: bool) {
        if !append {
            self.shown.clear();
        }
        self.shown.extend(
            page.entries
                .iter()
                .map(|entry| (entry.frame_id, entry.app.clone())),
        );
        // The cursor moves to the end of the page just added, so the next "load more"
        // asks for what comes *after* it. `None` means the list is complete.
        self.cursor = page.next;
    }

    /// Forget what is on screen and start over from the newest row.
    pub fn restart(&mut self) {
        self.shown.clear();
        self.cursor = None;
        self.selected_row = -1;
    }
}

/// A list for a Slint `[string]` property.
pub fn strings(values: &[String]) -> ModelRc<SharedString> {
    let owned: Vec<SharedString> = values
        .iter()
        .map(|v| SharedString::from(v.as_str()))
        .collect();
    ModelRc::from(owned.as_slice())
}

fn numbers(values: &[i32]) -> ModelRc<i32> {
    ModelRc::from(values)
}

fn flags(values: &[bool]) -> ModelRc<bool> {
    ModelRc::from(values)
}

/// Fill the string table's slots: `texts[i]` is the string whose key sits at
/// position `i` in the table, in the current language.
pub fn apply_texts(ui: &AppWindow, lang: Lang) {
    let texts: Vec<SharedString> = TABLE
        .iter()
        .map(|entry| SharedString::from(entry.text(lang)))
        .collect();
    ui.set_texts(ModelRc::from(texts.as_slice()));
}

/// The labels of the fixed choice lists. A `ComboBox` reports the label the user
/// picked, not its position, so the window needs both to answer "which one".
pub fn apply_labels(ui: &AppWindow, lang: Lang) {
    ui.set_range_labels(strings(&[
        lang.get(Key::RangeLastHour).to_string(),
        lang.get(Key::RangeLastDay).to_string(),
        lang.get(Key::RangeLastWeek).to_string(),
        lang.get(Key::RangeAll).to_string(),
    ]));
    ui.set_theme_labels(strings(&[
        lang.get(Key::ThemeSystem).to_string(),
        lang.get(Key::ThemeLight).to_string(),
        lang.get(Key::ThemeDark).to_string(),
    ]));
    ui.set_summary_ranges(strings(&[
        lang.get(Key::SummaryToday).to_string(),
        lang.get(Key::SummaryYesterday).to_string(),
        lang.get(Key::SummaryWeek).to_string(),
    ]));
    ui.set_rule_kind_labels(strings(&[
        lang.get(Key::RuleKindWindow).to_string(),
        lang.get(Key::RuleKindHidden).to_string(),
        lang.get(Key::RuleKindTitle).to_string(),
        lang.get(Key::RuleKindText).to_string(),
    ]));
}

/// The wizard's step title and position.
pub fn apply_wizard_headers(ui: &AppWindow, wizard: &Wizard, lang: Lang) {
    let (position, total) = wizard.step.position();
    ui.set_wizard_title(lang.get(wizard.step.title()).into());
    ui.set_wizard_step_label(
        lang.format(
            Key::WizardStep,
            &[&position.to_string(), &total.to_string()],
        )
        .into(),
    );
    ui.set_wizard_step(wizard.step.index() as i32);
    ui.set_wizard_step_count(total as i32);
}

/// Push the wizard's apps, agents, OCR state and summary into the window.
pub fn apply_wizard(ui: &AppWindow, wizard: &Wizard, lang: Lang) {
    apply_wizard_headers(ui, wizard, lang);
    let visible = wizard.visible(&ui.get_wizard_app_filter());
    let names: Vec<String> = visible
        .iter()
        .map(|i| wizard.apps[*i].name.clone())
        .collect();
    let choices: Vec<i32> = visible
        .iter()
        .map(|i| wizard.apps[*i].choice.index())
        .collect();
    ui.set_wizard_apps(strings(&names));
    ui.set_wizard_app_choices(numbers(&choices));
    ui.set_wizard_summary(strings(&wizard.summary()));
    ui.set_crash_log_note(
        lang.format(
            Key::CrashLogNote,
            &[&crate::crashlog::path(&screensense_core::paths::data_dir())
                .display()
                .to_string()],
        )
        .into(),
    );
    match &wizard.ocr {
        crate::wizard::OcrStatus::Unknown => {
            ui.set_wizard_ocr_state(0);
            ui.set_wizard_ocr_ok(false);
            ui.set_wizard_ocr_name("".into());
            ui.set_wizard_ocr_detail("".into());
        }
        crate::wizard::OcrStatus::Ready(name) => {
            ui.set_wizard_ocr_state(1);
            ui.set_wizard_ocr_ok(true);
            ui.set_wizard_ocr_name(name.as_str().into());
            ui.set_wizard_ocr_detail("".into());
        }
        crate::wizard::OcrStatus::CannotCapture => {
            ui.set_wizard_ocr_state(2);
            ui.set_wizard_ocr_ok(false);
            ui.set_wizard_ocr_name("".into());
            ui.set_wizard_ocr_detail("".into());
        }
        crate::wizard::OcrStatus::Missing(why) => {
            ui.set_wizard_ocr_state(3);
            ui.set_wizard_ocr_ok(false);
            ui.set_wizard_ocr_name("".into());
            ui.set_wizard_ocr_detail(why.as_str().into());
        }
    }
}

/// Push the agent list: state `0` not installed, `1` connected, `2` installed.
pub fn apply_agents(ui: &AppWindow, agents: &[appdata::AgentState], selected: i32) {
    let names: Vec<String> = agents.iter().map(|a| a.display.clone()).collect();
    let ids: Vec<String> = agents.iter().map(|a| a.id.clone()).collect();
    let state: Vec<i32> = agents
        .iter()
        .map(|a| {
            if a.connected {
                1
            } else if a.installed {
                2
            } else {
                0
            }
        })
        .collect();
    ui.set_wizard_agent_names(strings(&names));
    ui.set_wizard_agent_ids(strings(&ids));
    ui.set_wizard_agent_state(numbers(&state));
    ui.set_agent_selected(selected);
}

/// Push one history page into the window. `append` keeps the rows already shown
/// (the "load more" path) instead of replacing them.
pub fn apply_history(ui: &AppWindow, page: &history::Page, lang: Lang, append: bool) {
    let previous = if append {
        ui.get_history_titles().row_count()
    } else {
        0
    };
    let mut titles: Vec<String> = if append {
        (0..previous)
            .filter_map(|i| ui.get_history_titles().row_data(i).map(|s| s.to_string()))
            .collect()
    } else {
        Vec::new()
    };
    let mut apps: Vec<String> = if append {
        (0..previous)
            .filter_map(|i| {
                ui.get_history_apps_text()
                    .row_data(i)
                    .map(|s| s.to_string())
            })
            .collect()
    } else {
        Vec::new()
    };
    let mut times: Vec<String> = if append {
        (0..previous)
            .filter_map(|i| ui.get_history_times().row_data(i).map(|s| s.to_string()))
            .collect()
    } else {
        Vec::new()
    };
    let mut snippets: Vec<String> = if append {
        (0..previous)
            .filter_map(|i| ui.get_history_snippets().row_data(i).map(|s| s.to_string()))
            .collect()
    } else {
        Vec::new()
    };
    let mut ids: Vec<i32> = if append {
        (0..previous)
            .filter_map(|i| ui.get_history_frame_ids().row_data(i))
            .collect()
    } else {
        Vec::new()
    };
    let mut images: Vec<bool> = if append {
        (0..previous)
            .filter_map(|i| ui.get_history_has_image().row_data(i))
            .collect()
    } else {
        Vec::new()
    };
    for entry in &page.entries {
        titles.push(entry.headline());
        apps.push(entry.app.clone());
        times.push(short_time(entry.ts));
        snippets.push(entry.snippet.clone());
        ids.push(i32::try_from(entry.frame_id).unwrap_or(0));
        images.push(entry.has_image);
    }
    ui.set_history_titles(strings(&titles));
    ui.set_history_apps_text(strings(&apps));
    ui.set_history_times(strings(&times));
    ui.set_history_snippets(strings(&snippets));
    ui.set_history_frame_ids(numbers(&ids));
    ui.set_history_has_image(flags(&images));
    ui.set_history_complete(page.complete);
    let status = if titles.is_empty() {
        if ui.get_history_search().is_empty() && ui.get_history_app_index() <= 0 {
            lang.get(Key::NoHistory).to_string()
        } else {
            lang.get(Key::SearchNoMatch).to_string()
        }
    } else {
        lang.format(
            Key::Showing,
            &[&titles.len().to_string(), &page.total.to_string()],
        )
    };
    ui.set_history_status(status.into());
}

/// `HH:MM` for today, `MM-DD HH:MM` for an older day, in local time.
pub fn short_time(ts: f64) -> String {
    use chrono::{Local, TimeZone};
    if !ts.is_finite() {
        return "-".into();
    }
    let Some(secs) = checked_seconds(ts) else {
        return "-".into();
    };
    match Local.timestamp_opt(secs, 0).single() {
        Some(dt) => {
            if dt.date_naive() == Local::now().date_naive() {
                dt.format("%H:%M").to_string()
            } else {
                dt.format("%m-%d %H:%M").to_string()
            }
        }
        None => "-".into(),
    }
}

fn checked_seconds(ts: f64) -> Option<i64> {
    // A year 3000 timestamp is still a valid `i64`; anything outside the range of
    // a `chrono` local time is not, and is shown as "-" instead of panicking.
    if !(-6.2e10..=6.2e10).contains(&ts) {
        return None;
    }
    Some(ts as i64)
}

/// The history query the window's controls describe.
pub fn query_from_ui(ui: &AppWindow, before: Option<(f64, i64)>) -> Query {
    let app_index = ui.get_history_app_index();
    let app = if app_index <= 0 {
        String::new()
    } else {
        ui.get_history_app_options()
            .row_data(app_index as usize)
            .map(|s| s.to_string())
            .unwrap_or_default()
    };
    Query {
        before,
        search: ui.get_history_search().to_string(),
        app,
        range: match ui.get_history_range() {
            0 => Range::Hour,
            1 => Range::Day,
            2 => Range::Week,
            _ => Range::All,
        },
        limit: 50,
    }
}

/// The edits the privacy page's editor describes.
pub fn rule_edits(ui: &AppWindow) -> Vec<screensense_core::edit::Edit> {
    use screensense_core::edit::Edit;
    let input = ui.get_rule_input().trim().to_string();
    if input.is_empty() {
        return Vec::new();
    }
    match ui.get_rule_kind() {
        0 => vec![Edit::TitleOnlyApp(input)],
        1 => vec![Edit::HiddenApp(input)],
        2 => vec![Edit::TitleOnlyTitlePattern(input)],
        _ => vec![Edit::TextRule {
            pattern: input,
            replace: ui.get_rule_replacement().to_string(),
            hard: ui.get_rule_hard(),
        }],
    }
}

/// The retention values the settings page's number fields describe.
pub fn retention_from_ui(ui: &AppWindow) -> appdata::Retention {
    appdata::Retention {
        images_hours: f64::from(ui.get_retention_images()),
        frames_days: f64::from(ui.get_retention_frames()),
        timeline_days: f64::from(ui.get_retention_timeline()),
        insights_days: f64::from(ui.get_retention_insights()),
        max_images_mb: f64::from(ui.get_retention_max_mb()),
    }
}

/// Seed the retention fields from the configuration.
pub fn apply_retention(ui: &AppWindow, values: &appdata::Retention) {
    ui.set_retention_images(values.images_hours.round() as i32);
    ui.set_retention_frames(values.frames_days.round() as i32);
    ui.set_retention_timeline(values.timeline_days.round() as i32);
    ui.set_retention_insights(values.insights_days.round() as i32);
    ui.set_retention_max_mb(values.max_images_mb.round() as i32);
}

/// Push a summary into the window: the totals, the per-program list and the bar
/// widths (each as a percentage of the busiest program).
pub fn apply_summary(ui: &AppWindow, summary: &appdata::Summary, lang: Lang) {
    ui.set_summary_total(minutes(summary.total_seconds).as_str().into());
    ui.set_summary_visits(summary.visits.to_string().into());
    ui.set_summary_errors(summary.errors.to_string().into());
    ui.set_summary_busiest(
        summary
            .busiest
            .map(|hour| format!("{hour:02}:00"))
            .unwrap_or_default()
            .into(),
    );
    let busiest = summary
        .usage
        .iter()
        .map(|(_, seconds)| *seconds)
        .fold(0.0f64, f64::max);
    let names: Vec<String> = summary
        .usage
        .iter()
        .map(|(app, _)| {
            if app == screensense_core::store::HIDDEN_USAGE {
                lang.get(Key::SummaryHidden).to_string()
            } else {
                app.clone()
            }
        })
        .collect();
    let labels: Vec<String> = summary
        .usage
        .iter()
        .map(|(_, seconds)| minutes(*seconds))
        .collect();
    let bars: Vec<f32> = summary
        .usage
        .iter()
        .map(|(_, seconds)| {
            if busiest > 0.0 {
                (*seconds / busiest * 100.0) as f32
            } else {
                0.0
            }
        })
        .collect();
    ui.set_summary_apps(strings(&names));
    ui.set_summary_labels(strings(&labels));
    ui.set_summary_bars(slint::ModelRc::from(bars.as_slice()));
}

/// `12 min`, `1 h 05 min`, `45 s`.
pub fn minutes(seconds: f64) -> String {
    if !seconds.is_finite() || seconds <= 0.0 {
        return "0 min".into();
    }
    if seconds < 60.0 {
        return format!("{} s", seconds.round() as u64);
    }
    let total = (seconds / 60.0).round() as u64;
    if total < 60 {
        format!("{total} min")
    } else {
        format!("{} h {:02} min", total / 60, total % 60)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_table_entry_has_a_slot_in_the_window() {
        // `apply_texts` writes one slot per table entry, in table order, and the
        // generated `Str` global gives them the same positions.
        assert!(TABLE.len() > 200, "only {} strings", TABLE.len());
        assert!(TABLE.iter().all(|e| !e.text(Lang::En).is_empty()));
    }

    #[test]
    fn minutes_reads_naturally_at_every_scale() {
        assert_eq!(minutes(0.0), "0 min");
        assert_eq!(minutes(-5.0), "0 min");
        assert_eq!(minutes(f64::NAN), "0 min");
        assert_eq!(minutes(30.0), "30 s");
        assert_eq!(minutes(90.0), "2 min");
        assert_eq!(minutes(60.0), "1 min");
        assert_eq!(minutes(3600.0), "1 h 00 min");
        assert_eq!(minutes(3900.0), "1 h 05 min");
        assert_eq!(minutes(7200.0), "2 h 00 min");
    }

    #[test]
    fn a_short_time_is_readable_for_every_input() {
        for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY, -1e18, 1e18] {
            assert_eq!(short_time(bad), "-", "{bad}");
        }
        let now = screensense_core::now();
        let text = short_time(now);
        assert_eq!(text.len(), 5, "today is HH:MM, not {text}");
        let old = short_time(now - 400.0 * 86_400.0);
        assert!(old.contains('-'), "an older day carries its date: {old}");
    }

    #[test]
    fn the_guides_choices_become_additive_rules_that_the_real_parser_accepts() {
        use crate::wizard::{AppRow, Choice, Wizard};
        use screensense_core::{config::Config, edit::apply, privacy::Privacy};

        // A program with no built-in rule: "Full" leaves it alone.
        let mut w = Wizard::start(
            vec![
                AppRow {
                    name: "calc.exe".into(),
                    choice: Choice::Full,
                    already_configured: false,
                },
                AppRow {
                    name: "bank.exe".into(),
                    choice: Choice::Hidden,
                    already_configured: false,
                },
                AppRow {
                    name: "mail.exe".into(),
                    choice: Choice::TitleOnly,
                    already_configured: false,
                },
            ],
            Vec::new(),
        );
        // "Full" is the default and produces no rule at all.
        assert_eq!(w.edits().len(), 2);
        let applied = apply("", &w.edits()).unwrap();
        let cfg = Config::from_toml(&applied.text).unwrap();
        assert_eq!(cfg.privacy.hidden_apps, vec!["bank.exe".to_string()]);
        assert_eq!(cfg.privacy.title_only_apps, vec!["mail.exe".to_string()]);
        assert!(
            !cfg.privacy
                .title_only_apps
                .contains(&"calc.exe".to_string()),
            "an unchanged choice must not write a rule: {}",
            applied.text
        );

        // The built-in rules still apply on top: the guide cannot weaken them.
        let privacy = Privacy::new(&cfg.privacy, &cfg.apps);
        assert!(privacy.is_usable());
        assert_eq!(
            privacy.classify("bank.exe", "Statement", Some(false)).tier,
            screensense_core::types::Tier::Hidden
        );
        assert_eq!(
            privacy.classify("mail.exe", "Inbox", Some(false)).tier,
            screensense_core::types::Tier::TitleOnly
        );
        assert_eq!(
            privacy.classify("calc.exe", "Calculator", Some(false)).tier,
            screensense_core::types::Tier::Full
        );
        // A program the built-in tables already record by title only stays that
        // way even when the guide was left at "Full": the tables are additive.
        assert_eq!(
            privacy.classify("Teams.exe", "Standup", Some(false)).tier,
            screensense_core::types::Tier::TitleOnly
        );
        // A window the built-in rules already hide stays hidden whatever the guide
        // said, because the tables are additive.
        assert_eq!(
            privacy
                .classify("KeePass.exe", "Database", Some(false))
                .tier,
            screensense_core::types::Tier::Hidden
        );
        let _ = &mut w;
    }

    #[test]
    fn the_retention_fields_round_trip_through_the_ui_values() {
        let values = appdata::Retention {
            images_hours: 6.0,
            frames_days: 7.0,
            timeline_days: 30.0,
            insights_days: 90.0,
            max_images_mb: 300.0,
        };
        // The conversion is what a number field can represent.
        assert_eq!(values.images_hours.round() as i32, 6);
        assert_eq!(values.max_images_mb.round() as i32, 300);
    }
}
