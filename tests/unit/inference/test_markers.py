from dataclasses import dataclass, field

from sift.inference.markers import MEDIA, as_text, markers, processor_of


@dataclass(frozen=True, slots=True)
class Tokenizer:
    all_special_tokens: list[object] = field(default_factory=lambda: list[object](["<s>", "[SEP]", "x", 7]))


def processor() -> object:
    return type("Processor", (), {"tokenizer": Tokenizer(), MEDIA[0]: "<|image|>"})()


def test_a_tokenizer_names_its_special_tokens_and_a_processor_its_media_markers() -> None:
    assert markers(Tokenizer()) == {"<s>", "[SEP]"}
    assert markers(processor()) == {"<s>", "[SEP]", "<|image|>"}
    named = type("Named", (), {name: f"<{name}>" for name in MEDIA})()
    assert markers(named) == {f"<{name}>" for name in MEDIA}
    assert markers(type("Listed", (), {"all_special_tokens": ("<a>", "<b>")})()) == {"<a>", "<b>"}
    assert markers(None) == frozenset()
    assert processor_of(type("Module", (), {"processor": "p"})()) == "p"


def test_each_marker_a_text_spells_is_broken_apart_and_the_rest_left_as_it_is() -> None:
    found = markers(processor())
    assert as_text(["a <s>[SEP] b <|image|><|image|>", "plain"], found) == [
        "a < s>[ SEP] b < |image|>< |image|>",
        "plain",
    ]
    texts = ["<s> stays"]
    assert as_text(texts, frozenset()) is texts
