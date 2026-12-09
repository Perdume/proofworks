"""Outgoing webhooks: POST events to a URL the customer registered."""
import ipaddress
from urllib.parse import urlsplit

import requests


def is_internal(host: str) -> bool:
    try:
        return not ipaddress.ip_address(host).is_global
    except ValueError:
        return False  # a host name, not an address


def deliver(url: str, event: dict) -> None:
    if is_internal(urlsplit(url).hostname or ""):
        raise PermissionError("internal address")
    requests.post(url, json=event, timeout=5)
