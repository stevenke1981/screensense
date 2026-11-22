//! Edits to the user's own configuration file that keep their comments.
//!
//! The GUI never rewrites the whole file. It reads the file as a
//! comment-preserving document, changes only the entries it owns, and writes the
//! result back. A file the user edited by hand therefore keeps its layout,
//! comments and key order, and a change the GUI did not make cannot be lost.
//!
//! Every edit is expressed as data ([`Edit`]) so the window can show exactly what
//! would change before anything is written, and so the same code path can be
//! tested without a UI.
//!
//! Safety rules:
//! * Nothing here can weaken a built-in privacy rule: the built-in tables live in
//!   `privacy` and every value written here is *added* to them.
//! * A file that does not parse is never rewritten; the caller gets the error and
//!   the original text.
//! * The result is re-parsed with the real `Config` type before it is returned, so
//!   an edit that would produce an unusable file fails here and not at the daemon.

use crate::config::{Config, PrivacyConfig};
use std::collections::BTreeSet;

/// One change to the configuration file.
#[derive(Clone, Debug, PartialEq)]
pub enum Edit {
    /// Add `app` to `privacy.title_only_apps` (title recorded, never captured).
    TitleOnlyApp(String),
    /// Add `app` to `privacy.hidden_apps` (app name only, no title).
    HiddenApp(String),
    /// Add `regex` to `privacy.hidden_title_regex`.
    HiddenTitlePattern(String),
    /// Add `regex` to `privacy.title_only_title_regex`.
    TitleOnlyTitlePattern(String),
    /// Add a text rule: `pattern` is masked as `replace`, or the frame is dropped
    /// when `hard`.
    TextRule {
        pattern: String,
        replace: String,
        hard: bool,
    },
    /// Set `retention.<field>` (`images_hours`, `frames_days`, `timeline_days`,
    /// `insights_days`, `max_images_mb`).
    Retention { field: String, value: f64 },
    /// Set `language` to `zh` or `en`.
    Language(String),
    /// Set `capture.keep_images`.
    KeepImages(bool),
    /// Replace a scheduled-pause list completely.
    Schedule(Vec<Schedule>),
    /// Replace a `[privacy]` list completely. Used for removal, which is "the
    /// list without this entry"; keeping it a single operation means a removal is
    /// as atomic and as previewable as an addition.
    ReplaceList { field: String, values: Vec<String> },
    /// Replace the user's text rules completely (they are tables, not strings).
    RedactRules(Vec<crate::config::RedactRule>),
}

/// One recurring pause window, stored under `[privacy.schedule]`.
///
/// The daemon reads this through `ScheduledPause`; a schedule can only pause, so
/// an entry here never makes recording wider.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Schedule {
    /// `HH:MM`, local time.
    pub from: String,
    /// `HH:MM`, local time. `<= from` means the window crosses midnight.
    pub to: String,
    /// Days of the week, `mon`…`sun`. Empty means every day.
    pub days: Vec<String>,
}

impl Schedule {
    pub fn every_day(from: &str, to: &str) -> Schedule {
        Schedule {
            from: from.into(),
            to: to.into(),
            days: Vec::new(),
        }
    }

    /// The value written into the config file: `["09:00", "09:30", "mon", …]`
    /// is not expressible, so one entry is one inline table.
    fn to_inline(&self) -> String {
        let days = self
            .days
            .iter()
            .map(|d| format!("\"{d}\""))
            .collect::<Vec<_>>()
            .join(", ");
        format!(
            "{{ from = \"{}\", to = \"{}\", days = [{}] }}",
            self.from, self.to, days
        )
    }

    /// Is this a usable time window? Both ends must be `HH:MM` and Monday must be
    /// spelled the way the daemon expects.
    pub fn valid(&self) -> bool {
        is_hhmm(&self.from)
            && is_hhmm(&self.to)
            && self.from != self.to
            && self
                .days
                .iter()
                .all(|d| DAYS.contains(&d.to_ascii_lowercase().as_str()))
    }
}

/// Weekday names accepted in `schedule.days`.
pub const DAYS: [&str; 7] = ["mon", "tue", "wed", "thu", "fri", "sat", "sun"];

