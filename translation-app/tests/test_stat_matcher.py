"""Тесты для core/stat_matcher.py: шаблонный перевод статов."""

from __future__ import annotations

from translation_app.core.stat_matcher import (
    CompiledRule,
    ParsedTemplate,
    StatTemplateMatcher,
    match_and_render,
    match_rule,
    parse_template,
    skeletonize_line,
)


def test_parse_template_basic():
    tpl = parse_template("+{0}% to Chaos Resistance")
    assert tpl.literals == ["+", "% to Chaos Resistance"]
    assert tpl.order == [0]
    assert "#" in tpl.skeleton


def test_parse_template_multiple_placeholders():
    tpl = parse_template("{0}-{1} Fire Damage")
    assert tpl.order == [0, 1]
    assert tpl.skeleton.count("#") >= 2


def test_skeletonize_line():
    skeleton, values = skeletonize_line("+60-79% to Chaos Resistance")
    assert values == ["60", "79"]
    assert "#" in skeleton


def test_match_rule_basic():
    src = parse_template("+{0}% to Chaos Resistance")
    result = match_rule("+60-79% to Chaos Resistance", src)
    assert result is not None
    assert result[0] == "60-79"


def test_match_rule_no_match():
    src = parse_template("+{0}% to Chaos Resistance")
    result = match_rule("+60-79% to Fire Resistance", src)
    assert result is None


def test_match_rule_with_colour_codes():
    src = parse_template("+{0}% to Chaos Resistance")
    result = match_rule("^xFFFFFF+60-79% to Chaos Resistance^N", src)
    assert result is not None
    assert result[0] == "60-79"


def test_stat_matcher_translate():
    matcher = StatTemplateMatcher()
    matcher.add_template("+{0}% to Chaos Resistance", "+{0}% к хаосу")
    matcher.add_template("{0}-{1} Fire Damage", "{0}-{1} урона огнём")

    result = matcher.translate("+60-79% to Chaos Resistance")
    assert result == "+60-79% к хаосу"

    result = matcher.translate("10-15 Fire Damage")
    assert result == "10-15 урона огнём"


def test_stat_matcher_translate_negative():
    """Negative values should match signed templates."""
    matcher = StatTemplateMatcher()
    matcher.add_template("+{0}% to Chaos Resistance", "+{0}% к хаосу")

    result = matcher.translate("-10% to Chaos Resistance")
    assert result == "-10% к хаосу"


def test_stat_matcher_translate_exact():
    matcher = StatTemplateMatcher()
    matcher.add_stat_exact({"Increased Maximum Life": "Увеличение максимума здоровья"})

    result = matcher.translate_exact("Increased Maximum Life")
    assert result == "Увеличение максимума здоровья"

    result = matcher.translate_exact("Nonexistent Stat")
    assert result is None


def test_stat_matcher_translate_reverse():
    matcher = StatTemplateMatcher()
    matcher.add_template("+{0}% to Chaos Resistance", "+{0}% к хаосу")

    result = matcher.translate_reverse("+60-79% к хаосу")
    assert result == "+60-79% to Chaos Resistance"


def test_stat_matcher_stat_templates_batch():
    matcher = StatTemplateMatcher()
    matcher.add_stat_templates(
        {
            "+{0}% to Chaos Resistance": "+{0}% к хаосу",
            "{0}-{1} Fire Damage": "{0}-{1} урона огнём",
        }
    )
    assert matcher.translate("+60-79% to Chaos Resistance") == "+60-79% к хаосу"
    assert matcher.translate("10-15 Fire Damage") == "10-15 урона огнём"


def test_stat_matcher_no_match_returns_none():
    matcher = StatTemplateMatcher()
    matcher.add_template("+{0}% to Chaos Resistance", "+{0}% к хаосу")
    assert matcher.translate("Increased Maximum Life") is None


def test_compiled_rule_dataclass():
    rule = CompiledRule(
        src=ParsedTemplate(literals=["+"], order=[0], skeleton="+#"),
        dst=ParsedTemplate(literals=["+", " к хаосу"], order=[0], skeleton="+# к хаосу"),
    )
    assert rule.src.order == [0]
    assert rule.dst.order == [0]
    assert rule.require_negative == set()


def test_build_reverse_map():
    from translation_app.core.stat_matcher import build_reverse_map

    rev = build_reverse_map({"Life": "Здоровье", "Mana": "Мана"})
    assert rev["Здоровье"] == "Life"
    assert rev["Мана"] == "Mana"


def test_match_and_render_direct():
    from translation_app.core.stat_matcher import CompiledRule

    rule = CompiledRule(
        src=ParsedTemplate(
            literals=["+", "% к хаосу"], order=[0], skeleton="+#% к хаосу"
        ),
        dst=ParsedTemplate(
            literals=["+", "% to Chaos Resistance"],
            order=[0],
            skeleton="+#% to Chaos Resistance",
        ),
    )
    index = {"+#% к хаосу": [rule]}
    result = match_and_render("+60-79% к хаосу", index, all_rules=[rule])
    assert result == "+60-79% to Chaos Resistance"
