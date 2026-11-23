//! Desktop controls reuse the core's policy and transactional storage operations.
//! No foreground/title/clipboard/capture/model API is called here.
use anyhow::{bail, Context, Result};
use screensense_core::{
    analyzer, config::Config, digest, paths, privacy::Privacy, purge, store::Store,
};
use serde::Serialize;
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
};

#[derive(Clone, Debug, Serialize)]
pub struct Snapshot {
    pub usable: bool,
    pub policy_pending: bool,
    pub running: bool,
    pub stopped: bool,
    pub paused_minutes: i32,
    /// A configured schedule window is keeping recording paused right now.
    pub scheduled_pause: bool,
    pub capture_enabled: bool,
    pub images_enabled: bool,
    pub analysis_enabled: bool,
    pub backend: String,
    pub ocr: String,
    pub can_capture: bool,
    pub counts: [u64; 5],
    pub config_path: String,
    pub data_path: String,
    pub notes: String,
    pub draft: String,
    pub model: String,
    pub retention: String,
}

pub struct Service {
    pub store: Store,
    pub config_path: PathBuf,
    baseline: Option<String>,
    unreadable: bool,
}

impl Service {
    pub fn open(data: PathBuf, config_path: PathBuf) -> Result<Self> {
        fs::create_dir_all(&data)?;
        screensense_platform::restrict_dir(&data)?;
        Ok(Self {
            store: Store::open(&data)?,
            config_path,
            baseline: None,
            unreadable: false,
        })
    }

    pub fn read_draft(&mut self) -> Result<String> {
        match fs::read_to_string(&self.config_path) {
            Ok(text) => {
                self.baseline = Some(text.clone());
                self.unreadable = false;
                Ok(text)
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                self.baseline = None;
                self.unreadable = false;
                Ok(Config::template().into())
            }
            Err(e) => {
                self.unreadable = true;
                Err(e.into())
            }
        }
    }

    pub fn validate(text: &str) -> Result<Config> {
        let cfg = Config::from_toml(text.trim_start_matches('\u{feff}'))?;
        let privacy = Privacy::new(&cfg.privacy, &cfg.apps);
        if !privacy.is_usable() {
            bail!("{}", privacy.warnings().join("\n"));
        }
        if cfg.analyzer.enabled {
            analyzer::endpoint(&cfg.analyzer).map_err(anyhow::Error::msg)?;
        }
        Ok(cfg)
    }

    /// Called only after the GUI's explicit consequence/activation confirmation.
    /// Invalid files remain editable as their original text, never replaced by defaults.
    pub fn save(&mut self, text: &str, confirmed: bool) -> Result<()> {
        self.save_with_replace(text, confirmed, |from, to| fs::rename(from, to))
    }

