//! The first-run guide, as data.
//!
//! The window only draws what this module decides: which step comes next, which
//! programs are offered, and which configuration edits the chosen answers become.
//! Keeping it here means the walkthrough can be tested without a screen, and the
//! Slint file stays a description of a layout.
//!
//! The guide writes nothing itself. It produces [`Edit`]s; the caller shows them
//! and saves through the same confirmed path as the settings page.

use screensense_core::{
    edit::{Edit, Schedule},
    strings::Key,
};
use std::collections::BTreeMap;

/// What a user decided about one program.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Choice {
    /// Title, text and image, as the built-in rules allow.
    #[default]
    Full,
    /// The title only; never captured.
    TitleOnly,
    /// The app name only; the title is discarded.
    Hidden,
}

impl Choice {
    #[allow(dead_code)] // the label is resolved through the same choice index
    pub fn key(self) -> Key {
        match self {
            Choice::Full => Key::WizardAppsChoiceFull,
            Choice::TitleOnly => Key::WizardAppsChoiceTitle,
            Choice::Hidden => Key::WizardAppsChoiceHidden,
        }
    }

    /// Next value when the user clicks the same segmented control again.
    pub fn next(self) -> Choice {
        match self {
            Choice::Full => Choice::TitleOnly,
            Choice::TitleOnly => Choice::Hidden,
            Choice::Hidden => Choice::Full,
        }
    }

    pub fn from_index(index: i32) -> Choice {
        match index {
            1 => Choice::TitleOnly,
            2 => Choice::Hidden,
            _ => Choice::Full,
        }
    }

    pub fn index(self) -> i32 {
        match self {
            Choice::Full => 0,
            Choice::TitleOnly => 1,
            Choice::Hidden => 2,
        }
    }

    /// The configuration edit this choice means, if any.
    pub fn edit(self, app: &str) -> Option<Edit> {
        match self {
            Choice::Full => None,
            Choice::TitleOnly => Some(Edit::TitleOnlyApp(app.to_string())),
            Choice::Hidden => Some(Edit::HiddenApp(app.to_string())),
        }
    }
}

/// The steps of the guide, in order.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Step {
    Welcome,
    Privacy,
    Apps,
    Ocr,
    Agents,
    Done,
}

impl Step {
    pub const ALL: [Step; 6] = [
        Step::Welcome,
        Step::Privacy,
        Step::Apps,
        Step::Ocr,
        Step::Agents,
        Step::Done,
    ];

    pub fn index(self) -> usize {
        Step::ALL.iter().position(|s| *s == self).unwrap_or(0)
    }

    pub fn next(self) -> Step {
        let i = self.index();
        Step::ALL.get(i + 1).copied().unwrap_or(Step::Done)
    }

    pub fn prev(self) -> Step {
        let i = self.index();
        Step::ALL
            .get(i.saturating_sub(1))
            .copied()
            .unwrap_or(Step::Welcome)
    }

    pub fn title(self) -> Key {
        match self {
            Step::Welcome => Key::WizardWelcomeTitle,
            Step::Privacy => Key::WizardPrivacyTitle,
            Step::Apps => Key::WizardAppsTitle,
            Step::Ocr => Key::WizardOcrTitle,
            Step::Agents => Key::WizardAgentTitle,
            Step::Done => Key::WizardDoneTitle,
        }
    }

    /// `1`-based position for "step N of M".
    pub fn position(self) -> (usize, usize) {
        (self.index() + 1, Step::ALL.len())
    }
}

/// One program offered in the Apps step.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppRow {
    pub name: String,
    pub choice: Choice,
    /// True when the name came from the current configuration rather than from
    /// the running desktop, so the user can see an earlier decision.
    pub already_configured: bool,
}

/// Why the OCR check ended the way it did.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum OcrStatus {
    Unknown,
    Ready(String),
    Missing(String),
    CannotCapture,
}

