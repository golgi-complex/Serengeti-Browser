use crate::*;

pub(crate) fn project_root() -> &'static std::path::Path {
    static PROJECT_ROOT: OnceLock<std::path::PathBuf> = OnceLock::new();
    PROJECT_ROOT.get_or_init(|| {
        let is_project_root = |dir: &std::path::Path| {
            dir.join("templates").join("start_page.html").is_file()
                && dir.join("style.css").is_file()
                && dir.join("style-dark.css").is_file()
        };

        if let Ok(exe) = std::env::current_exe() {
            let mut dir = exe.parent().map(std::path::Path::to_path_buf);
            while let Some(current) = dir {
                if is_project_root(&current) {
                    return current;
                }
                dir = current.parent().map(std::path::Path::to_path_buf);
            }
        }

        if let Ok(cwd) = std::env::current_dir() {
            let mut current = cwd;
            loop {
                if is_project_root(&current) {
                    return current;
                }
                match current.parent() {
                    Some(parent) => current = parent.to_path_buf(),
                    None => break,
                }
            }
        }

        std::env::current_exe()
            .ok()
            .and_then(|path| path.parent().map(std::path::Path::to_path_buf))
            .unwrap_or_else(|| std::path::PathBuf::from("."))
    })
}


pub(crate) fn project_file(relative: impl AsRef<std::path::Path>) -> std::path::PathBuf {
    project_root().join(relative)
}


/// Путь к HTML-шаблону внутренней страницы в папке `templates/`.
pub(crate) fn template_file(name: &str) -> std::path::PathBuf {
    project_file("templates").join(name)
}


/// Папка пользовательских данных внутри проекта.
pub(crate) fn user_data_dir() -> std::path::PathBuf {
    #[cfg(test)]
    if let Ok(dir) = std::env::var("SERENGETI_TEST_DATA_DIR") {
        if !dir.trim().is_empty() {
            return std::path::PathBuf::from(dir);
        }
    }
    project_file("data")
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


/// Создаёт ярлык веб-сайта в папке data/dock проекта, устанавливает его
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
        let cache_dir = user_data_dir().join("webkit-cache");
        let _ = std::fs::create_dir_all(&data_dir);
        let _ = std::fs::create_dir_all(&cache_dir);
        let data_dir = data_dir.to_string_lossy().to_string();
        let cache_dir = cache_dir.to_string_lossy().to_string();
        let session = NetworkSession::new(Some(&data_dir), Some(&cache_dir));
        *cell.borrow_mut() = Some(session.clone());
        session
    })
}
