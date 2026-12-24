# Xenia Extension API 1

Расширение состоит из локального манифеста `extension.toml` и входного файла. Установщик копирует их в каталог профиля.

```toml
id = "uppercase"
version = "1.0.0"
api = 1
runtime = "lua"
entry = "main.lua"
```

По умолчанию расширение получает пустую строку. Флаг `--read-document` передаёт UTF-8 текущего документа. Флаг `--propose-edit` разрешает предложить замену документа. Ни одно расширение не записывает файл напрямую. В GUI и TUI предложение открывается как diff и ждёт команды `Apply proposal`.

```bash
xenia extension install ./uppercase --read-document --propose-edit
xenia extension list
xenia extension run uppercase sample.txt
xenia extension grant uppercase --read-document
xenia extension remove uppercase
```

`grant` заменяет весь набор разрешений. `run` в CLI возвращает JSON и оставляет рабочий файл без изменений.

## Lua

Расширение должно вернуть таблицу с необязательными строками `message` и `replacement`. `document` содержит входные данные. Окружение предоставляет простые функции языка и библиотеки `math`, `string`, `table` и `utf8`. Прямого доступа к сети, файловой системе, процессам и библиотеке package нет. Память и число инструкций ограничены.

```lua
return {
  message = "Uppercase preview",
  replacement = string.upper(document)
}
```

## WebAssembly

Укажите `runtime = "wasm"` и `entry = "main.wasm"`. Модуль экспортирует `xenia_run: () -> ()` и линейную память `memory`. Хост предоставляет только модуль импортов `xenia`.

| Импорт | Сигнатура | Действие |
| --- | --- | --- |
| `input_len` | `() -> i32` | Длина UTF-8-входа |
| `input_copy` | `(ptr: i32) -> i32` | Записать вход в память гостя, вернуть число байтов |
| `message` | `(ptr: i32, len: i32) -> i32` | Передать сообщение |
| `replace` | `(ptr: i32, len: i32) -> i32` | Предложить замену документа |

Код `-1` означает отсутствие разрешения, неверный диапазон памяти, некорректный UTF-8 или исчерпанный лимит обмена. Память гостя ограничена 16 МиБ. Выполнение ограничено бюджетом инструкций. Xenia не предоставляет WASI и гостевые дескрипторы.

## Категории, версии и отключение

Манифест может задавать `category` и таблицу `dependencies`. Категории `languages`, `themes`, `formatters`, `linters`, `debuggers`, `keymaps`, `productivity` и `ai` описывают назначение пакета. Интерфейс исполнения версии 1 остаётся общим для Lua и WASM.

```toml
category = "formatters"

[dependencies]
my-toolkit = "^1.2"
```

`xenia extension update ./my-extension` заменяет локальный пакет с сохранением выданных разрешений. `xenia extension disable ID` отключает вызов без удаления, `xenia extension enable ID` включает его снова. Зависимости устанавливаются отдельно и проверяются по версии. Установщик отклоняет операции, которые нарушают ограничения зависимых пакетов.

Бинарные WASM-расширения Veyra с пространством импорта `veyra` и экспортом `veyra_run` продолжают работать. Новые расширения могут использовать `xenia` и `xenia_run`.
