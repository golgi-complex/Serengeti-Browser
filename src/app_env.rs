use crate::*;

fn is_resource_root(dir: &std::path::Path) -> bool {
    dir.join("templates").join("start_page.html").is_file()
        && dir.join("style.css").is_file()
        && dir.join("style-dark.css").is_file()
}

fn xdg_resource_root() -> Option<std::path::PathBuf> {
    let dirs = std::env::var_os("XDG_DATA_DIRS")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::path::PathBuf::from("/usr/local/share:/usr/share"));
    for base in std::env::split_paths(&dirs) {
        if base.as_os_str().is_empty() {
            continue;
        }
        let candidate = base.join("serengeti");
        if is_resource_root(&candidate) {
            return Some(candidate);
        }
    }
    None
}

pub(crate) fn resource_root() -> &'static std::path::Path {
    static RESOURCE_ROOT: OnceLock<std::path::PathBuf> = OnceLock::new();
    RESOURCE_ROOT.get_or_init(|| {
        if let Ok(dir) = std::env::var("SERENGETI_RESOURCE_DIR") {
            let candidate = std::path::PathBuf::from(dir);
            if is_resource_root(&candidate) {
                return candidate;
            }
        }

        let exe_dir = std::env::current_exe()
            .ok()
            .and_then(|path| path.parent().map(std::path::Path::to_path_buf));

        if let Some(exe_dir) = exe_dir.as_ref() {
            if let Some(prefix) = exe_dir.parent() {
                let installed = prefix.join("share").join("serengeti");
                if is_resource_root(&installed) {
                    return installed;
                }
            }
            let portable = exe_dir.join("share").join("serengeti");
            if is_resource_root(&portable) {
                return portable;
            }
            for ancestor in exe_dir.ancestors() {
                if is_resource_root(ancestor) {
                    return ancestor.to_path_buf();
                }
            }
        }

        if let Some(installed) = xdg_resource_root() {
            return installed;
        }

        if let Ok(cwd) = std::env::current_dir() {
            for ancestor in cwd.ancestors() {
                if is_resource_root(ancestor) {
                    return ancestor.to_path_buf();
                }
            }
        }

        exe_dir.unwrap_or_else(|| std::path::PathBuf::from("."))
    })
}


pub(crate) fn resource_file(relative: impl AsRef<std::path::Path>) -> std::path::PathBuf {
    resource_root().join(relative)
}


/// Путь к HTML-шаблону внутренней страницы в папке `templates/`.
pub(crate) fn template_file(name: &str) -> std::path::PathBuf {
    resource_file("templates").join(name)
}


/// Папка пользовательских данных (`~/.local/share/serengeti`).
pub(crate) fn user_data_dir() -> std::path::PathBuf {
    static USER_DATA_INIT: OnceLock<()> = OnceLock::new();
    let dir = glib::user_data_dir().join("serengeti");
    USER_DATA_INIT.get_or_init(|| {
        let legacy = resource_file("data");
        if legacy.is_dir() {
            let _ = migrate_legacy_data_from(&legacy, &dir);
        }
    });
    dir
}


/// Папка кеша (`~/.cache/serengeti`).
pub(crate) fn cache_dir() -> std::path::PathBuf {
    glib::user_cache_dir().join("serengeti")
}


fn copy_dir_contents(
    src: &std::path::Path,
    dst: &std::path::Path,
    skip_webkit_cache: bool,
) -> std::io::Result<()> {
    std::fs::create_dir_all(dst)?;
    for entry in std::fs::read_dir(src)? {
        let entry = entry?;
        let name = entry.file_name();
        if skip_webkit_cache && name == "webkit-cache" {
            continue;
        }
        let src_path = entry.path();
        let dst_path = dst.join(&name);
        let file_type = entry.file_type()?;
        if file_type.is_dir() {
            copy_dir_contents(&src_path, &dst_path, false)?;
        } else if file_type.is_file() {
            std::fs::copy(&src_path, &dst_path)?;
        }
    }
    Ok(())
}

