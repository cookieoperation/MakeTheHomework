/* extension.rs
 *
 * Copyright 2026 Flynn Sandridge
 *
 * This program is free software: you can redistribute it and/or modify
 * it under the terms of the GNU General Public License as published by
 * the Free Software Foundation, either version 3 of the License, or
 * (at your option) any later version.
 *
 * This program is distributed in the hope that it will be useful,
 * but WITHOUT ANY WARRANTY; without even the implied warranty of
 * MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
 * GNU General Public License for more details.
 *
 * You should have received a copy of the GNU General Public License
 * along with this program.  If not, see <https://www.gnu.org/licenses/>.
 *
 * SPDX-License-Identifier: GPL-3.0-or-later
 */

//! Installs and enables the bundled GNOME Shell panel extension.
//!
//! The extension sources live in `extension/` and are compiled into the binary,
//! so a user never has to copy files or run `install.sh` by hand: the first
//! time the app starts it writes the files into the per-user extensions
//! directory and asks GNOME Shell to switch the extension on.
//!
//! GNOME Shell only scans the extensions directory when the session starts, so
//! an extension installed while the shell is already running cannot be loaded
//! immediately. In that case the extension is queued in the session's
//! `enabled-extensions` setting and the user is asked to log out once.

use std::path::PathBuf;
use std::process::{Command, Output};

use gtk::gio;
use gtk::glib;
use gtk::prelude::*;

/// UUID used by both `metadata.json` and GNOME Shell.
pub const UUID: &str = "makethehomework@flynn";

/// Files that make up the extension, embedded at compile time.
const FILES: [(&str, &str); 3] = [
    ("metadata.json", include_str!("../extension/metadata.json")),
    ("extension.js", include_str!("../extension/extension.js")),
    ("stylesheet.css", include_str!("../extension/stylesheet.css")),
];

const SHELL_SCHEMA: &str = "org.gnome.shell";
const ENABLED_KEY: &str = "enabled-extensions";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// Not running inside a GNOME Shell session; nothing to do.
    NotApplicable,
    /// The extension is installed and enabled in the running shell.
    Ready,
    /// Installed/queued just now; a logout is needed before it can appear.
    RestartRequired,
    /// Installed/queued on an earlier launch; still waiting for a logout.
    PendingRestart,
}

/// Make sure the panel extension is on disk and enabled.
///
/// This is cheap and idempotent: files are only rewritten when their contents
/// differ from the embedded copies, and the shell is only asked to enable the
/// extension when it is not enabled already.
pub fn ensure_installed() -> Result<Outcome, String> {
    if !shell_available() {
        return Ok(Outcome::NotApplicable);
    }

    let directory = extension_directory();
    let changed = install_files(&directory)?;

    if is_enabled() {
        return Ok(if changed {
            Outcome::RestartRequired
        } else {
            Outcome::Ready
        });
    }

    match enable() {
        Ok(()) => Ok(Outcome::Ready),
        Err(error) => {
            // The running shell does not know the extension yet (it only scans
            // for new extensions at login). Register it in the setting that is
            // read at the next login so it comes up enabled by itself.
            let queued = queue_for_next_login()?;
            eprintln!("GNOME Shell cannot enable the panel extension yet: {error}");
            Ok(if changed || queued {
                Outcome::RestartRequired
            } else {
                Outcome::PendingRestart
            })
        }
    }
}

fn extension_directory() -> PathBuf {
    glib::user_data_dir()
        .join("gnome-shell")
        .join("extensions")
        .join(UUID)
}

/// Write the embedded extension files, creating the directory if needed.
/// Returns `true` when at least one file was created or updated.
fn install_files(directory: &std::path::Path) -> Result<bool, String> {
    std::fs::create_dir_all(directory).map_err(|error| {
        format!(
            "could not create extension directory {}: {error}",
            directory.display()
        )
    })?;

    let mut changed = false;
    for (name, contents) in FILES {
        let path = directory.join(name);
        let up_to_date = std::fs::read_to_string(&path)
            .map(|existing| existing == contents)
            .unwrap_or(false);
        if !up_to_date {
            std::fs::write(&path, contents)
                .map_err(|error| format!("could not write {}: {error}", path.display()))?;
            changed = true;
        }
    }
    Ok(changed)
}

