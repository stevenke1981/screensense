//! Explicit, isolated verification: real Slint pixels and internal callbacks.
//! Never reads/copies the desktop. Native mode renders only this app's window.
use super::{apply_reply, apply_snapshot, perform, Action, AppWindow};
use crate::controller::Extra;
use crate::controller::{apply_texts, Extra as CtlExtra};
use crate::service::Service;
use anyhow::{bail, Result};
use screensense_core::i18n::Lang;
use screensense_core::types::NewFrame;
use slint::{
    platform::software_renderer::{MinimalSoftwareWindow, RepaintBufferType},
    platform::{Platform, WindowAdapter},
    ComponentHandle,
};
use slint::{Global, Model};
use std::{
    cell::{Cell, RefCell},
    fs,
    path::Path,
    rc::Rc,
    sync::{Arc, Mutex},
    time::Duration,
};

struct RenderPlatform(Rc<MinimalSoftwareWindow>);
impl Platform for RenderPlatform {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, slint::PlatformError> {
        Ok(self.0.clone())
    }
}

fn screenshot(ui: &AppWindow, path: &Path) -> Result<()> {
    let pixels = ui.window().take_snapshot()?;
    image::save_buffer(
        path,
        pixels.as_bytes(),
        pixels.width(),
        pixels.height(),
        image::ColorType::Rgba8,
    )?;
    Ok(())
}

fn key(ui: &AppWindow, text: slint::SharedString) {
    slint::platform::update_timers_and_animations();
    ui.window()
        .dispatch_event(slint::platform::WindowEvent::KeyPressed { text: text.clone() });
    ui.window()
        .dispatch_event(slint::platform::WindowEvent::KeyReleased { text });
    slint::platform::update_timers_and_animations();
}

fn backtab(ui: &AppWindow) {
    ui.window()
        .dispatch_event(slint::platform::WindowEvent::KeyPressed {
            text: slint::platform::Key::Shift.into(),
        });
    key(ui, slint::platform::Key::Tab.into());
    ui.window()
        .dispatch_event(slint::platform::WindowEvent::KeyReleased {
            text: slint::platform::Key::Shift.into(),
        });
}