fn migrate_legacy_data_from(
    legacy: &std::path::Path,
    new_dir: &std::path::Path,
) -> std::io::Result<bool> {
    if !legacy.is_dir() {
        return Ok(false);
    }
    if new_dir.exists() {
        let mut entries = std::fs::read_dir(new_dir)?;
        if entries.next().is_some() {
            return Ok(false);
        }
    }
    if let (Ok(old_path), Ok(new_path)) = (
        std::fs::canonicalize(legacy),
        std::fs::canonicalize(new_dir),
    ) {
        if old_path == new_path {
            return Ok(false);
        }
    }
    if let Some(parent) = new_dir.parent() {
        std::fs::create_dir_all(parent)?;
    }
    if new_dir.exists() {
        std::fs::remove_dir(new_dir)?;
    }
    if let Err(err) = copy_dir_contents(legacy, new_dir, true) {
        let _ = std::fs::remove_dir_all(new_dir);
        return Err(err);
    }
    Ok(true)
}


pub(crate) fn user_data_file(name: &str) -> std::path::PathBuf {
    user_data_dir().join(name)
}


pub(crate) fn desktop_value(value: &str) -> String {
    value
        .replace('\\', "\\\\")
        .replace('\n', "\\n")
        .replace('\r', "")
        .replace('\t', "\\t")
}


pub(crate) fn desktop_exec_arg(value: &str) -> String {
    let escaped = value.replace('\\', "\\\\").replace('"', "\\\"");
    format!("\"{}\"", escaped)
}


pub(crate) fn dock_shortcut_slug(value: &str) -> String {
    let mut out = String::new();
    for ch in value.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
        } else if !out.is_empty() && !out.ends_with('-') {
            out.push('-');
        }
    }
    let slug = out.trim_matches('-').to_string();
    if slug.is_empty() {
        "site".to_string()
    } else {
        slug
    }
}


/// Создаёт ярлык веб-сайта в папке dock пользовательских данных, устанавливает его
/// в пользовательские приложения и добавляет в избранное GNOME Shell.
pub(crate) fn write_dock_shortcut(
    url: &str,
    name: &str,
) -> Result<(std::path::PathBuf, std::path::PathBuf), String> {
    let parsed = url::Url::parse(url).map_err(|_| "некорректный адрес сайта".to_string())?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return Err("добавить на панель можно только веб-сайт".to_string());
    }
    let host = parsed.host_str().unwrap_or("site");
    let display_name = {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            host.to_string()
        } else {
            trimmed.to_string()
        }
    };
    let exe = std::env::current_exe().map_err(|err| err.to_string())?;
    let file_name = format!("serengeti-{}.desktop", dock_shortcut_slug(host));
    let contents = format!(
        "[Desktop Entry]\nVersion=1.0\nType=Application\nName={}\nComment={}\nExec={} {}\nIcon=web-browser\nTerminal=false\nCategories=Network;WebBrowser;\nStartupWMClass=serengeti\n",
        desktop_value(&display_name),
        desktop_value(url),
        desktop_exec_arg(&exe.to_string_lossy()),
        desktop_exec_arg(url),
    );

    let project_dir = user_data_dir().join("dock");
    std::fs::create_dir_all(&project_dir).map_err(|err| err.to_string())?;
    let project_path = project_dir.join(&file_name);
    std::fs::write(&project_path, &contents).map_err(|err| err.to_string())?;

    let applications_dir = glib::user_data_dir().join("applications");
    std::fs::create_dir_all(&applications_dir).map_err(|err| err.to_string())?;
    let installed_path = applications_dir.join(&file_name);
    std::fs::write(&installed_path, &contents).map_err(|err| err.to_string())?;

    if let Some(source) = gio::SettingsSchemaSource::default() {
        if source.lookup("org.gnome.shell", true).is_some() {
            let shell = gio::Settings::new("org.gnome.shell");
            let mut favorites: Vec<String> = shell
                .strv("favorite-apps")
                .into_iter()
                .map(|item| item.to_string())
                .collect();
            if !favorites.iter().any(|item| item == &file_name) {
                favorites.push(file_name.clone());
                let _ = shell.set_strv("favorite-apps", favorites);
            }
        }
    }

    Ok((project_path, installed_path))
}


