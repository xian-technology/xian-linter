from argparse import ArgumentParser
from contextlib import suppress

from ._native import run_server


def main() -> None:
    parser = ArgumentParser(
        prog="xian-linter",
        description="Serve the linter over HTTP. The standalone Rust executable has the check command.",
    )
    parser.add_argument("command", nargs="?", choices=["serve"], help="the default")
    parser.parse_args()
    with suppress(KeyboardInterrupt):
        run_server()


if __name__ == "__main__":
    main()
