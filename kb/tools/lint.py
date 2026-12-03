#!/usr/bin/env python3
"""Контроль качества текстов базы знаний.

Ловит то, что трудно заметить глазом в длинном документе:
  * символы неожидательных письменностей (например, вкравшиеся иероглифы);
  * битые маркеры AUTO и якоря, на которые никто не ссылается или которых нет;
  * задвоенные подряд слова;
  * маркеры-заполнители, оставшиеся после сборки.

Запуск:  python3 -I aoc-lang/kb/tools/lint.py
"""
from __future__ import annotations

import re
import sys
from pathlib import Path

# При запуске с -I Python исключает каталог самого скрипта из пути импорта.
sys.path.insert(0, str(Path(__file__).resolve().parent))
from auto_markers import AUTO_LINE, CLOSE, marker_errors

KB = Path(__file__).resolve().parent.parent

# допустимые диапазоны: базовая латиница, латиница-1, греческие буквы (математические обозначения в комментариях),
# кириллица, общая пунктуация, стрелки, математические знаки, псевдографика (блоки и линии для схем каталогов)
ALLOWED = [
    (0x0000, 0x007F), (0x00AB, 0x00BB), (0x00D7, 0x00D7), (0x0370, 0x03FF), (0x0400, 0x04FF),
    (0x2000, 0x206F), (0x2190, 0x21FF), (0x2200, 0x22FF), (0x2500, 0x259F),
]
PLACEHOLDERS = ("CONTINUE", "TBD", "TODO", "FIXME", "XXX")
# файлы, которые целиком собирает build.py: в них проверяем только символы и маркеры
GENERATED = {"catalog.md", "stats.md", "taxonomy.md", "tasks.csv"}
CYR, LAT = "[А-Яа-яЁё]", "[A-Za-z]"
MIXED_WORD = re.compile(rf"{CYR}+{LAT}+{CYR}*|{LAT}+{CYR}+{LAT}*")


def allowed(ch: str) -> bool:
    code = ord(ch)
    return ch in "\n\t" or any(lo <= code <= hi for lo, hi in ALLOWED)


def lint(path: Path) -> list[str]:
    text = path.read_text(encoding="utf-8")
    problems = marker_errors(path, text)
    for number, line in enumerate(text.split("\n"), 1):
        for ch in line:
            if not allowed(ch):
                problems.append(f"{path.name}:{number}: неожиданный символ {ch!r} (U+{ord(ch):04X})")
                break
        # HTML-комментарий, не являющийся корректным маркером или закрывающим маркером; якоря исключены
        comment = re.search(r"<!--.*?-->", line)
        if comment and not AUTO_LINE.fullmatch(comment.group(0)) and comment.group(0) != CLOSE:
            problems.append(f"{path.name}:{number}: подозрительный маркер: {comment.group(0)[:80]}")
        for word in PLACEHOLDERS:
            if word in line:
                problems.append(f"{path.name}:{number}: остался заполнитель {word}")
        if path.name in GENERATED or "`" in line or "](" in line or line.lstrip().startswith(("|", "- ")):
            continue  # дальше — проверки только для рукописной прозы без кода и ссылок
        prose = line.replace("**", "")
        for mixed in MIXED_WORD.findall(prose):
            problems.append(f"{path.name}:{number}: слово со смешанными азбуками: «{mixed}»")
        words = re.findall(r"[А-Яа-яЁё]{3,}", prose)
        for first, second in zip(words, words[1:]):
            if first.lower() == second.lower():
                problems.append(f"{path.name}:{number}: задвоенное слово «{first}»")
    return problems


def main() -> int:
    # без аргументов проверяются документы базы знаний; можно передать пути к другим markdown-файлам
    given = [Path(arg) for arg in sys.argv[1:]]
    files = sorted({path.resolve() for path in given}) if given else sorted(KB.glob("*.md"))
    problems: list[str] = []
    for path in files:
        problems += lint(path)

    # ссылки на якоря algorithms.md#alg-... должны вести на существующий якорь
    algorithms = KB / "algorithms.md"
    if algorithms.exists():
        text = algorithms.read_text(encoding="utf-8")
        anchors = set(re.findall(r'<a id="([^"]+)"></a>', text))
        for path in files:
            for target in re.findall(r"algorithms\.md#([\w-]+)", path.read_text(encoding="utf-8")):
                if target not in anchors:
                    problems.append(f"{path.name}: ссылка на несуществующий якорь algorithms.md#{target}")
        codes = re.findall(r"<!-- AUTO:code:([\w:-]+) -->", text)
        if len(codes) != len(set(codes)):
            dup = {c for c in codes if codes.count(c) > 1}
            problems.append(f"algorithms.md: шаблон вставлен повторно: {sorted(dup)}")

    for problem in problems:
        print(problem)
    print(f"проверено файлов: {len(files)}, замечаний: {len(problems)}")
    return 1 if problems else 0


if __name__ == "__main__":
    sys.exit(main())