pub(crate) fn default_network_session() -> NetworkSession {
    DEFAULT_NETWORK_SESSION.with(|cell| {
        if let Some(session) = cell.borrow().as_ref() {
            return session.clone();
        }
        let data_dir = user_data_dir().join("webkit");
        let cache_dir = cache_dir().join("webkit-cache");
        let _ = std::fs::create_dir_all(&data_dir);
        let _ = std::fs::create_dir_all(&cache_dir);
        let data_dir = data_dir.to_string_lossy().to_string();
        let cache_dir = cache_dir.to_string_lossy().to_string();
        let session = NetworkSession::new(Some(&data_dir), Some(&cache_dir));
        *cell.borrow_mut() = Some(session.clone());
        session
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::TempDir;

    #[test]
    fn recognizes_resource_root() {
        let dir = TempDir::new("resource-root");
        assert!(!is_resource_root(dir.path()));
        std::fs::create_dir_all(dir.path().join("templates")).unwrap();
        std::fs::write(dir.path().join("templates").join("start_page.html"), "").unwrap();
        std::fs::write(dir.path().join("style.css"), "").unwrap();
        assert!(!is_resource_root(dir.path()));
        std::fs::write(dir.path().join("style-dark.css"), "").unwrap();
        assert!(is_resource_root(dir.path()));
    }

    #[test]
    fn migrates_legacy_data_once_and_skips_webkit_cache() {
        let root = TempDir::new("legacy-migration");
        let legacy = root.path().join("legacy");
        let new_dir = root.path().join("new");
        std::fs::create_dir_all(legacy.join("webkit")).unwrap();
        std::fs::create_dir_all(legacy.join("webkit-cache")).unwrap();
        std::fs::write(legacy.join("bookmarks.db"), "legacy-db").unwrap();
        std::fs::write(legacy.join("webkit").join("cookies"), "cookies").unwrap();
        std::fs::write(legacy.join("webkit-cache").join("cache.bin"), "cache").unwrap();

        assert!(migrate_legacy_data_from(&legacy, &new_dir).unwrap());
        assert_eq!(
            std::fs::read_to_string(new_dir.join("bookmarks.db")).unwrap(),
            "legacy-db"
        );
        assert_eq!(
            std::fs::read_to_string(new_dir.join("webkit").join("cookies")).unwrap(),
            "cookies"
        );
        assert!(!new_dir.join("webkit-cache").exists());
        // Legacy directory stays intact as a backup.
        assert!(legacy.join("bookmarks.db").is_file());

        // Existing user data is never overwritten by a repeated migration.
        std::fs::write(new_dir.join("bookmarks.db"), "new-db").unwrap();
        assert!(!migrate_legacy_data_from(&legacy, &new_dir).unwrap());
        assert_eq!(
            std::fs::read_to_string(new_dir.join("bookmarks.db")).unwrap(),
            "new-db"
        );
    }

    #[test]
    fn migration_handles_missing_or_same_directory() {
        let root = TempDir::new("migration-edge");
        let legacy = root.path().join("legacy");
        let new_dir = root.path().join("new");

        assert!(!migrate_legacy_data_from(&legacy, &new_dir).unwrap());
        assert!(!new_dir.exists());

        std::fs::create_dir_all(&legacy).unwrap();
        std::fs::write(legacy.join("settings.db"), "settings").unwrap();
        assert!(!migrate_legacy_data_from(&legacy, &legacy).unwrap());
        assert_eq!(
            std::fs::read_to_string(legacy.join("settings.db")).unwrap(),
            "settings"
        );
    }
}
