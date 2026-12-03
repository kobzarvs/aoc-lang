"""Проверка парных маркеров генерируемого содержимого базы знаний."""
import re
from pathlib import Path

AUTO_LINE = re.compile(r"<!-- AUTO:(code|algos|domain|twist|input|optimal|hard):[\w:-]+ -->")
CLOSE = "<!-- /AUTO -->"


def marker_errors(path: Path, text: str) -> list[str]:
    opened = None
    errors = []
    for number, line in enumerate(text.splitlines(), 1):
        marker = line.strip()
        if AUTO_LINE.fullmatch(marker):
            if opened is not None:
                errors.append(f"{path.name}:{opened}: блок AUTO не закрыт перед строкой {number}")
            opened = number
        elif marker == CLOSE:
            if opened is None:
                errors.append(f"{path.name}:{number}: лишний закрывающий маркер AUTO")
            opened = None
    if opened is not None:
        errors.append(f"{path.name}:{opened}: блок AUTO не закрыт")
    return errors