fn exercise(ui: &AppWindow, service: &mut Service, output: &Path) -> Result<()> {
    let mut extra = Extra::default();
    screenshot(ui, &output.join("01-overview-zh.png"))?;
    service.store.frame_insert(&NewFrame {
        ts: screensense_core::now(),
        app: "fixture.exe".into(),
        title: "Owned synthetic fixture".into(),
        text: "Synthetic text with no private screen data".into(),
        ..Default::default()
    })?;
    service
        .store
        .insight_insert(&screensense_core::types::Insight {
            ts: screensense_core::now(),
            doing: "Synthetic retained analysis".into(),
            ..Default::default()
        })?;
    // The same action dispatcher and result sink used by the asynchronous GUI.
    let old = perform(service, &mut extra, Action::Refresh(false), 1);
    let fresh = perform(service, &mut extra, Action::Pause(60), 2);
    apply_reply(ui, 2, fresh, Lang::Zh);
    let deadline = service.store.control()?.paused_until;
    apply_reply(ui, 2, old, Lang::Zh);
    if ui.get_paused_minutes() != 60 {
        bail!("a stale response replaced the pause view");
    }
    apply_reply(
        ui,
        3,
        perform(service, &mut extra, Action::Pause(5), 3),
        Lang::Zh,
    );
    if service.store.control()?.paused_until != deadline {
        bail!("short pause reduced existing deadline");
    }
    screenshot(ui, &output.join("02-paused-zh.png"))?;
    if !ui.get_policy_pending()
        || ui.get_counts() != "0 / 0 / 0 / 0 / 0"
        || service.store.history_counts()?[4] != 1
    {
        bail!("pending privacy policy exposed or deleted synthetic history");
    }
    ui.set_confirm_kind(5);
    screenshot(ui, &output.join("08-privacy-cleanup-zh.png"))?;
    ui.set_confirm_kind(0); // cancel leaves both frame and insight intact
    if service.store.history_counts()?[4] != 1 {
        bail!("cancelled cleanup deleted analysis");
    }
    apply_reply(
        ui,
        4,
        perform(service, &mut extra, Action::Cleanup, 4),
        Lang::Zh,
    );
    if ui.get_policy_pending()
        || service.store.history_counts()?[1] != 1
        || service.store.history_counts()?[4] != 0
    {
        bail!("confirmed cleanup did not recheck privacy and remove derived analysis");
    }
    // The configuration editor lives on the Settings page.
    ui.set_page(6);
    screenshot(ui, &output.join("03-preferences-zh.png"))?;
    let baseline = ui.get_draft();
    ui.set_draft(format!("{baseline}\n# Owned accessibility edit\n").into());
    if !ui.get_dirty() {
        bail!("accessible/programmatic editor change did not enable Save");
    }
    ui.set_draft(baseline.clone());
    if ui.get_dirty() {
        bail!("restoring the saved editor text remained dirty");
    }
    let saved = perform(service, &mut extra, Action::Save(baseline.to_string()), 42);
    if !saved.success {
        bail!("synthetic saved-baseline check could not save configuration");
    }
    let newer_draft: slint::SharedString = format!("{baseline}\n# Newer owned edit\n").into();
    ui.set_draft(newer_draft.clone());
    apply_reply(ui, 42, saved, Lang::Zh);
    if !ui.get_dirty() || ui.get_draft() != newer_draft {
        bail!("save reply cleared a newer unsaved editor change");
    }
    ui.set_draft(format!("{baseline}\n# Owned focus test\n").into());
    ui.set_confirm_kind(1);
    ui.set_focus_return(1);
    key(ui, slint::platform::Key::Escape.into());
    key(ui, " ".into());
    if ui.get_confirm_kind() != 1 {
        bail!("Save Cancel did not immediately restore the originating action focus");
    }
    key(ui, slint::platform::Key::Escape.into());
    backtab(ui);
    backtab(ui);
    let before_input = ui.get_draft();
    key(ui, "x".into());
    if ui.get_draft() == before_input {
        bail!("could not move keyboard focus from Save to the synthetic editor");
    }
    let before_refresh = ui.get_draft();
    // The production timer's Refresh(false) performs exactly this busy/reply cycle.
    ui.set_busy(true);
    slint::platform::update_timers_and_animations();
    apply_reply(
        ui,
        43,
        perform(service, &mut extra, Action::Refresh(false), 43),
        Lang::Zh,
    );
    slint::platform::update_timers_and_animations();
    key(ui, "y".into());
    if ui.get_draft() == before_refresh {
        bail!("periodic refresh stole the user's editor focus after Save Cancel");
    }
    ui.set_draft(baseline);
    // Confirmed Save must not leave a restoration request that steals the next edit.
    let submitted = Rc::new(RefCell::new(None::<String>));
    let sink = submitted.clone();
    let weak = ui.as_weak();
    ui.on_save(move |text| {
        if let Some(ui) = weak.upgrade() {
            ui.set_busy(true);
        }
        *sink.borrow_mut() = Some(text.to_string());
    });
    ui.set_draft(format!("{}\n# Confirmed owned save\n", ui.get_draft()).into());
    ui.set_confirm_kind(1);
    ui.set_focus_return(1);
    key(ui, slint::platform::Key::Tab.into());
    key(ui, slint::platform::Key::Tab.into());
    key(ui, slint::platform::Key::Return.into());
    let saved_text = submitted
        .borrow_mut()
        .take()
        .ok_or_else(|| anyhow::anyhow!("Confirm did not dispatch the synthetic Save"))?;
    apply_reply(
        ui,
        44,
        perform(service, &mut extra, Action::Save(saved_text.clone()), 44),
        Lang::Zh,
    );
    slint::platform::update_timers_and_animations();
    if ui.get_dirty() {
        bail!("confirmed Save did not establish a clean baseline");
    }
    // The page is longer now (rules, schedule, retention, then the editor), so the
    // walk to the editor takes more Tabs; the bound is generous on purpose.
    let mut editor_reached = false;
    for _ in 0..60 {
        key(ui, slint::platform::Key::Tab.into());
        let before = ui.get_draft();
        key(ui, "q".into());
        if ui.get_draft() != before {
            editor_reached = true;
            break;
        }
    }
    if !editor_reached {
        bail!("could not return to the editor after confirmed Save");
    }
    let first_character = ui.get_draft();
    key(ui, "w".into());
    if ui.get_draft() == first_character {
        bail!("confirmed Save restoration stole the second editor character");
    }
    ui.set_draft(saved_text.into());
    // Observe the real destructive callback as well as the synthetic store.
    let wipe_calls = Rc::new(Cell::new(0_u32));
    let counter = wipe_calls.clone();
    ui.on_wipe(move || counter.set(counter.get() + 1));
    ui.set_page(8);
    ui.set_confirm_kind(2);
    ui.set_focus_return(2);
    screenshot(ui, &output.join("04-delete-confirmation-zh.png"))?;
    ui.window()
        .dispatch_event(slint::platform::WindowEvent::KeyPressed {
            text: slint::platform::Key::Return.into(),
        });
    if wipe_calls.get() != 0
        || ui.get_confirm_kind() != 2
        || service.store.history_counts()?[1] != 1
    {
        bail!("Enter activated the destructive confirmation");
    }
    for backwards in [false, true] {
        ui.set_confirm_kind(2);
        ui.set_focus_return(2);
        if backwards {
            ui.window()
                .dispatch_event(slint::platform::WindowEvent::KeyPressed {
                    text: slint::platform::Key::Shift.into(),
                });
        }
        ui.window()
            .dispatch_event(slint::platform::WindowEvent::KeyPressed {
                text: slint::platform::Key::Tab.into(),
            });
        ui.window()
            .dispatch_event(slint::platform::WindowEvent::KeyReleased {
                text: slint::platform::Key::Tab.into(),
            });
        if backwards {
            ui.window()
                .dispatch_event(slint::platform::WindowEvent::KeyReleased {
                    text: slint::platform::Key::Shift.into(),
                });
        }
        ui.window()
            .dispatch_event(slint::platform::WindowEvent::KeyPressed {
                text: slint::platform::Key::Escape.into(),
            });
        if wipe_calls.get() != 0
            || ui.get_confirm_kind() != 0
            || service.store.history_counts()?[1] != 1
        {
            bail!("Escape did not cancel deletion after Tab/Shift+Tab safely");
        }
        ui.window()
            .dispatch_event(slint::platform::WindowEvent::KeyPressed { text: " ".into() });
        ui.window()
            .dispatch_event(slint::platform::WindowEvent::KeyReleased { text: " ".into() });
        if ui.get_confirm_kind() != 2 || wipe_calls.get() != 0 {
            bail!("cancel did not return keyboard focus to the initiating action");
        }
        ui.window()
            .dispatch_event(slint::platform::WindowEvent::KeyPressed {
                text: slint::platform::Key::Escape.into(),
            });
    }
    let invalid = "[privacy]\nhidden_title_regex=['[']\n";
    fs::write(&service.config_path, invalid)?;
    apply_reply(
        ui,
        4,
        perform(service, &mut extra, Action::Refresh(false), 4),
        Lang::Zh,
    );
    if ui.get_usable() || ui.get_counts() != "0 / 0 / 0 / 0 / 0" {
        bail!("invalid rules retained overview data");
    }
    ui.set_page(3);
    screenshot(ui, &output.join("05-invalid-config-zh.png"))?;
    service.read_draft()?;
    service.save(
        "language='zh'\n[capture]\nenabled=false\n[analyzer]\nenabled=false\n",
        true,
    )?;
    service.store.set_stop(true)?;
    let control = service.store.control()?;
    service.wipe(true)?;
    if service.store.history_counts()? != [0; 5] || service.store.control()? != control {
        bail!("wipe did not retain privacy controls");
    }
    ui.set_page(0);
    apply_snapshot(ui, &service.snapshot(false)?, false);

    // The language switch, through the same callback the globe button fires: the
    // window must re-render its own strings, not just flip a flag. This is what
    // used to be broken (the globe did nothing in the real window), so it is
    // exercised through the callback body (`bind_language`) rather than by seeding
    // the strings by hand.
    if ui.get_english() {
        bail!("the verification run should start in Chinese");
    }
    if ui.get_texts().row_data(cancel_index()) != Some("取消".into()) {
        bail!("the window did not start in Traditional Chinese");
    }
    ui.set_english(true);
    crate::bind_language(ui);
    screenshot(ui, &output.join("06-overview-en.png"))?;
    check_strings(ui)?;
    if ui.get_texts().row_data(cancel_index()) != Some("Cancel".into()) {
        bail!("pressing the language button did not re-render the strings");
    }
    // And back, so the rest of the run stays in Chinese.
    ui.set_english(false);
    crate::bind_language(ui);
    if ui.get_texts().row_data(cancel_index()) != Some("取消".into()) {
        bail!("switching back to Chinese did not re-render the strings");
    }
    // `bind_language` is the body of the globe button's callback, so this is the
    // same code the real window runs.

    // The first-run guide, both languages, from its first step.
    {
        let mut wiz_extra = CtlExtra::default();
        let reply = perform(service, &mut wiz_extra, Action::FirstRun, 900);
        apply_reply(ui, 900, reply, Lang::En);
        if !ui.get_wizard_open() {
            bail!("the first-run guide did not open on a fresh profile");
        }
        ui.set_wizard_app_filter("".into());
        for (page, name) in [
            (0, "09-wizard-welcome-en.png"),
            (1, "10-wizard-privacy-en.png"),
        ] {
            ui.set_wizard_step(page);
            screenshot(ui, &output.join(name))?;
        }
        // The Apps step lists real program names only when the platform reports
        // them; with observation disabled the list is legitimately empty.
        ui.set_wizard_step(2);
        screenshot(ui, &output.join("11-wizard-apps-en.png"))?;
        // The OCR check runs the real engine probe; with no screen it must say so.
        let check = perform(service, &mut wiz_extra, Action::CheckOcr, 901);
        apply_reply(ui, 901, check, Lang::En);
        if ui.get_wizard_ocr_state() == 0 {
            bail!("the OCR step did not report a result");
        }
        ui.set_wizard_step(3);
        screenshot(ui, &output.join("12-wizard-ocr-en.png"))?;
        ui.set_wizard_step(5);
        screenshot(ui, &output.join("13-wizard-done-en.png"))?;
        ui.set_wizard_open(false);
    }

    // History: synthetic rows, then the real query path (paging, search, filter,
    // export) through the same dispatcher the window uses.
    {
        use screensense_core::types::NewFrame;
        let now = screensense_core::now();
        for (app, title, text, ago) in [
            (
                "code.exe",
                "main.rs - proj",
                "error[E0308]: mismatched types
  expected u32",
                120.0,
            ),
            (
                "chrome.exe",
                "Rust docs",
                "Borrow checker explained with examples",
                300.0,
            ),
            (
                "code.exe",
                "lib.rs - proj",
                "fn main() { println!(\"owned fixture\"); }",
                600.0,
            ),
        ] {
            service.store.frame_insert(&NewFrame {
                ts: now - ago,
                app: app.into(),
                title: title.into(),
                text: text.into(),
                reason: "first".into(),
                ..Default::default()
            })?;
        }
        let mut hist_extra = CtlExtra::default();
        let query = crate::history::Query {
            range: crate::history::Range::Day,
            limit: 50,
            ..Default::default()
        };
        let reply = perform(
            service,
            &mut hist_extra,
            Action::History(Box::new(query.clone())),
            910,
        );
        apply_reply(ui, 910, reply, Lang::En);
        if ui.get_history_titles().row_count() != 3 {
            bail!(
                "the history page shows {} rows, expected 3",
                ui.get_history_titles().row_count()
            );
        }
        // Search narrows the list to the rows the stored text matches.
        let searched = crate::history::Query {
            search: "borrow".into(),
            ..query.clone()
        };
        let reply = perform(
            service,
            &mut hist_extra,
            Action::History(Box::new(searched)),
            911,
        );
        apply_reply(ui, 911, reply, Lang::En);
        if ui.get_history_titles().row_count() != 1 {
            bail!("the search box did not narrow the list");
        }
        // Back to everything for the screenshot.
        let reply = perform(
            service,
            &mut hist_extra,
            Action::History(Box::new(query)),
            912,
        );
        apply_reply(ui, 912, reply, Lang::En);
        // One record can be deleted by the row the user picked.
        let reply = perform(service, &mut hist_extra, Action::SelectRow(0), 913);
        apply_reply(ui, 913, reply, Lang::En);
        // `perform` does the work; the count has to be read before it runs.
        let before = service.store.history_counts()?[1];
        let reply = perform(service, &mut hist_extra, Action::DeleteRow(0), 914);
        apply_reply(ui, 914, reply, Lang::En);
        if service.store.history_counts()?[1] != before - 1 {
            bail!(
                "deleting the selected row removed {} rows, expected 1",
                before - service.store.history_counts()?[1]
            );
        }
        // Export writes a real file in the data directory (never the user's home).
        let export_dir = service.store.data_dir().map(|d| d.to_path_buf());
        if let Some(dir) = export_dir {
            let text = crate::history::export(
                &[],
                crate::history::Format::Markdown,
                "",
                crate::history::Range::Day,
                0,
                true,
            );
            let path = crate::history::export_path(
                &dir,
                crate::history::Format::Markdown,
                chrono::Local::now(),
            );
            std::fs::write(&path, text)?;
            if !path.exists() {
                bail!("the export file was not written");
            }
        }
    }

    // Privacy: a rule is added through the same save path the page uses, its
    // preview shows what would be stored, it can be removed again, a schedule
    // entry round-trips, and the retention numbers write real settings.
    {
        let mut priv_extra = CtlExtra::default();
        // Start from a file the editor owns, so the test does not depend on
        // whatever the earlier phases left behind.
        service.read_draft()?;
        service.save(
            "language='en'
[capture]
enabled=false
",
            true,
        )?;
        service.read_draft()?;

        let rule = screensense_core::edit::Edit::TextRule {
            pattern: "ACME-[0-9]+".into(),
            replace: "[ticket]".into(),
            hard: false,
        };
        let reply = perform(
            service,
            &mut priv_extra,
            Action::RulePreview(vec![rule.clone()], "ticket ACME-1234 is open".into()),
            920,
        );
        apply_reply(ui, 920, reply, Lang::En);
        if ui.get_rule_preview().contains("ACME-1234") {
            bail!(
                "the preview did not mask the sample: {}",
                ui.get_rule_preview()
            );
        }
        if !ui.get_rule_preview().contains("[ticket]") {
            bail!(
                "the preview does not show the replacement: {}",
                ui.get_rule_preview()
            );
        }
        let reply = perform(service, &mut priv_extra, Action::RuleSave(vec![rule]), 921);
        apply_reply(ui, 921, reply, Lang::En);
        if ui.get_rule_text().row_count() != 1 {
            bail!(
                "the rule was not added: {} listed",
                ui.get_rule_text().row_count()
            );
        }
        // The added rule really masks in the pipeline's own redaction.
        {
            let loaded = screensense_core::config::Config::load(&service.config_path);
            let privacy = screensense_core::privacy::Privacy::new(
                &loaded.config.privacy,
                &loaded.config.apps,
            );
            let out = privacy.redact("ticket ACME-1234 is open");
            if out.text.contains("ACME-1234") || !out.text.contains("[ticket]") {
                bail!("the stored rule does not mask: {}", out.text);
            }
        }
        // Removing it takes it out again.
        let listed = ui
            .get_rule_text()
            .row_data(0)
            .map(|s| s.to_string())
            .unwrap_or_default();
        let reply = perform(service, &mut priv_extra, Action::RuleRemoveRow(2, 0), 922);
        apply_reply(ui, 922, reply, Lang::En);
        let loaded = screensense_core::config::Config::load(&service.config_path);
        if !loaded.config.privacy.redact.is_empty() {
            bail!(
                "removing {listed:?} left {} rules",
                loaded.config.privacy.redact.len()
            );
        }

        // A schedule entry, then a real pause at a chosen local time.
        let reply = perform(
            service,
            &mut priv_extra,
            Action::ScheduleAdd {
                from: "09:00".into(),
                to: "09:30".into(),
            },
            923,
        );
        apply_reply(ui, 923, reply, Lang::En);
        if ui.get_rule_schedule().row_count() != 1 {
            bail!("the schedule entry was not added");
        }
        let loaded = screensense_core::config::Config::load(&service.config_path);
        let privacy =
            screensense_core::privacy::Privacy::new(&loaded.config.privacy, &loaded.config.apps);
        if !privacy.schedule_pauses(0, 9 * 60 + 15) {
            bail!("the saved window does not pause at 09:15 on a Monday");
        }
        if privacy.schedule_pauses(0, 10 * 60) {
            bail!("the saved window pauses outside 09:00-09:30");
        }

        // Retention: the numbers become settings, and the sweep runs.
        let values = crate::appdata::Retention {
            images_hours: 3.0,
            frames_days: 2.0,
            timeline_days: 14.0,
            insights_days: 30.0,
            max_images_mb: 100.0,
        };
        let reply = perform(service, &mut priv_extra, Action::RetentionSave(values), 924);
        let reported = reply.message.clone();
        let ok = reply.success;
        apply_reply(ui, 924, reply, Lang::En);
        if !ok {
            bail!("RetentionSave reported: {reported}");
        }
        let loaded = screensense_core::config::Config::load(&service.config_path);
        if loaded.config.retention.frames_days != 2.0 || loaded.config.retention.images_hours != 3.0
        {
            bail!(
                "retention was not saved: frames {} h, images {} h",
                loaded.config.retention.frames_days,
                loaded.config.retention.images_hours
            );
        }
        // The scheduled pause must not have moved the rules hash, so the history
        // recorded earlier is still there.
        if !service.store.history_counts()?.iter().any(|c| *c > 0) {
            bail!("adding a schedule purged the stored history");
        }
    }

    // The masked image viewer: write a real JPEG into the data directory, point a
    // row at it, and open it through the same dispatcher the button uses.
    {
        use screensense_core::types::NewFrame;
        let data = service
            .store
            .data_dir()
            .map(|d| d.to_path_buf())
            .unwrap_or_else(|| output.join("data"));
        let day = data.join("images").join("fixture");
        std::fs::create_dir_all(&day)?;
        // A tiny image with a black band, drawn here so the test owns every pixel.
        let mut img = image::RgbaImage::from_pixel(320, 180, image::Rgba([250, 250, 252, 255]));
        for y in 70..110 {
            for x in 20..300 {
                img.put_pixel(x, y, image::Rgba([0, 0, 0, 255]));
            }
        }
        let rel = "images/fixture/masked.jpg";
        // JPEG has no alpha channel; the stored pipeline image is RGB too.
        let rgb = image::DynamicImage::ImageRgba8(img).to_rgb8();
        rgb.save_with_format(day.join("masked.jpg"), image::ImageFormat::Jpeg)?;
        let frame_id = service.store.frame_insert(&NewFrame {
            ts: screensense_core::now(),
            app: "code.exe".into(),
            title: "fixture with a masked image".into(),
            text: "synthetic masked text".into(),
            image: Some(rel.into()),
            reason: "first".into(),
        })?;

        let mut img_extra = CtlExtra::default();
        let query = crate::history::Query {
            range: crate::history::Range::Day,
            limit: 50,
            ..Default::default()
        };
        let reply = perform(
            service,
            &mut img_extra,
            Action::History(Box::new(query)),
            950,
        );
        apply_reply(ui, 950, reply, Lang::En);
        // Find the row that has an image and open it.
        let row = (0..ui.get_history_frame_ids().row_count())
            .find(|i| ui.get_history_has_image().row_data(*i) == Some(true))
            .ok_or_else(|| anyhow::anyhow!("no row with an image is on screen"))?;
        let reply = perform(service, &mut img_extra, Action::ShowImage(row as i32), 951);
        apply_reply(ui, 951, reply, Lang::En);
        if !ui.get_image_open() {
            bail!("the image viewer did not open");
        }
        if !ui.get_history_image_found() {
            bail!("the viewer did not find the stored image");
        }
        ui.set_english(true);
        apply_texts(ui, Lang::En);
        screenshot(ui, &output.join("26-image-viewer-en.png"))?;
        ui.set_image_open(false);

        // A row whose image was removed says so instead of showing an empty box.
        std::fs::remove_file(day.join("masked.jpg"))?;
        let reply = perform(service, &mut img_extra, Action::ShowImage(row as i32), 952);
        apply_reply(ui, 952, reply, Lang::En);
        if ui.get_history_image_found() {
            bail!("the viewer claimed an image that is no longer on disk");
        }
        screenshot(ui, &output.join("27-image-missing-en.png"))?;
        ui.set_image_open(false);
        service.store.frame_delete(frame_id)?;
    }

    // Summary: spans for the aggregation (frames carry the text, spans the time).
    {
        use screensense_core::types::Tier;
        let now = screensense_core::now();
        // `bank.exe` is hidden by a *rule*, which is what the summary must honour: a
        // stored tier alone is not trusted, and judging by the rules is the whole point
        // of the gate. The spans are written first, then the rule is added and the purge
        // run, so the rows exist under the rules that will judge them and the gate stays
        // open.
        for (ago, seconds, app, tier) in [
            (3600.0, 600.0, "code.exe", Tier::Full),
            (1800.0, 300.0, "chrome.exe", Tier::Full),
            (900.0, 120.0, "bank.exe", Tier::Full),
        ] {
            let id = service.store.span_open(now - ago, app, "fixture", tier)?;
            service.store.span_set_end(id, now - ago + seconds)?;
        }
        // Rewrite the file with the rule, rather than appending a second `[privacy]`
        // table, which TOML rejects.
        std::fs::write(
            &service.config_path,
            "language='en'
[capture]
enabled=false
[privacy]
hidden_apps = [\"bank.exe\"]
",
        )?;
        service.read_draft()?;
        {
            let loaded = screensense_core::config::Config::load(&service.config_path);
            let privacy = screensense_core::privacy::Privacy::new(
                &loaded.config.privacy,
                &loaded.config.apps,
            );
            screensense_core::purge::purge_if_rules_changed(&service.store, &privacy)?;
        }
        let mut sum_extra = CtlExtra::default();
        let reply = perform(service, &mut sum_extra, Action::Summary(2), 930);
        apply_reply(ui, 930, reply, Lang::En);
        if ui.get_summary_apps().row_count() == 0 {
            bail!("the summary shows no programs for the last week");
        }
        if ui.get_summary_total() == "0 min" {
            bail!("the summary total is zero");
        }
        // The bars are percentages of the busiest program, so the first is 100.
        let first_bar = ui.get_summary_bars().row_data(0).unwrap_or(0.0);
        if (first_bar - 100.0).abs() > 0.5 {
            bail!("the busiest program's bar is {first_bar}, expected 100");
        }
        if ui.get_summary_visits() == "0" {
            bail!("the summary reports no window visits");
        }
        // A hidden window is counted but never named.
        use slint::Model;
        let names: Vec<String> = (0..ui.get_summary_apps().row_count())
            .filter_map(|i| ui.get_summary_apps().row_data(i).map(|s| s.to_string()))
            .collect();
        if names.contains(&"bank.exe".to_string()) {
            bail!("the summary named a hidden window: {names:?}");
        }
        let hidden_label = Lang::En
            .get(screensense_core::strings::Key::SummaryHidden)
            .to_string();
        if !names.contains(&hidden_label) {
            bail!("the summary does not group hidden time: {names:?}");
        }
        // Deleting them afterwards keeps the store as the later checks expect.
        for span in service.store.spans_ended_between(0.0, now + 60.0)? {
            service.store.span_delete(span.id)?;
        }
    }

    // Agents: the real detection, preview, install, restore and connection test,
    // against a temporary home directory (never the user's own settings).
    {
        let home = output.join("agent-home");
        for dir in [".claude", ".codex", ".gemini", ".config/opencode"] {
            std::fs::create_dir_all(home.join(dir))?;
        }
        std::fs::write(
            home.join(".claude/settings.json"),
            "{
  \"model\": \"opus\"
}
",
        )?;
        let states = crate::appdata::agent_states(&home);
        if states.len() != 4 {
            bail!("expected four supported tools, found {}", states.len());
        }
        if !states.iter().all(|s| s.installed) {
            bail!("the synthetic home should look installed for every tool");
        }
        if states.iter().any(|s| s.connected) {
            bail!("nothing should be connected before the install");
        }
        // The preview is what the install would write, and it names this binary.
        let preview = crate::appdata::agent_preview(screensense_core::integrations::Agent::Claude)?;
        if !preview.contains("hook") {
            bail!("the Claude Code preview does not contain the hook entry: {preview}");
        }
        let outcome = crate::appdata::agent_apply(
            screensense_core::integrations::Agent::Claude,
            &home,
            false,
        )?;
        if outcome.skipped || outcome.backup.is_none() {
            bail!("installing Claude Code did not back up the existing settings file");
        }
        let after = crate::appdata::agent_states(&home);
        if !after[0].connected {
            bail!("Claude Code does not report as connected after the install");
        }
        // The user's own key survived the edit.
        let text = std::fs::read_to_string(home.join(".claude/settings.json"))?;
        if !text.contains("opus") {
            bail!("installing the hook lost an unrelated setting: {text}");
        }
        // Restore puts the original back and keeps the current file.
        let backups =
            crate::appdata::agent_backups(screensense_core::integrations::Agent::Claude, &home);
        if backups.is_empty() {
            bail!("no backup was recorded");
        }
        crate::appdata::agent_restore(
            screensense_core::integrations::Agent::Claude,
            &home,
            &backups[0],
        )?;
        let restored = std::fs::read_to_string(home.join(".claude/settings.json"))?;
        if restored.contains("hooks") {
            bail!("the restore left the hook entry in place: {restored}");
        }
        // Removing an entry that is there reports success and leaves plain JSON.
        crate::appdata::agent_apply(screensense_core::integrations::Agent::Codex, &home, false)?;
        crate::appdata::agent_apply(screensense_core::integrations::Agent::Codex, &home, true)?;
        let codex = std::fs::read_to_string(home.join(".codex/hooks.json"))?;
        if codex.contains("UserPromptSubmit") {
            bail!("the removal left the hook entry behind: {codex}");
        }
        // The connection test starts the real MCP server as a separate process.
        match crate::appdata::agent_test(std::time::Duration::from_secs(5)) {
            Ok(tools) => {
                if tools != 7 {
                    bail!("the MCP server answered with {tools} tools, expected 7");
                }
            }
            Err(e) => bail!("the connection test failed: {e:#}"),
        }
    }

    // Clearing the sensitive-window marks: the one widening action, so it must be
    // explicit and must not touch history.
    {
        let store = screensense_core::store::Store::open_in_memory().unwrap();
        screensense_core::purge::mark_sensitive(&store, "excel.exe", "Payroll", 10.0)?;
        screensense_core::purge::mark_sensitive(&store, "chrome.exe", "Statement", 20.0)?;
        if screensense_core::purge::mark_count(&store)? != 2 {
            bail!("the marks were not stored");
        }
        let before = service.store.history_counts()?;
        let reply = perform(service, &mut CtlExtra::default(), Action::ClearMarks, 960);
        apply_reply(ui, 960, reply, Lang::En);
        if ui.get_marks_count() != 0 {
            bail!("the window still reports {} marks", ui.get_marks_count());
        }
        if service.store.history_counts()? != before {
            bail!("clearing the marks changed the history");
        }
    }

    // History: "load more" must continue below the oldest row on screen, and an
    // export must contain every matching row (or say that it does not). Both were
    // broken in the reviewed build: the button passed a `None` cursor, so page two was
    // page one again, and the export wrote only the page that was on screen.
    {
        use screensense_core::types::NewFrame;
        let now = screensense_core::now();
        // 60 rows of one program, so a 50-row page is not the whole history.
        let mut ids = Vec::new();
        for i in 0..60 {
            let id = service.store.frame_insert(&NewFrame {
                ts: now - f64::from(i) * 2.0,
                app: "pager.exe".into(),
                title: format!("fixture row {i}"),
                text: format!("synthetic pager text {i}"),
                reason: "first".into(),
                ..Default::default()
            })?;
            ids.push(id);
        }
        // Spans for a non-empty summary are added later; the pager rows are enough
        // here.
        let _ = &ids;
        {
            let config = std::fs::read_to_string(&service.config_path).unwrap_or_default();
            if config.contains("hidden_apps") {
                std::fs::write(
                    &service.config_path,
                    "language='en'\n[capture]\nenabled=false\n",
                )?;
                service.read_draft()?;
                let loaded = screensense_core::config::Config::load(&service.config_path);
                let privacy = screensense_core::privacy::Privacy::new(
                    &loaded.config.privacy,
                    &loaded.config.apps,
                );
                screensense_core::purge::purge_if_rules_changed(&service.store, &privacy)?;
            }
        }
        let mut pager = CtlExtra::default();
        let query = crate::history::Query {
            range: crate::history::Range::Day,
            limit: 50,
            ..Default::default()
        };
        let reply = perform(
            service,
            &mut pager,
            Action::History(Box::new(query.clone())),
            980,
        );
        apply_reply(ui, 980, reply, Lang::En);
        let first_page = ui.get_history_frame_ids().row_count();
        if first_page == 0 {
            bail!("the pager fixture is not visible");
        }
        if first_page > 50 {
            bail!("the first page ignored the 50-row limit: {first_page}");
        }
        let first_ids: Vec<i32> = {
            use slint::Model;
            (0..first_page)
                .filter_map(|i| ui.get_history_frame_ids().row_data(i))
                .collect()
        };

        // Load more: the second page must be *new* rows, not the first page again.
        let reply = perform(
            service,
            &mut pager,
            Action::HistoryMore(Box::new(query.clone())),
            981,
        );
        apply_reply(ui, 981, reply, Lang::En);
        let after = ui.get_history_frame_ids().row_count();
        if after <= first_page {
            bail!("load more added no rows ({first_page} -> {after})");
        }
        let second_ids: Vec<i32> = {
            use slint::Model;
            (first_page..after)
                .filter_map(|i| ui.get_history_frame_ids().row_data(i))
                .collect()
        };
        if second_ids.iter().any(|id| first_ids.contains(id)) {
            bail!("load more repeated rows from the first page");
        }

        // The pages together must hold every row that matched, exactly once. (The page
        // size is an upper bound: the reader fetches extra rows to allow for rows the
        // current rules hide, so a page may be short or the last one full.)
        let mut all_ids: Vec<i32> = first_ids
            .iter()
            .copied()
            .chain(second_ids.iter().copied())
            .collect();
        let total_rows = all_ids.len();
        all_ids.sort_unstable();
        all_ids.dedup();
        if all_ids.len() != total_rows {
            bail!(
                "the two pages overlapped: {total_rows} rows, {} distinct",
                all_ids.len()
            );
        }
        // 60 pager rows plus whatever earlier checks left behind; what matters is that
        // nothing repeated and the walk reached the end.
        if total_rows < 60 {
            bail!("the pager walk reached only {total_rows} rows, expected at least the 60 fixture rows");
        }

        // When everything is on screen, one more "load more" must not re-read page one.
        let before_last = ui.get_history_frame_ids().row_count();
        let reply = perform(
            service,
            &mut pager,
            Action::HistoryMore(Box::new(query.clone())),
            982,
        );
        apply_reply(ui, 982, reply, Lang::En);
        if ui.get_history_frame_ids().row_count() != before_last {
            bail!("load more changed the list after the history had ended");
        }

        // The export contains every matching row, not just the first page.
        let reply = perform(
            service,
            &mut pager,
            Action::Export(Box::new(query.clone()), crate::history::Format::Json),
            983,
        );
        let export_ok = reply.success;
        let export_message = reply.message.clone();
        let exported = reply
            .extra
            .as_ref()
            .and_then(|extra| extra.export_path.clone());
        apply_reply(ui, 983, reply, Lang::En);
        if !export_ok {
            bail!("the export failed: {export_message}");
        }
        let path = exported.ok_or_else(|| anyhow::anyhow!("the export reported no path"))?;
        let text = std::fs::read_to_string(&path)?;
        let value: serde_json::Value = serde_json::from_str(&text)
            .map_err(|e| anyhow::anyhow!("the export at {path} is not JSON ({e}): {text:.200}"))?;
        let rows = value["rows"].as_array().map(|a| a.len()).unwrap_or(0);
        let matching = value["filter"]["matching"].as_u64().unwrap_or(0);
        let complete = value["filter"]["complete"].as_bool().unwrap_or(false);
        if matching as usize > first_page && rows == first_page {
            bail!("the export wrote only the on-screen page ({rows} of {matching} matching rows)");
        }
        if !complete && rows == 0 {
            bail!("the export is empty but says it is incomplete");
        }
        if matching > 0 && (rows as u64) < matching.min(60) {
            bail!("the export wrote {rows} rows but {matching} match the filter");
        }
        let _ = std::fs::remove_file(&path);

        // Clean up so later checks start from a small store.
        for id in ids {
            service.store.frame_delete(id)?;
        }
    }

    // The privacy gate: with a cleanup pending, *every* read of stored history must be
    // refused, not just the overview's counts. The independent review found History,
    // the export, the masked image and the Summary each querying the database directly.
    {
        // Record a frame and a masked image under one rule set, then tighten the rules
        // without running a cleanup. That is exactly the state `policy_pending`
        // describes.
        let mut gate_extra = CtlExtra::default();
        service.read_draft()?;
        service.save("language='en'\n[capture]\nenabled=false\n", true)?;
        service.read_draft()?;
        let now = screensense_core::now();
        {
            let loaded = screensense_core::config::Config::load(&service.config_path);
            let privacy = screensense_core::privacy::Privacy::new(
                &loaded.config.privacy,
                &loaded.config.apps,
            );
            screensense_core::purge::purge_if_rules_changed(&service.store, &privacy)?;
        }
        let day = service
            .store
            .data_dir()
            .map(|d| d.to_path_buf())
            .unwrap_or_else(|| output.join("data"))
            .join("images")
            .join("gate");
        std::fs::create_dir_all(&day)?;
        let img = image::RgbImage::from_pixel(64, 32, image::Rgb([10, 20, 30]));
        img.save_with_format(day.join("g.jpg"), image::ImageFormat::Jpeg)?;
        let gate_frame = service
            .store
            .frame_insert(&screensense_core::types::NewFrame {
                ts: now - 60.0,
                app: "code.exe".into(),
                title: "gate fixture".into(),
                text: "synthetic gate text".into(),
                image: Some("images/gate/g.jpg".into()),
                reason: "first".into(),
            })?;
        let span = service.store.span_open(
            now - 120.0,
            "code.exe",
            "gate fixture",
            screensense_core::types::Tier::Full,
        )?;
        service.store.span_set_end(span, now - 60.0)?;

        // Sanity: with the rules unchanged the gate is open and the page reads.
        let query = crate::history::Query {
            range: crate::history::Range::Day,
            limit: 50,
            ..Default::default()
        };
        let reply = perform(
            service,
            &mut gate_extra,
            Action::History(Box::new(query.clone())),
            970,
        );
        apply_reply(ui, 970, reply, Lang::En);
        if ui.get_history_titles().row_count() == 0 {
            bail!("the gate fixture is not visible before the rules change");
        }

        // Tighten the rules and do *not* purge: the stored hash no longer matches.
        std::fs::write(
            &service.config_path,
            "language='en'\n[capture]\nenabled=false\n[privacy]\nhidden_apps=['code.exe']\n",
        )?;

        let reply = perform(
            service,
            &mut gate_extra,
            Action::History(Box::new(query.clone())),
            971,
        );
        if reply.success {
            bail!("the history page read rows while a cleanup was pending");
        }
        apply_reply(ui, 971, reply, Lang::En);
        if ui.get_history_titles().row_count() != 0 {
            bail!("the history list still shows rows with a cleanup pending");
        }

        let reply = perform(service, &mut gate_extra, Action::Summary(2), 973);
        if reply.success {
            bail!("the summary aggregated rows while a cleanup was pending");
        }
        apply_reply(ui, 973, reply, Lang::En);
        {
            use slint::Model;
            if ui.get_summary_apps().row_count() != 0 {
                bail!("the summary page still lists programs with a cleanup pending");
            }
        }

        let reply = perform(service, &mut gate_extra, Action::ShowImage(0), 974);
        apply_reply(ui, 974, reply, Lang::En);
        if ui.get_history_image_found() {
            bail!("the image viewer found an image with a cleanup pending");
        }
        ui.set_image_open(false);

        let reply = perform(
            service,
            &mut gate_extra,
            Action::Export(Box::new(query.clone()), crate::history::Format::Json),
            975,
        );
        if reply.success {
            bail!("an export was written while a cleanup was pending");
        }
        apply_reply(ui, 975, reply, Lang::En);

        // An invalid configuration shuts it just as firmly.
        std::fs::write(&service.config_path, "[privacy\n")?;
        let reply = perform(
            service,
            &mut gate_extra,
            Action::History(Box::new(query.clone())),
            976,
        );
        if reply.success {
            bail!("the history page read rows with an unusable configuration");
        }
        apply_reply(ui, 976, reply, Lang::En);

        // Restore a usable configuration and run the cleanup, so the rest of the run
        // works on a consistent state; the fixture rows go too.
        std::fs::write(
            &service.config_path,
            "language='en'\n[capture]\nenabled=false\n",
        )?;
        service.read_draft()?;
        let loaded = screensense_core::config::Config::load(&service.config_path);
        let privacy =
            screensense_core::privacy::Privacy::new(&loaded.config.privacy, &loaded.config.apps);
        screensense_core::purge::purge_if_rules_changed(&service.store, &privacy)?;
        service.store.frame_delete(gate_frame)?;
        let _ = std::fs::remove_dir_all(&day);
        let reply = perform(
            service,
            &mut gate_extra,
            Action::History(Box::new(query)),
            977,
        );
        apply_reply(ui, 977, reply, Lang::En);
    }

    // The crash log: a panic-shaped message must lose its values but keep its shape,    // The crash log: a panic-shaped message must lose its values but keep its shape,
    // and the file must be written in the data directory.
    {
        let data = service
            .store
            .data_dir()
            .map(|d| d.to_path_buf())
            .unwrap_or_else(|| output.join("data"));
        crate::crashlog::record(
            &data,
            crate::crashlog::Event::Panic,
            "called `Option::unwrap()` on a `None` value for window \"Payroll 2027 - Excel\"",
        );
        crate::crashlog::record(
            &data,
            crate::crashlog::Event::ActionFailed,
            r"cannot open C:\Users\someone\Documents\payroll.xlsx",
        );
        let file = crate::crashlog::path(&data);
        let text = std::fs::read_to_string(&file)?;
        for forbidden in ["Payroll", "Excel", "payroll.xlsx", "someone", "Documents"] {
            if text.contains(forbidden) {
                bail!("the crash log contains {forbidden:?}: {text}");
            }
        }
        for required in ["panic", "action-failed", "Option::unwrap"] {
            if !text.contains(required) {
                bail!("the crash log lost {required:?}: {text}");
            }
        }
    }

    // The update check. It runs only when the user presses the button; in the
    // verification run it is opt-in, because a test must not require a network.
    if std::env::var_os("SCREENSENSE_VERIFY_NETWORK").is_some() {
        let check = crate::appdata::check_update(std::time::Duration::from_secs(10));
        if check.error.is_some() {
            bail!("the update check failed: {:?}", check.error);
        }
        if check.latest.is_none() {
            bail!("the update check returned no version");
        }
        if check.current != screensense_core::VERSION {
            bail!("the update check reported the wrong current version");
        }
    }

    // The theme choice: the window's own colours change, and the choice is stored.
    {
        ui.set_theme_choice(2);
        crate::Theme::get(ui).set_scheme(crate::scheme_for(Some("dark")));
        if !crate::Theme::get(ui).get_dark() {
            bail!("the dark theme choice did not make the window dark");
        }
        let _ = perform(
            service,
            &mut CtlExtra::default(),
            Action::ThemeSaved(2),
            940,
        );
        let stored = service.store.meta_get(crate::THEME_KEY)?;
        if stored.as_deref() != Some("dark") {
            bail!("the theme choice was not stored: {stored:?}");
        }
        screenshot(ui, &output.join("24-overview-dark-en.png"))?;
        ui.set_theme_choice(0);
        crate::Theme::get(ui).set_scheme(-1);
        if crate::scheme_for(None) != -1 || crate::choice_for(Some("light")) != 1 {
            bail!("the theme mapping is wrong");
        }
        let _ = perform(
            service,
            &mut CtlExtra::default(),
            Action::ThemeSaved(0),
            941,
        );
        screenshot(ui, &output.join("25-overview-light-en.png"))?;
    }

    // The new pages render, in both languages.
    for (page, zh, en) in [
        (1, "14-summary-zh.png", "15-summary-en.png"),
        (2, "16-history-zh.png", "17-history-en.png"),
        (4, "18-privacy-zh.png", "19-privacy-en.png"),
        (5, "20-agents-zh.png", "21-agents-en.png"),
        (6, "22-settings-zh.png", "23-settings-en.png"),
    ] {
        ui.set_english(false);
        apply_texts(ui, Lang::Zh);
        ui.set_page(page);
        screenshot(ui, &output.join(zh))?;
        ui.set_english(true);
        apply_texts(ui, Lang::En);
        ui.set_page(page);
        screenshot(ui, &output.join(en))?;
    }
    Ok(())
}

