import logging
from datetime import datetime

logging.basicConfig(format="%(asctime)s %(levelname)s %(message)s", datefmt="%Y-%m-%d %H:%M:%S.%f")


def backup_name(now: datetime) -> str:
    return now.strftime("backup-%Y-%m-%d_%H-%m-%S.tar.gz")
