// src/bookmarks.rs
use rusqlite::Connection;
use std::path::PathBuf;

pub struct Bookmarks {
    conn: Connection,
}

#[derive(Clone)]
pub struct BookmarkRecord {
    pub id: i64,
    pub url: String,
    pub title: Option<String>,
    pub folder: String,
}

fn db_path() -> PathBuf {
    crate::user_data_file("bookmarks.db")
}

impl Bookmarks {
    pub fn new() -> rusqlite::Result<Self> {
        let path = db_path();
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let conn = Connection::open(path)?;
        conn.execute(
            "CREATE TABLE IF NOT EXISTS bookmarks (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                url TEXT NOT NULL UNIQUE,
                title TEXT,
                folder TEXT NOT NULL DEFAULT '',
                created_at TIMESTAMP DEFAULT CURRENT_TIMESTAMP
            )",
            [],
        )?;
        // Миграция баз прошлых версий без колонки folder.
        let _ = conn.execute(
            "ALTER TABLE bookmarks ADD COLUMN folder TEXT NOT NULL DEFAULT ''",
            [],
        );
        conn.execute(
            "CREATE TABLE IF NOT EXISTS folders (
                name TEXT PRIMARY KEY
            )",
            [],
        )?;
        Ok(Bookmarks { conn })
    }

    pub fn add(&self, url: &str, title: Option<&str>) {
        if url.is_empty() {
            return;
        }
        let _ = self.conn.execute(
            "INSERT OR REPLACE INTO bookmarks (url, title) VALUES (?1, ?2)",
            rusqlite::params![url, title],
        );
    }

    pub fn add_record(&self, url: &str, title: Option<&str>, folder: &str) -> bool {
        let url = url.trim();
        if url.is_empty() {
            return false;
        }
        self.conn
            .execute(
                "INSERT INTO bookmarks (url, title, folder) VALUES (?1, ?2, ?3)
                 ON CONFLICT(url) DO UPDATE SET title = excluded.title, folder = excluded.folder",
                rusqlite::params![url, title, folder.trim()],
            )
            .is_ok()
    }

    pub fn update_record(
        &self,
        id: i64,
        url: &str,
        title: Option<&str>,
        folder: &str,
    ) -> bool {
        let url = url.trim();
        if id <= 0 || url.is_empty() {
            return false;
        }
        self.conn
            .execute(
                "UPDATE bookmarks SET url = ?1, title = ?2, folder = ?3 WHERE id = ?4",
                rusqlite::params![url, title, folder.trim(), id],
            )
            .is_ok()
    }

    pub fn remove(&self, url: &str) {
        let _ = self.conn.execute(
            "DELETE FROM bookmarks WHERE url = ?1",
            rusqlite::params![url],
        );
    }

    pub fn remove_id(&self, id: i64) {
        let _ = self.conn.execute(
            "DELETE FROM bookmarks WHERE id = ?1",
            rusqlite::params![id],
        );
    }

    pub fn add_folder(&self, name: &str) -> bool {
        let name = name.trim();
        if name.is_empty() {
            return false;
        }
        self.conn
            .execute(
                "INSERT OR IGNORE INTO folders (name) VALUES (?1)",
                rusqlite::params![name],
            )
            .is_ok()
    }

    pub fn rename_folder(&self, old: &str, new: &str) {
        let old = old.trim();
        let new = new.trim();
        if new.is_empty() || old == new {
            return;
        }
        if old.is_empty() {
            let _ = self.add_folder(new);
            return;
        }
        // Если имя занято, объединяем папки без создания дублей URL.
        if self.folder_exists(new) {
            let _ = self.conn.execute(
                "UPDATE OR REPLACE bookmarks SET folder = ?1 WHERE folder = ?2",
                rusqlite::params![new, old],
            );
        } else {
            let _ = self.conn.execute(
                "UPDATE bookmarks SET folder = ?1 WHERE folder = ?2",
                rusqlite::params![new, old],
            );
        }
        let _ = self.conn.execute(
            "UPDATE folders SET name = ?1 WHERE name = ?2",
            rusqlite::params![new, old],
        );
        let _ = self.conn.execute(
            "DELETE FROM folders WHERE name = ?1 AND EXISTS (SELECT 1 FROM folders WHERE name = ?2)",
            rusqlite::params![old, new],
        );
    }

    pub fn delete_folder(&self, folder: &str) {
        let folder = folder.trim();
        if folder.is_empty() {
            return;
        }
        let _ = self.conn.execute(
            "UPDATE bookmarks SET folder = '' WHERE folder = ?1",
            rusqlite::params![folder],
        );
        let _ = self.conn.execute(
            "DELETE FROM folders WHERE name = ?1",
            rusqlite::params![folder],
        );
    }

    pub fn folder_exists(&self, folder: &str) -> bool {
        let folder = folder.trim();
        if folder.is_empty() {
            return false;
        }
        self.conn
            .query_row(
                "SELECT 1 FROM bookmarks WHERE folder = ?1 LIMIT 1",
                rusqlite::params![folder],
                |_| Ok(()),
            )
            .is_ok()
    }

    pub fn is_bookmarked(&self, url: &str) -> bool {
        if url.is_empty() {
            return false;
        }
        self.conn
            .query_row(
                "SELECT 1 FROM bookmarks WHERE url = ?1 LIMIT 1",
                rusqlite::params![url],
                |_| Ok(()),
            )
            .is_ok()
    }

    /// Импортирует закладки из HTML-файла формата Netscape (Chrome, Firefox,
    /// Edge, Safari и др.). Возвращает количество добавленных закладок.
    pub fn import_html(&self, html: &str) -> usize {
        let mut imported = 0usize;
        for raw_line in html.lines() {
            let line = raw_line.trim();
            let lower = line.to_ascii_lowercase();
            let Some(anchor_pos) = lower.find("<a ") else {
                continue;
            };
            let Some(tag_end_rel) = line[anchor_pos..].find('>') else {
                continue;
            };
            let tag_end = anchor_pos + tag_end_rel;
            let tag = &line[anchor_pos..tag_end];
            let tag_lower = &lower[anchor_pos..tag_end];
            let Some(href_pos) = tag_lower.find("href") else {
                continue;
            };
            let mut rest = tag[href_pos + 4..].trim_start();
            if let Some(stripped) = rest.strip_prefix('=') {
                rest = stripped.trim_start();
            } else {
                continue;
            }
            let mut chars = rest.chars();
            let Some(first) = chars.next() else {
                continue;
            };
            let quote = if first == '"' || first == '\'' {
                Some(first)
            } else {
                None
            };
            let raw_url = if let Some(q) = quote {
                let after = &rest[first.len_utf8()..];
                let Some(end) = after.find(q) else {
                    continue;
                };
                &after[..end]
            } else {
                rest.split_whitespace().next().unwrap_or("")
            };
            let url = decode_html_entities(raw_url.trim());
            let lower_url = url.to_ascii_lowercase();
            if !(lower_url.starts_with("http://")
                || lower_url.starts_with("https://")
                || lower_url.starts_with("ftp://"))
            {
                continue;
            }
            let after_tag = &line[tag_end + 1..];
            let lower_after = &lower[tag_end + 1..];
            let title_raw = if let Some(end_a) = lower_after.find("</a>") {
                &after_tag[..end_a]
            } else {
                ""
            };
            let title = strip_html_tags(title_raw);
            let title = decode_html_entities(title.trim());
            let title_opt = if title.is_empty() { None } else { Some(title.as_str()) };
            if let Ok(changed) = self.conn.execute(
                "INSERT OR IGNORE INTO bookmarks (url, title) VALUES (?1, ?2)",
                rusqlite::params![url, title_opt],
            ) {
                imported += changed;
            }
        }
        imported
    }

    pub fn list_all(&self) -> Vec<(String, Option<String>)> {
        let mut stmt = match self.conn.prepare(
            "SELECT url, title FROM bookmarks ORDER BY id DESC",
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

    pub fn list_records(&self) -> Vec<BookmarkRecord> {
        let mut stmt = match self.conn.prepare(
            "SELECT id, url, title, folder FROM bookmarks
             ORDER BY folder COLLATE NOCASE, COALESCE(title, url) COLLATE NOCASE, id DESC",
        ) {
            Ok(s) => s,
            Err(_) => return Vec::new(),
        };
        let iter = stmt.query_map([], |row| {
            Ok(BookmarkRecord {
                id: row.get::<_, i64>(0)?,
                url: row.get::<_, String>(1)?,
                title: row.get::<_, Option<String>>(2)?,
                folder: row.get::<_, String>(3).unwrap_or_default(),
            })
        });
        match iter {
            Ok(rows) => rows.filter_map(|r| r.ok()).collect(),
            Err(_) => Vec::new(),
        }
    }

    pub fn list_folders(&self) -> Vec<String> {
        let mut stmt = match self.conn.prepare(
            "SELECT name FROM (
                SELECT folder AS name FROM bookmarks WHERE folder <> ''
                UNION
                SELECT name FROM folders WHERE name <> ''
             ) ORDER BY name COLLATE NOCASE",
        ) {
            Ok(s) => s,
            Err(_) => return Vec::new(),
        };
        let iter = stmt.query_map([], |row| row.get::<_, String>(0));
        match iter {
            Ok(rows) => rows.filter_map(|r| r.ok()).collect(),
            Err(_) => Vec::new(),
        }
    }

    /// Экспортирует закладки в Netscape HTML с папками.
    pub fn export_html(&self) -> String {
        let records = self.list_records();
        let mut folders: Vec<String> = Vec::new();
        for rec in &records {
            if !rec.folder.is_empty() && !folders.contains(&rec.folder) {
                folders.push(rec.folder.clone());
            }
        }
        folders.sort_by_key(|f| f.to_lowercase());

        let esc = |s: &str| html_escape(s);
        let mut out = String::from(
            "<!DOCTYPE NETSCAPE-Bookmark-file-1>\n\
             <META HTTP-EQUIV=\"Content-Type\" CONTENT=\"text/html; charset=UTF-8\">\n\
             <TITLE>Bookmarks</TITLE>\n<H1>Bookmarks</H1>\n<DL><p>\n",
        );
        for rec in records.iter().filter(|r| r.folder.is_empty()) {
            let title = rec.title.clone().unwrap_or_else(|| rec.url.clone());
            out.push_str(&format!(
                "    <DT><A HREF=\"{}\">{}</A>\n",
                esc(&rec.url),
                esc(&title)
            ));
        }
        for folder in folders {
            out.push_str(&format!("    <DT><H3>{}</H3>\n    <DL><p>\n", esc(&folder)));
            for rec in records.iter().filter(|r| r.folder == folder) {
                let title = rec.title.clone().unwrap_or_else(|| rec.url.clone());
                out.push_str(&format!(
                    "        <DT><A HREF=\"{}\">{}</A>\n",
                    esc(&rec.url),
                    esc(&title)
                ));
            }
            out.push_str("    </DL><p>\n");
        }
        out.push_str("</DL><p>\n");
        out
    }
}

