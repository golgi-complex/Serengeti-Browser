// src/reading_list.rs
use rusqlite::Connection;
use std::path::PathBuf;

pub struct ReadingList {
    conn: Connection,
}

fn db_path() -> PathBuf {
    crate::user_data_file("reading_list.db")
}

impl ReadingList {
    pub fn new() -> rusqlite::Result<Self> {
        Self::new_at(db_path())
    }

    pub fn new_at(path: impl AsRef<std::path::Path>) -> rusqlite::Result<Self> {
        let path = path.as_ref();
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let conn = Connection::open(path)?;
        conn.execute(
            "CREATE TABLE IF NOT EXISTS reading_list (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                url TEXT NOT NULL UNIQUE,
                title TEXT,
                added_at TIMESTAMP DEFAULT CURRENT_TIMESTAMP
            )",
            [],
        )?;
        Ok(ReadingList { conn })
    }

    pub fn add(&self, url: &str, title: Option<&str>) {
        if url.is_empty() {
            return;
        }
        let _ = self.conn.execute(
            "INSERT OR REPLACE INTO reading_list (url, title) VALUES (?1, ?2)",
            rusqlite::params![url, title],
        );
    }

    pub fn remove(&self, url: &str) {
        let _ = self.conn.execute(
            "DELETE FROM reading_list WHERE url = ?1",
            rusqlite::params![url],
        );
    }

    pub fn is_in_list(&self, url: &str) -> bool {
        if url.is_empty() {
            return false;
        }
        self.conn
            .query_row(
                "SELECT 1 FROM reading_list WHERE url = ?1 LIMIT 1",
                rusqlite::params![url],
                |_| Ok(()),
            )
            .is_ok()
    }

    pub fn list_all(&self) -> Vec<(String, Option<String>)> {
        let mut stmt = match self.conn.prepare(
            "SELECT url, title FROM reading_list ORDER BY id DESC",
        ) {
            Ok(s) => s,
            Err(_) => return Vec::new(),
        };
        let iter = stmt.query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, Option<String>>(1)?))
        });
        match iter {
            Ok(rows) => rows.filter_map(|r| r.ok()).collect(),
            Err(_) => Vec::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::TempDir;

    #[test]
    fn adds_removes_and_lists_items() {
        let dir = TempDir::new("reading-list");
        let list = ReadingList::new_at(dir.path().join("reading_list.db")).unwrap();
        assert!(!list.is_in_list(""));
        assert!(!list.is_in_list("https://example.com"));
        list.add("", Some("ignored"));
        assert!(list.list_all().is_empty());

        list.add("https://example.com", Some("Example"));
        list.add("https://rust-lang.org", Some("Rust"));
        assert!(list.is_in_list("https://example.com"));
        assert_eq!(
            list.list_all(),
            vec![
                (
                    "https://rust-lang.org".to_string(),
                    Some("Rust".to_string())
                ),
                (
                    "https://example.com".to_string(),
                    Some("Example".to_string())
                ),
            ]
        );

        list.add("https://example.com", Some("Updated"));
        assert_eq!(list.list_all().len(), 2);
        assert_eq!(
            list.list_all()[0],
            (
                "https://example.com".to_string(),
                Some("Updated".to_string())
            )
        );
        list.remove("https://example.com");
        assert!(!list.is_in_list("https://example.com"));
        assert_eq!(list.list_all().len(), 1);
    }
}