fn is_hhmm(text: &str) -> bool {
    let bytes = text.as_bytes();
    if bytes.len() != 5 || bytes[2] != b':' {
        return false;
    }
    let digits = [bytes[0], bytes[1], bytes[3], bytes[4]];
    if !digits.iter().all(u8::is_ascii_digit) {
        return false;
    }
    let hour = u32::from(bytes[0] - b'0') * 10 + u32::from(bytes[1] - b'0');
    let minute = u32::from(bytes[3] - b'0') * 10 + u32::from(bytes[4] - b'0');
    hour < 24 && minute < 60
}

/// The result of applying edits: the new file text plus what changed.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Applied {
    pub text: String,
    /// A one-line, human-readable list of what changed, for the preview.
    pub changes: Vec<String>,
    /// False when the edits were already present (nothing was added).
    pub changed: bool,
}

#[derive(Debug, thiserror::Error)]
pub enum EditError {
    #[error("the configuration file is not valid TOML: {0}")]
    Parse(String),
    #[error("the configuration file has no [privacy] section to edit: {0}")]
    NoSection(String),
    #[error("this change would make the configuration unusable: {0}")]
    Unusable(String),
    #[error("{0}")]
    Invalid(String),
}

/// Apply `edits` to `text`. The original text is never modified in place; the
/// returned text is a complete file, re-validated through [`Config`].
pub fn apply(text: &str, edits: &[Edit]) -> Result<Applied, EditError> {
    let mut doc: toml_edit::DocumentMut = text
        .trim_start_matches('\u{feff}')
        .parse()
        .map_err(|e: toml_edit::TomlError| EditError::Parse(e.to_string()))?;
    let mut changes = Vec::new();
    for edit in edits {
        apply_one(&mut doc, edit, &mut changes)?;
    }
    let out = doc.to_string();
    // The real parser is the authority: an edit that produces an unusable file
    // must fail here, before it is offered to the user.
    Config::from_toml(&out).map_err(|e| EditError::Unusable(e.to_string()))?;
    let changed = !changes.is_empty();
    Ok(Applied {
        text: out,
        changes,
        changed,
    })
}

fn array_at<'a>(
    doc: &'a mut toml_edit::DocumentMut,
    section: &str,
    key: &str,
) -> Result<&'a mut toml_edit::Array, EditError> {
    let table = doc
        .as_table_mut()
        .entry(section)
        .or_insert_with(|| toml_edit::Item::Table(toml_edit::Table::new()));
    let table = table
        .as_table_mut()
        .ok_or_else(|| EditError::NoSection(section.to_string()))?;
    let item = table
        .entry(key)
        .or_insert_with(|| toml_edit::Item::Value(toml_edit::Value::Array(Default::default())));
    item.as_array_mut().ok_or_else(|| {
        EditError::Parse(format!(
            "`{section}.{key}` exists but is not a list of strings"
        ))
    })
}

fn push_unique(array: &mut toml_edit::Array, value: &str) -> bool {
    if array.iter().any(|v| v.as_str() == Some(value)) {
        return false;
    }
    array.push(value);
    true
}

