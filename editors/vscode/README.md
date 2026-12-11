# aoclang (Antigravity IDE / VS Code / Cursor / VSCodium)

Расширение для работы с автономными `.aoc`-файлами (профили `core`, `no_std`, `aoc`), блоками `aoc! { ... }`, `program! { ... }`, `module! { ... }`, `tests! { ... }` внутри `.rs`-файлов и Markdown-блоками ```` ```aoclang ```` / ```` ```aoc ```` в `.md` / `.mdx`:

- **Языковой сервер `aoclang-lsp` (stdio JSON-RPC 2.0)**:
  - Мгновенная диагностика ошибок с точными границами токенов для `.aoc` и `.rs`-блоков (`aoc!`, `program!`, `module!`, `tests!`).
  - **Hover**: выведенные и объявленные типы, сигнатуры функций/структур/перечислений, документация встроенных функций и ключевых слов.
  - **Автодополнение (Completion)**: встроенные функции по профилю (`Core` / `NoStd` / `Aoc`), локальные и импортированные `pub`-символы, поля и методы структур/коллекций/`Bytes`/`Result`, пути `rust::...` из кэшированных метаданных.
  - **Переход к определению (Go to Definition)**: локальные `import ./foo` и `../shared`, функции/структуры/перечисления/константы/переменные, пути `rust::...` при наличии исходников крейта.
  - **Автоматический fallback**: если бинарник `aoclang-lsp` не установлен или отключён (`aoclang.lsp.enabled = false`), расширение автоматически переключается на проверку через `aoc check --json --stdin`.
- **Подсветка синтаксиса** (`source.aoclang` для `.aoc`, TextMate-инъекция `aoclang.injection` для Rust `aoc!` / `program!` / `module!` / `tests!` и `markdown.aoclang.codeblock` для fenced-блоков Markdown ```` ```aoclang ```` / ```` ```aoc ```` и `~~~aoclang` / `~~~aoc`, включая опции мета-строки вроде `snippet`, `compile-error`, `title="..."`): ключевые слова ядра (`import`, `pub`, `struct`, `enum`, `impl`, `unsafe`, `extern`, `when`, `type`, `as`, `let`, `mut`, `async`, `await`, `test`), контекстные секции `const:`, `common:`, `part1:`, `part2:`, `do { ... }`, оператор `?`, размерные типы (`i8`..`u128`, `isize`, `usize`, `f32`, `Bytes`, `Result`, `Ok`, `Err`), конвейеры `|>`, `|?>`, `|>>`, `|?>>`.
- **Конфигурация языка для `.aoc`**: комментарии `//`, автозакрытие скобок и кавычек, сворачивание по отступам и автоотступ после `:`.
- **Команды запуска**: кнопка `▶` в заголовке редактора, команды `aoclang: Run .aoc File` / `aoclang: Run .aoc File (Release)` и горячие клавиши для `.aoc`-файлов: `F5` (Release) и `Cmd+F5` / `Ctrl+F5` (Debug).

## Установка LSP, CLI и расширения

1. Установите языковой сервер `aoclang-lsp` и нативный раннер `aoc` (один раз):

```sh
cargo install --path aoclang-lsp
cargo install --path aoclang-cli
```

2. Соберите `.vsix` и установите расширение (требуется `Python 3.9+`, версия пакета `0.4.0`):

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

- `aoclang.lspPath` — явный путь к бинарнику `aoclang-lsp` (если пусто, ищется в `PATH` и `~/.cargo/bin`).
- `aoclang.lsp.enabled` — включить или отключить LSP-сервер `aoclang-lsp` (по умолчанию `true`; при недоступности используется fallback `aoc check --json`).
- `aoclang.cliPath` — явный путь к бинарнику `aoc` (если пусто, ищется в `PATH` и `~/.cargo/bin`).
- `aoclang.diagnostics.enabled` — включить или отключить проверку ошибок на лету (по умолчанию `true`).
