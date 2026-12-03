# aoclang Syntax Highlighting (Antigravity IDE / VS Code)

TextMate-инъекция для подсветки блоков `aoc! { ... }` внутри `.rs`-файлов:
- ключевые слова управления потоком: `if`, `elif`, `else`, `match`, `case`, `while`, `for`, `return`, `break`, `continue`, `pass`, `assert`;
- секции: `common:`, `part1:`, `part2:`;
- словесные операторы и константы: `in`, `and`, `or`, `not`, `null`, `true`, `false`;
- определения и вызовы функций (`fn name(...):`), без «съедания» тела функции Rust-грамматикой.

## Сборка `.vsix` и установка

```sh
python3 editors/vscode/install.py
```

Скрипт упаковывает расширение в временный `.vsix` и устанавливает его через CLI `antigravity-ide --install-extension`. После установки перезагрузите окно IDE (`Cmd+Shift+P` → `Developer: Reload Window`).