    fn save_with_replace(
        &mut self,
        text: &str,
        confirmed: bool,
        replace: impl FnOnce(&Path, &Path) -> std::io::Result<()>,
    ) -> Result<()> {
        if !confirmed {
            bail!("save requires explicit confirmation");
        }
        let cfg = Self::validate(text)?;
        if self.unreadable {
            bail!("configuration could not be read; reload before saving");
        }
        let current = match fs::read_to_string(&self.config_path) {
            Ok(s) => Some(s),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
            Err(e) => return Err(e.into()),
        };
        if current != self.baseline {
            bail!("configuration changed outside this editor; reload before saving");
        }
        // Compare edited privacy policy, not the last cleanup hash. A built-in
        // policy upgrade must not turn a language-only save into data deletion.
        let privacy = Privacy::new(&cfg.privacy, &cfg.apps);
        let privacy_changed = match current
            .as_deref()
            .map(|old| Config::from_toml(old.trim_start_matches('\u{feff}')))
            .transpose()
        {
            Ok(old) => {
                let old = old.unwrap_or_default();
                Privacy::new(&old.privacy, &old.apps).rules_hash() != privacy.rules_hash()
            }
            // An unreadable old policy cannot establish a privacy edit. Save the
            // repaired file, then require the separate history cleanup confirmation.
            Err(_) => false,
        };
        if let Ok(metadata) = fs::symlink_metadata(&self.config_path) {
            if metadata.file_type().is_symlink() {
                bail!("refusing to replace a symlink configuration");
            }
            if metadata.permissions().readonly() {
                bail!("configuration is read-only; no file was changed");
            }
        }
        let parent = self
            .config_path
            .parent()
            .context("configuration has no parent directory")?;
        fs::create_dir_all(parent)?;
        let temp = parent.join(format!(
            ".screensense-{}-{}.tmp",
            std::process::id(),
            screensense_core::now().to_bits()
        ));
        let result = (|| -> Result<()> {
            let mut options = fs::OpenOptions::new();
            options.write(true).create_new(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt;
                options.mode(0o600);
            }
            let mut file = options.open(&temp)?;
            if let Ok(meta) = fs::metadata(&self.config_path) {
                file.set_permissions(meta.permissions())?;
            }
            file.write_all(text.as_bytes())?;
            file.sync_all()?;
            drop(file);
            // Serialize file replacement with final recording writes. The fence
            // rolls back on replacement failure and never deletes retained analysis.
            self.store.privacy_fenced(|| {
                replace(&temp, &self.config_path)?;
                Ok(())
            })?;
            self.baseline = Some(text.into());
            if privacy_changed {
                purge::purge_if_rules_changed(&self.store, &privacy)
                    .context("configuration was saved but privacy cleanup failed; history views remain hidden until confirmed cleanup succeeds")?;
            }
            Ok(())
        })();
        if temp.exists() {
            let _ = fs::remove_file(&temp);
        }
        result
    }

    pub fn pause(&self, minutes: u32) -> Result<()> {
        if !(1..=1440).contains(&minutes) {
            bail!("pause must be 1..1440 minutes");
        }
        self.store
            .extend_paused_until(screensense_core::now() + f64::from(minutes) * 60.0)?;
        Ok(())
    }

    pub fn resume(&self) -> Result<()> {
        self.store.set_paused_until(None)?;
        Ok(())
    }

    pub fn wipe(&self, confirmed: bool) -> Result<()> {
        if !confirmed {
            bail!("deletion requires explicit confirmation");
        }
        self.store.wipe()?;
        Ok(())
    }

    /// An explicit confirmation covers matching history and all derived insights.
    pub fn cleanup(&self, confirmed: bool) -> Result<()> {
        if !confirmed {
            bail!("privacy cleanup requires explicit confirmation");
        }
        let loaded = Config::load(&self.config_path);
        if !loaded.usable() {
            bail!("repair the invalid configuration before privacy cleanup");
        }
        let privacy = Privacy::new(&loaded.config.privacy, &loaded.config.apps);
        purge::purge_if_rules_changed(&self.store, &privacy)?;
        Ok(())
    }