/// The whole state of the guide. `Default` is "not started yet".
#[derive(Clone, Debug, PartialEq)]
pub struct Wizard {
    pub step: Step,
    /// Programs offered in the Apps step, sorted by name.
    pub apps: Vec<AppRow>,
    pub ocr: OcrStatus,
    /// Every agent the machine has, with whether it is already connected.
    pub agents: Vec<(String, bool)>,
    /// The last failure, shown in place instead of silently doing nothing.
    pub error: Option<String>,
    /// The exact edits the guide would apply, for the preview.
    pub pending: Vec<Edit>,
    /// True when a previous run finished the guide. It then starts at the first
    /// step when reopened from the settings page.
    pub completed_before: bool,
    /// The filter text of the Apps step, so a click maps to the row it came from.
    pub filter: String,
}

impl Default for Wizard {
    fn default() -> Self {
        Wizard {
            step: Step::Welcome,
            apps: Vec::new(),
            ocr: OcrStatus::Unknown,
            agents: Vec::new(),
            error: None,
            pending: Vec::new(),
            completed_before: false,
            filter: String::new(),
        }
    }
}

impl Wizard {
    /// A guide that starts at the first step with `apps` already offered.
    pub fn start(apps: Vec<AppRow>, agents: Vec<(String, bool)>) -> Wizard {
        let mut apps = apps;
        apps.sort_by(|a, b| {
            a.name
                .to_ascii_lowercase()
                .cmp(&b.name.to_ascii_lowercase())
        });
        apps.dedup_by(|a, b| a.name.eq_ignore_ascii_case(&b.name));
        Wizard {
            step: Step::Welcome,
            apps,
            ocr: OcrStatus::Unknown,
            agents,
            error: None,
            pending: Vec::new(),
            completed_before: false,
            filter: String::new(),
        }
    }

    #[allow(dead_code)] // the window closes the dialog on `Step::Done`; tests use this
    pub fn is_finished(&self) -> bool {
        self.step == Step::Done
    }

    /// Move forward. The Apps and OCR steps never block: a user who does not want
    /// to answer must be able to continue, because recording stays off until the
    /// sensor is started.
    pub fn advance(&mut self) {
        if self.step != Step::Done {
            self.step = self.step.next();
        }
        self.error = None;
    }

    pub fn back(&mut self) {
        if self.step != Step::Welcome {
            self.step = self.step.prev();
        }
        self.error = None;
    }

    /// Jump to a step (the step list on the left of the dialog).
    pub fn go(&mut self, step: Step) {
        self.step = step;
        self.error = None;
    }

    /// Cycle one program's choice.
    pub fn cycle(&mut self, index: usize) {
        if let Some(row) = self.apps.get_mut(index) {
            row.choice = row.choice.next();
        }
    }

    /// Cycle the choice of the `visible` row `row`, which is the list the window
    /// draws: the Apps step is filtered, so a clicked row is not a table index.
    pub fn cycle_visible(&mut self, row: usize) {
        if let Some(index) = self.visible(&self.filter.clone()).get(row).copied() {
            self.cycle(index);
        }
    }

    /// Pick one program by name (the OCR and agent steps report by name).
    #[allow(dead_code)] // kept for a step that reports by name rather than row
    pub fn set_choice_by_name(&mut self, name: &str, choice: Choice) {
        if let Some(row) = self.apps.iter_mut().find(|r| r.name == name) {
            row.choice = choice;
        }
    }

    #[allow(dead_code)] // exercised by the guide's tests
    pub fn set_choice(&mut self, index: usize, choice: Choice) {
        if let Some(row) = self.apps.get_mut(index) {
            row.choice = choice;
        }
    }

    /// Keep only the programs whose name contains `filter`, case-insensitively.
    /// The rows keep their choices; filtering is a view, not an edit.
    pub fn visible(&self, filter: &str) -> Vec<usize> {
        let needle = filter.trim().to_lowercase();
        self.apps
            .iter()
            .enumerate()
            .filter(|(_, row)| needle.is_empty() || row.name.to_lowercase().contains(&needle))
            .map(|(i, _)| i)
            .collect()
    }

    /// The edits the current answers mean. Choosing "Full" for a program that an
    /// earlier run made title-only does not remove that rule: rules are additive,
    /// and the guide says so rather than silently widening what is recorded.
    pub fn edits(&self) -> Vec<Edit> {
        let mut out = Vec::new();
        for row in &self.apps {
            if let Some(edit) = row.choice.edit(&row.name) {
                out.push(edit);
            }
        }
        out
    }

