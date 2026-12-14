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
mod extension;
mod ui;

use std::cell::RefCell;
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
    install_actions(app, &ui);
    start_reminders(app, &ui);
    ui.window.present();

    // Install the panel extension once the window is on screen, so the user
    // never has to run the install script or toggle it manually.
    let weak = Rc::downgrade(&ui);
    glib::idle_add_local_once(move || {
        let Some(ui) = weak.upgrade() else { return };
        install_panel_extension(&ui);
    });
}

fn install_panel_extension(ui: &Rc<ui::App>) {
    match extension::ensure_installed() {
        Ok(extension::Outcome::RestartRequired) => {
            ui.show_toast(
                "Panel extension installed. Log out and back in to show it in the top panel.",
            );
        }
        Ok(_) => {}
        Err(error) => eprintln!("Could not install the panel extension: {error}"),
    }
}

fn install_actions(app: &adw::Application, ui: &Rc<ui::App>) {
    let quit = gio::ActionEntry::builder("quit")
        .activate(|app: &adw::Application, _, _| app.quit())
        .build();
    let about = gio::ActionEntry::builder("about")
        .activate(|app: &adw::Application, _, _| show_about(app))
        .build();
    let show = gio::ActionEntry::builder("show")
        .activate(|app: &adw::Application, _, _| {
            if let Some(window) = app.active_window() {
                window.present();
            }
        })
        .build();
    app.add_action_entries([quit, about, show]);

    let new_action = gio::SimpleAction::new("new", None);
    let weak = Rc::downgrade(ui);
    new_action.connect_activate(move |_, _| {
        let Some(ui) = weak.upgrade() else { return };
        if let Some(window) = ui.app.active_window() {
            window.present();
        }
        ui.open_editor(None);
    });
    app.add_action(&new_action);

    let add_class = gio::SimpleAction::new("add-class", None);
    let weak = Rc::downgrade(ui);
    add_class.connect_activate(move |_, _| {
        if let Some(ui) = weak.upgrade() {
            ui.open_class_dialog();
        }
    });
    app.add_action(&add_class);

    let mark_done = gio::SimpleAction::new("mark-done", Some(glib::VariantTy::STRING));
    let weak = Rc::downgrade(ui);
    mark_done.connect_activate(move |_, parameter| {
        let Some(id) = parameter.and_then(|value| value.str()) else {
            return;
        };
        let Some(ui) = weak.upgrade() else { return };
        if let Err(error) = ui.db.set_completed(id, true) {
            eprintln!("Could not complete assignment: {error}");
            return;
        }
        ui.refresh();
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

    about.present(app.active_window().as_ref());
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
