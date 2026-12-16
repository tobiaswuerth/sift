from urllib.parse import urlparse

RECIPE = 1
MEDIA = (
    *(".jpg", ".jpeg", ".png", ".gif", ".bmp", ".tiff", ".webp"),
    *(".mp4", ".avi", ".mov", ".wmv", ".flv", ".mkv"),
    *(".mp3", ".wav", ".ogg", ".flac", ".aac"),
)
VIDEO_HOSTS = frozenset({"www.youtube.com", "youtube.com", "youtu.be", "m.youtube.com"})


def embedded(title: str, text: str, *, first: bool) -> str:
    return text if first or text.lstrip("# ").startswith(title) else f"{title}\n\n{text}"


def read_as_media(text: str) -> bool:
    if text.startswith("data:image/"):
        return True
    if text.startswith(("http://", "https://")) and " " not in text:
        return _media_address(text)
    return "\n" not in text and text.lower().endswith(MEDIA)


def _media_address(text: str) -> bool:
    try:
        address = urlparse(text)
    except ValueError:
        return False
    return address.path.lower().endswith(MEDIA) or address.netloc in VIDEO_HOSTS
