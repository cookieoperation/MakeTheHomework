/* main.rs
 *
 * Copyright 2026 Flynn sandridge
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

mod config;
mod db;
mod ui;

use std::cell::RefCell;
use std::path::PathBuf;
use std::process::Command;
use std::rc::Rc;

use adw::prelude::*;
use chrono::{Duration, Local};
use gtk::{gio, glib};

use db::Database;

thread_local! {
    /// Keeps the UI alive for as long as the process runs.
    ///
    /// Widget signals only hold `Weak<ui::App>` references so they do not form
    /// reference cycles. Without this strong reference the `Rc` returned by
    /// `ui::App::new` would be dropped as soon as `build_ui` returns, and every
    /// button would silently do nothing.
    static ACTIVE_UI: RefCell<Option<Rc<ui::App>>> = const { RefCell::new(None) };
}

fn main() -> glib::ExitCode {
    let app = adw::Application::builder()
        .application_id("com.flynn.MakeTheHomeWork")
        .build();

    app.connect_startup(|app| {
        install_actions(app);
    });
    app.connect_activate(build_ui);
    app.run()
}

fn build_ui(app: &adw::Application) {
    if let Some(window) = app.active_window() {
        window.present();
        return;
    }

    let database = match Database::open() {
        Ok(database) => database,
        Err(error) => {
            eprintln!("Could not open the homework database: {error}");
            show_error(app, &error.to_string());
            return;
        }
    };

    let ui = ui::App::new(app.clone(), database);
    ACTIVE_UI.with(|slot| *slot.borrow_mut() = Some(ui.clone()));
    start_reminders(app, &ui);
    maybe_prompt_install_extension(app);
    ui.window.present();
}

fn install_actions(app: &adw::Application) {
    let quit = gio::ActionEntry::builder("quit")
        .activate(|app: &adw::Application, _, _| app.quit())
        .build();
    let about = gio::ActionEntry::builder("about")
        .activate(|app: &adw::Application, _, _| show_about(app))
        .build();
    let show = gio::ActionEntry::builder("show")
        .activate(|app: &adw::Application, _, _| {
            app.activate();
            if let Some(window) = app.active_window() {
                window.present();
            }
        })
        .build();
    let install_ext = gio::ActionEntry::builder("install-extension")
        .activate(|app: &adw::Application, _, _| {
            match install_and_enable_extension() {
                Ok(msg) => {
                    let dialog = adw::AlertDialog::new(
                        Some("Extension installed"),
                        Some(&msg),
                    );
                    dialog.add_response("ok", "OK");
                    dialog.set_default_response(Some("ok"));
                    dialog.present(app.active_window().as_ref());
                }
                Err(err) => {
                    eprintln!("Could not install/enable extension: {err}");
                    let dialog = adw::AlertDialog::new(
                        Some("Extension not installed"),
                        Some(&format!(
                            "Could not install or enable the extension automatically:\n{err}\n\nYou can install it manually from:\n{}",
                            extension_source_dir().display()
                        )),
                    );
                    dialog.add_response("ok", "OK");
                    dialog.set_default_response(Some("ok"));
                    dialog.present(app.active_window().as_ref());
                }
            }
        })
        .build();
    let remove_ext = gio::ActionEntry::builder("remove-extension")
        .activate(|app: &adw::Application, _, _| {
            match remove_extension() {
                Ok(msg) => {
                    let dialog = adw::AlertDialog::new(Some("Extension removed"), Some(&msg));
                    dialog.add_response("ok", "OK");
                    dialog.set_default_response(Some("ok"));
                    dialog.present(app.active_window().as_ref());
                }
                Err(err) => {
                    eprintln!("Could not remove extension: {err}");
                    let dialog = adw::AlertDialog::new(
                        Some("Extension not removed"),
                        Some(&format!("Could not remove the extension:\n{err}")),
                    );
                    dialog.add_response("ok", "OK");
                    dialog.set_default_response(Some("ok"));
                    dialog.present(app.active_window().as_ref());
                }
            }
        })
        .build();
    app.add_action_entries([quit, about, show, install_ext, remove_ext]);

    let new_action = gio::SimpleAction::new("new", None);
    let app_clone = app.clone();
    new_action.connect_activate(move |_, _| {
        app_clone.activate();
        glib::idle_add_local_once(|| {
            ACTIVE_UI.with(|slot| {
                if let Some(ui) = slot.borrow().clone() {
                    if let Some(window) = ui.app.active_window() {
                        window.present();
                    }
                    ui.open_editor(None);
                }
            });
        });
    });
    app.add_action(&new_action);

    let add_class = gio::SimpleAction::new("add-class", None);
    let app_clone = app.clone();
    add_class.connect_activate(move |_, _| {
        app_clone.activate();
        glib::idle_add_local_once(|| {
            ACTIVE_UI.with(|slot| {
                if let Some(ui) = slot.borrow().clone() {
                    ui.open_class_dialog();
                }
            });
        });
    });
    app.add_action(&add_class);

    let mark_done = gio::SimpleAction::new("mark-done", Some(glib::VariantTy::STRING));
    let app_clone = app.clone();
    mark_done.connect_activate(move |_, parameter| {
        let Some(id) = parameter.and_then(|value| value.str().map(str::to_owned)) else {
            return;
        };

        // Prefer the live UI's database if the app window is open.
        let handled_by_ui = ACTIVE_UI.with(|slot| {
            if let Some(ui) = slot.borrow().clone() {
                if let Err(error) = ui.db.set_completed(&id, true) {
                    eprintln!("Could not complete assignment: {error}");
                    return true;
                }
                app_clone.withdraw_notification(&format!("assignment-{id}"));
                ui.refresh();
                true
            } else {
                false
            }
        });

        if !handled_by_ui {
            // App is not open: update the database directly so the extension works headlessly.
            match Database::open() {
                Ok(db) => {
                    if let Err(error) = db.set_completed(&id, true) {
                        eprintln!("Could not complete assignment: {error}");
                    } else {
                        if let Err(error) = db.export_panel() {
                            eprintln!("Could not update panel summary: {error}");
                        }
                        app_clone.withdraw_notification(&format!("assignment-{id}"));
                    }
                }
                Err(error) => eprintln!("Could not open the homework database: {error}"),
            }

            // If we were started only to handle this action, exit cleanly.
            if app_clone.active_window().is_none() {
                glib::idle_add_local_once({
                    let app = app_clone.clone();
                    move || app.quit()
                });
            }
        }
    });
    app.add_action(&mark_done);

    app.set_accels_for_action("app.quit", &["<primary>q"]);
    app.set_accels_for_action("app.new", &["<primary>n"]);
}

fn show_about(app: &adw::Application) {
    let about = adw::AboutDialog::builder()
        .application_name("Make The Homework")
        .application_icon("com.flynn.MakeTheHomeWork")
        .developer_name("Cookie Operation")
        .version(config::VERSION)
        .developers(vec!["Cookie Operation"])
        .copyright("© 2026 Flynn Sandridge")
        .build();
        about.add_credit_section(
        Some("Icon Foundation by"),
        &["https://github.com/Diego-Ivan/Paper-Clip/blob/main/data/icons/hicolor/scalable/apps/io.github.diegoivan.pdf_metadata_editor.svg"],
    );

    about.present(app.active_window().as_ref());
}

fn maybe_prompt_install_extension(app: &adw::Application) {
    let settings = match gio::Settings::new("com.flynn.MakeTheHomeWork") {
        settings => settings,
    };
    if settings.boolean("asked-extension-prompt") {
        return;
    }

    let dialog = adw::AlertDialog::new(
        Some("Install GNOME Shell extension?"),
        Some(
            "Install the Make The Homework extension for GNOME? You can choose to install it later.",
        ),
    );
    dialog.add_response("no", "No");
    dialog.add_response("yes", "Install & Enable");
    dialog.set_default_response(Some("no"));
    dialog.set_close_response("no");
    dialog.choose(
        app.active_window().as_ref(),
        Option::<&gio::Cancellable>::None,
        {
            let app = app.clone();
            move |response| {
                let response_s = response.to_string();
                let settings = gio::Settings::new("com.flynn.MakeTheHomeWork");
                let _ = settings.set_boolean("asked-extension-prompt", true);

                if response_s == "yes" {
                    match install_and_enable_extension() {
                        Err(err) => {
                            eprintln!("Could not install/enable extension: {err}");
                            let err_dialog = adw::AlertDialog::new(
                                Some("Extension not installed"),
                                Some(&format!(
                                    "Could not install or enable the extension automatically:\n{err}\n\nYou can install it manually from:\n{}",
                                    extension_source_dir().display()
                                )),
                            );
                            err_dialog.add_response("ok", "OK");
                            err_dialog.set_default_response(Some("ok"));
                            err_dialog.present(app.active_window().as_ref());
                        }
                        Ok(msg) => {
                            let ok_dialog = adw::AlertDialog::new(Some("Extension installed"), Some(&msg));
                            ok_dialog.add_response("ok", "OK");
                            ok_dialog.set_default_response(Some("ok"));
                            ok_dialog.present(app.active_window().as_ref());
                        }
                    }
                }
            }
        },
    );
}

fn extension_source_dir() -> PathBuf {
    let p = PathBuf::from(config::EXTENSIONDIR);
    if p.exists() {
        return p;
    }
    // Dev fallback: repo extension/ dir relative to typical run location
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("extension")
}

fn extension_uuid() -> &'static str {
    "makethehomework@flynn"
}

fn extension_dest_dir() -> Result<PathBuf, String> {
    let home = std::env::var("HOME").map_err(|_| "HOME is not set".to_string())?;
    Ok(PathBuf::from(home)
        .join(".local/share/gnome-shell/extensions")
        .join(extension_uuid()))
}

fn install_and_enable_extension() -> Result<String, String> {
    let src = extension_source_dir();
    let dest = extension_dest_dir()?;
    std::fs::create_dir_all(&dest).map_err(|e| format!("create dir {}: {e}", dest.display()))?;

    for name in ["metadata.json", "extension.js", "stylesheet.css"] {
        let from = src.join(name);
        let to = dest.join(name);
        std::fs::copy(&from, &to)
            .map_err(|e| format!("copy {name} from {}: {e}", from.display()))?;
    }

    // Best-effort enable (may not take effect until GNOME Shell reload on Wayland).
    let status = Command::new("gnome-extensions")
        .args(["enable", extension_uuid()])
        .status()
        .map_err(|e| format!("run gnome-extensions: {e}"))?;

    if status.success() {
        Ok(format!(
            "Installed to:\n{}\n\nThe extension was enabled. If you don't see it yet, log out and back in (or restart GNOME Shell) and check GNOME Extensions.",
            dest.display()
        ))
    } else {
        Ok(format!(
            "Installed to:\n{}\n\nFiles were copied, but enabling it automatically failed (status: {status}).\nEnable it manually with:\n  gnome-extensions enable {}\nThen log out/in if needed.",
            dest.display(),
            extension_uuid()
        ))
    }
}

fn remove_extension() -> Result<String, String> {
    let dest = extension_dest_dir()?;
    let uuid = extension_uuid();

    // Best-effort disable first.
    let _ = Command::new("gnome-extensions").args(["disable", uuid]).status();

    if dest.exists() {
        std::fs::remove_dir_all(&dest)
            .map_err(|e| format!("remove {}: {e}", dest.display()))?;
        Ok(format!(
            "Removed extension files from:\n{}\n\nIf it is still visible, log out and back in (or restart GNOME Shell) to fully unload it.",
            dest.display()
        ))
    } else {
        Ok(format!(
            "No installed extension files found at:\n{}\n\nIf it is still enabled, disable it in GNOME Extensions or run:\n  gnome-extensions disable {}",
            dest.display(),
            uuid
        ))
    }
}

fn show_error(app: &adw::Application, message: &str) {
    let status = adw::StatusPage::new();
    status.set_icon_name(Some("dialog-error-symbolic"));
    status.set_title("Could not open the homework database");
    status.set_description(Some(message));

    let window = adw::ApplicationWindow::builder()
        .application(app)
        .title("Make The Homework")
        .default_width(520)
        .default_height(320)
        .content(&status)
        .build();
    window.present();
}

fn start_reminders(app: &adw::Application, ui: &Rc<ui::App>) {
    check_reminders(app, ui);

    let app = app.clone();
    let weak = Rc::downgrade(ui);
    glib::timeout_add_seconds_local(30 * 60, move || {
        let Some(ui) = weak.upgrade() else {
            return glib::ControlFlow::Break;
        };
        check_reminders(&app, &ui);
        glib::ControlFlow::Continue
    });
}

/// Send one GNOME notification for every unfinished assignment that has
/// entered the reminder window (due tomorrow, today, or already overdue).
pub(crate) fn check_reminders(app: &adw::Application, ui: &Rc<ui::App>) {
    let today = Local::now().date_naive();
    let through = today + Duration::days(1);

    let reminders = match ui.db.pending_reminders(through) {
        Ok(reminders) => reminders,
        Err(error) => {
            eprintln!("Could not load reminders: {error}");
            return;
        }
    };

    for assignment in reminders {
        let title = if assignment.due_date < today {
            format!("Overdue: {}", assignment.title)
        } else if assignment.due_date == today {
            format!("Due today: {}", assignment.title)
        } else {
            format!("Due tomorrow: {}", assignment.title)
        };
        let body = format!(
            "{} · {}",
            assignment.class_name,
            db::meta_line(&assignment)
        );

        let notification = gio::Notification::new(&title);
        notification.set_body(Some(&body));
        notification.set_icon(&gio::ThemedIcon::new("com.flynn.MakeTheHomeWork"));
        notification.set_priority(gio::NotificationPriority::High);
        notification.set_default_action("app.show");
        notification.add_button_with_target_value(
            "Mark Done",
            "app.mark-done",
            Some(&assignment.id.to_variant()),
        );

        app.send_notification(
            Some(&format!("assignment-{}", assignment.id)),
            &notification,
        );
        let _ = ui.db.mark_notified(&assignment.id);
    }
}
