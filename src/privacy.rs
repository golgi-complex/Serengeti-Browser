use rusqlite::{params, Connection};
use std::io::{Read, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::OnceLock;
use std::time::Duration;

/// Домены известных рекламных и аналитических трекеров.
pub const TRACKER_DOMAINS: &[&str] = &[
    "doubleclick.net",
    "googlesyndication.com",
    "google-analytics.com",
    "googletagmanager.com",
    "googleadservices.com",
    "facebook.net",
    "connect.facebook.net",
    "scorecardresearch.com",
    "quantserve.com",
    "criteo.com",
    "taboola.com",
    "outbrain.com",
    "hotjar.com",
    "mc.yandex.ru",
    "an.yandex.ru",
];

pub fn is_tracker_host(host: &str) -> bool {
    let host = host.trim_end_matches('.').to_ascii_lowercase();
    TRACKER_DOMAINS.iter().any(|domain| {
        host == *domain || host.ends_with(&format!(".{}", domain))
    })
}

pub fn tracker_host_from_uri(uri: &str) -> Option<String> {
    let parsed = url::Url::parse(uri).ok()?;
    let host = parsed.host_str()?.to_ascii_lowercase();
    if is_tracker_host(&host) {
        Some(host)
    } else {
        None
    }
}

#[derive(Clone, Debug, Default)]
pub struct PrivacySummary {
    pub blocked: i64,
    pub percent: i64,
    pub top_tracker: Option<String>,
}

fn db_path() -> PathBuf {
    crate::user_data_file("privacy.db")
}

fn ensure_schema(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS tracker_stats (
            day TEXT NOT NULL,
            site TEXT NOT NULL,
            tracker TEXT NOT NULL,
            hits INTEGER NOT NULL DEFAULT 0,
            PRIMARY KEY (day, site, tracker)
        );
        CREATE TABLE IF NOT EXISTS site_visits (
            day TEXT NOT NULL,
            site TEXT NOT NULL,
            hits INTEGER NOT NULL DEFAULT 0,
            PRIMARY KEY (day, site)
        );",
    )
}

fn open_db() -> Option<Connection> {
    let path = db_path();
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let conn = Connection::open(path).ok()?;
    ensure_schema(&conn).ok()?;
    Some(conn)
}

fn record_tracker_hit_conn(conn: &Connection, site: &str, tracker: &str) {
    let _ = ensure_schema(conn);
    let _ = conn.execute(
        "DELETE FROM tracker_stats WHERE day < date('now', '-30 days')",
        [],
    );
    let _ = conn.execute(
        "INSERT INTO tracker_stats (day, site, tracker, hits)
         VALUES (date('now'), ?1, ?2, 1)
         ON CONFLICT(day, site, tracker) DO UPDATE SET hits = hits + 1",
        params![site.to_ascii_lowercase(), tracker.to_ascii_lowercase()],
    );
}

pub fn record_tracker_hit(site: &str, tracker: &str) {
    let Some(conn) = open_db() else {
        return;
    };
    record_tracker_hit_conn(&conn, site, tracker);
}

fn record_site_visit_conn(conn: &Connection, site: &str) {
    let _ = ensure_schema(conn);
    let _ = conn.execute(
        "DELETE FROM site_visits WHERE day < date('now', '-30 days')",
        [],
    );
    let _ = conn.execute(
        "INSERT OR IGNORE INTO site_visits (day, site, hits) VALUES (date('now'), ?1, 1)",
        params![site.to_ascii_lowercase()],
    );
}

pub fn record_site_visit(site: &str) {
    let Some(conn) = open_db() else {
        return;
    };
    record_site_visit_conn(&conn, site);
}

fn summary_conn(conn: &Connection, days: i64) -> PrivacySummary {
    let _ = ensure_schema(conn);
    let since = format!("-{} days", (days - 1).max(0));
    let blocked: i64 = conn
        .query_row(
            "SELECT COALESCE(SUM(hits), 0) FROM tracker_stats WHERE day >= date('now', ?1)",
            params![since],
            |row| row.get(0),
        )
        .unwrap_or(0);
    let sites_with_trackers: i64 = conn
        .query_row(
            "SELECT COUNT(DISTINCT site) FROM tracker_stats WHERE day >= date('now', ?1)",
            params![since],
            |row| row.get(0),
        )
        .unwrap_or(0);
    let total_sites: i64 = conn
        .query_row(
            "SELECT COUNT(DISTINCT site) FROM site_visits WHERE day >= date('now', ?1)",
            params![since],
            |row| row.get(0),
        )
        .unwrap_or(0);
    let top_tracker = conn
        .query_row(
            "SELECT tracker, SUM(hits) AS total
             FROM tracker_stats
             WHERE day >= date('now', ?1)
             GROUP BY tracker
             ORDER BY total DESC, tracker ASC
             LIMIT 1",
            params![since],
            |row| row.get::<_, String>(0),
        )
        .ok();
    let percent = if total_sites > 0 {
        ((sites_with_trackers * 100) / total_sites).clamp(0, 100)
    } else {
        0
    };
    PrivacySummary {
        blocked,
        percent,
        top_tracker,
    }
}

