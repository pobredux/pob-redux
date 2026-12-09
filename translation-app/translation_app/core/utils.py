"""Shared utilities for parsing Lua/TS table bodies."""

from __future__ import annotations

import re


def extract_brace_body(text: str, start_pos: int) -> str:
    """Extract the body inside balanced braces starting at *start_pos*.

    *start_pos* should point at the opening ``{``.  The function tracks brace
    depth and correctly skips over quoted strings (including backslash escapes).

    Returns the text between the opening and matching closing brace (exclusive).
    Raises :exc:`ValueError` if braces are unbalanced.
    """
    i = start_pos + 1  # position right after the opening '{'
    depth = 1
    n = len(text)
    while i < n and depth > 0:
        ch = text[i]
        if ch == "{":
            depth += 1
            i += 1
        elif ch == "}":
            depth -= 1
            i += 1
            if depth == 0:
                break
        elif ch == '"':
            i += 1  # skip opening quote
            while i < n:
                if text[i] == "\\":
                    i += 2  # skip escaped character
                    continue
                if text[i] == '"':
                    i += 1
                    break
                i += 1
        else:
            i += 1
    if depth != 0:
        raise ValueError("Unbalanced braces")
    # Body lies between the opening '{' (start_pos) and matching '}' (i - 1).
    return text[start_pos + 1: i - 1]


_KV_RE = re.compile(
    r'"((?:[^"\\]|\\.)*)"\s*:\s*"((?:[^"\\]|\\.)*)"', re.DOTALL
)


def parse_kv_pairs(body: str) -> list[tuple[str, str]]:
    """Extract ``"KEY": "VALUE"`` pairs from a table body."""
    pairs: list[tuple[str, str]] = []
    for key, value in _KV_RE.findall(body):
        pairs.append((key, value.replace('\\"', '"').replace("\\\\", "\\")))
    return pairs