    /// A short description of what the answers will change, for the Done step.
    /// Empty when the user left every program at "Full".
    pub fn summary(&self) -> Vec<String> {
        let mut counts: BTreeMap<i32, usize> = BTreeMap::new();
        for row in &self.apps {
            *counts.entry(row.choice.index()).or_default() += 1;
        }
        let mut out = Vec::new();
        for (index, n) in counts {
            if index == 0 {
                continue;
            }
            let choice = Choice::from_index(index);
            out.push(format!("{}: {n}", choice_key_name(choice)));
        }
        out
    }

    /// Record that the OCR check found an engine.
    pub fn set_ocr_ready(&mut self, name: &str) {
        self.ocr = OcrStatus::Ready(name.to_string());
    }

    pub fn set_ocr_missing(&mut self, why: &str) {
        self.ocr = OcrStatus::Missing(why.to_string());
    }

    pub fn set_cannot_capture(&mut self) {
        self.ocr = OcrStatus::CannotCapture;
    }
}

/// The English name of a choice, for a summary line the window prints as data
/// (it is accompanied by the translated label in the UI).
fn choice_key_name(choice: Choice) -> &'static str {
    match choice {
        Choice::Full => "full",
        Choice::TitleOnly => "title only",
        Choice::Hidden => "hidden",
    }
}