pub fn summary_last_days(days: i64) -> PrivacySummary {
    let Some(conn) = open_db() else {
        return PrivacySummary::default();
    };
    summary_conn(&conn, days)
}

static PROXY_PORT: OnceLock<Option<u16>> = OnceLock::new();

/// Запускает один локальный HTTP-прокси на 127.0.0.1 и возвращает его порт.
pub fn ensure_tracker_proxy() -> Option<u16> {
    *PROXY_PORT.get_or_init(|| {
        let listener = TcpListener::bind(("127.0.0.1", 0)).ok()?;
        let port = listener.local_addr().ok()?.port();
        std::thread::Builder::new()
            .name("serengeti-tracker-proxy".to_string())
            .spawn(move || {
                for stream in listener.incoming().flatten() {
                    let _ = std::thread::Builder::new()
                        .name("serengeti-proxy-client".to_string())
                        .spawn(move || {
                            let _ = handle_proxy_client(stream);
                        });
                }
            })
            .ok()?;
        Some(port)
    })
}

fn authority_host(authority: &str) -> &str {
    let authority = authority.trim();
    if let Some(rest) = authority.strip_prefix('[') {
        return rest.split(']').next().unwrap_or(rest);
    }
    authority.split(':').next().unwrap_or(authority)
}

fn authority_port(authority: &str) -> Option<u16> {
    let authority = authority.trim();
    if authority.starts_with('[') {
        return authority
            .split("]:")
            .nth(1)
            .and_then(|port| port.parse().ok());
    }
    authority.rsplit_once(':').and_then(|(_, port)| port.parse().ok())
}

fn write_forbidden(stream: &mut TcpStream) {
    let _ = stream.write_all(
        b"HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
    );
}

fn copy_client_to_server(mut client: TcpStream, mut upstream: TcpStream) {
    let _ = std::io::copy(&mut client, &mut upstream);
    let _ = upstream.shutdown(Shutdown::Write);
}

