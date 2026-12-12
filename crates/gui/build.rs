//! Build script for `screensense-gui`.
//!
//! Two jobs:
//!
//! 1. Compile the Slint window.
//! 2. Generate the bridge between the one string table
//!    (`screensense_core::strings`) and the Slint file.
//!
//! The window must not contain English text or `english ? "a" : "b"` expressions:
//! every label comes from the table, so a translator edits one file and a
//! reviewer reads one file. Slint cannot name a Rust enum, so this script reads
//! the table's key list — the single source of truth — and writes:
//!
//! * `ui/strings.slint` under `OUT_DIR`: a `global Str` with one
//!   `out property <int>` per key, holding its position in the table, and
//! * `string_keys.rs` under `OUT_DIR`: the same names as a Rust array plus the
//!   count, so a unit test can prove the generated bridge still matches the table
//!   (a key added to the table without regenerating, or a rename, fails there).
//!
//! Reading the key names out of the Rust source is deliberate: the table is
//! written as `Name => ("en", "zh"),` lines, which is a stable shape that the
//! table's own tests also enforce.

use std::collections::BTreeSet;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};

/// A build script has no caller to return an error to: it either produces the
/// generated files or the compile fails. `fail` makes that explicit instead of
/// panicking on `unwrap`/`expect`, which CLAUDE.md forbids outside tests.
fn fail(message: &str) -> ! {
    eprintln!("{message}");
    std::process::exit(1);
}

fn main() {
    let Some(out_dir) = env::var_os("OUT_DIR").map(PathBuf::from) else {
        fail("OUT_DIR is not set; cargo always sets it for a build script");
    };
    let strings_rs = Path::new("../core/src/strings.rs");
    println!("cargo:rerun-if-changed={}", strings_rs.display());
    println!("cargo:rerun-if-changed=ui/app.slint");
    println!("cargo:rerun-if-changed=ui/icons");

    let keys = match parse_keys(strings_rs) {
        Ok(keys) => keys,
        Err(error) => {
            eprintln!(
                "cannot read the string table from {}: {error}",
                strings_rs.display()
            );
            std::process::exit(1);
        }
    };
    if keys.is_empty() {
        eprintln!(
            "the string table in {} produced no keys; the window would show nothing",
            strings_rs.display()
        );
        std::process::exit(1);
    }

    write_indices(&out_dir.join("strings.slint"), &keys);
    write_key_list(&out_dir.join("string_keys.rs"), &keys);

    if let Err(error) = slint_build::compile_with_config(
        "ui/app.slint",
        slint_build::CompilerConfiguration::new()
            .with_style("fluent-light".into())
            .with_include_paths(vec![out_dir.clone()]),
    ) {
        eprintln!("cannot compile ScreenSense UI: {error}");
        std::process::exit(1);
    }
}

/// `Name => ("English", "中文"),` → `Name`, in file order.
fn parse_keys(path: &Path) -> Result<Vec<String>, String> {
    let text = fs::read_to_string(path).map_err(|e| e.to_string())?;
    // Only the `table! { … }` body, so a key name mentioned in a comment or in
    // an enum declaration cannot be picked up by accident.
    let start = text.find("table! {").ok_or("no `table! {` block")?;
    let body = &text[start..];
    let end = body.find("\n}").ok_or("the `table!` block is not closed")?;
    let body = &body[..end];

    let mut keys = Vec::new();
    let mut seen = BTreeSet::new();
    for line in body.lines() {
        let line = line.trim();
        let Some((name, rest)) = line.split_once("=>") else {
            continue;
        };
        let name = name.trim();
        if name.is_empty()
            || !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
            || !rest.trim_start().starts_with('(')
        {
            continue;
        }
        if !seen.insert(name.to_string()) {
            return Err(format!("duplicate key `{name}`"));
        }
        keys.push(name.to_string());
    }
    Ok(keys)
}

/// `AppName` → `app-name`: a Slint property name.
///
/// A word boundary is either an underscore or the change from a lower-case
/// letter to an upper-case one, so `WizardAppsChoiceFull` becomes
/// `wizard-apps-choice-full` and `RulePreviewDropped` becomes
/// `rule-preview-dropped`.
fn slint_name(key: &str) -> String {
    let mut out = String::with_capacity(key.len() + 4);
    let mut previous_lower = false;
    for ch in key.chars() {
        if ch == '_' {
            out.push('-');
            previous_lower = false;
        } else if ch.is_ascii_uppercase() {
            if previous_lower {
                out.push('-');
            }
            out.push(ch.to_ascii_lowercase());
            previous_lower = false;
        } else {
            out.push(ch);
            previous_lower = ch.is_ascii_lowercase() || ch.is_ascii_digit();
        }
    }
    out
}

fn write_indices(path: &Path, keys: &[String]) {
    let mut out = String::new();
    out.push_str("// Generated by build.rs from crates/core/src/strings.rs.\n");
    out.push_str("// Do not edit: add the string to the table instead.\n\n");
    out.push_str("// The position of every interface string in `AppWindow.texts`.\n");
    // Explicitly exported: an implicit export of a global is deprecated in Slint 1.18.
    out.push_str("export global Str {\n");
    for (index, key) in keys.iter().enumerate() {
        out.push_str(&format!(
            "    out property <int> {}: {index};\n",
            slint_name(key)
        ));
    }
    out.push_str("}\n");
    if let Err(error) = fs::write(path, out) {
        fail(&format!("cannot write {}: {error}", path.display()));
    }
}

fn write_key_list(path: &Path, keys: &[String]) {
    let mut out = String::new();
    out.push_str("// Generated by build.rs from crates/core/src/strings.rs.\n\n");
    out.push_str(&format!(
        "pub const GENERATED_COUNT: usize = {};\n",
        keys.len()
    ));
    out.push_str("pub const GENERATED_KEYS: [&str; ");
    out.push_str(&keys.len().to_string());
    out.push_str("] = [\n");
    for key in keys {
        out.push_str(&format!("    \"{key}\",\n"));
    }
    out.push_str("];\n");
    if let Err(error) = fs::write(path, out) {
        fail(&format!("cannot write {}: {error}", path.display()));
    }
}
