"""After login, send the user back to the page they came from."""
from urllib.parse import urlsplit


def safe_next(target: str, our_host: str) -> str:
    parts = urlsplit(target)
    if parts.netloc and parts.netloc != our_host:
        return "/"
    return target  # becomes the Location header of a 302
