# Serengeti Browser

Нативный браузер на Rust (GTK4 + WebKitGTK 6).

## Структура проекта

- `src/` — исходный код браузера.
- `templates/` — HTML-шаблоны внутренних страниц (`start_page.html`, `settings.html`, `bookmarks.html`, `history.html`, `downloads.html`). Содержат плейсхолдеры, которые заполняются при генерации страниц.
- `style.css`, `style-dark.css` — темы оформления.
- `backgrounds/`, `icons/`, `logo/` — графические ресурсы.
- `Readability.js` — скрипт для режима чтения.
- `data/` — устаревшая папка данных внутри репозитория. При первом запуске её содержимое автоматически копируется в `~/.local/share/serengeti` (кроме кеша WebKit); сама папка остаётся как резервная копия и указана в `.gitignore`.

## Где хранятся данные

- Ресурсы приложения (`templates/`, CSS, `icons/`, `backgrounds/`, `logo/`) берутся из `SERENGETI_RESOURCE_DIR`, из `../share/serengeti` рядом с установленным бинарником, из корня проекта при запуске из исходников или из `XDG_DATA_DIRS/serengeti`.
- Пользовательские данные (базы SQLite, сгенерированные HTML-страницы, `dock/`, `downloads/`, `content-filters`, профиль WebKit) хранятся в `~/.local/share/serengeti`.
- Кеш WebKit хранится в `~/.cache/serengeti/webkit-cache`.

## Сборка и запуск

```sh
cargo run
```

Установка ресурсов в `/usr/share/serengeti` позволяет запускать бинарник из любого каталога.