    pub fn snapshot(&mut self, reload_draft: bool) -> Result<Snapshot> {
        let loaded = Config::load(&self.config_path);
        let cfg = &loaded.config;
        let privacy = Privacy::new(&cfg.privacy, &cfg.apps);
        let usable = loaded.usable();
        let mut notes = Vec::new();
        if let Some(error) = &loaded.error {
            notes.push(error.clone());
        }
        notes.extend(privacy.warnings().iter().cloned());
        if cfg.analyzer.enabled {
            if let Err(error) = analyzer::endpoint(&cfg.analyzer) {
                notes.push(format!(
                    "Analysis configuration error / 分析設定錯誤: {error}"
                ));
            }
        }
        let counts = self.store.history_counts()?;
        let policy_pending = usable
            && counts.iter().any(|count| *count != 0)
            && purge::rules_changed(&self.store, &privacy)?;
        if policy_pending {
            notes.push(
                "History hidden pending confirmed privacy cleanup / 歷史已隱藏，待確認隱私清理"
                    .into(),
            );
        }
        let control = self.store.control()?;
        let hb = self.store.heartbeat()?;
        let now = screensense_core::now();
        let running = digest::daemon_alive(hb.as_ref(), now)
            && hb
                .as_ref()
                .is_some_and(|h| screensense_platform::pid_alive(h.pid));
        if usable && !policy_pending {
            if let Some(h) = &hb {
                notes.extend(h.notes.iter().cloned());
            }
        }
        let platform = screensense_platform::create_platform();
        let caps = platform.capabilities(); // capability flags only, no observation
        notes.extend(caps.notes.iter().cloned());
        let draft = if reload_draft {
            match self.read_draft() {
                Ok(s) => s,
                Err(e) => {
                    notes.push(e.to_string());
                    String::new()
                }
            }
        } else {
            String::new()
        };
        Ok(Snapshot {
            usable,
            policy_pending,
            running,
            stopped: control.stop,
            paused_minutes: control
                .paused_until
                .filter(|t| *t > now)
                .map_or(0, |t| ((t - now) / 60.0).ceil().clamp(0.0, 1440.0) as i32),
            // Reported so the window can say *why* nothing is being recorded: a
            // schedule is not the user's pause and has no deadline to count down.
            scheduled_pause: hb.as_ref().is_some_and(|h| h.schedule_paused)
                || privacy.schedule_pauses_now(),
            capture_enabled: usable && cfg.capture.enabled,
            images_enabled: usable && cfg.capture.keep_images,
            analysis_enabled: usable && cfg.analyzer.enabled,
            backend: platform.name().into(),
            ocr: hb.as_ref().map_or_else(String::new, |h| h.ocr.clone()),
            can_capture: caps.capture,
            counts: if usable && !policy_pending {
                counts
            } else {
                [0; 5]
            },
            config_path: self.config_path.display().to_string(),
            data_path: self
                .store
                .data_dir()
                .map_or_else(String::new, |d| d.display().to_string()),
            notes: notes.join("\n"),
            draft,
            model: if usable {
                cfg.analyzer.model.clone()
            } else {
                String::new()
            },
            retention: if usable {
                format!(
                    "{} h / {} d / {} d",
                    cfg.retention.images_hours,
                    cfg.retention.frames_days,
                    cfg.retention.timeline_days
                )
            } else {
                String::new()
            },
        })
    }
}

pub fn standard_paths() -> (PathBuf, PathBuf) {
    (paths::data_dir(), paths::config_path())
}

#[cfg(test)]
mod tests {
    use super::*;
    use screensense_core::types::NewFrame;
    fn service() -> (tempfile::TempDir, Service) {
        let t = tempfile::tempdir().unwrap();
        let s = Service::open(t.path().join("data"), t.path().join("config.toml")).unwrap();
        (t, s)
    }
    fn history_fixture(s: &Service, legacy_policy: bool) -> String {
        let text = "language='en'\n[capture]\nenabled=false\n[analyzer]\nenabled=false\n";
        fs::write(&s.config_path, text).unwrap();
        let mut cfg = Config::from_toml(text).unwrap();
        if legacy_policy {
            cfg.privacy.hidden_apps.push("legacy-fixture.exe".into());
        }
        let privacy = Privacy::new(&cfg.privacy, &cfg.apps);
        purge::purge_if_rules_changed(&s.store, &privacy).unwrap();
        s.store
            .frame_insert(&NewFrame {
                ts: screensense_core::now(),
                app: "fixture.exe".into(),
                title: "Owned historical fixture".into(),
                text: "Synthetic historical frame".into(),
                ..Default::default()
            })
            .unwrap();
        s.store
            .insight_insert(&screensense_core::types::Insight {
                ts: screensense_core::now(),
                trigger: "fixture".into(),
                model: "synthetic-no-model-call".into(),
                doing: "Synthetic retained analysis".into(),
                ..Default::default()
            })
            .unwrap();
        text.into()
    }
    #[test]
    fn review_regression_open_and_refresh_preserve_history_and_block_old_views() {
        let (t, s) = service();
        history_fixture(&s, true);
        let before = s.store.history_counts().unwrap();
        assert_eq!(before[4], 1);
        let revision = s.store.privacy_revision().unwrap();
        drop(s);
        let mut s = Service::open(t.path().join("data"), t.path().join("config.toml")).unwrap();
        for reload in [true, false] {
            let view = s.snapshot(reload).unwrap();
            assert_eq!(
                s.store.history_counts().unwrap(),
                before,
                "opening/refreshing must not delete existing analysis"
            );
            assert_eq!(
                view.counts, [0; 5],
                "pending privacy review must hide old counts"
            );
            assert!(view.policy_pending);
            assert_eq!(s.store.privacy_revision().unwrap(), revision);
        }
    }

