"""Avatar upload (Starlette)."""
import os

from starlette.requests import Request

UPLOAD_DIR = "/srv/avatars"


async def upload(request: Request) -> str:
    form = await request.form()
    file = form["avatar"]
    path = os.path.join(UPLOAD_DIR, file.filename)
    with open(path, "wb") as out:
        out.write(await file.read())
    return path
