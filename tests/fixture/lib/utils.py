from typing import List
import os
import re


def process(items: List[str]) -> List[str]:
    """Process a list of items: strip, lowercase, and filter empty."""
    result = []
    for item in items:
        cleaned = item.strip().lower()
        if cleaned:
            result.append(cleaned)
    return result


def find_pattern(text: str, pattern: str) -> List[str]:
    """Find all occurrences of a regex pattern in text."""
    compiled = re.compile(pattern)
    matches = compiled.findall(text)
    return matches


def read_file(path: str) -> str:
    """Read and return the contents of a file."""
    abs_path = os.path.abspath(path)
    with open(abs_path, "r", encoding="utf-8") as f:
        return f.read()