    #[test]
    fn language_only_save_does_not_approve_pending_builtin_policy_cleanup() {
        let (_t, mut s) = service();
        let text = history_fixture(&s, true);
        s.read_draft().unwrap();
        let before = s.store.history_counts().unwrap();
        s.save(&text.replace("'en'", "'zh'"), true).unwrap();
        assert_eq!(s.store.history_counts().unwrap(), before);
        let view = s.snapshot(false).unwrap();
        assert!(view.policy_pending);
        assert_eq!(view.counts, [0; 5]);
    }

    #[test]
    fn analyzer_endpoint_repair_preserves_analysis_when_privacy_is_unchanged() {
        let (_t, mut s) = service();
        history_fixture(&s, false);
        let broken = "language='en'\n[capture]\nenabled=false\n[analyzer]\nenabled=true\nmodel='synthetic'\nurl='https://remote.invalid'\n";
        assert!(Config::from_toml(broken).is_ok());
        assert!(Service::validate(broken).is_err());
        fs::write(&s.config_path, broken).unwrap();
        s.read_draft().unwrap();
        let before = s.store.history_counts().unwrap();
        s.save(&broken.replace("enabled=true", "enabled=false"), true)
            .unwrap();
        assert_eq!(s.store.history_counts().unwrap(), before);
    }

    #[test]
    fn repair_unparseable_toml_requires_separate_history_cleanup_confirmation() {
        let (_t, mut s) = service();
        let valid = history_fixture(&s, true);
        fs::write(&s.config_path, "[privacy\n").unwrap();
        s.read_draft().unwrap();
        let before = s.store.history_counts().unwrap();
        s.save(&valid, true).unwrap();
        assert_eq!(s.store.history_counts().unwrap(), before);
        assert!(s.snapshot(false).unwrap().policy_pending);
    }

