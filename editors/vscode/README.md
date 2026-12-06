# aoclang (Antigravity IDE / VS Code / Cursor / VSCodium)

Расширение для работы с автономными `.aoc`-файлами, блоками `aoc! { day01 { ... } }` / `aoc! { day01 r#"..."# }` внутри `.rs`-файлов и Markdown-блоками ```` ```aoclang ```` / ```` ```aoc ```` в `.md` / `.mdx`:

- **Подсветка синтаксиса** (`source.aoclang` для `.aoc`, TextMate-инъекция `aoclang.injection` для Rust `aoc!` и `markdown.aoclang.codeblock` для fenced-блоков Markdown ```` ```aoclang ```` / ```` ```aoc ```` и `~~~aoclang` / `~~~aoc`, включая опции мета-строки вроде `snippet`, `compile-error`, `title="..."`): секции `const:`, `common:`, `part1:`, `part2:`, управляющие конструкции (`if`, `elif`, `else`, `match`, `case`, `while`, `for`, `do { ... }`, `return`, `break`, `continue`, `pass`, `assert`, `it`), операторы и конвейеры `|>`, `|?>`, `|>>`, `|?>>`, направления и оси (`NORTH`..`BACK`, `X`, `Y`, `Z`), встроенные типы (`Grid`, `RectIndex`, `Rectangle`, `Box`, `Segment`, `Ray`, `Line`, `Circle`, `Sphere`) и определения/вызовы функций.
- **Конфигурация языка для `.aoc`**: комментарии `//`, автозакрытие скобок и кавычек, сворачивание по отступам и автоотступ после `:`.
- **Мгновенный анализ ошибок в `.aoc`**: при открытии, редактировании и сохранении запускается `aoc check --json --stdin` (из крейта `aoclang-cli`) и ошибки подчёркиваются прямо в редакторе с точными границами токенов.
- **Команды запуска**: кнопка `▶` в заголовке редактора и команды `aoclang: Run .aoc File` / `aoclang: Run .aoc File (Release)`.

## Установка CLI и расширения

1. Установите нативный раннер `aoc` (один раз):

```sh
cargo install --path aoclang-cli
```

2. Соберите `.vsix` и установите расширение (требуется `Python 3.9+`, версия пакета `0.3.1`):

```sh
python3 editors/vscode/install.py
```

Скрипт проверяет JSON грамматик, конфигурацию языка, `extension.js` и XML-манифест, упаковывает расширение во временный `.vsix` и устанавливает его через доступный CLI редактора (`antigravity-ide`, `code`, `code-insiders`, `cursor`, `codium` или `remote-cli/code`).

Дополнительные режимы:
- `python3 editors/vscode/install.py --verify-only` — проверка JSON, XML и `.vsix` без установки (используется в CI);
- `python3 editors/vscode/install.py --allow-headless` — прямая распаковка в `~/.vscode-server/extensions/` при сборке Dev Container без GUI CLI;
- `python3 editors/vscode/install.py /path/to/code` — явный путь к CLI редактора.

После установки перезагрузите окно IDE (`Cmd+Shift+P` → `Developer: Reload Window`).

## Настройки расширения

- `aoclang.cliPath` — явный путь к бинарнику `aoc` (если пусто, ищется в `PATH` и `~/.cargo/bin`).
- `aoclang.diagnostics.enabled` — включить или отключить проверку ошибок на лету для `.aoc`-файлов (по умолчанию `true`).
