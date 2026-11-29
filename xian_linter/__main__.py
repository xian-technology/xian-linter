from contextlib import suppress

from ._native import run_server


def main() -> None:
    with suppress(KeyboardInterrupt):
        run_server()


if __name__ == "__main__":
    main()
