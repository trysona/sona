"""Analyse des LRC « tordus » : ce que les sites de paroles envoient vraiment."""
from app.providers.lrclib import parse_lrc


def times(text: str) -> list[float]:
    return [line.time for line in parse_lrc(text)]


def texts(text: str) -> list[str]:
    return [line.text for line in parse_lrc(text)]


def test_minutes_without_padding_and_three_digit_fractions():
    assert times("[1:05.5]A\n[00:10.123]B") == [10.123, 65.5]


def test_colon_as_fraction_separator():
    assert times("[00:10:50]A") == [10.5]


def test_windows_line_endings_and_blank_lines():
    assert texts("[00:01.00]A\r\n\r\n[00:02.00]B\r\n") == ["A", "B"]


def test_byte_order_mark_does_not_hide_the_first_line():
    assert texts("\ufeff[00:01.00]A\n[00:02.00]B") == ["A", "B"]


def test_metadata_tags_and_plain_text_are_ignored():
    assert texts("[ti:Titre]\n[by:quelqu'un]\n[length: 03:20]\nune ligne sans horodatage\n[00:01.00]A") == ["A"]


def test_empty_line_keeps_its_stamp_as_an_instrumental_gap():
    lines = parse_lrc("[00:01.00]A\n[00:05.00]\n[00:09.00]B")
    assert [(l.time, l.text) for l in lines] == [(1.0, "A"), (5.0, ""), (9.0, "B")]


def test_offset_never_goes_before_zero():
    assert times("[offset:+5000]\n[00:01.00]A") == [0.0]


def test_offset_with_spaces_and_uppercase():
    assert times("[OFFSET: -500 ]\n[00:01.00]A") == [1.5]


def test_text_is_trimmed_and_inner_brackets_are_kept():
    assert texts("[00:01.00]   Je suis [ici]   ") == ["Je suis [ici]"]


def test_garbage_gives_no_lines():
    assert parse_lrc("") == [] and parse_lrc("pas du LRC du tout\n[abc]") == []