/// Whether GNOME Shell is running in this session and exposes its extension
/// interface. Any failure (no CLI, no session bus, other desktop) means the
/// extension is not applicable.
fn shell_available() -> bool {
    Command::new("gnome-extensions")
        .arg("list")
        .output()
        .map(|output| output.status.success())
        .unwrap_or(false)
}

fn is_enabled() -> bool {
    extensions("--enabled").is_some_and(|list| list.iter().any(|uuid| uuid == UUID))
}

/// Ask the running shell to enable the extension.
fn enable() -> Result<(), String> {
    let output = run_gnome_extensions(&["enable", UUID])?;
    if output.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&output.stderr).trim().to_string())
    }
}

/// Append the extension to `org.gnome.shell enabled-extensions` so the next
/// login enables it without any user interaction.
///
/// Returns `true` when the setting had to be changed.
fn queue_for_next_login() -> Result<bool, String> {
    let source = gio::SettingsSchemaSource::default();
    let schema_exists = source
        .as_ref()
        .and_then(|source| source.lookup(SHELL_SCHEMA, true))
        .is_some();
    if !schema_exists {
        return Err(format!("settings schema {SHELL_SCHEMA} is not installed"));
    }

    let settings = gio::Settings::new(SHELL_SCHEMA);
    let mut enabled: Vec<String> = settings
        .strv(ENABLED_KEY)
        .iter()
        .map(|uuid| uuid.to_string())
        .collect();

    if enabled.iter().any(|uuid| uuid == UUID) {
        return Ok(false);
    }

    enabled.push(UUID.to_string());
    settings
        .set_strv(ENABLED_KEY, enabled)
        .map_err(|error| format!("could not update {ENABLED_KEY}: {error}"))?;
    Ok(true)
}

fn run_gnome_extensions(arguments: &[&str]) -> Result<Output, String> {
    Command::new("gnome-extensions")
        .args(arguments)
        .output()
        .map_err(|error| format!("could not run gnome-extensions: {error}"))
}

/// UUIDs reported by `gnome-extensions list [--enabled]`.
fn extensions(flag: &str) -> Option<Vec<String>> {
    let output = run_gnome_extensions(&["list", flag]).ok()?;
    if !output.status.success() {
        return None;
    }
    Some(
        String::from_utf8_lossy(&output.stdout)
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .map(str::to_string)
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_files_are_valid() {
        for (name, contents) in FILES {
            assert!(!contents.trim().is_empty(), "{name} is empty");
        }

        let (_, metadata) = FILES[0];
        assert!(metadata.contains(&format!("\"uuid\": \"{UUID}\"")));
        assert!(metadata.contains("\"shell-version\""));
    }

    #[test]
    fn extension_directory_uses_user_data() {
        let directory = extension_directory();
        assert!(directory.ends_with(format!("gnome-shell/extensions/{UUID}")));
    }

    #[test]
    fn installs_and_refreshes_embedded_files() {
        let directory = std::env::temp_dir().join(format!("mthw-extension-{}", uuid::Uuid::new_v4()));

        // First run creates every file.
        assert!(install_files(&directory).unwrap());
        for (name, contents) in FILES {
            let installed = std::fs::read_to_string(directory.join(name)).unwrap();
            assert_eq!(installed, contents);
        }

        // Second run is a no-op.
        assert!(!install_files(&directory).unwrap());

        // A stale file is replaced.
        std::fs::write(directory.join("extension.js"), "// stale").unwrap();
        assert!(install_files(&directory).unwrap());

        std::fs::remove_dir_all(&directory).ok();
    }
}
