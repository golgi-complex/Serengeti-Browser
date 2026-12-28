// src/settings.rs
use rusqlite::Connection;
use std::path::PathBuf;

pub struct Settings {
    conn: Connection,
}

fn db_path() -> PathBuf {
    crate::user_data_file("settings.db")
}

impl Settings {
    pub fn new() -> rusqlite::Result<Self> {
        let path = db_path();
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let conn = Connection::open(path)?;
        conn.execute(
            "CREATE TABLE IF NOT EXISTS settings (
                key TEXT PRIMARY KEY,
                value TEXT
            )",
            [],
        )?;
        conn.execute(
            "CREATE TABLE IF NOT EXISTS closed_tabs (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                url TEXT NOT NULL,
                title TEXT,
                closed_at INTEGER NOT NULL
            )",
            [],
        )?;
        Ok(Settings { conn })
    }

    pub fn add_closed_tab(&self, url: &str, title: Option<&str>) {
        if url.trim().is_empty() {
            return;
        }
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);
        let _ = self
            .conn
            .execute("DELETE FROM closed_tabs WHERE url = ?1", rusqlite::params![url]);
        let _ = self.conn.execute(
            "INSERT INTO closed_tabs (url, title, closed_at) VALUES (?1, ?2, ?3)",
            rusqlite::params![url, title, now],
        );
        let _ = self.conn.execute(
            "DELETE FROM closed_tabs WHERE id NOT IN (
                SELECT id FROM closed_tabs ORDER BY closed_at DESC, id DESC LIMIT 20
            )",
            [],
        );
    }

    pub fn list_closed_tabs(&self, limit: usize) -> Vec<(String, Option<String>)> {
        let mut result = Vec::new();
        let Ok(mut stmt) = self.conn.prepare(
            "SELECT url, title FROM closed_tabs ORDER BY closed_at DESC, id DESC LIMIT ?1",
        ) else {
            return result;
        };
        if let Ok(rows) = stmt.query_map(rusqlite::params![limit as i64], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, Option<String>>(1)?))
        }) {
            for row in rows.flatten() {
                result.push(row);
            }
        }
        result
    }

    pub fn clear_closed_tabs(&self) {
        let _ = self.conn.execute("DELETE FROM closed_tabs", []);
    }

    pub fn get(&self, key: &str, default: &str) -> String {
        self.conn
            .query_row(
                "SELECT value FROM settings WHERE key = ?1 LIMIT 1",
                rusqlite::params![key],
                |row| row.get::<_, String>(0),
            )
            .unwrap_or_else(|_| default.to_string())
    }

    pub fn set(&self, key: &str, value: &str) {
        let _ = self.conn.execute(
            "INSERT OR REPLACE INTO settings (key, value) VALUES (?1, ?2)",
            rusqlite::params![key, value],
        );
    }

    pub fn get_int(&self, key: &str, default: i32) -> i32 {
        self.get(key, &default.to_string())
            .parse::<i32>()
            .unwrap_or(default)
    }

    pub fn set_int(&self, key: &str, value: i32) {
        self.set(key, &value.to_string());
    }

    pub fn list_prefix(&self, prefix: &str) -> Vec<(String, String)> {
        let mut result = Vec::new();
        let pattern = format!("{}%", prefix);
        let Ok(mut stmt) = self
            .conn
            .prepare("SELECT key, value FROM settings WHERE key LIKE ?1 ORDER BY key")
        else {
            return result;
        };
        if let Ok(rows) = stmt.query_map(rusqlite::params![pattern], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        }) {
            for row in rows.flatten() {
                result.push(row);
            }
        }
        result
    }

    pub fn remove_prefix(&self, prefix: &str) {
        let pattern = format!("{}%", prefix);
        let _ = self
            .conn
            .execute("DELETE FROM settings WHERE key LIKE ?1", rusqlite::params![pattern]);
    }

    pub fn remove(&self, key: &str) {
        let _ = self
            .conn
            .execute("DELETE FROM settings WHERE key = ?1", rusqlite::params![key]);
    }
}