fn html_escape(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn strip_html_tags(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let mut in_tag = false;
    for ch in value.chars() {
        match ch {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if !in_tag => out.push(ch),
            _ => {}
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn imports_netscape_html() {
        let old_data_dir = std::env::var("SERENGETI_TEST_DATA_DIR").ok();
        let dir = std::env::temp_dir().join(format!("serengeti-bookmarks-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        unsafe {
                std::env::set_var("SERENGETI_TEST_DATA_DIR", &dir);
        }
        let bookmarks = Bookmarks::new().unwrap();
        let html = r#"<DT><A HREF="https://example.com/?a=1&amp;b=2">Example &amp; Co</A>
<DT><A HREF='https://rust-lang.org/'>Rust</A>
<DT><A HREF="javascript:alert(1)">Bad</A>
<DT><A HREF="https://example.com/?a=1&amp;b=2">Duplicate</A>"#;
        assert_eq!(bookmarks.import_html(html), 2);
        let imported = bookmarks.list_all();
        assert_eq!(imported.len(), 2);
        assert!(imported.iter().any(|(url, title)| {
            url == "https://example.com/?a=1&b=2" && title.as_deref() == Some("Example & Co")
        }));
        match old_data_dir {
            Some(data_dir) => unsafe {
                std::env::set_var("SERENGETI_TEST_DATA_DIR", data_dir);
            },
            None => unsafe {
                std::env::remove_var("SERENGETI_TEST_DATA_DIR");
            },
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn stores_folders_and_exports() {
        let old_data_dir = std::env::var("SERENGETI_TEST_DATA_DIR").ok();
        let dir = std::env::temp_dir().join(format!("serengeti-bookmarks-folders-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        unsafe {
                std::env::set_var("SERENGETI_TEST_DATA_DIR", &dir);
        }
        let bookmarks = Bookmarks::new().unwrap();
        assert!(bookmarks.add_record("https://example.com/", Some("Example"), "Работа"));
        assert!(bookmarks.add_record("https://rust-lang.org/", Some("Rust"), ""));
        assert_eq!(bookmarks.list_folders(), vec!["Работа".to_string()]);
        assert_eq!(bookmarks.list_records().len(), 2);
        let exported = bookmarks.export_html();
        assert!(exported.contains("<H3>Работа</H3>"));
        assert!(exported.contains("https://example.com/"));
        bookmarks.rename_folder("Работа", "Учёба");
        assert_eq!(bookmarks.list_folders(), vec!["Учёба".to_string()]);
        bookmarks.delete_folder("Учёба");
        assert!(bookmarks.list_folders().is_empty());
        assert_eq!(bookmarks.list_records().len(), 2);
        match old_data_dir {
            Some(data_dir) => unsafe {
                std::env::set_var("SERENGETI_TEST_DATA_DIR", data_dir);
            },
            None => unsafe {
                std::env::remove_var("SERENGETI_TEST_DATA_DIR");
            },
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}

fn decode_html_entities(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let chars: Vec<char> = value.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '&' {
            if let Some(semi_rel) = chars[i..].iter().position(|c| *c == ';') {
                let end = i + semi_rel;
                let entity: String = chars[i + 1..end].iter().collect();
                let decoded = match entity.as_str() {
                    "amp" => Some('&'),
                    "lt" => Some('<'),
                    "gt" => Some('>'),
                    "quot" => Some('"'),
                    "apos" | "#39" => Some('\''),
                    "nbsp" => Some(' '),
                    _ if entity.starts_with("#x") || entity.starts_with("#X") => {
                        u32::from_str_radix(&entity[2..], 16)
                            .ok()
                            .and_then(char::from_u32)
                    }
                    _ if entity.starts_with('#') => entity[1..]
                        .parse::<u32>()
                        .ok()
                        .and_then(char::from_u32),
                    _ => None,
                };
                if let Some(ch) = decoded {
                    out.push(ch);
                    i = end + 1;
                    continue;
                }
            }
        }
        out.push(chars[i]);
        i += 1;
    }
    out
}
