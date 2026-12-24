# Языки и серверы Veyra

Язык выбирается по имени файла, расширению и shebang. Команда `Set document language…` переопределяет выбор для вкладки. Veyra распознаёт 33 языковых режима от Rust до CMake. Грамматики поставляются в сборке. JSX разделяет грамматику с JavaScript, TSX имеет собственную грамматику, JSONC использует грамматику JSON с комментариями. Поддержка построения Outline зависит от структуры языка.

Veyra ищет серверы среди абсолютных каталогов `PATH`. Профиль может указать свою команду в `[servers]`. Для запуска сервера откройте корень проекта, вызовите `Trust project language tooling…` и введите `trust`. Доверие сохраняется для конкретного канонического пути. Оно также включает команды Run и Test, которые требуют отдельного подтверждения при каждом запуске. Настройки из открытой папки могут влиять на сам сервер после запуска, например через Cargo или Bundler.

## Установка и совместимость

Таблица описывает способы установки от поставщиков. Для нативной проверки сборки нужен сервер, совместимый с установленными SDK и архитектурой. Реальный LSP-сеанс Veyra проверен с rust-analyzer на Linux. Остальные строки описывают обнаружение и команду запуска, а также требования поставщиков.

| Язык | Сервер и установка | Платформы и окружение |
| --- | --- | --- |
| Rust | Управляемая установка Veyra, компонент rustup или выпуск. [rust-analyzer](https://rust-analyzer.github.io/book/installation.html) | Linux, Windows, macOS. Нужен совместимый toolchain и `rust-src` |
| C, C++ | LLVM, системный пакет или standalone-выпуск. [clangd](https://clangd.llvm.org/installation.html) | Linux, Windows, macOS. Для флагов проекта используется compilation database |
| Python | PyPI или npm для BasedPyright, npm для Pyright. [BasedPyright](https://docs.basedpyright.com/latest/installation/command-line-and-language-server/), [Pyright](https://github.com/microsoft/pyright/blob/main/docs/installation.md) | Linux, Windows, macOS с поддерживаемым Python или Node.js |
| JavaScript, TypeScript, JSX, TSX | Пакеты TypeScript и TypeScript Language Server в npm. [Установка и stdio](https://github.com/typescript-language-server/typescript-language-server) | Linux, Windows, macOS с Node.js и версией TypeScript, указанной поставщиком |
| Go | Установка через Go toolchain с выбранным тегом. [gopls](https://go.dev/gopls/) | Linux, Windows, macOS с поддерживаемым Go |
| Lua | Полный архив LuaLS. [LuaLS](https://luals.github.io/wiki/usage/) | Linux, Windows, macOS. Серверу нужны его соседние файлы |
| Java | Архив JDT LS и launcher для своей ОС. [Eclipse JDT LS](https://github.com/eclipse-jdtls/eclipse.jdt.ls) | Linux, Windows, macOS. Выпуски требуют JDK соответствующей версии, текущая ветка upstream указывает Java 25 |
| C# | Пакет Roslyn Language Server через .NET SDK по инструкции upstream. [Roslyn](https://github.com/dotnet/roslyn/tree/main/src/LanguageServer/roslyn-language-server) | Linux, Windows, macOS с совместимым .NET |
| Zig | Дистрибутив ZLS под свою версию Zig. [ZLS](https://github.com/zigtools/zls) | Linux, Windows, macOS. Версии Zig и ZLS должны совпадать по ветке |
| Nix | Системный пакет или flake. [nil](https://github.com/oxalica/nil), [nixd](https://github.com/nix-community/nixd) | Linux и macOS с Nix |
| Bash | Пакет bash-language-server в npm или дистрибутиве. [Bash Language Server](https://github.com/bash-lsp/bash-language-server) | Linux, macOS и Windows с подходящим окружением Bash и Node.js |
| PHP | PHAR или пакет по инструкции PHPactor. [PHPactor](https://phpactor.readthedocs.io/en/master/usage/standalone.html) | Linux, macOS и Windows с PHP. Для PHAR задайте явную команду `["php", "…/phpactor.phar", "language-server"]` |
| Ruby | Gem ruby-lsp. [Ruby LSP](https://shopify.github.io/ruby-lsp/) | Linux, macOS и Windows с подходящими Ruby и Bundler |
| YAML | Пакет yaml-language-server в npm. [YAML Language Server](https://github.com/redhat-developer/yaml-language-server) | Linux, Windows, macOS с версией Node.js из инструкции поставщика |

## Управляемые версии rust-analyzer

```bash
veyra lsp list
veyra lsp install rust-analyzer latest
veyra lsp install rust-analyzer 2026-12-21
veyra lsp pin rust-analyzer 2026-12-21 /path/to/project
veyra lsp pin rust-analyzer system /path/to/project
veyra lsp remove rust-analyzer 2026-12-21
```

В GUI и TUI есть команды установки, выбора версии, просмотра логов и перезапуска. Установка использует HTTPS, официальный выпуск и контрольную сумму SHA-256 из метаданных GitHub. Бинарник хранится в профиле. Установка SDK и запуск скриптов установки из проекта не входят в этот процесс. Опция `lsp_offline = true` отключает загрузки менеджера. Локальные серверы могут использовать свою сеть независимо от этой опции.
