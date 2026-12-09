"""Install a plugin bundle: check the member names, then unpack it."""
import subprocess
import tarfile


def install(bundle: str, dest: str) -> None:
    with tarfile.open(bundle) as tar:
        for member in tar.getmembers():
            if member.name.startswith("/") or ".." in member.name.split("/"):
                raise ValueError(f"unsafe member {member.name}")
    subprocess.run(["tar", "-xzf", bundle, "-C", dest], check=True)
