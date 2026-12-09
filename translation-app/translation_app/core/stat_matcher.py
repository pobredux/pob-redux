"""Template-based stat translation matcher.

Port of pob-redux ``CompiledGameLocale`` (src/lib/game-locale.ts) to Python.
Matches PoE mod lines like ``+60-79% to Chaos Resistance`` against stat
templates with value placeholders (``{0}``) and renders the localized
translation with the matched values.

Supports:
- Value ranges in parentheses: ``(60-79)``
- Bare ranges without parentheses: ``60-79``
- Signed values: ``{0}`` with optional ``+`` prefix
- PoB colour codes: ``^xRRGGBB``, ``^N``
- Forward (EN -> RU) and reverse (RU -> EN) matching
"""

from __future__ import annotations

import re
from dataclasses import dataclass, field
from typing import Optional

# Matches PoB value ranges in parentheses like (60-79) or (1.5-2.5),
# or signed/plain decimals/integers.  Bare ranges like 60-79 are NOT
# matched here — they are handled by match_rule backtracking instead,
# so that multi-placeholder templates like {0}-{1} work correctly.
VALUE_TOKEN_RE = re.compile(
    r"\(-?\d+(?:\.\d+)?--?\d+(?:\.\d+)?\)"
    r"|(?<![A-Za-z0-9_])-?\d+(?:\.\d+)?"
)

PLACEHOLDER_RE = re.compile(r"\{(\d+)\}")
SIGNED_PLACEHOLDER_RE = re.compile(r"\+{(\d+)}")
POB_COLOR_RE = re.compile(r"\^x[0-9a-fA-f]{6}|\^N")


@dataclass
class ParsedTemplate:
    """A parsed template with literals, placeholder order, and skeleton."""

    literals: list[str] = field(default_factory=list)
    order: list[int] = field(default_factory=list)
    skeleton: str = ""


@dataclass
class CompiledRule:
    """A compiled translation rule: source template -> destination template."""

    src: ParsedTemplate
    dst: ParsedTemplate
    require_negative: set[int] = field(default_factory=set)


def _strip_colour(text: str) -> str:
    """Remove PoB colour codes from text."""
    return POB_COLOR_RE.sub("", text)


def parse_template(tpl: str) -> ParsedTemplate:
    """Parse a template string into literals, placeholder order, and skeleton.

    Example: ``"+{0}% to Chaos Resistance"`` ->
        literals=["+", "% to Chaos Resistance", ""]
        order=[0]
        skeleton="+#% to Chaos Resistance#"
    """
    literals: list[str] = []
    order: list[int] = []
    skeleton = ""
    last = 0
    for m in PLACEHOLDER_RE.finditer(tpl):
        lit = tpl[last : m.start()]
        literals.append(lit)
        skeleton += VALUE_TOKEN_RE.sub("#", lit) + "#"
        order.append(int(m.group(1)))
        last = m.end()
    tail = tpl[last:]
    literals.append(tail)
    skeleton += VALUE_TOKEN_RE.sub("#", tail)
    return ParsedTemplate(literals=literals, order=order, skeleton=skeleton)


def skeletonize_line(line: str) -> tuple[str, list[str]]:
    """Replace value tokens in a line with ``#`` and return (skeleton, values)."""
    values: list[str] = []

    def _replace(m: re.Match[str]) -> str:
        values.append(m.group(0))
        return "#"

    skeleton = VALUE_TOKEN_RE.sub(_replace, line)
    return skeleton, values


def match_rule(line: str, src: ParsedTemplate) -> Optional[dict[int, str]]:
    """Try to match a line against a source template.

    Returns a mapping of placeholder index -> matched value, or None.

    Uses backtracking: tries value patterns (range in parens, bare range,
    single value) in order, and backtracks if the following literal doesn't
    match. This handles both bare ranges like ``60-79`` with a single
    placeholder and multi-placeholder templates like ``{0}-{1}``.
    """
    stripped = _strip_colour(line)
    if not stripped.startswith(src.literals[0]):
        return None

    # Value patterns tried in order: range in parens, bare range, single value.
    _VALUE_PATTERNS = [
        re.compile(r"^\(-?\d+(?:\.\d+)?--?\d+(?:\.\d+)?\)"),
        re.compile(r"^-?\d+(?:-\d+(?:\.\d+)?)?"),
        re.compile(r"^-?\d+(?:\.\d+)?"),
    ]

    def _try_match(pos: int, value_idx: int) -> Optional[dict[int, str]]:
        if value_idx >= len(src.order):
            # All placeholders matched — verify the trailing literal.
            last_lit = src.literals[-1] if src.literals else ""
            rest = stripped[pos:]
            if rest.startswith(last_lit) and pos + len(last_lit) == len(stripped):
                return {}
            return None

        idx = src.order[value_idx]
        remaining = stripped[pos:]

        for pattern in _VALUE_PATTERNS:
            m = pattern.match(remaining)
            if not m:
                continue
            val = m.group(0)
            new_pos = pos + len(val)

            if value_idx + 1 < len(src.order):
                next_lit = src.literals[value_idx + 1]
                if not stripped.startswith(next_lit, new_pos):
                    continue
                new_pos += len(next_lit)

            result = _try_match(new_pos, value_idx + 1)
            if result is not None:
                result[idx] = val
                return result

        return None

    return _try_match(len(src.literals[0]), 0)