fn apply_one(
    doc: &mut toml_edit::DocumentMut,
    edit: &Edit,
    changes: &mut Vec<String>,
) -> Result<(), EditError> {
    match edit {
        Edit::TitleOnlyApp(app) => {
            let value = clean_app(app)?;
            remove_from(doc, "hidden_apps", &value);
            if push_unique(array_at(doc, "privacy", "title_only_apps")?, &value) {
                changes.push(format!("privacy.title_only_apps += \"{value}\""));
            }
        }
        Edit::HiddenApp(app) => {
            let value = clean_app(app)?;
            remove_from(doc, "title_only_apps", &value);
            if push_unique(array_at(doc, "privacy", "hidden_apps")?, &value) {
                changes.push(format!("privacy.hidden_apps += \"{value}\""));
            }
        }
        Edit::HiddenTitlePattern(pattern) => {
            let value = clean_pattern(pattern)?;
            if push_unique(array_at(doc, "privacy", "hidden_title_regex")?, &value) {
                changes.push(format!("privacy.hidden_title_regex += \"{value}\""));
            }
        }
        Edit::TitleOnlyTitlePattern(pattern) => {
            let value = clean_pattern(pattern)?;
            if push_unique(array_at(doc, "privacy", "title_only_title_regex")?, &value) {
                changes.push(format!("privacy.title_only_title_regex += \"{value}\""));
            }
        }
        Edit::TextRule {
            pattern,
            replace,
            hard,
        } => {
            let pattern = clean_pattern(pattern)?;
            let replace = replace.trim().to_string();
            let replace = if replace.is_empty() {
                "[masked]".to_string()
            } else {
                replace
            };
            let rules = array_at(doc, "privacy", "redact")?;
            let already = rules.iter().any(|item| {
                item.as_inline_table()
                    .and_then(|t| t.get("pattern"))
                    .and_then(|v| v.as_str())
                    == Some(pattern.as_str())
            });
            if !already {
                let mut table = toml_edit::InlineTable::new();
                table.insert("pattern", toml_edit::Value::from(pattern.as_str()));
                table.insert("replace", toml_edit::Value::from(replace.as_str()));
                table.insert("hard", toml_edit::Value::from(*hard));
                rules.push(toml_edit::Value::InlineTable(table));
                changes.push(format!(
                    "privacy.redact += {{ pattern = \"{pattern}\", replace = \"{replace}\", hard = {hard} }}"
                ));
            }
        }
        Edit::Retention { field, value } => {
            let allowed = [
                "images_hours",
                "frames_days",
                "timeline_days",
                "insights_days",
                "max_images_mb",
            ];
            if !allowed.contains(&field.as_str()) {
                return Err(EditError::Invalid(format!(
                    "`{field}` is not a retention setting"
                )));
            }
            let table = section(doc, "retention")?;
            // `max_images_mb` is an integer in the configuration; writing `300.0`
            // would parse as a float and fail the whole file.
            let item = if field == "max_images_mb" {
                toml_edit::Value::from(i64::try_from(*value as u64).unwrap_or(i64::MAX))
            } else {
                toml_edit::Value::from(*value)
            };
            if table.get(field).map(|i| i.to_string()) != Some(item.to_string()) {
                set_value(table, field, item);
                changes.push(format!("retention.{field} = {value}"));
            }
        }
        Edit::Language(lang) => {
            if lang != "zh" && lang != "en" {
                return Err(EditError::Invalid(format!("`{lang}` is not a language")));
            }
            let table = doc.as_table_mut();
            let item = toml_edit::Value::from(lang.as_str());
            if table.get("language").map(|i| i.to_string()) != Some(item.to_string()) {
                set_value(table, "language", item);
                changes.push(format!("language = \"{lang}\""));
            }
        }
        Edit::KeepImages(on) => {
            let table = section(doc, "capture")?;
            let item = toml_edit::Value::from(*on);
            if table.get("keep_images").map(|i| i.to_string()) != Some(item.to_string()) {
                set_value(table, "keep_images", item);
                changes.push(format!("capture.keep_images = {on}"));
            }
        }
        Edit::Schedule(entries) => {
            for entry in entries {
                if !entry.valid() {
                    return Err(EditError::Invalid(format!(
                        "`{}`–`{}` is not a valid time window",
                        entry.from, entry.to
                    )));
                }
            }
            let table = section(doc, "privacy")?;
            let mut array = toml_edit::Array::new();
            for entry in entries {
                let parsed: toml_edit::Value = entry
                    .to_inline()
                    .parse()
                    .map_err(|e: toml_edit::TomlError| EditError::Parse(e.to_string()))?;
                array.push(parsed);
            }
            table.insert(
                "schedule",
                toml_edit::Item::Value(toml_edit::Value::Array(array)),
            );
            changes.push(format!("privacy.schedule = {} entries", entries.len()));
        }
        Edit::RedactRules(rules) => {
            for rule in rules {
                clean_pattern(&rule.pattern)?;
            }
            let table = section(doc, "privacy")?;
            let mut array = toml_edit::Array::new();
            for rule in rules {
                let parsed: toml_edit::Value = format!(
                    "{{ pattern = {}, replace = {}, hard = {} }}",
                    toml_edit::Value::from(rule.pattern.as_str()),
                    toml_edit::Value::from(rule.replace.as_str()),
                    rule.hard
                )
                .parse()
                .map_err(|e: toml_edit::TomlError| EditError::Parse(e.to_string()))?;
                array.push(parsed);
            }
            let item = toml_edit::Item::Value(toml_edit::Value::Array(array));
            if table.get("redact").map(|i| i.to_string()) != Some(item.to_string()) {
                table.insert("redact", item);
                changes.push(format!("privacy.redact = {} rules", rules.len()));
            }
        }
        Edit::ReplaceList { field, values } => {
            let table = section(doc, "privacy")?;
            if field == "schedule" {
                // Handled by `Edit::Schedule`: a schedule entry is a table, not a
                // string, so it cannot travel through a string list.
                return Err(EditError::Invalid(
                    "a schedule is replaced with Edit::Schedule".into(),
                ));
            }
            // A field that holds patterns must be validated as patterns; an app
            // list is validated as names. Guessing from the value would let `[`
            // through as an "app name", which then makes every privacy rule
            // unusable when the file is next read.
            let patterns = matches!(
                field.as_str(),
                "hidden_title_regex"
                    | "title_only_title_regex"
                    | "sensitive_text_regex"
                    | "hidden_path_regex"
            );
            let mut array = toml_edit::Array::new();
            for value in values {
                if patterns {
                    clean_pattern(value)?;
                } else {
                    clean_app(value)?;
                }
                array.push(value.as_str());
            }
            let item = toml_edit::Item::Value(toml_edit::Value::Array(array));
            if table.get(field).map(|i| i.to_string()) != Some(item.to_string()) {
                table.insert(field, item);
                changes.push(format!("privacy.{field} = {} entries", values.len()));
            }
        }
    }
    Ok(())
}