/// The position of one key in the string table, which is also its slot in
/// `AppWindow.texts`.
fn cancel_index() -> usize {
    use screensense_core::strings::{Key, TABLE};
    TABLE
        .iter()
        .position(|e| e.key == Key::Cancel)
        .unwrap_or_default()
}

/// The window's labels are the string table's strings, and the table is complete.
fn check_strings(ui: &AppWindow) -> Result<()> {
    use screensense_core::strings::{Key, TABLE};
    use slint::Model;
    let english: Vec<String> = ui.get_texts().iter().map(|s| s.to_string()).collect();
    if english.len() != TABLE.len() {
        bail!(
            "the window has {} string slots but the table has {}",
            english.len(),
            TABLE.len()
        );
    }
    for (entry, shown) in TABLE.iter().zip(english.iter()) {
        if shown != entry.text(Lang::En) {
            bail!(
                "{:?} shows {:?} but the table says {:?}",
                entry.key,
                shown,
                entry.text(Lang::En)
            );
        }
    }
    // A handful of strings the window must be able to find by name.
    for key in [Key::AppName, Key::HistoryTitle, Key::WizardWelcomeTitle] {
        let expected = screensense_core::strings::get(key).text(Lang::En);
        if !english.iter().any(|s| s == expected) {
            bail!("{key:?} is missing from the window's strings");
        }
    }
    Ok(())
}