def match_and_render(
    line: str, index: dict[str, list[CompiledRule]], all_rules: Optional[list[CompiledRule]] = None
) -> Optional[str]:
    """Match a line against compiled rules and render the localized translation.

    First tries a fast skeleton lookup in *index*.  If no rule matches,
    falls back to iterating *all_rules* (handles bare ranges like
    ``60-79`` that split into multiple tokens for multi-placeholder
    templates).
    """
    skeleton, values = skeletonize_line(line)
    if values:
        rules = index.get(skeleton)
        if rules:
            result = _try_render(line, rules)
            if result is not None:
                return result

    # Fallback: try every rule (handles bare ranges that split into
    # multiple tokens for multi-placeholder templates).
    if all_rules:
        for rule in all_rules:
            result = _try_render(line, [rule])
            if result is not None:
                return result

    return None


def _try_render(line: str, rules: list[CompiledRule]) -> Optional[str]:
    for rule in rules:
        by_index = match_rule(line, rule.src)
        if by_index is None:
            continue
        if rule.require_negative:
            if not all(by_index.get(idx, "").startswith("-") for idx in rule.require_negative):
                continue
        out = ""
        ok = True
        for i in range(len(rule.dst.order)):
            val = by_index.get(rule.dst.order[i])
            if val is None:
                ok = False
                break
            lit = rule.dst.literals[i]
            if lit.endswith("+") and val.startswith("-"):
                out += lit[:-1] + val
            else:
                out += lit + val
        if not ok:
            continue
        out += rule.dst.literals[len(rule.dst.order)]
        return out
    return None


def build_reverse_map(src: dict[str, str]) -> dict[str, str]:
    """Build a reverse map from localized value -> English key (first wins)."""
    rev: dict[str, str] = {}
    for en, loc in src.items():
        if loc and loc not in rev:
            rev[loc] = en
    return rev


class StatTemplateMatcher:
    """Compile stat templates from a game locale pack into a matcher.

    Usage::

        matcher = StatTemplateMatcher()
        matcher.add_template("+{0}% to Chaos Resistance", "+{0}% к хаосу")
        matcher.add_template("{0}-{1} Fire Damage", "{0}-{1} урона огнём")
        ru = matcher.translate("+60-79% to Chaos Resistance")
        # -> "+60-79% к хаосу"
    """

    def __init__(self) -> None:
        self.forward: dict[str, list[CompiledRule]] = {}
        self.reverse: dict[str, list[CompiledRule]] = {}
        self.forward_all: list[CompiledRule] = []
        self.reverse_all: list[CompiledRule] = []
        self.rev_stat_exact: dict[str, str] = {}

    # ------------------------------------------------------------------ #
    # Building from templates
    # ------------------------------------------------------------------ #
    def add_template(self, en_template: str, ru_template: str) -> None:
        """Add a single EN -> RU stat template pair."""
        en_parsed = parse_template(en_template)
        ru_parsed = parse_template(ru_template)
        if not en_parsed.order or not ru_parsed.order:
            return

        rule = CompiledRule(src=en_parsed, dst=ru_parsed)
        self.forward.setdefault(en_parsed.skeleton, []).append(rule)
        self.forward_all.append(rule)

        # Handle negative values (e.g. "-10% to Chaos Resistance")
        if SIGNED_PLACEHOLDER_RE.search(en_template):
            neg_indices: set[int] = set()

            def _replace_signed(m: re.Match[str]) -> str:
                neg_indices.add(int(m.group(1)))
                return "{" + m.group(1) + "}"

            neg_src_tpl = SIGNED_PLACEHOLDER_RE.sub(_replace_signed, en_template)
            neg_src = parse_template(neg_src_tpl)
            neg_rule = CompiledRule(src=neg_src, dst=ru_parsed, require_negative=neg_indices)
            self.forward.setdefault(neg_src.skeleton, []).append(neg_rule)
            self.forward_all.append(neg_rule)

        # Reverse: RU -> EN
        rev_rule = CompiledRule(src=ru_parsed, dst=en_parsed)
        self.reverse.setdefault(ru_parsed.skeleton, []).append(rev_rule)
        self.reverse_all.append(rev_rule)

        if SIGNED_PLACEHOLDER_RE.search(ru_template):
            neg_indices = set()

            def _replace_signed_ru(m: re.Match[str]) -> str:
                neg_indices.add(int(m.group(1)))
                return "{" + m.group(1) + "}"

            neg_ru_tpl = SIGNED_PLACEHOLDER_RE.sub(_replace_signed_ru, ru_template)
            neg_ru = parse_template(neg_ru_tpl)
            neg_rev_rule = CompiledRule(
                src=neg_ru, dst=en_parsed, require_negative=neg_indices
            )
            self.reverse.setdefault(neg_ru.skeleton, []).append(neg_rev_rule)
            self.reverse_all.append(neg_rev_rule)

    def add_stat_templates(self, stat_templates: dict[str, str]) -> None:
        """Add all templates from a ``statTemplates`` record (EN -> RU)."""
        for en_tpl, ru_tpl in stat_templates.items():
            self.add_template(en_tpl, ru_tpl)

    def add_stat_exact(self, stat_exact: dict[str, str]) -> None:
        """Add exact stat translations from a ``statExact`` record (EN -> RU)."""
        self.rev_stat_exact = dict(stat_exact)

    # ------------------------------------------------------------------ #
    # Translation
    # ------------------------------------------------------------------ #
    def translate(self, en_line: str) -> Optional[str]:
        """Translate an English stat line to Russian using templates."""
        return match_and_render(en_line, self.forward, self.forward_all)

    def translate_reverse(self, ru_line: str) -> Optional[str]:
        """Translate a Russian stat line back to English using templates."""
        return match_and_render(ru_line, self.reverse, self.reverse_all)

    def translate_exact(self, en_stat: str) -> Optional[str]:
        """Look up an exact stat translation (no template matching)."""
        return self.rev_stat_exact.get(en_stat)
