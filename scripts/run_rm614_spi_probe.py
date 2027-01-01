#!/usr/bin/env python3
"""Run a bounded optional SPI helper probe using the exact user-owned archive.

Requires the locally built c3emu-core example. Uses a private temporary directory
and deletes copies on exit; prints only structural verification and counters.
No firmware output or upload, and no guest network or physical-device access.
"""
import argparse
import hashlib
import subprocess
import tempfile
from pathlib import Path
from zipfile import ZipFile

from inspect_rm614_wlan_idb import ARCHIVE_SHA256, inspect_archive

COMPONENTS = ("rm614__08.71.mcusw", "rm614__08.71.ppm_mr", "rm614__08.71.image_mr_059B810")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("archive", type=Path)
    parser.add_argument("executable", type=Path)
    parser.add_argument("--expect", choices=("baseline", "fixed"), default="fixed")
    args = parser.parse_args()
    inspect_archive(args.archive)
    with args.archive.open("rb") as stream:
        # Re-verify the opened handle before using it (archive may have changed
        # between the structural check and this second open).
        if hashlib.file_digest(stream, "sha256").hexdigest() != ARCHIVE_SHA256:
            parser.error("archive changed after verification")
        stream.seek(0)
        with ZipFile(stream) as archive, tempfile.TemporaryDirectory(prefix="rm614-probe-") as tmp:
            paths = []
            for basename in COMPONENTS:
                path = Path(tmp) / basename
                path.write_bytes(archive.read("RM-614/" + basename))
                path.chmod(0o600)
                paths.append(str(path))
            subprocess.run(
                [str(args.executable.resolve()), *paths, args.expect],
                check=True, timeout=30, cwd=tmp
            )


if __name__ == "__main__":
    main()