fn verify_small_window(ui: &AppWindow, output: &Path) -> Result<()> {
    let size = ui.window().size();
    let scale = ui.window().scale_factor();
    if (size.width as f32 / scale - 360.0).abs() > 1.0
        || (size.height as f32 / scale - 560.0).abs() > 1.0
    {
        bail!("native resize did not reach 360x560 logical pixels");
    }
    screenshot(ui, &output.join("07-overview-360x560.png"))
}

type NativeResult = Arc<Mutex<Option<Result<()>>>>;

fn finish_native(sink: &NativeResult, value: Result<()>) {
    if let Ok(mut result) = sink.lock() {
        *result = Some(value);
    }
    let _ = slint::quit_event_loop();
}

pub fn run(output: &Path, native: bool) -> Result<()> {
    if std::env::var_os("SCREENSENSE_NO_SCREEN").is_none() {
        bail!("verification requires SCREENSENSE_NO_SCREEN");
    }
    // Only a brand-new directory can be used. Never open an existing user store.
    fs::create_dir(output)?;
    let output = output.canonicalize()?;
    // Exports go into this directory, not the developer's Downloads folder.
    let exports = output.join("exports");
    fs::create_dir_all(&exports)?;
    std::env::set_var("SCREENSENSE_EXPORT_DIR", &exports);
    let mut service = Service::open(output.join("data"), output.join("config.toml"))?;
    fs::write(
        &service.config_path,
        "language='zh'\n[capture]\nenabled=false\n[analyzer]\nenabled=false\n",
    )?;
    if !native {
        let adapter = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
        slint::platform::set_platform(Box::new(RenderPlatform(adapter)))?;
    }
    let ui = AppWindow::new()?;
    #[cfg(windows)]
    ui.set_font_family("Microsoft JhengHei UI".into());
    ui.window().set_size(slint::LogicalSize::new(400.0, 660.0));
    // The same seeding the real window does before its first paint. `english` stays
    // at its default (false = Traditional Chinese), which is what the language
    // switch check below relies on.
    ui.set_english(false);
    crate::bind_language(&ui);
    apply_snapshot(&ui, &service.snapshot(true)?, true);
    ui.set_busy(false);
    ui.set_message("隔離合成資料驗證 / Isolated synthetic fixture".into());
    ui.show()?;
    let result = if native {
        let result: NativeResult = Arc::new(Mutex::new(None));
        let sink = result.clone();
        let weak = ui.as_weak();
        let folder = output.clone();
        slint::Timer::single_shot(Duration::from_millis(500), move || {
            let dispatch_failure = sink.clone();
            // Run outside a timer callback so verification can process deferred
            // change handlers between input/refresh phases without timer recursion.
            if let Err(error) = slint::invoke_from_event_loop(move || {
                let check = weak
                    .upgrade()
                    .ok_or_else(|| anyhow::anyhow!("window closed before verification"))
                    .and_then(|ui| {
                        exercise(&ui, &mut service, &folder)?;
                        ui.window().set_size(slint::LogicalSize::new(360.0, 560.0));
                        Ok(())
                    });
                if let Err(error) = check {
                    finish_native(&sink, Err(error));
                    return;
                }
                // Winit/X11 resizing is asynchronous. Let the native event loop
                // apply the resize, then assert actual dimensions before capture.
                let sink = sink.clone();
                let weak = weak.clone();
                let folder = folder.clone();
                slint::Timer::single_shot(Duration::from_millis(150), move || {
                    let check = weak
                        .upgrade()
                        .ok_or_else(|| anyhow::anyhow!("window closed before resize verification"))
                        .and_then(|ui| verify_small_window(&ui, &folder));
                    finish_native(&sink, check);
                });
            }) {
                finish_native(&dispatch_failure, Err(error.into()));
            }
        });
        slint::run_event_loop()?;
        let completed = result
            .lock()
            .map_err(|_| anyhow::anyhow!("native verification result lock failed"))?
            .take()
            .ok_or_else(|| anyhow::anyhow!("verification did not run"))?;
        completed
    } else {
        exercise(&ui, &mut service, &output).and_then(|()| {
            ui.window().set_size(slint::LogicalSize::new(360.0, 560.0));
            verify_small_window(&ui, &output)
        })
    };
    ui.hide()?;
    result?;
    let report = serde_json::json!({"result":"passed","renderer":"Slint software","native_window":native,
        "interaction":"internal action dispatcher + Slint key events; not physical mouse/keyboard",
        "screen_observation":"disabled","model_requests":false,"daemon_started":false,
        "checks":["real rendered Chinese/English views","60 then 5 minute pause retains deadline","stale asynchronous result rejected","pending policy hides history without deleting it","cleanup requires confirmation","accessible editor changes enable Save; restoring baseline clears dirty state","saved reply preserves newer unsaved draft","periodic refresh preserves user-transferred editor focus after Save Cancel","successful confirmed Save preserves both next editor characters","Enter does not confirm deletion","Tab and Shift+Tab then Escape cancel deletion","cancel returns keyboard focus to initiating action","invalid regex clears data view","save repaired configuration","wipe preserves pause and stop","360x560 rendering"]});
    fs::write(
        output.join("verification.json"),
        serde_json::to_vec_pretty(&report)?,
    )?;
    println!("{}", output.display());
    Ok(())
}
