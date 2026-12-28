# Serengeti Browser

Нативный браузер на Rust (GTK4 + WebKitGTK 6).

## Структура проекта

- `src/` — исходный код браузера.
- `templates/` — HTML-шаблоны внутренних страниц (`start_page.html`, `settings.html`, `bookmarks.html`, `history.html`, `downloads.html`). Содержат плейсхолдеры, которые заполняются при генерации страниц.
- `data/` — пользовательские данные (базы SQLite, кеш WebKit и т. п.) и **автоматически сгенерированные** внутренние HTML-страницы. Файлы `data/*.html` создаются из шаблонов `templates/*.html` при работе браузера, поэтому не редактируйте их вручную и не добавляйте в git — вся папка `data/` указана в `.gitignore`.
- `style.css`, `style-dark.css` — темы оформления.
- `backgrounds/`, `icons/`, `logo/` — графические ресурсы.
- `Readability.js` — скрипт для режима чтения.

## Сборка и запуск

```sh
cargo run
```