    #[test]
    fn pending_cleanup_requires_confirmation_and_retains_recording_controls() {
        let (_t, mut s) = service();
        history_fixture(&s, true);
        s.pause(60).unwrap();
        s.store.set_stop(true).unwrap();
        let before = s.store.history_counts().unwrap();
        let controls = s.store.control().unwrap();
        assert!(s.cleanup(false).is_err());
        assert_eq!(s.store.history_counts().unwrap(), before);
        assert!(s.snapshot(false).unwrap().policy_pending);
        s.cleanup(true).unwrap();
        assert!(!s.snapshot(false).unwrap().policy_pending);
        assert_eq!(s.store.history_counts().unwrap()[1], 1);
        assert_eq!(s.store.history_counts().unwrap()[4], 0);
        assert_eq!(s.store.control().unwrap(), controls);
    }
    #[test]
    fn review_regression_language_only_save_preserves_analysis() {
        let (_t, mut s) = service();
        let text = history_fixture(&s, false);
        s.read_draft().unwrap();
        let before = s.store.history_counts().unwrap();
        s.save(&text.replace("'en'", "'zh'"), true).unwrap();
        assert_eq!(
            s.store.history_counts().unwrap(),
            before,
            "changing only language must not invalidate retained analysis"
        );
    }
    #[test]
    fn review_regression_rename_failure_preserves_config_history_and_revision() {
        let (_t, mut s) = service();
        let text = history_fixture(&s, false);
        s.read_draft().unwrap();
        let before = s.store.history_counts().unwrap();
        let revision = s.store.privacy_revision().unwrap();
        let changed = format!("{text}\n[privacy]\nhidden_apps=['fixture.exe']\n");
        let result = s.save_with_replace(&changed, true, |_, _| {
            Err(std::io::Error::new(
                std::io::ErrorKind::PermissionDenied,
                "synthetic atomic-replace failure",
            ))
        });
        assert!(result.is_err());
        assert_eq!(fs::read_to_string(&s.config_path).unwrap(), text);
        assert_eq!(
            s.store.history_counts().unwrap(),
            before,
            "failed replacement must not delete retained analysis"
        );
        assert_eq!(s.store.privacy_revision().unwrap(), revision);
    }
    #[test]
    fn review_regression_cancel_preserves_configuration_and_analysis() {
        let (_t, mut s) = service();
        let text = history_fixture(&s, false);
        s.read_draft().unwrap();
        let before = s.store.history_counts().unwrap();
        assert!(s.save(&text.replace("'en'", "'zh'"), false).is_err());
        assert_eq!(fs::read_to_string(&s.config_path).unwrap(), text);
        assert_eq!(s.store.history_counts().unwrap(), before);
    }
    #[test]
    fn startup_refresh_and_short_pause_preserve_controls() {
        let (_t, mut s) = service();
        s.store.set_stop(true).unwrap();
        s.pause(60).unwrap();
        let deadline = s.store.control().unwrap().paused_until;
        s.snapshot(true).unwrap();
        s.snapshot(false).unwrap();
        s.pause(5).unwrap();
        assert_eq!(s.store.control().unwrap().paused_until, deadline);
        assert!(s.store.control().unwrap().stop);
    }
    #[test]
    fn invalid_config_is_not_overwritten_by_defaults_or_exposed_as_valid() {
        let (_t, mut s) = service();
        let bad = "[privacy]\nhidden_title_regex=['[']\n";
        fs::write(&s.config_path, bad).unwrap();
        let snapshot = s.snapshot(true).unwrap();
        assert!(!snapshot.usable);
        assert_eq!(snapshot.counts, [0; 5]);
        assert_eq!(snapshot.draft, bad);
        assert!(s.save(bad, true).is_err());
        assert_eq!(fs::read_to_string(&s.config_path).unwrap(), bad);
    }
    #[test]
    fn external_edit_and_cancel_do_not_write() {
        let (_t, mut s) = service();
        s.read_draft().unwrap();
        assert!(s.save("language='zh'", false).is_err());
        assert!(!s.config_path.exists());
        fs::write(&s.config_path, "language='en'").unwrap();
        assert!(s.save("language='zh'", true).is_err());
        assert_eq!(fs::read_to_string(&s.config_path).unwrap(), "language='en'");
    }
    #[test]
    fn read_only_save_failure_preserves_original_and_leaves_no_temp_file() {
        let (t, mut s) = service();
        fs::write(&s.config_path, "language='en'").unwrap();
        s.read_draft().unwrap();
        let original = fs::metadata(&s.config_path).unwrap().permissions();
        let mut readonly = original.clone();
        readonly.set_readonly(true);
        fs::set_permissions(&s.config_path, readonly).unwrap();
        let error = s.save("language='zh'", true).unwrap_err();
        assert!(error.to_string().contains("read-only"));
        assert_eq!(fs::read_to_string(&s.config_path).unwrap(), "language='en'");
        assert!(!fs::read_dir(t.path()).unwrap().any(|entry| {
            entry
                .unwrap()
                .path()
                .extension()
                .is_some_and(|ext| ext == "tmp")
        }));
        fs::set_permissions(&s.config_path, original).unwrap();
    }
    #[test]
    fn save_tighter_rules_purges_old_data_and_wipe_preserves_pause_stop() {
        let (_t, mut s) = service();
        s.read_draft().unwrap();
        s.store
            .frame_insert(&NewFrame {
                ts: screensense_core::now(),
                app: "fixture.exe".into(),
                title: "Owned fixture".into(),
                text: "Synthetic fixture text".into(),
                ..Default::default()
            })
            .unwrap();
        assert_eq!(s.store.history_counts().unwrap()[1], 1);
        s.save("[privacy]\nhidden_apps=['fixture.exe']", true)
            .unwrap();
        assert_eq!(s.store.history_counts().unwrap()[1], 0);
        s.pause(60).unwrap();
        s.store.set_stop(true).unwrap();
        let before = s.store.control().unwrap();
        assert!(s.wipe(false).is_err());
        assert_eq!(s.store.control().unwrap(), before);
        s.wipe(true).unwrap();
        assert_eq!(s.store.control().unwrap(), before);
    }
}