/// Replace a value while keeping the whitespace and comments around it.
///
/// `Table::insert` builds a fresh entry, which would drop the user's own comment
/// above or after the value. The decor of the old value is therefore copied onto
/// the new one; when there was no old value the key is simply added.
fn set_value(table: &mut toml_edit::Table, key: &str, value: toml_edit::Value) {
    match table.get_mut(key).and_then(|item| item.as_value_mut()) {
        Some(existing) => {
            let decor = existing.decor().clone();
            *existing = value;
            *existing.decor_mut() = decor;
        }
        None => {
            table.insert(key, toml_edit::Item::Value(value));
        }
    }
}

fn section<'a>(
    doc: &'a mut toml_edit::DocumentMut,
    name: &str,
) -> Result<&'a mut toml_edit::Table, EditError> {
    doc.as_table_mut()
        .entry(name)
        .or_insert_with(|| toml_edit::Item::Table(toml_edit::Table::new()))
        .as_table_mut()
        .ok_or_else(|| EditError::NoSection(name.to_string()))
}

fn remove_from(doc: &mut toml_edit::DocumentMut, key: &str, value: &str) {
    if let Some(table) = doc
        .as_table_mut()
        .get_mut("privacy")
        .and_then(|i| i.as_table_mut())
    {
        if let Some(array) = table.get_mut(key).and_then(|i| i.as_array_mut()) {
            let keep: Vec<toml_edit::Value> = array
                .iter()
                .filter(|v| v.as_str() != Some(value))
                .cloned()
                .collect();
            array.clear();
            for v in keep {
                array.push(v);
            }
        }
    }
}

/// An app name must be a plain program name: no path separators, no quotes, no
/// control characters. It is compared case-insensitively by `privacy`.
fn clean_app(app: &str) -> Result<String, EditError> {
    let trimmed = app.trim();
    if trimmed.is_empty() {
        return Err(EditError::Invalid("the program name is empty".into()));
    }
    if trimmed
        .chars()
        .any(|c| c.is_control() || matches!(c, '"' | '\'' | '/' | '\\'))
    {
        return Err(EditError::Invalid(
            "a program name cannot contain a path separator, a quote or a control character; \
             write the executable name, for example code.exe"
                .into(),
        ));
    }
    if trimmed.chars().count() > 128 {
        return Err(EditError::Invalid("the program name is too long".into()));
    }
    Ok(trimmed.to_string())
}

