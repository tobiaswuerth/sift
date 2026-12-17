from sift.api.fields import Fields, FieldValue
from sift.domain.text.front_matter import front_matter


def fields(text: str) -> Fields:
    head = front_matter(text)
    assert head is not None
    return head.fields


def field(written: str) -> FieldValue:
    return fields(f"---\nkey: {written}\n---\n")["key"]
