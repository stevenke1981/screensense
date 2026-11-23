//! The one gate every read of stored history goes through.
//!
//! `Service::snapshot` has always hidden the history counts when the stored rules
//! hash differs from the configuration's, because that means rows on disk were
//! recorded under rules the user has since tightened and the cleanup has not run
//! yet. The independent review found that the newer pages did not ask the same
//! question: History, the masked image, the export and the Summary each queried the
//! database directly, so content that the overview was hiding could still be read,
//! and exported to a file.
//!
//! This module is that question, asked once. A [`Gate`] is either open (with the
//! rules to judge each row by) or shut (with the reason, which the pages show
//! instead of a list). Nothing in the GUI may read `frames`, `spans`, `errors` or a
//! stored image without holding an open gate.
//!
//! Three states close the gate:
//!
//! * the configuration file cannot be used (invalid TOML, invalid privacy regex, a
//!   schedule warning). Recording fails closed, so reading must too.
//! * a cleanup is pending: history exists and its rules hash is not the current one.
//!   The rows were recorded under looser rules, so they must not be shown until the
//!   user confirms the cleanup (or the daemon performs it).
//! * the store cannot be read at all.

use screensense_core::{config::Config, privacy::Privacy, purge, store::Store};
use std::path::Path;

/// Why a page has nothing to show.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Closed {
    /// The configuration file is invalid or its privacy rules are unusable.
    UnusableConfig,
    /// History was recorded under different privacy rules and the cleanup has not
    /// run yet.
    CleanupPending,
    /// The store could not be read.
    StoreError,
}

impl Closed {
    /// The string key the pages show for this state.
    pub fn key(self) -> screensense_core::strings::Key {
        use screensense_core::strings::Key;
        match self {
            Closed::UnusableConfig => Key::GateUnusableConfig,
            Closed::CleanupPending => Key::GateCleanupPending,
            Closed::StoreError => Key::GateStoreError,
        }
    }
}

/// Whether the stored history may be read, and by which rules.
pub enum Gate {
    /// Read, judging each row by these rules.
    Open(Box<Privacy>),
    /// Do not read; show this instead.
    Shut(Closed),
}

impl Gate {
    /// The rules, when the gate is open.
    #[allow(dead_code)] // the tests inspect the gate's parts; pages use `open`
    pub fn privacy(&self) -> Option<&Privacy> {
        match self {
            Gate::Open(privacy) => Some(privacy),
            Gate::Shut(_) => None,
        }
    }

    #[allow(dead_code)] // used by the module's own tests and the pages' guards
    pub fn is_open(&self) -> bool {
        matches!(self, Gate::Open(_))
    }

    /// Why the gate is shut, for the message the page shows.
    #[allow(dead_code)] // the tests and diagnostics read the reason directly
    pub fn closed(&self) -> Option<Closed> {
        match self {
            Gate::Open(_) => None,
            Gate::Shut(reason) => Some(*reason),
        }
    }

    /// The rules, or the reason nothing may be read.
    ///
    /// Every read path calls this, so "the page forgot to check" is a visible
    /// decision in one place rather than a review finding spread over five files.
    pub fn open(self) -> Result<Privacy, Closed> {
        match self {
            Gate::Open(privacy) => Ok(*privacy),
            Gate::Shut(reason) => Err(reason),
        }
    }
}

/// Evaluate the gate for one invocation.
///
/// This is the same test `Service::snapshot` makes for `policy_pending`, which is
/// deliberate: the overview and the history pages must never disagree about whether
/// the stored data may be shown.
pub fn gate(store: &Store, config_path: &Path) -> Gate {
    let loaded = Config::load(config_path);
    if !loaded.usable() {
        return Gate::Shut(Closed::UnusableConfig);
    }
    let privacy = Privacy::new(&loaded.config.privacy, &loaded.config.apps);
    if !privacy.is_usable() || !privacy.warnings().is_empty() {
        return Gate::Shut(Closed::UnusableConfig);
    }
    // A schedule warning is not a privacy problem (a mistyped pause time does not
    // widen what may be recorded), so it does not shut the gate.
    let counts = match store.history_counts() {
        Ok(counts) => counts,
        Err(_) => return Gate::Shut(Closed::StoreError),
    };
    if counts.iter().any(|count| *count != 0) {
        match purge::rules_changed(store, &privacy) {
            Ok(true) => return Gate::Shut(Closed::CleanupPending),
            Ok(false) => {}
            Err(_) => return Gate::Shut(Closed::StoreError),
        }
    }
    Gate::Open(Box::new(privacy))
}

#[cfg(test)]
mod tests {
    use super::*;
    use screensense_core::types::{NewFrame, Tier};

    fn store_with_a_frame() -> Store {
        let store = Store::open_in_memory().unwrap();
        store
            .frame_insert(&NewFrame {
                ts: 1.0,
                app: "code.exe".into(),
                title: "main.rs".into(),
                text: "fn main() {}".into(),
                ..Default::default()
            })
            .unwrap();
        store
    }

