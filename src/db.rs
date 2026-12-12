/* db.rs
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

//! SQLite storage for classes and assignments, plus the JSON summary that the
//! GNOME Shell panel extension reads.

use std::path::PathBuf;

use chrono::{Duration, Local, NaiveDate};
use gtk::glib;
use rusqlite::{params, Connection, OptionalExtension};
use uuid::Uuid;

pub const CLASS_COLORS: [&str; 8] = [
    "#3584e4", "#33d17a", "#f6d32d", "#ff7800", "#e01b24", "#9141ac", "#986a44", "#62a0ea",
];

#[derive(Debug, Clone)]
pub struct Class {
    pub id: String,
    pub name: String,
    pub color: String,
}

#[derive(Debug, Clone)]
pub struct Assignment {
    pub id: String,
    pub class_id: String,
    pub class_name: String,
    pub class_color: String,
    pub title: String,
    pub kind: String,
    pub pages: i64,
    pub difficulty: i64,
    pub minutes: i64,
    pub due_date: NaiveDate,
    pub notes: String,
    pub location: String,
    pub completed: bool,
    pub notified: bool,
}

#[derive(Debug, Clone)]
pub struct AssignmentDraft {
    pub class_id: String,
    pub title: String,
    pub kind: String,
    pub pages: i64,
    pub difficulty: i64,
    pub minutes: i64,
    pub due_date: NaiveDate,
    pub notes: String,
    pub location: String,
}

pub struct Database {
    conn: Connection,
    data_dir: PathBuf,
}

impl Database {
    pub fn open() -> Result<Self, Box<dyn std::error::Error>> {
        let data_dir = glib::user_data_dir().join("makethehomework");
        std::fs::create_dir_all(&data_dir)?;
        let conn = Connection::open(data_dir.join("homework.db"))?;
        Ok(Self::from_conn(conn, data_dir)?)
    }

    fn from_conn(conn: Connection, data_dir: PathBuf) -> rusqlite::Result<Self> {
        conn.execute_batch(
            "PRAGMA foreign_keys = ON;
             PRAGMA journal_mode = WAL;

             CREATE TABLE IF NOT EXISTS meta (
                 key   TEXT PRIMARY KEY,
                 value TEXT NOT NULL
             );

             CREATE TABLE IF NOT EXISTS classes (
                 id    TEXT PRIMARY KEY,
                 name  TEXT NOT NULL COLLATE NOCASE UNIQUE,
                 color TEXT NOT NULL
             );

             CREATE TABLE IF NOT EXISTS assignments (
                 id         TEXT PRIMARY KEY,
                 class_id   TEXT NOT NULL REFERENCES classes(id) ON DELETE CASCADE,
                 title      TEXT NOT NULL,
                 kind       TEXT NOT NULL DEFAULT 'homework',
                 pages      INTEGER NOT NULL DEFAULT 0,
                 difficulty INTEGER NOT NULL DEFAULT 2,
                 minutes    INTEGER NOT NULL DEFAULT 30,
                 due_date   TEXT NOT NULL,
                 notes      TEXT NOT NULL DEFAULT '',
                 location   TEXT NOT NULL DEFAULT '',
                 completed  INTEGER NOT NULL DEFAULT 0,
                 notified   INTEGER NOT NULL DEFAULT 0,
                 created_at TEXT NOT NULL
             );

             CREATE INDEX IF NOT EXISTS idx_assignments_due
                 ON assignments (due_date);",
        )?;

        // Databases created before the "where it is found" field existed need
        // the column added in place.
        {
            let mut stmt = conn.prepare("PRAGMA table_info(assignments)")?;
            let has_location = stmt
                .query_map([], |row| row.get::<_, String>(1))?
                .filter_map(Result::ok)
                .any(|name| name == "location");
            drop(stmt);
            if !has_location {
                conn.execute(
                    "ALTER TABLE assignments ADD COLUMN location TEXT NOT NULL DEFAULT ''",
                    [],
                )?;
            }
        }

        let db = Self { conn, data_dir };
        db.seed()?;
        Ok(db)
    }

    /// On the very first launch, create a starter class so the app is usable
    /// right away.
    fn seed(&self) -> rusqlite::Result<()> {
        let seeded: Option<String> = self
            .conn
            .query_row("SELECT value FROM meta WHERE key = 'seeded'", [], |row| {
                row.get(0)
            })
            .optional()?;

        if seeded.is_none() {
            let count: i64 = self
                .conn
                .query_row("SELECT COUNT(*) FROM classes", [], |row| row.get(0))?;
            if count == 0 {
                self.conn.execute(
                    "INSERT INTO classes (id, name, color) VALUES (?1, ?2, ?3)",
                    params![Uuid::new_v4().to_string(), "General", CLASS_COLORS[0]],
                )?;
            }
            self.conn.execute(
                "INSERT OR REPLACE INTO meta (key, value) VALUES ('seeded', '1')",
                [],
            )?;
        }
        Ok(())
    }

    pub fn classes(&self) -> rusqlite::Result<Vec<Class>> {
        let mut stmt = self
            .conn
            .prepare("SELECT id, name, color FROM classes ORDER BY name COLLATE NOCASE")?;
        let rows = stmt.query_map([], |row| {
            Ok(Class {
                id: row.get(0)?,
                name: row.get(1)?,
                color: row.get(2)?,
            })
        })?;
        rows.collect()
    }

    pub fn class(&self, id: &str) -> rusqlite::Result<Option<Class>> {
        self.conn
            .query_row(
                "SELECT id, name, color FROM classes WHERE id = ?1",
                params![id],
                |row| {
                    Ok(Class {
                        id: row.get(0)?,
                        name: row.get(1)?,
                        color: row.get(2)?,
                    })
                },
            )
            .optional()
    }

    /// Classes paired with the number of incomplete assignments in each.
    pub fn classes_with_counts(&self) -> rusqlite::Result<Vec<(Class, i64)>> {
        let mut stmt = self.conn.prepare(
            "SELECT c.id, c.name, c.color,
                    COALESCE(SUM(CASE WHEN a.completed = 0 THEN 1 ELSE 0 END), 0)
             FROM classes c
             LEFT JOIN assignments a ON a.class_id = c.id
             GROUP BY c.id
             ORDER BY c.name COLLATE NOCASE",
        )?;
        let rows = stmt.query_map([], |row| {
            Ok((
                Class {
                    id: row.get(0)?,
                    name: row.get(1)?,
                    color: row.get(2)?,
                },
                row.get(3)?,
            ))
        })?;
        rows.collect()
    }

    pub fn create_class(&self, name: &str) -> rusqlite::Result<Option<Class>> {
        let count: i64 = self
            .conn
            .query_row("SELECT COUNT(*) FROM classes", [], |row| row.get(0))?;
        let color = CLASS_COLORS[(count as usize) % CLASS_COLORS.len()];
        let id = Uuid::new_v4().to_string();
        let changed = self.conn.execute(
            "INSERT OR IGNORE INTO classes (id, name, color) VALUES (?1, ?2, ?3)",
            params![id, name, color],
        )?;
        if changed == 0 {
            return Ok(None);
        }
        Ok(Some(Class {
            id,
            name: name.to_string(),
            color: color.to_string(),
        }))
    }

    pub fn delete_class(&self, id: &str) -> rusqlite::Result<()> {
        self.conn
            .execute("DELETE FROM classes WHERE id = ?1", params![id])?;
        Ok(())
    }

    pub fn assignments(
        &self,
        class_id: Option<&str>,
        show_completed: bool,
    ) -> rusqlite::Result<Vec<Assignment>> {
        let mut stmt = self.conn.prepare(
            "SELECT a.id, a.class_id, c.name, c.color, a.title, a.kind, a.pages,
                    a.difficulty, a.minutes, a.due_date, a.notes, a.location,
                    a.completed, a.notified
             FROM assignments a
             JOIN classes c ON c.id = a.class_id
             WHERE (?1 IS NULL OR a.class_id = ?1)
               AND (?2 = 1 OR a.completed = 0)
             ORDER BY a.completed ASC, a.due_date ASC, c.name COLLATE NOCASE,
                      a.title COLLATE NOCASE",
        )?;
        let rows = stmt.query_map(
            params![class_id, if show_completed { 1 } else { 0 }],
            |row| {
                let due: String = row.get(9)?;
                Ok(Assignment {
                    id: row.get(0)?,
                    class_id: row.get(1)?,
                    class_name: row.get(2)?,
                    class_color: row.get(3)?,
                    title: row.get(4)?,
                    kind: row.get(5)?,
                    pages: row.get(6)?,
                    difficulty: row.get(7)?,
                    minutes: row.get(8)?,
                    due_date: NaiveDate::parse_from_str(&due, "%Y-%m-%d")
                        .unwrap_or_else(|_| Local::now().date_naive()),
                    notes: row.get(10)?,
                    location: row.get(11)?,
                    completed: row.get::<_, i64>(12)? != 0,
                    notified: row.get::<_, i64>(13)? != 0,
                })
            },
        )?;
        rows.collect()
    }

    pub fn insert_assignment(&self, draft: &AssignmentDraft) -> rusqlite::Result<String> {
        let id = Uuid::new_v4().to_string();
        self.conn.execute(
            "INSERT INTO assignments
                 (id, class_id, title, kind, pages, difficulty, minutes, due_date,
                  notes, location, completed, notified, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, 0, 0, ?11)",
            params![
                id,
                draft.class_id,
                draft.title,
                draft.kind,
                draft.pages,
                draft.difficulty,
                draft.minutes,
                draft.due_date.format("%Y-%m-%d").to_string(),
                draft.notes,
                draft.location,
                Local::now().to_rfc3339(),
            ],
        )?;
        Ok(id)
    }

    pub fn update_assignment(&self, id: &str, draft: &AssignmentDraft) -> rusqlite::Result<()> {
        self.conn.execute(
            "UPDATE assignments
             SET class_id = ?2, title = ?3, kind = ?4, pages = ?5, difficulty = ?6,
                 minutes = ?7, due_date = ?8, notes = ?9, location = ?10, notified = 0
             WHERE id = ?1",
            params![
                id,
                draft.class_id,
                draft.title,
                draft.kind,
                draft.pages,
                draft.difficulty,
                draft.minutes,
                draft.due_date.format("%Y-%m-%d").to_string(),
                draft.notes,
                draft.location,
            ],
        )?;
        Ok(())
    }

    pub fn set_completed(&self, id: &str, completed: bool) -> rusqlite::Result<()> {
        self.conn.execute(
            "UPDATE assignments SET completed = ?2 WHERE id = ?1",
            params![id, if completed { 1 } else { 0 }],
        )?;
        Ok(())
    }

    pub fn delete_assignment(&self, id: &str) -> rusqlite::Result<()> {
        self.conn
            .execute("DELETE FROM assignments WHERE id = ?1", params![id])?;
        Ok(())
    }

    /// Assignments that are incomplete, not yet reminded about, and due on or
    /// before `through`.
    pub fn pending_reminders(&self, through: NaiveDate) -> rusqlite::Result<Vec<Assignment>> {
        Ok(self
            .assignments(None, false)?
            .into_iter()
            .filter(|a| !a.notified && a.due_date <= through)
            .collect())
    }

    pub fn mark_notified(&self, id: &str) -> rusqlite::Result<()> {
        self.conn.execute(
            "UPDATE assignments SET notified = 1 WHERE id = ?1",
            params![id],
        )?;
        Ok(())
    }

    /// Write the summary consumed by the GNOME Shell extension.
    pub fn export_panel(&self) -> Result<(), Box<dyn std::error::Error>> {
        let today = Local::now().date_naive();
        let assignments = self.assignments(None, false)?;
        let mut items = Vec::new();
        let mut due_soon = 0i64;

        for assignment in assignments.iter().take(30) {
            if assignment.due_date <= today + Duration::days(1) {
                due_soon += 1;
            }
            items.push(assignment_json(assignment));
        }

        let json = format!(
            "{{\"updated\":\"{}\",\"count\":{},\"due_soon\":{},\"items\":[{}]}}",
            json_escape(&Local::now().to_rfc3339()),
            assignments.len(),
            due_soon,
            items.join(",")
        );

        let path = self.data_dir.join("panel.json");
        let tmp = self.data_dir.join("panel.json.tmp");
        std::fs::write(&tmp, json)?;
        std::fs::rename(&tmp, &path)?;
        Ok(())
    }
}

fn assignment_json(assignment: &Assignment) -> String {
    format!(
        "{{\"id\":\"{}\",\"title\":\"{}\",\"class\":\"{}\",\"class_color\":\"{}\",\
         \"kind\":\"{}\",\"due\":\"{}\",\"pages\":{},\"difficulty\":\"{}\",\
         \"location\":\"{}\",\"minutes\":{},\"meta\":\"{}\"}}",
        json_escape(&assignment.id),
        json_escape(&assignment.title),
        json_escape(&assignment.class_name),
        json_escape(&assignment.class_color),
        json_escape(&assignment.kind),
        assignment.due_date.format("%Y-%m-%d"),
        assignment.pages,
        difficulty_label(assignment.difficulty),
        json_escape(&assignment.location),
        assignment.minutes,
        json_escape(&meta_line(assignment)),
    )
}

fn json_escape(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for character in value.chars() {
        match character {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out
}

pub fn difficulty_label(value: i64) -> &'static str {
    match value {
        1 => "Easy",
        3 => "Hard",
        _ => "Medium",
    }
}

pub fn difficulty_index(value: i64) -> u32 {
    match value {
        1 => 0,
        3 => 2,
        _ => 1,
    }
}

pub fn difficulty_from_index(index: u32) -> i64 {
    (index.min(2) + 1) as i64
}

pub fn format_minutes(minutes: i64) -> String {
    if minutes <= 0 {
        return "No estimate".to_string();
    }
    if minutes < 60 {
        return format!("~{} min", minutes);
    }
    let hours = minutes / 60;
    let rest = minutes % 60;
    if rest == 0 {
        format!("~{}h", hours)
    } else {
        format!("{}h {}m", hours, rest)
    }
}

pub fn format_due_date(date: NaiveDate) -> String {
    date.format("%a, %b %d").to_string()
}

/// A short human-readable due date plus the CSS class used to colour it.
pub fn due_description(due: NaiveDate, completed: bool) -> (String, &'static str) {
    if completed {
        return ("Completed".to_string(), "dim-label");
    }

    let today = Local::now().date_naive();
    let days = (due - today).num_days();
    match days {
        d if d < 0 => (
            format!(
                "{} day{} overdue",
                -d,
                if d == -1 { "" } else { "s" }
            ),
            "error",
        ),
        0 => ("Due today".to_string(), "warning"),
        1 => ("Due tomorrow".to_string(), "warning"),
        d if d <= 7 => (
            format!("Due in {} days · {}", d, due.format("%a, %b %d")),
            "accent",
        ),
        _ => (format!("Due {}", due.format("%a, %b %d")), "dim-label"),
    }
}

pub fn meta_line(assignment: &Assignment) -> String {
    let mut parts = Vec::new();
    if assignment.kind == "project" {
        parts.push("Project".to_string());
    } else {
        parts.push(difficulty_label(assignment.difficulty).to_string());
    }
    if assignment.pages > 0 {
        parts.push(format!(
            "{} page{}",
            assignment.pages,
            if assignment.pages == 1 { "" } else { "s" }
        ));
    }
    let location = assignment.location.trim();
    if !location.is_empty() {
        parts.push(location.to_string());
    }
    if assignment.minutes > 0 {
        parts.push(format_minutes(assignment.minutes));
    }
    parts.join(" · ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn memory_db() -> Database {
        let conn = Connection::open_in_memory().unwrap();
        Database::from_conn(conn, PathBuf::from("/tmp")).unwrap()
    }

    fn draft(class_id: &str, title: &str, due: NaiveDate) -> AssignmentDraft {
        AssignmentDraft {
            class_id: class_id.to_string(),
            title: title.to_string(),
            kind: "homework".to_string(),
            pages: 12,
            difficulty: 3,
            minutes: 45,
            due_date: due,
            notes: String::new(),
            location: "Science binder".to_string(),
        }
    }

    #[test]
    fn seed_creates_general_class() {
        let db = memory_db();
        let classes = db.classes().unwrap();
        assert_eq!(classes.len(), 1);
        assert_eq!(classes[0].name, "General");
    }

    #[test]
    fn assignment_round_trip() {
        let db = memory_db();
        let class_id = db.classes().unwrap()[0].id.clone();
        let due = Local::now().date_naive() + Duration::days(2);
        let id = db.insert_assignment(&draft(&class_id, "Essay", due)).unwrap();

        let assignments = db.assignments(None, false).unwrap();
        assert_eq!(assignments.len(), 1);
        assert_eq!(assignments[0].title, "Essay");
        assert_eq!(assignments[0].pages, 12);
        assert_eq!(assignments[0].location, "Science binder");
        assert_eq!(assignments[0].due_date, due);
        assert!(meta_line(&assignments[0]).starts_with("Hard · 12 pages · Science binder"));

        db.set_completed(&id, true).unwrap();
        assert!(db.assignments(None, false).unwrap().is_empty());
        assert_eq!(db.assignments(None, true).unwrap().len(), 1);

        db.delete_assignment(&id).unwrap();
        assert!(db.assignments(None, true).unwrap().is_empty());
    }

    #[test]
    fn reminders_respect_notified_flag() {
        let db = memory_db();
        let class_id = db.classes().unwrap()[0].id.clone();
        let today = Local::now().date_naive();
        let id = db
            .insert_assignment(&draft(&class_id, "Math", today + Duration::days(1)))
            .unwrap();
        let later = db
            .insert_assignment(&draft(&class_id, "Later", today + Duration::days(9)))
            .unwrap();

        let pending = db.pending_reminders(today + Duration::days(1)).unwrap();
        assert_eq!(pending.len(), 1);
        assert_eq!(pending[0].title, "Math");

        db.mark_notified(&id).unwrap();
        assert!(db
            .pending_reminders(today + Duration::days(1))
            .unwrap()
            .is_empty());

        db.set_completed(&later, true).unwrap();
        assert!(db.pending_reminders(today).unwrap().is_empty());
    }

    #[test]
    fn migrates_databases_without_location() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE meta (
                 key   TEXT PRIMARY KEY,
                 value TEXT NOT NULL
             );
             CREATE TABLE classes (
                 id    TEXT PRIMARY KEY,
                 name  TEXT NOT NULL COLLATE NOCASE UNIQUE,
                 color TEXT NOT NULL
             );
             CREATE TABLE assignments (
                 id         TEXT PRIMARY KEY,
                 class_id   TEXT NOT NULL REFERENCES classes(id) ON DELETE CASCADE,
                 title      TEXT NOT NULL,
                 kind       TEXT NOT NULL DEFAULT 'homework',
                 pages      INTEGER NOT NULL DEFAULT 0,
                 difficulty INTEGER NOT NULL DEFAULT 2,
                 minutes    INTEGER NOT NULL DEFAULT 30,
                 due_date   TEXT NOT NULL,
                 notes      TEXT NOT NULL DEFAULT '',
                 completed  INTEGER NOT NULL DEFAULT 0,
                 notified   INTEGER NOT NULL DEFAULT 0,
                 created_at TEXT NOT NULL
             );",
        )
        .unwrap();

        let db = Database::from_conn(conn, PathBuf::from("/tmp")).unwrap();
        let class_id = db.classes().unwrap()[0].id.clone();
        let mut assignment = draft(&class_id, "Old database", Local::now().date_naive());
        assignment.location.clear();
        db.insert_assignment(&assignment).unwrap();

        let loaded = db.assignments(None, false).unwrap();
        assert_eq!(loaded.len(), 1);
        assert_eq!(loaded[0].location, "");
    }

    #[test]
    fn exports_panel_summary() {
        let dir = std::env::temp_dir().join(format!("mthw-test-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let conn = Connection::open_in_memory().unwrap();
        let db = Database::from_conn(conn, dir.clone()).unwrap();

        let class_id = db.classes().unwrap()[0].id.clone();
        let today = Local::now().date_naive();
        db.insert_assignment(&draft(&class_id, "Math \"homework\"", today + Duration::days(1)))
            .unwrap();
        db.export_panel().unwrap();

        let json = std::fs::read_to_string(dir.join("panel.json")).unwrap();
        assert!(json.contains("\"count\":1"));
        assert!(json.contains("\"due_soon\":1"));
        assert!(json.contains("\"title\":\"Math \\\"homework\\\"\""));
        assert!(json.contains("\"class\":\"General\""));
        assert!(json.contains("\"location\":\"Science binder\""));

        std::fs::remove_dir_all(&dir).ok();
    }
}
