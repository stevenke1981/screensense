//! Where ScreenSense keeps its files.
//!
//! | | Windows | Linux |
//! |---|---|---|
//! | data | `%LOCALAPPDATA%\screensense` | `$XDG_DATA_HOME/screensense` (`~/.local/share/screensense`) |
//! | config | `%APPDATA%\screensense\config.toml` | `$XDG_CONFIG_HOME/screensense/config.toml` |
//!
//! `SCREENSENSE_DATA` and `SCREENSENSE_CONFIG` override both.
//!
//! A **portable** copy keeps its data next to the program: if a file named
//! `portable` (or `portable.txt`) sits in the executable's own directory, the
//! database, images, logs and configuration all live under that directory instead
//! of the user's profile. That is what the portable ZIP uses; an installed copy
//! has no such file and is unaffected. The environment variables still win, so a
//! portable copy can be pointed somewhere else for a test.

use std::path::PathBuf;

fn env_path(name: &str) -> Option<PathBuf> {
    match std::env::var_os(name) {
        Some(v) if !v.is_empty() => Some(PathBuf::from(v)),
        _ => None,
    }
}

pub fn home_dir() -> PathBuf {
    env_path("HOME")
        .or_else(|| env_path("USERPROFILE"))
        .unwrap_or_else(|| PathBuf::from("."))
}

/// The directory of the running program, when a portable marker sits in it.
///
/// Two spellings are accepted so the file can be created by any editor or by
/// `touch`: `portable` and `portable.txt`.
pub fn portable_root() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let dir = exe.parent()?.to_path_buf();
    let marker = dir.join("portable");
    if marker.is_file() || dir.join("portable.txt").is_file() {
        Some(dir)
    } else {
        None
    }
}

/// Directory holding the database, images and the daemon log.
pub fn data_dir() -> PathBuf {
    if let Some(p) = env_path("SCREENSENSE_DATA") {
        return p;
    }
    if let Some(root) = portable_root() {
        return root.join("data");
    }
    if cfg!(windows) {
        env_path("LOCALAPPDATA")
            .unwrap_or_else(|| home_dir().join("AppData").join("Local"))
            .join("screensense")
    } else {
        env_path("XDG_DATA_HOME")
            .unwrap_or_else(|| home_dir().join(".local").join("share"))
            .join("screensense")
    }
}

pub fn config_path() -> PathBuf {
    if let Some(p) = env_path("SCREENSENSE_CONFIG") {
        return p;
    }
    if let Some(root) = portable_root() {
        return root.join("config.toml");
    }
    if cfg!(windows) {
        env_path("APPDATA")
            .unwrap_or_else(|| home_dir().join("AppData").join("Roaming"))
            .join("screensense")
            .join("config.toml")
    } else {
        env_path("XDG_CONFIG_HOME")
            .unwrap_or_else(|| home_dir().join(".config"))
            .join("screensense")
            .join("config.toml")
    }
}

pub fn db_path(data: &std::path::Path) -> PathBuf {
    data.join("screensense.db")
}

pub fn images_dir(data: &std::path::Path) -> PathBuf {
    data.join("images")
}

pub fn log_path(data: &std::path::Path) -> PathBuf {
    data.join("daemon.log")
}

pub fn lock_path(data: &std::path::Path) -> PathBuf {
    data.join("daemon.lock")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_environment_overrides_win_over_the_portable_marker() {
        // Safe here: this test does not run in parallel with another that sets
        // the same variables, and the value is restored before returning.
        let before = std::env::var_os("SCREENSENSE_DATA");
        std::env::set_var("SCREENSENSE_DATA", "x-env-data");
        assert_eq!(data_dir(), PathBuf::from("x-env-data"));
        match before {
            Some(v) => std::env::set_var("SCREENSENSE_DATA", v),
            None => std::env::remove_var("SCREENSENSE_DATA"),
        }
    }

    #[test]
    fn an_installed_copy_has_no_portable_root_at_the_test_binary() {
        // The test binary lives in `target/debug/deps`, which has no marker, so the
        // default paths apply. This documents that the marker is opt-in and is not
        // created by a build.
        assert!(
            portable_root().is_none(),
            "a portable marker appeared in the build directory"
        );
    }

    #[test]
    fn the_paths_are_under_the_home_directory_by_default() {
        // Without environment overrides the data and config paths are under the
        // user's profile, never the current directory.
        let home = home_dir();
        if std::env::var_os("SCREENSENSE_DATA").is_none() && portable_root().is_none() {
            assert!(data_dir().starts_with(&home), "{:?}", data_dir());
            assert!(config_path().starts_with(&home), "{:?}", config_path());
        }
    }

    #[test]
    fn the_derived_paths_sit_inside_the_data_directory() {
        let data = PathBuf::from("/tmp/fixture-data");
        for path in [
            db_path(&data),
            images_dir(&data),
            log_path(&data),
            lock_path(&data),
        ] {
            assert!(path.starts_with(&data), "{path:?}");
        }
    }
}
