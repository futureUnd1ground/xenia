# Xenia

[![Build and test](https://github.com/futureUnd1ground/xenia/actions/workflows/ci.yml/badge.svg)](https://github.com/futureUnd1ground/xenia/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/futureUnd1ground/xenia?include_prereleases&label=release&color=607D49)](https://github.com/futureUnd1ground/xenia/releases)
![Rust](https://img.shields.io/badge/Rust-2024-242522?logo=rust)

**Нативный редактор кода на Rust с общим ядром для GUI и TUI.** Xenia объединяет графический интерфейс GTK 4, терминальный редактор и headless-команды. Основная платформа сейчас — Linux с Wayland и X11.

[Скачать Xenia](https://github.com/futureUnd1ground/xenia/releases/latest) · [Архив Veyra 0.2.0-alpha.1](https://github.com/futureUnd1ground/xenia/releases/tag/v0.2.0-alpha.1) · [Roadmap](ROADMAP.md) · [Совместимость Vim](docs/vim-compatibility.md) · [Языки и серверы](docs/languages.md)

![Xenia GUI с темой Gruvbox Dark, деревом проекта и Outline](docs/screenshots/gruvbox-dark.png)

[Gruvbox Light](docs/screenshots/gruvbox-light.png) · [Выбор темы](docs/screenshots/theme-picker.png)

## Что входит в альфу

- Графитовая тема, настраиваемый акцент, отдельные шрифты интерфейса и кода.
- Дерево проекта, закреплённые вкладки, два направления split, Outline и встроенный терминал.
- 33 языковых режима Tree-sitter, LSP и установка версий rust-analyzer с проверкой SHA-256.
- Поиск по проекту и предпросмотр замены, локальная история, Git, Lua и WASM.

Сборка проверена на Linux. Полная нативная проверка Windows и macOS остаётся в [roadmap](ROADMAP.md).

## Готовые сборки

[Windows x64](https://github.com/futureUnd1ground/xenia/releases/latest/download/xenia-windows-x86_64.zip) · [Linux x64](https://github.com/futureUnd1ground/xenia/releases/latest/download/xenia-linux-x86_64.tar.gz) · [Все архивы и статус macOS](https://github.com/futureUnd1ground/xenia/releases/latest) · [Теги версий](https://github.com/futureUnd1ground/xenia/tags)

| Платформа | Архив и запуск |
| --- | --- |
| Windows 10/11 x64 | Распакуйте `xenia-windows-x86_64.zip` целиком и запустите `xenia.exe`. DLL находятся в архиве. |
| macOS 15+ Apple Silicon | Выберите `xenia-macos-arm64.tar.gz`, установите GTK 4 через `brew install gtk4`, выполните `./xenia`. |
| macOS 15+ Intel | Выберите `xenia-macos-x86_64.tar.gz` и установите GTK 4 через Homebrew для Intel. |
| Linux x86-64 | Распакуйте `xenia-linux-x86_64.tar.gz`, установите GTK 4 и выполните `./xenia`. |

Для TUI добавьте `--tui`. Архивы macOS содержат CLI-бинарник с GUI, который запускается из терминала. Сборки Windows и macOS выпускаются без подписи издателя.

## Запуск

На Arch Linux нужны GTK 4, pkg-config, компилятор C для зависимостей Rust и актуальный stable Rust. На macOS зависимости доступны через Homebrew (`brew install gtk4 pkgconf`). На Windows используется среда MSYS2 UCRT64 с GTK 4, GCC, pkgconf и Rust-таргет `x86_64-pc-windows-gnu`. Точный набор пакетов и параметры компоновки перечислены в [CI](.github/workflows/ci.yml).

```bash
cargo build --release --locked -p xenia-cli
target/release/xenia .
target/release/xenia --tui src/main.rs
target/release/xenia --headless info Cargo.toml
```

Второй пример принимает путь к любому UTF-8-файлу. Для сборки только TUI и headless используйте `--no-default-features`. На Linux GTK сам выбирает Wayland или X11. Бэкенд можно задать переменной `GDK_BACKEND`. GTK и системные шрифты остаются зависимостями обычных сборок Linux и macOS.

## Темы и внешний вид

В палитре команд выберите **Choose color theme** (`theme-picker`). Стрелки сразу показывают выбранную тему, **Enter** сохраняет её, **Esc** возвращает прежний вид. Доступны 19 тем. Graphite, Slate, Monokai Dimmed, Paper, Abyss, Aurora, Ember, Iris, Frost, Sand и Ink, а также Gruvbox Dark и Light, Nord, Tokyo Night, Catppuccin Mocha, Rosé Pine и Solarized Dark и Light.

Палитры адаптированы к цветовым ролям Xenia. Источники: [Gruvbox](https://github.com/morhetz/gruvbox), [Nord](https://www.nordtheme.com/docs/colors-and-palettes/), [Tokyo Night](https://github.com/folke/tokyonight.nvim), [Catppuccin](https://catppuccin.com/palette/), [Rosé Pine](https://rosepinetheme.com/palette/) и [Solarized](https://ethanschoonover.com/solarized/).

**Customize appearance** открывает настройки плотности, иконок, межстрочного интервала и номеров строк. **Customize colors** позволяет выбрать цвет из образцов или ввести свой `#RRGGBB`. Сброс отдельного цвета возвращает значение текущей темы. Цвета, подсветка строки и номера строк действуют в GUI и TUI. Плотность, межстрочный интервал и стиль векторных иконок действуют в GUI.

```toml
[appearance]
theme = "abyss"
accent = "#84C2F3"
icons = "solid"           # outline | bold | solid
file_icons = "colored"    # plain | symbols | colored
density = "compact"       # compact | standard | roomy
line_numbers = "relative" # absolute | relative | hidden
line_padding = 4
highlight_line = true

[appearance.colors]
keyword = "#C4AFF2"
selection = "#30445C"
```

## Проекты и папки

Откройте папку значком рядом с **Project**, через **Open project folder** в палитре или сочетанием `Ctrl+Alt+Shift+O` в GUI. В выборе папки **Tab** переходит к выбранной папке, **Enter** открывает её как проект. Меню имени проекта показывает недавние проекты и действие **Close current project**.

Один щелчок по папке разворачивает её в дереве, двойной делает её текущей папкой проводника. Стрелки над деревом ведут назад, вперёд и на уровень выше внутри проекта. Чтобы сделать вложенную папку новым корнем, используйте **Open as project** в контекстном меню. В TUI выберите дерево через `Shift+F6`, затем используйте `→` или `Enter` для входа в папку, `Space` для раскрытия и `Backspace` для перехода выше.

При закрытии или смене проекта открытые вкладки, несохранённый текст и терминалы остаются доступны. Корень определяет дерево, поиск по проекту и автоматически предложенные команды запуска.

## Терминал и запуск

`F12` открывает терминал или возвращает фокус редактору. `F5` запускает обнаруженную команду проекта, `F7` запускает тесты. В Vim доступны команды `:terminal`, `:run` и `:test`. Для обнаруженного запуска Xenia показывает команду и ждёт ввода `run` в доверенном проекте.

Задача выполняется в отдельном PTY с интерактивным вводом, живым выводом и итоговым статусом. `Ctrl+C` в панели Task прерывает программу. `F10` переключает Shell и Task, сохраняя оболочку и последний вывод. В GUI эти панели также доступны в доке Terminal.

## Управление

| Действие | Клавиши |
| --- | --- |
| Палитра | Ctrl+Shift+P в GUI, F1 в TUI |
| Файлы проекта | Ctrl+P |
| Открыть путь | Ctrl+O в стандартном режиме, `:e` в Vim |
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

`xenia --profile work profile path` печатает каталог профиля. Создайте `config.toml` в этом каталоге. `XENIA_HOME` переопределяет корень всех профилей. При первом запуске Xenia переносит стандартный каталог Veyra целиком вместе с историей, восстановлением и расширениями. Если каталог Xenia уже есть, отдельный профиль переносится только при отсутствии одноимённого профиля Xenia. Явно заданный `VEYRA_HOME` поддерживается как старое имя переменной.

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

Xenia перечитывает настройки после изменения файла. Автовосстановление записывает изменённые вкладки в профиль. `auto_save = true` дополнительно сохраняет открытые рабочие файлы на диск. При внешнем изменении Xenia сохраняет буфер в памяти и предлагает выбрать другой путь. `--no-restore` начинает запуск с чистого сеанса.

## LSP, DAP и AI

В сборку входят грамматики 33 языковых режимов. Языковые серверы обнаруживаются в системе или задаются в профиле. Прежде чем запускать LSP, вызовите `Trust project language tooling…` для текущего проекта и введите `trust`. Управляемый менеджер устанавливает rust-analyzer в профиль. Debug adapters задаются отдельно. Для отладки укажите исполняемый файл с отладочной информацией в `Debug executable…`. Команды `Debug next`, `Debug continue`, `Debug scopes` и `Debug variables` работают через DAP.

AI использует совместимый с Ollama локальный HTTP endpoint. Plan и Analyze из палитры создают вкладку с результатом. Build показывает diff текущего файла и ждёт отдельного действия `Apply proposal`. Изменения попадают в историю отмены и сохраняются по обычной команде. Предложенные модели команды остаются текстом для просмотра. Xenia не отправляет обязательную телеметрию.

## CLI и документация

```text
xenia --headless cat PATH
xenia --headless info PATH
xenia --headless replace START_BYTE END_BYTE TEXT PATH
xenia project info [PATH]
xenia project files [PATH]
xenia --profile work extension list
xenia --profile work extension install ./my-extension --read-document --propose-edit
```

[Архитектура и форматы данных](docs/architecture.md) · [API расширений](docs/extensions.md) · [Тесты и производительность](docs/performance.md)