fn handle_proxy_client(mut client: TcpStream) -> std::io::Result<()> {
    let _ = client.set_read_timeout(Some(Duration::from_secs(20)));
    let _ = client.set_write_timeout(Some(Duration::from_secs(20)));
    let mut buffer = Vec::with_capacity(8192);
    let mut temp = [0u8; 4096];
    loop {
        let read = match client.read(&mut temp) {
            Ok(0) | Err(_) => return Ok(()),
            Ok(read) => read,
        };
        buffer.extend_from_slice(&temp[..read]);
        if buffer.windows(4).any(|window| window == b"\r\n\r\n") || buffer.len() > 64 * 1024 {
            break;
        }
    }
    let header_end = buffer
        .windows(4)
        .position(|window| window == b"\r\n\r\n")
        .map(|position| position + 4)
        .unwrap_or(buffer.len());
    let head = String::from_utf8_lossy(&buffer[..header_end]).to_string();
    let mut lines = head.split("\r\n");
    let request_line = lines.next().unwrap_or_default();
    let parts: Vec<&str> = request_line.split_whitespace().collect();
    if parts.len() < 2 {
        write_forbidden(&mut client);
        return Ok(());
    }
    let method = parts[0];
    let target = parts[1];
    let version = parts.get(2).copied().unwrap_or("HTTP/1.1");

    if method.eq_ignore_ascii_case("CONNECT") {
        let host = authority_host(target).to_ascii_lowercase();
        if is_tracker_host(&host) {
            write_forbidden(&mut client);
            return Ok(());
        }
        let mut upstream = match TcpStream::connect(target) {
            Ok(stream) => stream,
            Err(_) => {
                let _ = client.write_all(
                    b"HTTP/1.1 502 Bad Gateway\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                );
                return Ok(());
            }
        };
        client.write_all(b"HTTP/1.1 200 Connection Established\r\n\r\n")?;
        if buffer.len() > header_end {
            upstream.write_all(&buffer[header_end..])?;
        }
        let _ = client.set_read_timeout(None);
        let _ = client.set_write_timeout(None);
        let _ = upstream.set_read_timeout(None);
        let _ = upstream.set_write_timeout(None);
        let client_reader = client.try_clone()?;
        let upstream_writer = upstream.try_clone()?;
        let uplink = std::thread::spawn(move || {
            copy_client_to_server(client_reader, upstream_writer);
        });
        let mut upstream_reader = upstream;
        let _ = std::io::copy(&mut upstream_reader, &mut client);
        let _ = client.shutdown(Shutdown::Both);
        let _ = upstream_reader.shutdown(Shutdown::Both);
        let _ = uplink.join();
        return Ok(());
    }

    let (host, port, path) = if let Ok(parsed) = url::Url::parse(target) {
        if parsed.scheme() == "http" {
            let host = parsed.host_str().unwrap_or_default().to_string();
            let port = parsed.port().unwrap_or(80);
            let mut path = parsed.path().to_string();
            if path.is_empty() {
                path.push('/');
            }
            if let Some(query) = parsed.query() {
                path.push('?');
                path.push_str(query);
            }
            (host, port, path)
        } else {
            write_forbidden(&mut client);
            return Ok(());
        }
    } else {
        let host_header = head
            .lines()
            .skip(1)
            .find_map(|line| {
                let (key, value) = line.split_once(':')?;
                if key.eq_ignore_ascii_case("host") {
                    Some(value.trim())
                } else {
                    None
                }
            })
            .unwrap_or_default();
        let host = authority_host(host_header).to_string();
        let port = authority_port(host_header).unwrap_or(80);
        (host, port, target.to_string())
    };
    if host.is_empty() || is_tracker_host(&host) {
        write_forbidden(&mut client);
        return Ok(());
    }
    let mut upstream = match TcpStream::connect(format!("{}:{}", host, port)) {
        Ok(stream) => stream,
        Err(_) => {
            let _ = client.write_all(
                b"HTTP/1.1 502 Bad Gateway\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
            );
            return Ok(());
        }
    };
    let mut forwarded = String::new();
    forwarded.push_str(&format!("{} {} {}\r\n", method, path, version));
    let mut wrote_connection = false;
    for line in lines {
        if line.is_empty() {
            continue;
        }
        let lower = line.to_ascii_lowercase();
        if lower.starts_with("proxy-connection:") {
            continue;
        }
        if lower.starts_with("connection:") {
            if !wrote_connection {
                forwarded.push_str("Connection: close\r\n");
                wrote_connection = true;
            }
            continue;
        }
        forwarded.push_str(line);
        forwarded.push_str("\r\n");
    }
    if !wrote_connection {
        forwarded.push_str("Connection: close\r\n");
    }
    forwarded.push_str("\r\n");
    upstream.write_all(forwarded.as_bytes())?;
    if buffer.len() > header_end {
        upstream.write_all(&buffer[header_end..])?;
    }
    let _ = client.set_read_timeout(None);
    let _ = client.set_write_timeout(None);
    let client_reader = client.try_clone()?;
    let upstream_writer = upstream.try_clone()?;
    let uplink = std::thread::spawn(move || {
        copy_client_to_server(client_reader, upstream_writer);
    });
    let mut upstream_reader = upstream;
    let _ = std::io::copy(&mut upstream_reader, &mut client);
    let _ = client.shutdown(Shutdown::Both);
    let _ = upstream_reader.shutdown(Shutdown::Both);
    let _ = uplink.join();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tracker_matching_and_summary() {
        assert!(is_tracker_host("doubleclick.net"));
        assert!(is_tracker_host("stats.g.doubleclick.net"));
        assert!(is_tracker_host("mc.yandex.ru"));
        assert!(!is_tracker_host("example.com"));
        assert_eq!(
            tracker_host_from_uri("https://google-analytics.com/collect").as_deref(),
            Some("google-analytics.com")
        );

        let conn = Connection::open_in_memory().unwrap();
        record_site_visit_conn(&conn, "example.com");
        record_site_visit_conn(&conn, "example.com");
        record_site_visit_conn(&conn, "news.example");
        record_tracker_hit_conn(&conn, "example.com", "doubleclick.net");
        record_tracker_hit_conn(&conn, "example.com", "doubleclick.net");
        record_tracker_hit_conn(&conn, "news.example", "google-analytics.com");
        let summary = summary_conn(&conn, 30);
        assert_eq!(summary.blocked, 3);
        assert_eq!(summary.percent, 100);
        assert_eq!(summary.top_tracker.as_deref(), Some("doubleclick.net"));
    }

    #[test]
    fn empty_summary_has_zero_percent() {
        let conn = Connection::open_in_memory().unwrap();
        let summary = summary_conn(&conn, 30);
        assert_eq!(summary.blocked, 0);
        assert_eq!(summary.percent, 0);
        assert!(summary.top_tracker.is_none());

        record_site_visit_conn(&conn, "example.com");
        let summary = summary_conn(&conn, 30);
        assert_eq!(summary.blocked, 0);
        assert_eq!(summary.percent, 0);
        assert!(summary.top_tracker.is_none());
    }
}
