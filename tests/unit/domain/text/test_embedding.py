import pytest

from sift.domain.text.embedding import embedded, read_as_media


@pytest.mark.parametrize(
    "title, text, first, wanted",
    [
        ("Halo", "Dark matter halos.", True, "Dark matter halos."),
        ("Halo", "Their profiles.", False, "Halo\n\nTheir profiles."),
        ("Halo", "## Halo profiles", False, "## Halo profiles"),
        ("Halo", "Halo again.", False, "Halo again."),
        ("", "Untitled.", False, "Untitled."),
    ],
)
def test_chunks_after_the_first_repeat_their_title_unless_they_start_with_it(
    title: str, text: str, *, first: bool, wanted: str
) -> None:
    assert embedded(title, text, first=first) == wanted


@pytest.mark.parametrize(
    "text",
    [
        "data:image/png;base64,AAAA\nand words after it",
        "https://example.org/a/logo.PNG",
        "http://example.org/clip.mp4?t=3",
        "https://youtu.be/abc",
        "https://www.youtube.com/watch?v=abc",
        "C:/pictures/photo.jpeg",
        "SONG.MP3",
    ],
)
def test_a_text_shaped_like_a_picture_a_clip_or_a_sound_is_one_a_model_may_read_as_media(text: str) -> None:
    assert read_as_media(text)


@pytest.mark.parametrize(
    "text",
    [
        "plain words",
        "See https://example.org/logo.png for it.\nMore.",
        "https://example.org/page",
        "notes on a picture\nphoto.png",
        "https://[[broken]]/a.png",
        "data:text/plain,hello",
        "https://youtu.be/abc and more",
    ],
)
def test_other_text_is_read_as_text(text: str) -> None:
    assert not read_as_media(text)