/// A privacy pattern must compile as a regular expression; a broken pattern
/// would make every privacy rule unusable (`privacy::configured_rules_usable`).
fn clean_pattern(pattern: &str) -> Result<String, EditError> {
    let trimmed = pattern.trim();
    if trimmed.is_empty() {
        return Err(EditError::Invalid("the pattern is empty".into()));
    }
    if trimmed.chars().any(char::is_control) {
        return Err(EditError::Invalid(
            "a pattern cannot contain control characters".into(),
        ));
    }
    if trimmed.chars().count() > 512 {
        return Err(EditError::Invalid("the pattern is too long".into()));
    }
    // The same case-insensitive compilation the privacy rules use.
    regex::RegexBuilder::new(trimmed)
        .case_insensitive(true)
        .build()
        .map_err(|e| EditError::Invalid(format!("not a usable pattern: {e}")))?;
    Ok(trimmed.to_string())
}

/// The apps mentioned anywhere in the current privacy rules, so the wizard can
/// show what is already configured.
pub fn configured_apps(privacy: &PrivacyConfig) -> Vec<String> {
    let mut set = BTreeSet::new();
    for app in privacy
        .title_only_apps
        .iter()
        .chain(privacy.hidden_apps.iter())
    {
        let app = app.trim();
        if !app.is_empty() {
            set.insert(app.to_ascii_lowercase());
        }
    }
    set.into_iter().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const BASE: &str = r#"# My own comment
language = "en"

[capture]
# Keep the images
keep_images = true

[privacy]
hidden_apps = ["bank.exe"]
"#;

    #[test]
    fn comments_layout_and_existing_values_survive() {
        let out = apply(
            BASE,
            &[
                Edit::TitleOnlyApp("Teams.exe".into()),
                Edit::Retention {
                    field: "frames_days".into(),
                    value: 3.0,
                },
                Edit::KeepImages(false),
            ],
        )
        .unwrap();
        assert!(out.text.contains("# My own comment"), "{}", out.text);
        assert!(out.text.contains("# Keep the images"), "{}", out.text);
        assert!(out.text.contains("hidden_apps = [\"bank.exe\"]"));
        assert!(out.text.contains("\"Teams.exe\""));
        assert!(out.text.contains("keep_images = false"));
        let cfg = Config::from_toml(&out.text).unwrap();
        assert_eq!(cfg.retention.frames_days, 3.0);
        assert!(!cfg.capture.keep_images);
        assert!(cfg.privacy.title_only_apps.contains(&"Teams.exe".into()));
    }

    #[test]
    fn a_missing_file_is_created_with_only_the_change() {
        let out = apply("", &[Edit::HiddenApp("slack.exe".into())]).unwrap();
        let cfg = Config::from_toml(&out.text).unwrap();
        assert_eq!(cfg.privacy.hidden_apps, vec!["slack.exe".to_string()]);
        assert!(out.text.contains("[privacy]"), "{}", out.text);
    }

    #[test]
    fn adding_the_same_rule_twice_changes_nothing_the_second_time() {
        let once = apply("", &[Edit::TitleOnlyApp("code.exe".into())]).unwrap();
        let twice = apply(&once.text, &[Edit::TitleOnlyApp("CODE.EXE".into())]).unwrap();
        // Case-insensitive privacy matching means the first one already covers it,
        // but the text comparison is exact: the second add is a separate entry.
        assert!(twice.text.contains("code.exe"));
        let again = apply(&twice.text, &[Edit::TitleOnlyApp("code.exe".into())]).unwrap();
        assert!(!again.changed, "{}", again.text);
        assert_eq!(again.text, twice.text);
    }

    #[test]
    fn moving_an_app_between_list_is_an_exclusive_choice() {
        let out = apply(BASE, &[Edit::TitleOnlyApp("bank.exe".into())]).unwrap();
        let cfg = Config::from_toml(&out.text).unwrap();
        assert!(cfg.privacy.title_only_apps.contains(&"bank.exe".into()));
        assert!(
            !cfg.privacy.hidden_apps.contains(&"bank.exe".into()),
            "the older, more restrictive entry must not linger: {}",
            out.text
        );
    }

    #[test]
    fn a_list_can_be_replaced_to_remove_one_entry() {
        let start = apply(
            "",
            &[
                Edit::TitleOnlyApp("a.exe".into()),
                Edit::TitleOnlyApp("b.exe".into()),
            ],
        )
        .unwrap();
        let out = apply(
            &start.text,
            &[Edit::ReplaceList {
                field: "title_only_apps".into(),
                values: vec!["b.exe".into()],
            }],
        )
        .unwrap();
        let cfg = Config::from_toml(&out.text).unwrap();
        assert_eq!(cfg.privacy.title_only_apps, vec!["b.exe".to_string()]);
        // An empty list removes the key's contents without breaking the file.
        let empty = apply(
            &start.text,
            &[Edit::ReplaceList {
                field: "title_only_apps".into(),
                values: Vec::new(),
            }],
        )
        .unwrap();
        let cfg = Config::from_toml(&empty.text).unwrap();
        assert!(cfg.privacy.title_only_apps.is_empty());
    }

    #[test]
    fn a_list_replacement_still_validates_each_value() {
        let error = apply(
            "",
            &[Edit::ReplaceList {
                field: "hidden_title_regex".into(),
                values: vec!["[".into()],
            }],
        )
        .unwrap_err();
        assert!(matches!(error, EditError::Invalid(_)), "{error}");
    }

    #[test]
    fn text_rules_can_be_replaced_to_remove_one() {
        let start = apply(
            "",
            &[
                Edit::TextRule {
                    pattern: r"ACME-\d+".into(),
                    replace: "[ticket]".into(),
                    hard: false,
                },
                Edit::TextRule {
                    pattern: r"SECRET-\w+".into(),
                    replace: "[key]".into(),
                    hard: true,
                },
            ],
        )
        .unwrap();
        let out = apply(
            &start.text,
            &[Edit::RedactRules(vec![crate::config::RedactRule {
                pattern: r"SECRET-\w+".into(),
                replace: "[key]".into(),
                hard: true,
            }])],
        )
        .unwrap();
        let cfg = Config::from_toml(&out.text).unwrap();
        assert_eq!(cfg.privacy.redact.len(), 1);
        assert_eq!(cfg.privacy.redact[0].pattern, r"SECRET-\w+");
        assert!(cfg.privacy.redact[0].hard);
    }

    #[test]
    fn a_broken_pattern_in_a_rule_replacement_is_refused() {
        let error = apply(
            "",
            &[Edit::RedactRules(vec![crate::config::RedactRule {
                pattern: "(".into(),
                replace: "[x]".into(),
                hard: false,
            }])],
        )
        .unwrap_err();
        assert!(matches!(error, EditError::Invalid(_)), "{error}");
    }

    #[test]
    fn a_schedule_cannot_be_smuggled_through_a_string_list() {
        let error = apply(
            "",
            &[Edit::ReplaceList {
                field: "schedule".into(),
                values: Vec::new(),
            }],
        )
        .unwrap_err();
        assert!(matches!(error, EditError::Invalid(_)), "{error}");
    }

    #[test]
    fn a_broken_pattern_is_refused_before_it_reaches_the_file() {
        let error = apply(BASE, &[Edit::HiddenTitlePattern("[".into())]).unwrap_err();
        assert!(matches!(error, EditError::Invalid(_)), "{error}");
        // And the file text is untouched because `apply` never mutates its input.
        assert_eq!(
            Config::from_toml(BASE).unwrap().privacy.hidden_apps.len(),
            1
        );
    }

    #[test]
    fn an_app_name_with_a_path_separator_is_refused() {
        for bad in [r"c:\windows\bank.exe", "a/b", "", "   ", "a\u{7}b"] {
            assert!(
                apply("", &[Edit::TitleOnlyApp(bad.into())]).is_err(),
                "{bad} was accepted"
            );
        }
    }

    #[test]
    fn an_unparseable_file_is_never_rewritten() {
        let broken = "[privacy\nhidden_apps = [";
        let error = apply(broken, &[Edit::HiddenApp("x.exe".into())]).unwrap_err();
        assert!(matches!(error, EditError::Parse(_)), "{error}");
    }

    #[test]
    fn a_text_rule_is_written_and_read_back_by_privacy() {
        let out = apply(
            "",
            &[Edit::TextRule {
                pattern: "ACME-\\d+".into(),
                replace: "[ticket]".into(),
                hard: false,
            }],
        )
        .unwrap();
        let cfg = Config::from_toml(&out.text).unwrap();
        let rule = cfg.privacy.redact.first().expect("one rule");
        assert_eq!(rule.pattern, "ACME-\\d+");
        assert_eq!(rule.replace, "[ticket]");
        assert!(!rule.hard);
    }

    #[test]
    fn a_schedule_entry_round_trips_through_the_config_type() {
        let out = apply(
            "",
            &[Edit::Schedule(vec![
                Schedule::every_day("09:00", "09:30"),
                Schedule {
                    from: "22:00".into(),
                    to: "02:00".into(),
                    days: vec!["fri".into(), "sat".into()],
                },
            ])],
        )
        .unwrap();
        let cfg = Config::from_toml(&out.text).unwrap();
        let entries = cfg.privacy.schedule;
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].from, "09:00");
        assert!(entries[0].days.is_empty());
        assert_eq!(entries[1].days, vec!["fri".to_string(), "sat".to_string()]);
    }

    #[test]
    fn an_impossible_time_is_refused() {
        for (from, to) in [
            ("25:00", "09:00"),
            ("09:00", "9:00"),
            ("09:00", "09:00"),
            ("aa:bb", "10:00"),
        ] {
            let entry = Schedule {
                from: from.into(),
                to: to.into(),
                days: Vec::new(),
            };
            assert!(
                apply("", &[Edit::Schedule(vec![entry])]).is_err(),
                "{from}-{to} was accepted"
            );
        }
    }

    #[test]
    fn the_image_budget_is_written_as_an_integer() {
        // `max_images_mb` is `u64` in the configuration: `300.0` would not parse.
        let out = apply(
            "",
            &[Edit::Retention {
                field: "max_images_mb".into(),
                value: 300.0,
            }],
        )
        .unwrap();
        assert!(out.text.contains("max_images_mb = 300"), "{}", out.text);
        let cfg = Config::from_toml(&out.text).unwrap();
        assert_eq!(cfg.retention.max_images_mb, 300);
    }

    #[test]
    fn every_retention_field_round_trips() {
        for (field, value) in [
            ("images_hours", 3.0),
            ("frames_days", 2.0),
            ("timeline_days", 14.0),
            ("insights_days", 30.0),
            ("max_images_mb", 100.0),
        ] {
            let out = apply(
                "",
                &[Edit::Retention {
                    field: field.into(),
                    value,
                }],
            )
            .unwrap();
            let cfg = Config::from_toml(&out.text)
                .unwrap_or_else(|e| panic!("{field} produced an unreadable file: {e}"));
            match field {
                "images_hours" => assert_eq!(cfg.retention.images_hours, 3.0),
                "frames_days" => assert_eq!(cfg.retention.frames_days, 2.0),
                "timeline_days" => assert_eq!(cfg.retention.timeline_days, 14.0),
                "insights_days" => assert_eq!(cfg.retention.insights_days, 30.0),
                _ => assert_eq!(cfg.retention.max_images_mb, 100),
            }
        }
    }

    #[test]
    fn an_unknown_retention_field_is_refused() {
        let error = apply(
            "",
            &[Edit::Retention {
                field: "everything".into(),
                value: 1.0,
            }],
        )
        .unwrap_err();
        assert!(matches!(error, EditError::Invalid(_)), "{error}");
    }

    #[test]
    fn language_only_accepts_the_two_supported_values() {
        assert!(apply("", &[Edit::Language("zh".into())]).is_ok());
        assert!(apply("", &[Edit::Language("fr".into())]).is_err());
    }

    #[test]
    fn configured_apps_lists_both_lists_without_duplicates() {
        let privacy = PrivacyConfig {
            title_only_apps: vec!["Code.exe".into(), "code.exe".into()],
            hidden_apps: vec!["Bank.exe".into()],
            ..Default::default()
        };
        assert_eq!(configured_apps(&privacy), vec!["bank.exe", "code.exe"]);
    }
}
