"""Check an unpacked release download directory without running its contents."""
import argparse
import hashlib
from pathlib import Path
import re
import tarfile
import zipfile


def verify(directory, tag):
    if not re.fullmatch(r"v\d+\.\d+\.\d+(?:-(?:alpha|rc)\.\d+)?", tag):
        raise ValueError("expected a Kea release tag")
    expected = {f"kea-{tag}-{suffix}" for suffix in (
        "linux-x86_64.tar.gz", "macos-arm64.tar.gz", "windows-x86_64.zip")}
    if tag not in {"v0.0.1-alpha.1", "v0.0.1-alpha.2", "v0.0.1-alpha.3"}:
        expected.add(f"kea-{tag}-windows-x86_64-setup.exe")
    hashes = {}
    for line in (directory / "SHA256SUMS").read_text().splitlines():
        digest, name = line.split()
        if name in hashes or name not in expected or not re.fullmatch("[0-9a-f]{64}", digest):
            raise ValueError(f"invalid manifest entry {name!r}")
        hashes[name] = digest
    if expected != hashes.keys():
        raise ValueError(f"missing checksums for {sorted(expected - hashes.keys())}")
    for name in sorted(expected):
        path = directory / name
        with path.open("rb") as stream:
            digest = hashlib.file_digest(stream, "sha256").hexdigest()
        if digest != hashes[name]:
            raise ValueError(f"checksum mismatch for {name}")
        required = {"LICENSE", "README.md", "CHANGELOG.md", "licenses/gpui-LICENSE-APACHE",
                    "licenses/gpui-component-LICENSE-APACHE"}
        if name.endswith(".zip"):
            with zipfile.ZipFile(path) as archive:
                files = {item.filename.replace("\\", "/") for item in archive.infolist()
                         if item.file_size}
            required.add("kea.exe")
        elif name.endswith(".tar.gz"):
            with tarfile.open(path) as archive:
                files = {item.name.removeprefix("./") for item in archive
                         if item.isfile() and item.size}
            required.add("kea")
        else:
            print(name, digest, "digest only")
            continue
        if required - files:
            raise ValueError(f"{name} missing {sorted(required - files)}")
        print(name, digest, "archive inventory passed")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("directory", type=Path)
    parser.add_argument("tag")
    args = parser.parse_args()
    verify(args.directory, args.tag)