    fn write(path: &Path, text: &str) {
        std::fs::write(path, text).unwrap();
    }

    #[test]
    fn an_empty_store_is_open_even_without_a_stored_hash() {
        let dir = tempfile::tempdir().unwrap();
        let config = dir.path().join("config.toml");
        write(&config, "language='en'\n");
        let store = Store::open_in_memory().unwrap();
        assert!(gate(&store, &config).is_open());
    }

    #[test]
    fn history_under_a_different_rules_hash_shuts_the_gate() {
        let dir = tempfile::tempdir().unwrap();
        let config = dir.path().join("config.toml");
        // The rows were purged under one rule set…
        write(
            &config,
            "language='en'\n[privacy]\nhidden_apps=['legacy.exe']\n",
        );
        let store = store_with_a_frame();
        let loaded = Config::load(&config);
        let old = Privacy::new(&loaded.config.privacy, &loaded.config.apps);
        purge::purge_if_rules_changed(&store, &old).unwrap();
        assert!(
            gate(&store, &config).is_open(),
            "matching rules are readable"
        );

        // …and the user then tightens them without a cleanup.
        write(
            &config,
            "language='en'\n[privacy]\nhidden_apps=['newly.exe']\n",
        );
        match gate(&store, &config) {
            Gate::Shut(Closed::CleanupPending) => {}
            other => panic!(
                "a pending cleanup must shut the gate, got {:?}",
                other.closed()
            ),
        }
    }

    #[test]
    fn an_unusable_configuration_shuts_the_gate_even_when_empty() {
        let dir = tempfile::tempdir().unwrap();
        let config = dir.path().join("config.toml");
        for bad in [
            "[privacy\n",
            "[privacy]\nhidden_title_regex=['[']\n",
            "[privacy]\nunknown_key = 1\n",
        ] {
            write(&config, bad);
            let store = Store::open_in_memory().unwrap();
            assert!(
                matches!(gate(&store, &config), Gate::Shut(Closed::UnusableConfig)),
                "{bad:?} should shut the gate"
            );
        }
    }

    #[test]
    fn a_mistyped_schedule_does_not_shut_the_gate() {
        // A pause time is not a privacy rule: it only decides *when* recording
        // happens, so a typo in it must not hide the history.
        let dir = tempfile::tempdir().unwrap();
        let config = dir.path().join("config.toml");
        write(
            &config,
            "language='en'\n[privacy]\nschedule = [{ from = '25:00', to = '26:00' }]\n",
        );
        let store = Store::open_in_memory().unwrap();
        assert!(gate(&store, &config).is_open());
    }

    #[test]
    fn an_open_gate_hands_out_the_rules_and_a_shut_one_does_not() {
        let dir = tempfile::tempdir().unwrap();
        let config = dir.path().join("config.toml");
        write(&config, "language='en'\n");
        let store = Store::open_in_memory().unwrap();
        let open = gate(&store, &config);
        assert!(open.privacy().is_some());
        assert!(open.is_open());
        assert!(open.open().is_ok());

        write(&config, "[privacy\n");
        let shut = gate(&store, &config);
        assert!(shut.privacy().is_none());
        assert!(!shut.is_open());
        assert_eq!(shut.closed(), Some(Closed::UnusableConfig));
        assert!(shut.open().is_err());
    }

    #[test]
    fn the_gate_judges_rows_by_the_current_rules() {
        let dir = tempfile::tempdir().unwrap();
        let config = dir.path().join("config.toml");
        write(&config, "language='en'\n");
        let store = store_with_a_frame();
        // Rows written before any rule set was recorded make the gate shut: their
        // provenance is unknown. Purge under the current rules first, which is what
        // the daemon does on its first run.
        assert!(matches!(
            gate(&store, &config),
            Gate::Shut(Closed::CleanupPending)
        ));
        purge::purge_if_rules_changed(&store, &gate_privacy(&config)).unwrap();
        let opened = gate(&store, &config);
        let privacy = opened.open().unwrap();
        assert_eq!(
            privacy.classify("code.exe", "main.rs", Some(false)).tier,
            Tier::Full
        );
        // Tightening the rules shuts the gate until the cleanup runs…
        write(
            &config,
            "language='en'\n[privacy]\nhidden_apps=['bank.exe']\n",
        );
        assert!(matches!(
            gate(&store, &config),
            Gate::Shut(Closed::CleanupPending)
        ));
        // …and once it has, the same rows are judged by the new rules.
        purge::purge_if_rules_changed(&store, &gate_privacy(&config)).unwrap();
        let opened = gate(&store, &config);
        assert_eq!(
            opened
                .open()
                .unwrap()
                .classify("bank.exe", "Statement", Some(false))
                .tier,
            Tier::Hidden
        );
    }

    fn gate_privacy(config_path: &Path) -> Privacy {
        let loaded = Config::load(config_path);
        Privacy::new(&loaded.config.privacy, &loaded.config.apps)
    }
}
