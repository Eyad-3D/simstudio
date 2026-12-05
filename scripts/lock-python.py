"""Write backend/locks/: the exact version and hashes of every Python package
CI and the desktop build install, for Linux and Windows on Python 3.11, from
the ranges in backend/requirements*.txt.

    python scripts/lock-python.py                            # after editing a requirements file
    python scripts/lock-python.py --upgrade-package fastapi  # move one package to its newest version
    python scripts/lock-python.py --upgrade                  # move every package

It needs uv (MIT or Apache-2.0; `python -m pip install uv`), used only here:
it resolves for Windows on Linux and the other way round. README.md
("Python dependencies") says how the locks are used and updated.
"""
import shutil
import subprocess
import sys
from pathlib import Path

BACKEND = Path(__file__).resolve().parent.parent / "backend"
PLATFORMS = {"linux": "x86_64-unknown-linux-gnu", "windows": "x86_64-pc-windows-msvc"}
# Each lock and its inputs. A lock is held to the one before it (-c), so a
# package has the same version in all three: the tests run what ships.
SETS = [
    ("requirements", ["requirements.txt", "requirements-fmu.txt"]),  # what the app runs on
    ("requirements-build", ["requirements-build.txt", "requirements-fmu.txt"]),  # + freezing it
    ("requirements-dev", ["requirements-dev.txt", "requirements-build.txt",
                          "requirements-fmu.txt"]),  # + the tests
]


def compile_(uv: str, inputs: list[str], out: str, *options: str) -> None:
    subprocess.run([uv, "pip", "compile", "--quiet", "--python-version", "3.11",
                    "--generate-hashes", "--only-binary", ":all:",
                    "--custom-compile-command", "python scripts/lock-python.py",
                    *options, *inputs, "-o", out, *sys.argv[1:]], cwd=BACKEND, check=True)


def main() -> None:
    uv = shutil.which("uv") or sys.exit("uv not found: python -m pip install uv")
    for name, target in PLATFORMS.items():
        held: list[str] = []
        for lock, inputs in SETS:
            out = f"locks/{lock}-{name}.txt"
            compile_(uv, inputs, out, "--python-platform", target, *held)
            held = ["-c", out]
    # FMPy alone: it is installed without its declared dependencies
    # (requirements-fmu.txt says why), and its wheel is the same everywhere
    compile_(uv, ["requirements-fmpy.txt"], "locks/requirements-fmpy.txt", "--no-deps")
    # twine, for the upload to PyPI (python-package.yml, on Linux); held to the
    # dev lock, so that CI's backend job can install it beside it to check it
    compile_(uv, ["requirements-twine.txt"], "locks/requirements-twine-linux.txt",
             "--python-platform", PLATFORMS["linux"], "-c", "locks/requirements-dev-linux.txt")


if __name__ == "__main__":
    main()
