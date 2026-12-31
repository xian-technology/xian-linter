# xian-linter

[![CI](https://github.com/xian-technology/xian-linter/actions/workflows/validate.yml/badge.svg)](https://github.com/xian-technology/xian-linter/actions/workflows/validate.yml)
[![PyPI](https://img.shields.io/pypi/v/xian-tech-linter.svg)](https://pypi.org/project/xian-tech-linter/)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](https://github.com/xian-technology/xian-linter/blob/main/LICENSE)

`xian-linter` checks Xian smart contracts before you deploy them. It uses the
same Rust compiler and IR validator as the VM, so it reports the errors that would
make a network refuse the contract. It adds PyFlakes-style warnings from Ruff's
Rust library.

It comes as a standalone executable with a command line and an HTTP service, and
as the Python package
[`xian-tech-linter`](https://pypi.org/project/xian-tech-linter/). The
[user documentation](https://docs.xian.technology/tools/linter) explains the
diagnostics.

## Overview

```mermaid
flowchart LR
  CLI["xian-linter check"] --> Core["Rust linter"]
  HTTP["HTTP service"] --> Core
  Python["Python package"] --> Core
  Core --> Compiler["Xian compiler and IR validator"]
  Core --> Warnings["PyFlakes-style warnings"]
```

The compiler and VM crates come from
[`xian-contracting`](https://github.com/xian-technology/xian-contracting), pinned
in `release-manifest.json`.

## Quick Start

Install the executable from a checkout with Rust 1.98 or later:

```bash
cargo install --path . --locked
xian-linter check contract.py
xian-linter check - < contract.py
```

Or use it from Python:

```bash
pip install xian-tech-linter
```

```python
from xian_linter import lint_code_sync

diagnostics = lint_code_sync("@export\ndef transfer():\n    return 1\n")
```

## Command Line

`check` prints the same JSON as the HTTP service.

| Exit status | Meaning |
| --- | --- |
| 0 | no findings |
| 1 | diagnostics are present |
| 2 | command or I/O failure, invalid contract name, or source that is not valid UTF-8 |

| Option | Meaning |
| --- | --- |
| `--contract-name NAME` | the name the contract will be deployed under |
| `--mode MODE` | the profile: `xian_vm_v2` (default), `xian_vm_v1` for historical contracts, or `python` for V1 compiler rules without IR validation |

In the default `xian_vm_v2` mode, pass the deployment name to catch a contract
that imports itself (`xian.lint.E027`). The `xian_vm_v1` and `python` modes
keep the earlier import rules and skip this check.

```bash
xian-linter check con_token.py --contract-name con_token
```

A name has 1 to 64 lowercase ASCII letters, digits or underscores and starts with
a letter.

## HTTP Service

```bash
xian-linter serve
curl -X POST http://127.0.0.1:8000/lint --data-binary @contract.py
```

| Endpoint | Body |
| --- | --- |
| `POST /lint` | raw source |
| `POST /lint_base64` | standard base64 |
| `POST /lint_gzip` | gzip |

All endpoints accept the query parameters `mode`, `contract_name` and
`whitelist_patterns`. A nonempty comma-separated whitelist replaces the profile's
default list of names that are left out of undefined-name warnings. Invalid
UTF-8 in the decoded source, malformed gzip and invalid contract names return
HTTP 400. Malformed base64 returns HTTP 200 with `success: false` and an
`E000` diagnostic.

Requests are capped at 1,000,000 bytes. Gzip is capped before and after
decompression and may expand by at most 100 times. The compiler limits contract
source to 128 KiB and reports its limits as `xian.limit.*`.

## Python API

```python
from xian_linter import lint_code_inline, lint_code_sync

all_names = lint_code_inline(source, whitelist_patterns=[])
named = lint_code_sync(source, contract_name="con_token")
```

`contract_name` works with `lint_code_sync`, `lint_code_inline` and the async
`lint_code`; an invalid name raises `ValueError`. The Rust API takes the same name
as an optional `ContractName` argument to `lint`.

The package also installs a launcher named `xian-linter`, which only takes
`serve`. Use the standalone executable for `check`, or to run the service without
Python.

## Configuration

These variables configure the HTTP service:

| Setting | Default | Meaning |
| --- | --- | --- |
| `XIAN_LINTER_HOST` | `127.0.0.1` | bind address; use `::1` for IPv6 loopback |
| `XIAN_LINTER_PORT` | `8000` | port |
| `XIAN_LINTER_CORS_ORIGINS` | local origins | comma-separated list that replaces the allowed origins |

## Principles

- **The compiler decides.** Contract rules live in `xian-contracting`. This repo
  does not reimplement them.
- **One result everywhere.** The command line, the service and the Python package
  return the same diagnostics for the same source.
- **Bounded input.** Every way in has a size limit, because the service handles
  untrusted source.

## Key Directories

- `src/` — Rust linter, HTTP server, warnings and Python bindings
- `xian_linter/` — the Python package around the native extension
- `scripts/` — release helper
- `tests/` — Rust and Python tests, with compiler parity checks
- `docs/` — architecture, backlog and release process

## Validation

```bash
cargo fmt --all --check
cargo clippy --locked --all-targets --all-features -- -D warnings
cargo test --locked
uv sync --locked --group dev
uv run --locked ruff check .
uv run --locked ruff format --check .
uv run --locked pytest -q
```

The Python compiler parity tests use fixtures from a sibling `xian-contracting`
checkout. CI uses the commit pinned in `release-manifest.json`.

## Related Docs

- [AGENTS.md](https://github.com/xian-technology/xian-linter/blob/main/AGENTS.md) — guidance for AI agents and contributors
- [docs/ARCHITECTURE.md](https://github.com/xian-technology/xian-linter/blob/main/docs/ARCHITECTURE.md) — component boundaries
- [docs/BACKLOG.md](https://github.com/xian-technology/xian-linter/blob/main/docs/BACKLOG.md) — open work and follow-ups
- [docs/RELEASING.md](https://github.com/xian-technology/xian-linter/blob/main/docs/RELEASING.md) — build and publication gates

## License

MIT, see [LICENSE](https://github.com/xian-technology/xian-linter/blob/main/LICENSE).
