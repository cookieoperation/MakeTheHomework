/* ui.rs
 *
 * Copyright 2026 Flynn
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

//! The application window: a class sidebar, an assignment list, and the
//! dialogs used to create and edit homework.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use adw::prelude::*;
use chrono::{Datelike, Duration, Local, NaiveDate};
use gtk::{gio, glib, pango};

use crate::db::{self, Assignment, AssignmentDraft, Class, Database};

struct UiState {
    selected_class: Option<String>,
    show_completed: bool,
}

pub struct App {
    pub app: adw::Application,
    pub db: Database,
    pub window: adw::ApplicationWindow,
    class_list: gtk::ListBox,
    assignment_list: gtk::ListBox,
    stack: gtk::Stack,
    status: adw::StatusPage,
    title: adw::WindowTitle,
    toast_overlay: adw::ToastOverlay,
    completed_toggle: gtk::ToggleButton,
    split: adw::NavigationSplitView,
    state: RefCell<UiState>,
    updating_sidebar: Cell<bool>,
}

impl App {
    pub fn new(app: adw::Application, db: Database) -> Rc<Self> {
        let title = adw::WindowTitle::new("All Homework", "Nothing here");

        let add_button = gtk::Button::from_icon_name("list-add-symbolic");
        add_button.set_tooltip_text(Some("Add homework or project"));
        add_button.add_css_class("suggested-action");
        add_button.set_action_name(Some("app.new"));

        let completed_toggle = gtk::ToggleButton::new();
        completed_toggle.set_icon_name("emblem-ok-symbolic");
        completed_toggle.set_tooltip_text(Some("Show completed"));
        completed_toggle.add_css_class("flat");

        let menu_button = gtk::MenuButton::new();
        menu_button.set_icon_name("open-menu-symbolic");
        menu_button.set_tooltip_text(Some("Main menu"));
        menu_button.set_menu_model(Some(&build_app_menu()));

        let content_header = adw::HeaderBar::new();
        content_header.set_title_widget(Some(&title));
        content_header.pack_end(&menu_button);
        content_header.pack_end(&completed_toggle);
        content_header.pack_end(&add_button);

        let assignment_list = gtk::ListBox::builder()
            .selection_mode(gtk::SelectionMode::None)
            .valign(gtk::Align::Start)
            .build();
        assignment_list.add_css_class("boxed-list");

        let clamp = adw::Clamp::new();
        clamp.set_maximum_size(760);
        clamp.set_margin_top(18);
        clamp.set_margin_bottom(24);
        clamp.set_margin_start(18);
        clamp.set_margin_end(18);
        clamp.set_child(Some(&assignment_list));

        let scrolled = gtk::ScrolledWindow::new();
        scrolled.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
        scrolled.set_vexpand(true);
        scrolled.set_child(Some(&clamp));

        let status = adw::StatusPage::new();
        status.set_icon_name(Some("x-office-calendar-symbolic"));
        status.set_title("No homework yet");
        status.set_description(Some(
            "Add an assignment to start tracking what is due.",
        ));
        let empty_add = gtk::Button::with_label("Add Homework");
        empty_add.add_css_class("suggested-action");
        empty_add.add_css_class("pill");
        empty_add.set_action_name(Some("app.new"));
        status.set_child(Some(&empty_add));

        let stack = gtk::Stack::new();
        stack.set_vexpand(true);
        stack.add_named(&scrolled, Some("list"));
        stack.add_named(&status, Some("empty"));

        let toast_overlay = adw::ToastOverlay::new();
        toast_overlay.set_child(Some(&stack));

        let content_toolbar = adw::ToolbarView::new();
        content_toolbar.add_top_bar(&content_header);
        content_toolbar.set_content(Some(&toast_overlay));
        let content_page = adw::NavigationPage::new(&content_toolbar, "Homework");

        let class_list = gtk::ListBox::builder()
            .selection_mode(gtk::SelectionMode::Single)
            .build();
        class_list.add_css_class("navigation-sidebar");

        let sidebar_scrolled = gtk::ScrolledWindow::new();
        sidebar_scrolled.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
        sidebar_scrolled.set_child(Some(&class_list));

        let add_class_button = gtk::Button::from_icon_name("list-add-symbolic");
        add_class_button.set_tooltip_text(Some("Add class"));
        add_class_button.add_css_class("flat");
        add_class_button.set_action_name(Some("app.add-class"));

        let sidebar_header = adw::HeaderBar::new();
        sidebar_header.set_title_widget(Some(&adw::WindowTitle::new("Classes", "")));
        sidebar_header.pack_end(&add_class_button);

        let sidebar_toolbar = adw::ToolbarView::new();
        sidebar_toolbar.add_top_bar(&sidebar_header);
        sidebar_toolbar.set_content(Some(&sidebar_scrolled));
        let sidebar_page = adw::NavigationPage::new(&sidebar_toolbar, "Classes");

        let split = adw::NavigationSplitView::new();
        split.set_min_sidebar_width(230.0);
        split.set_max_sidebar_width(320.0);
        split.set_sidebar_width_fraction(0.24);
        split.set_sidebar(Some(&sidebar_page));
        split.set_content(Some(&content_page));

        let window = adw::ApplicationWindow::builder()
            .application(&app)
            .title("Make The Homework")
            .default_width(1000)
            .default_height(700)
            .content(&split)
            .build();

        let ui = Rc::new(Self {
            app,
            db,
            window,
            class_list,
            assignment_list,
            stack,
            status,
            title,
            toast_overlay,
            completed_toggle,
            split,
            state: RefCell::new(UiState {
                selected_class: None,
                show_completed: false,
            }),
            updating_sidebar: Cell::new(false),
        });

        ui.connect_signals();
        ui.refresh();
        ui
    }

    fn connect_signals(self: &Rc<Self>) {
        let weak = Rc::downgrade(self);
        self.completed_toggle.connect_toggled(move |button| {
            let Some(app) = weak.upgrade() else { return };
            app.state.borrow_mut().show_completed = button.is_active();
            app.refresh_list();
        });

        let weak = Rc::downgrade(self);
        self.class_list.connect_row_selected(move |_, row| {
            let Some(app) = weak.upgrade() else { return };
            if app.updating_sidebar.get() {
                return;
            }
            let Some(row) = row else { return };
            let id = row.widget_name().to_string();
            app.state.borrow_mut().selected_class = if id.is_empty() { None } else { Some(id) };
            app.refresh_list();
            app.split.set_show_content(true);
        });
    }

    pub fn refresh(self: &Rc<Self>) {
        if let Err(error) = self.db.export_panel() {
            eprintln!("Could not update panel summary: {error}");
        }
        self.refresh_sidebar();
        self.refresh_list();
    }

    fn refresh_sidebar(self: &Rc<Self>) {
        self.updating_sidebar.set(true);
        clear_list_box(&self.class_list);

        let selected_id = self.selected_class();
        let classes = self.db.classes_with_counts().unwrap_or_default();
        let total: i64 = classes.iter().map(|(_, count)| count).sum();

        self.class_list.append(&self.class_row(None, total));

        let mut target_index = 0;
        let mut found = selected_id.is_none();
        for (index, (class, count)) in classes.iter().enumerate() {
            if selected_id.as_deref() == Some(class.id.as_str()) {
                found = true;
                target_index = index as i32 + 1;
            }
            let row = self.class_row(Some(class), *count);
            self.class_list.append(&row);
        }

        if !found {
            self.state.borrow_mut().selected_class = None;
            target_index = 0;
        }

        if let Some(row) = self.class_list.row_at_index(target_index) {
            self.class_list.select_row(Some(&row));
        }
        self.updating_sidebar.set(false);
    }

    fn class_row(self: &Rc<Self>, class: Option<&Class>, count: i64) -> gtk::ListBoxRow {
        let action_row = adw::ActionRow::new();
        action_row.set_title(class.map(|class| class.name.as_str()).unwrap_or("All Homework"));
        action_row.set_subtitle(&if count == 0 {
            "Nothing due".to_string()
        } else {
            format!("{} due", count)
        });
        action_row.set_activatable(false);

        match class {
            Some(class) => {
                let dot = gtk::Label::new(None);
                dot.set_markup(&format!("<span foreground=\"{}\">●</span>", class.color));
                dot.set_valign(gtk::Align::Center);
                action_row.add_prefix(&dot);

                let delete = gtk::Button::from_icon_name("user-trash-symbolic");
                delete.add_css_class("flat");
                delete.set_valign(gtk::Align::Center);
                delete.set_tooltip_text(Some("Delete class"));
                let weak = Rc::downgrade(self);
                let class_id = class.id.clone();
                delete.connect_clicked(move |_| {
                    if let Some(app) = weak.upgrade() {
                        app.confirm_delete_class(class_id.clone());
                    }
                });
                action_row.add_suffix(&delete);
            }
            None => {
                let icon = gtk::Image::from_icon_name("view-grid-symbolic");
                action_row.add_prefix(&icon);
            }
        }

        let row = gtk::ListBoxRow::new();
        row.set_child(Some(&action_row));
        row.set_widget_name(class.map(|class| class.id.as_str()).unwrap_or(""));
        row
    }

    fn refresh_list(self: &Rc<Self>) {
        let selected = self.selected_class();
        let assignments = self
            .db
            .assignments(selected.as_deref(), self.show_completed())
            .unwrap_or_default();

        clear_list_box(&self.assignment_list);
        for assignment in &assignments {
            let row = self.assignment_row(assignment);
            self.assignment_list.append(&row);
        }

        let heading = match &selected {
            Some(id) => self
                .db
                .class(id)
                .ok()
                .flatten()
                .map(|class| class.name)
                .unwrap_or_else(|| "Homework".to_string()),
            None => "All Homework".to_string(),
        };
        self.title.set_title(&heading);

        let active: Vec<&Assignment> = assignments.iter().filter(|a| !a.completed).collect();
        let active_minutes: i64 = active.iter().map(|a| a.minutes).sum();
        let subtitle = if assignments.is_empty() {
            "Nothing here".to_string()
        } else if active.is_empty() {
            format!("{} completed", assignments.len())
        } else {
            format!(
                "{} active · {}",
                active.len(),
                db::format_minutes(active_minutes)
            )
        };
        self.title.set_subtitle(&subtitle);

        if assignments.is_empty() {
            self.stack.set_visible_child_name("empty");
            self.status.set_title(if selected.is_some() {
                "All clear"
            } else {
                "No homework yet"
            });
            self.status.set_description(Some(if selected.is_some() {
                "Nothing is due in this class. Add an assignment to get started."
            } else {
                "Add an assignment to start tracking what is due."
            }));
        } else {
            self.stack.set_visible_child_name("list");
        }
    }

    fn assignment_row(self: &Rc<Self>, assignment: &Assignment) -> gtk::ListBoxRow {
        let check = gtk::CheckButton::new();
        check.set_active(assignment.completed);
        check.set_valign(gtk::Align::Center);
        let weak = Rc::downgrade(self);
        let id = assignment.id.clone();
        check.connect_toggled(move |check| {
            let Some(app) = weak.upgrade() else { return };
            if let Err(error) = app.db.set_completed(&id, check.is_active()) {
                eprintln!("Could not update assignment: {error}");
                return;
            }
            let _ = app.db.export_panel();
            let app = app.clone();
            glib::idle_add_local_once(move || app.refresh());
        });

        let title = gtk::Label::new(None);
        let escaped = glib::markup_escape_text(&assignment.title);
        if assignment.completed {
            title.set_markup(&format!("<s>{}</s>", escaped));
        } else {
            title.set_markup(&escaped);
        }
        title.add_css_class("heading");
        title.set_xalign(0.0);
        title.set_ellipsize(pango::EllipsizeMode::End);

        let meta = gtk::Label::new(None);
        let meta_text = glib::markup_escape_text(&format!(
            "{} · {}",
            assignment.class_name,
            db::meta_line(assignment)
        ));
        meta.set_markup(&format!(
            "<span foreground=\"{}\">●</span> {}",
            assignment.class_color, meta_text
        ));
        meta.add_css_class("dim-label");
        meta.add_css_class("caption");
        meta.set_xalign(0.0);
        meta.set_ellipsize(pango::EllipsizeMode::End);

        let (due_text, due_class) = db::due_description(assignment.due_date, assignment.completed);
        let due = gtk::Label::new(Some(&due_text));
        due.add_css_class("caption");
        due.set_xalign(0.0);
        if !due_class.is_empty() {
            due.add_css_class(due_class);
        }

        let text = gtk::Box::new(gtk::Orientation::Vertical, 2);
        text.set_hexpand(true);
        text.append(&title);
        text.append(&meta);

        let description_text = assignment.notes.trim();
        if !description_text.is_empty() {
            let description = gtk::Label::new(Some(description_text));
            description.add_css_class("dim-label");
            description.add_css_class("caption");
            description.set_xalign(0.0);
            description.set_wrap(true);
            description.set_wrap_mode(pango::WrapMode::WordChar);
            description.set_lines(2);
            description.set_ellipsize(pango::EllipsizeMode::End);
            text.append(&description);
        }

        text.append(&due);

        let more = gtk::MenuButton::new();
        more.set_icon_name("view-more-symbolic");
        more.set_valign(gtk::Align::Center);
        more.add_css_class("flat");
        more.set_tooltip_text(Some("Assignment actions"));

        let popover = gtk::Popover::new();
        let popover_box = gtk::Box::new(gtk::Orientation::Vertical, 2);
        popover_box.set_margin_top(6);
        popover_box.set_margin_bottom(6);
        popover_box.set_margin_start(6);
        popover_box.set_margin_end(6);

        let edit = menu_button("Edit");
        let delete = menu_button("Delete");
        delete.add_css_class("destructive-action");

        let weak = Rc::downgrade(self);
        let existing = assignment.clone();
        let edit_popover = popover.clone();
        edit.connect_clicked(move |_| {
            edit_popover.popdown();
            if let Some(app) = weak.upgrade() {
                app.open_editor(Some(existing.clone()));
            }
        });

        let weak = Rc::downgrade(self);
        let delete_id = assignment.id.clone();
        let delete_title = assignment.title.clone();
        let delete_popover = popover.clone();
        delete.connect_clicked(move |_| {
            delete_popover.popdown();
            if let Some(app) = weak.upgrade() {
                app.confirm_delete_assignment(delete_id.clone(), delete_title.clone());
            }
        });

        popover_box.append(&edit);
        popover_box.append(&delete);
        popover.set_child(Some(&popover_box));
        more.set_popover(Some(&popover));

        let row_box = gtk::Box::new(gtk::Orientation::Horizontal, 12);
        row_box.set_margin_top(12);
        row_box.set_margin_bottom(12);
        row_box.set_margin_start(12);
        row_box.set_margin_end(8);
        row_box.append(&check);
        row_box.append(&text);
        row_box.append(&more);

        let row = gtk::ListBoxRow::new();
        row.set_activatable(false);
        row.set_child(Some(&row_box));
        row
    }

    pub fn toast(&self, message: &str) {
        self.toast_overlay.add_toast(adw::Toast::new(message));
    }

    fn selected_class(&self) -> Option<String> {
        self.state.borrow().selected_class.clone()
    }

    fn show_completed(&self) -> bool {
        self.state.borrow().show_completed
    }

    pub fn open_editor(self: &Rc<Self>, existing: Option<Assignment>) {
        let classes = match self.db.classes() {
            Ok(classes) => classes,
            Err(error) => {
                eprintln!("Could not load classes: {error}");
                return;
            }
        };
        if classes.is_empty() {
            self.toast("Add a class first");
            self.open_class_dialog();
            return;
        }

        let is_edit = existing.is_some();
        let today = Local::now().date_naive();

        let title_entry = adw::EntryRow::new();
        title_entry.set_title("Title");
        if let Some(assignment) = &existing {
            title_entry.set_text(&assignment.title);
        }

        let class_combo = adw::ComboRow::new();
        class_combo.set_title("Class");
        let class_names: Vec<&str> = classes.iter().map(|class| class.name.as_str()).collect();
        class_combo.set_model(Some(&gtk::StringList::new(&class_names)));
        let class_index = existing
            .as_ref()
            .and_then(|assignment| {
                classes
                    .iter()
                    .position(|class| class.id == assignment.class_id)
            })
            .unwrap_or(0) as u32;
        class_combo.set_selected(class_index);

        let ranking_combo = adw::ComboRow::new();
        ranking_combo.set_title("Ranking");
        ranking_combo.set_model(Some(&gtk::StringList::new(&[
            "Easy", "Medium", "Hard", "Project",
        ])));
        ranking_combo.set_selected(
            existing
                .as_ref()
                .map(|assignment| {
                    if assignment.kind == "project" {
                        3
                    } else {
                        db::difficulty_index(assignment.difficulty)
                    }
                })
                .unwrap_or(1),
        );

        let location_entry = adw::EntryRow::new();
        location_entry.set_title("Where it is found");
        location_entry
            .set_tooltip_text(Some("For example: science binder, Schoology, Google Classroom"));
        if let Some(assignment) = &existing {
            location_entry.set_text(&assignment.location);
        }

        let pages_row = spin_row(
            "Pages",
            0.0,
            2000.0,
            1.0,
            existing
                .as_ref()
                .map(|assignment| assignment.pages as f64)
                .unwrap_or(0.0),
        );

        let minutes_row = spin_row(
            "Estimated time (minutes)",
            0.0,
            1440.0,
            5.0,
            existing
                .as_ref()
                .map(|assignment| assignment.minutes as f64)
                .unwrap_or(30.0),
        );

        let due = Rc::new(Cell::new(
            existing
                .as_ref()
                .map(|assignment| assignment.due_date)
                .unwrap_or(today + Duration::days(1)),
        ));
        let date_button = gtk::MenuButton::new();
        date_button.set_label(&db::format_due_date(due.get()));
        date_button.add_css_class("flat");
        date_button.set_valign(gtk::Align::Center);
        date_button.set_tooltip_text(Some("Choose a due date"));

        let date_popover = gtk::Popover::new();
        let calendar = gtk::Calendar::new();
        if let Ok(datetime) = glib::DateTime::from_local(
            due.get().year(),
            due.get().month() as i32,
            due.get().day() as i32,
            0,
            0,
            0.0,
        ) {
            // GTK 4.20 added a `date` property, but earlier versions do not
            // have it. `select_day()` is available in every GTK 4 release and
            // switches to the date's month and year as well.
            calendar.select_day(&datetime);
        }
        date_popover.set_child(Some(&calendar));
        date_button.set_popover(Some(&date_popover));

        {
            let due = due.clone();
            let date_button = date_button.clone();
            let date_popover = date_popover.clone();
            calendar.connect_day_selected(move |calendar| {
                let date = calendar.date();
                let picked = NaiveDate::from_ymd_opt(
                    date.year(),
                    date.month() as u32,
                    date.day_of_month() as u32,
                );
                if let Some(picked) = picked {
                    due.set(picked);
                    date_button.set_label(&db::format_due_date(picked));
                    date_popover.popdown();
                }
            });
        }

        let due_row = adw::ActionRow::new();
        due_row.set_title("Due date");
        due_row.add_suffix(&date_button);

        let notes_view = gtk::TextView::new();
        notes_view.set_wrap_mode(gtk::WrapMode::WordChar);
        notes_view.set_top_margin(8);
        notes_view.set_bottom_margin(8);
        notes_view.set_left_margin(8);
        notes_view.set_right_margin(8);
        if let Some(assignment) = &existing {
            notes_view.buffer().set_text(&assignment.notes);
        }

        let notes_scrolled = gtk::ScrolledWindow::new();
        notes_scrolled.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
        notes_scrolled.set_min_content_height(90);
        notes_scrolled.set_child(Some(&notes_view));
        notes_scrolled.add_css_class("card");

        let notes_group = adw::PreferencesGroup::new();
        notes_group.set_title("Description");
        notes_group.add(&notes_scrolled);

        let group = adw::PreferencesGroup::new();
        group.set_title("Assignment");
        group.add(&title_entry);
        group.add(&class_combo);
        group.add(&pages_row);
        group.add(&location_entry);
        group.add(&ranking_combo);
        group.add(&minutes_row);
        group.add(&due_row);

        let content_box = gtk::Box::new(gtk::Orientation::Vertical, 18);
        content_box.set_margin_top(18);
        content_box.set_margin_bottom(24);
        content_box.set_margin_start(18);
        content_box.set_margin_end(18);
        content_box.append(&group);
        content_box.append(&notes_group);

        let dialog_scrolled = gtk::ScrolledWindow::new();
        dialog_scrolled.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
        dialog_scrolled.set_vexpand(true);
        dialog_scrolled.set_propagate_natural_height(true);
        dialog_scrolled.set_child(Some(&content_box));

        let header = adw::HeaderBar::new();
        header.set_title_widget(Some(&adw::WindowTitle::new(
            if is_edit {
                "Edit Assignment"
            } else {
                "New Assignment"
            },
            "",
        )));
        let cancel = gtk::Button::with_label("Cancel");
        cancel.add_css_class("flat");
        let save = gtk::Button::with_label("Save");
        save.add_css_class("suggested-action");
        header.pack_start(&cancel);
        header.pack_end(&save);

        let toolbar = adw::ToolbarView::new();
        toolbar.add_top_bar(&header);
        toolbar.set_content(Some(&dialog_scrolled));

        let dialog = adw::Dialog::builder()
            .title(if is_edit {
                "Edit Assignment"
            } else {
                "New Assignment"
            })
            .content_width(540)
            .content_height(640)
            .build();
        dialog.set_child(Some(&toolbar));

        let dialog_cancel = dialog.clone();
        cancel.connect_clicked(move |_| {
            dialog_cancel.close();
        });

        title_entry.connect_changed(move |entry| {
            entry.remove_css_class("error");
        });

        let weak = Rc::downgrade(self);
        let dialog_save = dialog.clone();
        let classes = Rc::new(classes);
        let existing_id = existing.as_ref().map(|assignment| assignment.id.clone());
        let title_entry_save = title_entry.clone();
        let notes_view_save = notes_view.clone();
        let location_entry_save = location_entry.clone();
        save.connect_clicked(move |_| {
            let Some(app) = weak.upgrade() else { return };

            let title = title_entry_save.text().trim().to_string();
            if title.is_empty() {
                title_entry_save.add_css_class("error");
                return;
            }

            let Some(class) = classes.get(class_combo.selected() as usize) else {
                return;
            };

            let buffer = notes_view_save.buffer();
            let notes = buffer
                .text(&buffer.start_iter(), &buffer.end_iter(), false)
                .to_string();

            let ranking = ranking_combo.selected();
            let (kind, difficulty) = if ranking == 3 {
                ("project".to_string(), 2)
            } else {
                ("homework".to_string(), db::difficulty_from_index(ranking))
            };

            let draft = AssignmentDraft {
                class_id: class.id.clone(),
                title,
                kind,
                pages: pages_row.value() as i64,
                difficulty,
                minutes: minutes_row.value() as i64,
                due_date: due.get(),
                notes,
                location: location_entry_save.text().trim().to_string(),
            };

            let result = match &existing_id {
                Some(id) => app.db.update_assignment(id, &draft),
                None => app.db.insert_assignment(&draft).map(|_| ()),
            };

            match result {
                Ok(()) => {
                    let is_project = draft.kind == "project";
                    dialog_save.close();
                    app.refresh();
                    app.toast(if is_project {
                        "Project saved"
                    } else {
                        "Homework saved"
                    });
                    crate::check_reminders(&app.app, &app);
                }
                Err(error) => {
                    eprintln!("Could not save assignment: {error}");
                    app.toast("Could not save assignment");
                }
            }
        });

        dialog.present(Some(&self.window));
    }

    pub fn open_class_dialog(self: &Rc<Self>) {
        let entry = adw::EntryRow::new();
        entry.set_title("Class name");

        let group = adw::PreferencesGroup::new();
        group.set_title("New Class");
        group.add(&entry);

        let content = gtk::Box::new(gtk::Orientation::Vertical, 0);
        content.set_margin_top(18);
        content.set_margin_bottom(18);
        content.set_margin_start(18);
        content.set_margin_end(18);
        content.append(&group);

        let header = adw::HeaderBar::new();
        header.set_title_widget(Some(&adw::WindowTitle::new("New Class", "")));
        let cancel = gtk::Button::with_label("Cancel");
        cancel.add_css_class("flat");
        let add = gtk::Button::with_label("Add Class");
        add.add_css_class("suggested-action");
        header.pack_start(&cancel);
        header.pack_end(&add);

        let toolbar = adw::ToolbarView::new();
        toolbar.add_top_bar(&header);
        toolbar.set_content(Some(&content));

        let dialog = adw::Dialog::builder()
            .title("New Class")
            .content_width(420)
            .build();
        dialog.set_child(Some(&toolbar));

        let dialog_cancel = dialog.clone();
        cancel.connect_clicked(move |_| {
            dialog_cancel.close();
        });

        entry.connect_changed(move |entry| {
            entry.remove_css_class("error");
        });

        let weak = Rc::downgrade(self);
        let dialog_add = dialog.clone();
        let entry_save = entry.clone();
        add.connect_clicked(move |_| {
            let Some(app) = weak.upgrade() else { return };
            let name = entry_save.text().trim().to_string();
            if name.is_empty() {
                entry_save.add_css_class("error");
                return;
            }
            match app.db.create_class(&name) {
                Ok(Some(_)) => {
                    dialog_add.close();
                    app.refresh();
                    app.toast("Class added");
                }
                Ok(None) => {
                    entry_save.add_css_class("error");
                }
                Err(error) => {
                    eprintln!("Could not create class: {error}");
                }
            }
        });

        dialog.present(Some(&self.window));
    }

    fn confirm_delete_assignment(self: &Rc<Self>, id: String, title: String) {
        let alert = adw::AlertDialog::new(
            Some("Delete assignment?"),
            Some(&format!(
                "“{}” will be permanently deleted.",
                title
            )),
        );
        alert.add_response("cancel", "Cancel");
        alert.add_response("delete", "Delete");
        alert.set_response_appearance("delete", adw::ResponseAppearance::Destructive);
        alert.set_default_response(Some("cancel"));
        alert.set_close_response("cancel");

        let weak = Rc::downgrade(self);
        alert.choose(Some(&self.window), gio::Cancellable::NONE, move |response| {
            if response.as_str() != "delete" {
                return;
            }
            let Some(app) = weak.upgrade() else { return };
            if let Err(error) = app.db.delete_assignment(&id) {
                eprintln!("Could not delete assignment: {error}");
                return;
            }
            app.refresh();
            app.toast("Assignment deleted");
        });
    }

    fn confirm_delete_class(self: &Rc<Self>, class_id: String) {
        let Some(class) = self.db.class(&class_id).ok().flatten() else {
            return;
        };
        let count = self
            .db
            .assignments(Some(&class_id), true)
            .map(|assignments| assignments.len())
            .unwrap_or(0);
        let alert = adw::AlertDialog::new(
            Some("Delete class?"),
            Some(&format!(
                "Deleting “{}” will also delete {} assignment{}.",
                class.name,
                count,
                if count == 1 { "" } else { "s" }
            )),
        );
        alert.add_response("cancel", "Cancel");
        alert.add_response("delete", "Delete");
        alert.set_response_appearance("delete", adw::ResponseAppearance::Destructive);
        alert.set_default_response(Some("cancel"));
        alert.set_close_response("cancel");

        let weak = Rc::downgrade(self);
        alert.choose(Some(&self.window), gio::Cancellable::NONE, move |response| {
            if response.as_str() != "delete" {
                return;
            }
            let Some(app) = weak.upgrade() else { return };
            if app.selected_class().as_deref() == Some(class_id.as_str()) {
                app.state.borrow_mut().selected_class = None;
            }
            if let Err(error) = app.db.delete_class(&class_id) {
                eprintln!("Could not delete class: {error}");
                return;
            }
            app.refresh();
            app.toast("Class deleted");
        });
    }
}

fn clear_list_box(list: &gtk::ListBox) {
    while let Some(child) = list.first_child() {
        list.remove(&child);
    }
}

fn spin_row(title: &str, lower: f64, upper: f64, step: f64, value: f64) -> adw::SpinRow {
    let adjustment = gtk::Adjustment::new(value, lower, upper, step, step * 10.0, 0.0);
    let row = adw::SpinRow::new(Some(&adjustment), 1.0, 0);
    row.set_title(title);
    row
}

fn menu_button(label: &str) -> gtk::Button {
    let text = gtk::Label::new(Some(label));
    text.set_xalign(0.0);
    text.set_hexpand(true);
    let button = gtk::Button::new();
    button.set_child(Some(&text));
    button.add_css_class("flat");
    button
}

fn build_app_menu() -> gio::Menu {
    let menu = gio::Menu::new();

    let ext = gio::Menu::new();
    ext.append(Some("Install/Update GNOME Extension"), Some("app.install-extension"));
    ext.append(Some("Remove GNOME Extension"), Some("app.remove-extension"));
    menu.append_section(None, &ext);

    let section = gio::Menu::new();
    section.append(Some("About Make The Homework"), Some("app.about"));
    section.append(Some("Quit"), Some("app.quit"));
    menu.append_section(None, &section);
    menu
}
