// src/history.rs
use rusqlite::Connection;
use std::path::PathBuf;

pub struct History {
    conn: Connection,
}

fn db_path() -> PathBuf {
    crate::user_data_file("history.db")
}

impl History {
    pub fn new() -> rusqlite::Result<Self> {
        let path = db_path();
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let conn = Connection::open(path)?;
        conn.execute(
            "CREATE TABLE IF NOT EXISTS history (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                url TEXT NOT NULL,
                title TEXT,
                visited_at TIMESTAMP DEFAULT CURRENT_TIMESTAMP
            )",
            [],
        )?;
        Ok(History { conn })
    }

    pub fn add(&self, url: &str, title: Option<&str>) {
        if url.is_empty() || url.starts_with("about:") || url.starts_with("file:") {
            return;
        }
        let _ = self.conn.execute(
            "INSERT INTO history (url, title) VALUES (?1, ?2)",
            rusqlite::params![url, title],
        );
    }

    pub fn clear(&self) {
        let _ = self.conn.execute("DELETE FROM history", []);
    }

    pub fn remove_id(&self, id: i64) {
        let _ = self.conn.execute(
            "DELETE FROM history WHERE id = ?1",
            rusqlite::params![id],
        );
    }

    /// Записи с идентификаторами для страницы истории: (id, url, title, visited_at).
    pub fn recent_records(&self, limit: i64) -> Vec<(i64, String, Option<String>, String)> {
        let mut stmt = match self.conn.prepare(
            "SELECT id, url, title, visited_at FROM history ORDER BY id DESC LIMIT ?1",
        ) {
            Ok(s) => s,
            Err(_) => return Vec::new(),
        };
        let iter = stmt.query_map(rusqlite::params![limit], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, Option<String>>(2)?,
                row.get::<_, String>(3)?,
            ))
        });
        match iter {
            Ok(rows) => rows.filter_map(|r| r.ok()).collect(),
            Err(_) => Vec::new(),
        }
    }

    /// Возвращает последние записи: (url, title, visited_at)
    pub fn recent(&self, limit: i64) -> Vec<(String, Option<String>, String)> {
        let mut stmt = match self.conn.prepare(
            "SELECT url, title, visited_at FROM history ORDER BY id DESC LIMIT ?1",
        ) {
            Ok(s) => s,
            Err(_) => return Vec::new(),
        };
        let iter = stmt.query_map(rusqlite::params![limit], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, Option<String>>(1)?,
                row.get::<_, String>(2)?,
            ))
        });
        match iter {
            Ok(rows) => rows.filter_map(|r| r.ok()).collect(),
            Err(_) => Vec::new(),
        }
    }

    /// Топ сайтов по частоте посещений: (адрес сайта, заголовок)
    pub fn top_sites(&self, limit: usize) -> Vec<(String, Option<String>)> {
        use std::collections::HashMap;

        let mut stmt = match self
            .conn
            .prepare("SELECT url, title FROM history ORDER BY id DESC LIMIT 5000")
        {
            Ok(s) => s,
            Err(_) => return Vec::new(),
        };
        let rows: Vec<(String, Option<String>)> = match stmt.query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, Option<String>>(1)?,
            ))
        }) {
            Ok(it) => it.filter_map(|r| r.ok()).collect(),
            Err(_) => return Vec::new(),
        };

        struct Info {
            count: usize,
            title: Option<String>,
        }
        let mut map: HashMap<String, Info> = HashMap::new();
        for (url, title) in rows {
            let Ok(parsed) = url::Url::parse(&url) else {
                continue;
            };
            let Some(host) = parsed.host_str() else {
                continue;
            };
            let host = host.to_string();
            let entry = map.entry(host).or_insert(Info {
                count: 0,
                title: None,
            });
            entry.count += 1;
            if entry.title.is_none() {
                if let Some(t) = title.filter(|t| !t.trim().is_empty()) {
                    entry.title = Some(t);
                }
            }
        }

        let mut items: Vec<(String, usize, Option<String>)> = map
            .into_iter()
            .map(|(host, info)| (host, info.count, info.title))
            .collect();
        items.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        items
            .into_iter()
            .take(limit)
            .map(|(host, _, title)| (format!("https://{}/", host), title))
            .collect()
    }
}
