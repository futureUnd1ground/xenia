# Veyra

[![Build and test](https://github.com/futureUnd1ground/veyra/actions/workflows/ci.yml/badge.svg)](https://github.com/futureUnd1ground/veyra/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/futureUnd1ground/veyra?include_prereleases&label=release&color=607D49)](https://github.com/futureUnd1ground/veyra/releases)
![Rust](https://img.shields.io/badge/Rust-2024-242522?logo=rust)

**Нативный редактор кода на Rust с общим ядром для GUI и TUI.** Veyra объединяет графический интерфейс GTK 4, терминальный редактор и headless-команды. Основная платформа сейчас — Linux с Wayland и X11.

[Скачать 0.2.0-alpha.1 для Linux x86-64](https://github.com/futureUnd1ground/veyra/releases/tag/v0.2.0-alpha.1) · [Roadmap](ROADMAP.md) · [Языки и серверы](docs/languages.md)

![Veyra GUI с деревом проекта, Outline и выводом cargo check](docs/screenshots/gui-linux.png)

<details>
<summary>Терминальный интерфейс и настройки</summary>

![Veyra TUI с меню команд Space](docs/screenshots/tui-linux.png)

![Графический редактор настроек Veyra](docs/screenshots/settings-linux.png)

</details>

## Что входит в альфу

- Графитовая тема, настраиваемый акцент, отдельные шрифты интерфейса и кода.
- Дерево проекта, закреплённые вкладки, два направления split, Outline и встроенный терминал.
- 33 языковых режима Tree-sitter, LSP и установка версий rust-analyzer с проверкой SHA-256.
- Поиск по проекту и предпросмотр замены, локальная история, Git, Lua и WASM.

Сборка проверена на Linux. Полная нативная проверка Windows и macOS остаётся в [roadmap](ROADMAP.md).

## Запуск

На Arch Linux нужны GTK 4, pkg-config, компилятор C для зависимостей Rust и актуальный stable Rust. На macOS зависимости доступны через Homebrew (`brew install gtk4 pkgconf`). На Windows используется среда MSYS2 UCRT64 с GTK 4, GCC, pkgconf и Rust-таргет `x86_64-pc-windows-gnu`. Точный набор пакетов и параметры компоновки перечислены в [CI](.github/workflows/ci.yml).

```bash
cargo build --release --locked -p veyra-cli
target/release/veyra .
target/release/veyra --tui src/main.rs
target/release/veyra --headless info Cargo.toml
```

Второй пример принимает путь к любому UTF-8-файлу. Для сборки только TUI и headless используйте `--no-default-features`. На Linux GTK сам выбирает Wayland или X11. Бэкенд можно задать переменной `GDK_BACKEND`. GTK и системные шрифты остаются зависимостями обычных сборок Linux и macOS.

## Управление

| Действие | Клавиши |
| --- | --- |
| Палитра | Ctrl+Shift+P в GUI, F1 в TUI |
| Файлы проекта | Ctrl+P |
| Открыть путь | Ctrl+O |
| Сохранить / сохранить как | Ctrl+S / Ctrl+Shift+S |
| Поиск / следующее совпадение | Ctrl+F / F3 |
| Разделить область / переключить область | Ctrl+\ / F6 |
| Следующая вкладка / закрыть вкладку | Ctrl+Tab / Ctrl+W |
| Панель проекта / фокус | Ctrl+B / F11 |
| Курсор на соседней строке | Ctrl+Alt+↑ / Ctrl+Alt+↓ |
| Свернуть блок с отступом | Ctrl+L |
| Записать / воспроизвести макрос | F8 / F9 |
| Терминал / переключить фокус терминала | Ctrl+` / F12 |
| Определение / ссылки / переименование | F2 / Shift+F2 / F4 |

В палитре доступны Git status, diff, staging, диагностика, форматирование, команды отладчика и расширения. В TUI часть сочетаний зависит от терминала и раскладки. Палитра даёт доступ к тем же действиям. В Vim есть Normal, Insert, Visual, Command и меню Space. Helix Mode поддерживает базовые действия с выделением, а Emacs Mode — перемещения, mark, kill/yank и поиск. В палитре есть `Edit keyboard shortcuts…`. TOML поддерживает последовательности и префиксы контекста `editor:`, `terminal:`, `normal:`, `select:`.

## Рабочее пространство

- Открытая папка индексируется с учётом правил игнорирования. Недавние корни доступны через `Switch workspace…`.
- Правая кнопка на вкладке открывает закрепление и перенос. Разделитель можно перетаскивать мышью. `Shift+F6` переносит клавиатурный фокус, а `Ctrl+Shift+↑/↓` меняет размер панели в фокусе.
- `Ctrl+Shift+F` открывает поиск по строкам проекта с регулярным выражением. Замена по проекту сначала показывает diff. `Apply workspace replacement preview` применяет его к буферам, а `Save open modified files` записывает файлы.
- `Browse local file history…` показывает предыдущие сохранения небольших файлов. `Compare active buffer with disk` помогает разобрать изменение файла другой программой.
- `Preview Markdown` создаёт вкладку для просмотра. PNG, JPEG, GIF и WebP открываются как изображения. GIF отображается первым кадром.

## Профили

`veyra --profile work profile path` печатает каталог профиля. Создайте `config.toml` в этом каталоге. `VEYRA_HOME` переопределяет корень всех профилей.

```toml
mode = "vim"
font_size = 15
tab_width = 4
sidebar = true
sidebar_width = 234
terminal_rows = 10
local_history = true
recovery_seconds = 12
auto_save = false
ai_model = "qwen2.5-coder:7b"
ai_endpoint = "http://127.0.0.1:11434"

[appearance]
theme = "graphite"
accent = ""
interface_font = "system-ui"
editor_font = "JetBrains Mono, Fira Code, Monospace"
ligatures = true
reduced_motion = false

[keymap]
"ctrl+shift+l" = "format"

[servers]
rust = ["rust-analyzer"]
python = ["pyright-langserver", "--stdio"]

[adapters]
default = ["gdb", "-i", "dap"]
```

Veyra перечитывает настройки после изменения файла. Автовосстановление записывает изменённые вкладки в профиль. `auto_save = true` дополнительно сохраняет открытые рабочие файлы на диск. При внешнем изменении Veyra сохраняет буфер в памяти и предлагает выбрать другой путь. `--no-restore` начинает запуск с чистого сеанса.

## LSP, DAP и AI

В сборку входят грамматики 33 языковых режимов. Языковые серверы обнаруживаются в системе или задаются в профиле. Прежде чем запускать LSP, вызовите `Trust project language tooling…` для текущего проекта и введите `trust`. Управляемый менеджер устанавливает rust-analyzer в профиль. Debug adapters задаются отдельно. Для отладки укажите исполняемый файл с отладочной информацией в `Debug executable…`. Команды `Debug next`, `Debug continue`, `Debug scopes` и `Debug variables` работают через DAP.

AI использует совместимый с Ollama локальный HTTP endpoint. Chat, Plan и Analyze создают вкладку с ответом. Build показывает diff текущего файла и ждёт отдельного действия `Apply proposal`. Изменения попадают в историю отмены и сохраняются по обычной команде. Предложенные модели команды остаются текстом для просмотра. Veyra не отправляет обязательную телеметрию.

## CLI и документация

```text
veyra --headless cat PATH
veyra --headless info PATH
veyra --headless replace START_BYTE END_BYTE TEXT PATH
veyra project info [PATH]
veyra project files [PATH]
veyra --profile work extension list
veyra --profile work extension install ./my-extension --read-document --propose-edit
```

[Архитектура и форматы данных](docs/architecture.md) · [API расширений](docs/extensions.md) · [Тесты и производительность](docs/performance.md)
