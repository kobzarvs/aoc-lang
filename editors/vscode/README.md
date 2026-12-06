# aoclang Syntax Highlighting (Antigravity IDE / VS Code / Cursor / VSCodium)

TextMate-инъекция для подсветки блоков `aoc! { day01 { ... } }` и сырых строковых тел `aoc! { day01 r#"..."# }` внутри `.rs`-файлов:
- секции: `const:`, `common:`, `part1:`, `part2:`;
- ключевые слова управления потоком и конвейера: `if`, `elif`, `else`, `match`, `case`, `while`, `for`, `return`, `break`, `continue`, `pass`, `assert`, `it`;
- словесные операторы и константы: `in`, `and`, `or`, `not`, `null`, `true`, `false`, оси `X`, `Y`, `Z`, направления и сдвиги `NORTH`, `EAST`, `SOUTH`, `WEST`, `DIRS4`, `DIRS8`, `LEFT`, `RIGHT`, `FORWARD`, `BACK`;
- конвейеры `|>`, `|?>`, `|>>`, `|?>>`, строковые литералы `"..."` и `'...'` с заполнителями `{int}`, `{word}`, числа с `_` и экспонентой (`1_000_000`, `2e9`), встроенные типы (`Grid`, `RectIndex`, `Rectangle`, `Rect`, `Box`, `Segment`, `Ray`, `Line`, `Circle`, `Sphere`);
- определения и вызовы функций (`fn name(...):`, `rotate!(...)`), без «съедания» тела функции Rust-грамматикой.

## Сборка `.vsix` и установка

Требуется `Python 3.9+` (версия пакета `0.2.0`):

```sh
python3 editors/vscode/install.py
```

Скрипт проверяет JSON грамматики и XML-манифест, упаковывает расширение во временный `.vsix` и устанавливает его через доступный CLI редактора (`antigravity-ide`, `code`, `code-insiders`, `cursor`, `codium` или `remote-cli/code`).

Дополнительные режимы:
- `python3 editors/vscode/install.py --verify-only` — проверка JSON, XML и `.vsix` без установки (используется в CI);
- `python3 editors/vscode/install.py --allow-headless` — прямая распаковка в `~/.vscode-server/extensions/` при сборке Dev Container без GUI CLI;
- `python3 editors/vscode/install.py /path/to/code` — явный путь к CLI редактора.

После установки перезагрузите окно IDE (`Cmd+Shift+P` → `Developer: Reload Window`).