/// Turn the "record everything except these" answer of the guide into a starting
/// privacy configuration. A program the user leaves at `Full` produces no rule.
#[allow(dead_code)] // a future "when should it be off?" step uses the same edit path
pub fn default_schedule() -> Vec<Schedule> {
    // A guide should not invent a pause window; the type exists so a future
    // "when do you want it off?" step can use the same edit path.
    Vec::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wizard() -> Wizard {
        // Sorted by name on construction: Code.exe, chrome.exe, slack.exe.
        Wizard::start(
            vec![
                AppRow {
                    name: "Code.exe".into(),
                    choice: Choice::Full,
                    already_configured: false,
                },
                AppRow {
                    name: "chrome.exe".into(),
                    choice: Choice::Full,
                    already_configured: false,
                },
                AppRow {
                    name: "slack.exe".into(),
                    choice: Choice::Full,
                    already_configured: false,
                },
            ],
            vec![("Claude Code".into(), false), ("OpenCode".into(), true)],
        )
    }

    #[test]
    fn the_steps_run_in_order_and_stop_at_the_end() {
        let mut w = wizard();
        assert_eq!(w.step, Step::Welcome);
        let mut seen = vec![w.step];
        for _ in 0..10 {
            w.advance();
            if seen.last() != Some(&w.step) {
                seen.push(w.step);
            }
        }
        assert_eq!(
            seen,
            vec![
                Step::Welcome,
                Step::Privacy,
                Step::Apps,
                Step::Ocr,
                Step::Agents,
                Step::Done
            ]
        );
        assert!(w.is_finished());
        // Advancing past the end is harmless.
        w.advance();
        assert_eq!(w.step, Step::Done);
    }

    #[test]
    fn going_back_from_the_first_step_stays_there() {
        let mut w = wizard();
        w.back();
        assert_eq!(w.step, Step::Welcome);
        w.advance();
        w.back();
        assert_eq!(w.step, Step::Welcome);
    }

    #[test]
    fn the_position_is_one_based_and_ends_at_the_step_count() {
        assert_eq!(Step::Welcome.position(), (1, 6));
        assert_eq!(Step::Done.position(), (6, 6));
    }

    #[test]
    fn apps_are_sorted_and_deduplicated() {
        let w = Wizard::start(
            vec![
                AppRow {
                    name: "slack.exe".into(),
                    choice: Choice::Full,
                    already_configured: false,
                },
                AppRow {
                    name: "Code.exe".into(),
                    choice: Choice::Full,
                    already_configured: false,
                },
                AppRow {
                    name: "SLACK.EXE".into(),
                    choice: Choice::Hidden,
                    already_configured: true,
                },
            ],
            Vec::new(),
        );
        assert_eq!(w.apps.len(), 2);
        assert_eq!(w.apps[0].name, "Code.exe");
    }

    #[test]
    fn cycling_a_choice_visits_all_three_and_wraps() {
        let mut w = wizard();
        assert_eq!(w.apps[0].choice, Choice::Full);
        w.cycle(0);
        assert_eq!(w.apps[0].choice, Choice::TitleOnly);
        w.cycle(0);
        assert_eq!(w.apps[0].choice, Choice::Hidden);
        w.cycle(0);
        assert_eq!(w.apps[0].choice, Choice::Full);
        // An index that does not exist is ignored rather than panicking.
        w.cycle(99);
    }

    #[test]
    fn the_choice_index_maps_both_ways() {
        for choice in [Choice::Full, Choice::TitleOnly, Choice::Hidden] {
            assert_eq!(Choice::from_index(choice.index()), choice);
        }
        assert_eq!(Choice::from_index(-1), Choice::Full);
        assert_eq!(Choice::from_index(42), Choice::Full);
    }

    #[test]
    fn full_means_no_rule_and_the_other_choices_mean_additive_rules() {
        let mut w = wizard();
        // Sorted case-insensitively: chrome.exe, Code.exe, slack.exe.
        w.set_choice(1, Choice::TitleOnly);
        w.set_choice(0, Choice::Hidden);
        let edits = w.edits();
        assert_eq!(edits.len(), 2);
        assert!(matches!(&edits[0], Edit::HiddenApp(app) if app == "chrome.exe"));
        assert!(matches!(&edits[1], Edit::TitleOnlyApp(app) if app == "Code.exe"));
    }

    #[test]
    fn the_preview_shows_only_the_programs_the_user_changed() {
        let mut w = wizard();
        assert!(w.summary().is_empty(), "nothing chosen yet");
        w.set_choice(2, Choice::Hidden);
        assert_eq!(w.summary(), vec!["hidden: 1".to_string()]);
        w.set_choice(0, Choice::TitleOnly);
        assert_eq!(
            w.summary(),
            vec!["title only: 1".to_string(), "hidden: 1".to_string()]
        );
    }

    #[test]
    fn filtering_keeps_the_underlying_choices() {
        let mut w = wizard();
        w.set_choice(2, Choice::Hidden);
        let visible = w.visible("code");
        assert_eq!(visible.len(), 1);
        assert_eq!(w.apps[visible[0]].name, "Code.exe");
        assert_eq!(
            w.apps[2].choice,
            Choice::Hidden,
            "filtering must not lose an answer"
        );
        assert!(w.visible("nothing-matches").is_empty());
        assert_eq!(w.visible("").len(), 3, "an empty filter shows everything");
    }

    #[test]
    fn the_ocr_check_records_each_outcome() {
        let mut w = wizard();
        assert_eq!(w.ocr, OcrStatus::Unknown);
        w.set_ocr_ready("windows-ocr(zh-Hant-TW)");
        assert_eq!(w.ocr, OcrStatus::Ready("windows-ocr(zh-Hant-TW)".into()));
        w.set_ocr_missing("no language pack");
        assert_eq!(w.ocr, OcrStatus::Missing("no language pack".into()));
        w.set_cannot_capture();
        assert_eq!(w.ocr, OcrStatus::CannotCapture);
    }

    #[test]
    fn a_failed_step_can_be_retried_without_losing_the_answers() {
        let mut w = wizard();
        w.set_choice(0, Choice::Hidden);
        w.go(Step::Agents);
        w.error = Some("the settings file could not be written".into());
        w.back();
        assert_eq!(w.error, None, "leaving a step clears its error");
        assert_eq!(w.apps[0].choice, Choice::Hidden);
    }

    #[test]
    fn the_guide_never_produces_a_schedule_of_its_own() {
        assert!(default_schedule().is_empty());
    }

    #[test]
    fn an_empty_desktop_is_a_valid_guide_state() {
        let w = Wizard::start(Vec::new(), Vec::new());
        assert!(w.apps.is_empty());
        assert!(w.edits().is_empty());
        assert!(w.summary().is_empty());
    }
}
