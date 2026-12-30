#!/usr/bin/env sh
# Запуск release-сборки Serengeti WebKit с правильным каталогом ресурсов.
# Дополнительные флаги можно передать через переменные окружения, например:
#   WEBKIT_DISABLE_DMABUF_RENDERER=1 scripts/serengeti-webkit.sh
#   SERENGETI_BACKDROP=off scripts/serengeti-webkit.sh
#   GDK_BACKEND=x11 scripts/serengeti-webkit.sh
set -eu
DIR="$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)"
export SERENGETI_RESOURCE_DIR="${SERENGETI_RESOURCE_DIR:-$DIR}"
BIN="$DIR/target/release/serengeti"
if [ ! -x "$BIN" ]; then
  echo "Бинарник не найден: $BIN. Соберите его командой: cargo build --release" >&2
  exit 1
fi
exec "$BIN" "$@"
