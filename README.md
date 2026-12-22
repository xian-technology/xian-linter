# xian-linter

`xian-linter` checks Xian smart contracts using the same Rust compiler and IR
validator as the VM. It adds PyFlakes-style warnings using Ruff's Rust library.
The standalone executable offers a local command and an HTTP service. Python
applications can also use the same linter through the `xian-tech-linter` package.

## Quick Start

Install the standalone executable from a Git checkout with Rust 1.98 or later:

```bash
cargo install --path . --locked
xian-linter check contract.py
xian-linter check - < contract.py
xian-linter serve
```

`check` prints the same JSON as the HTTP service. It exits with status 0 when
there are no findings, 1 when diagnostics are present, and 2 for a command or
I/O failure. `xian-linter` without arguments starts the service.
Files and standard input must contain valid UTF-8. Invalid source encoding exits
with status 2 and a message on standard error.

The default profile is `xian_vm_v2`. Use `--mode xian_vm_v1` with `check`, or
`?mode=xian_vm_v1` with HTTP, to check historical contracts. The compatibility
mode `python` selects V1 compiler rules and skips VM IR validation.

Without a name, the linter cannot know which contract the source becomes, so
it cannot report a contract that imports itself (`xian.lint.E027`). Pass the
name the contract will be deployed under to check that too:

```bash
xian-linter check con_token.py --contract-name con_token
```

The name must follow the deployment rule: 1 to 64 lowercase ASCII letters,
digits or underscores, starting with a letter. An invalid name exits with
status 2.

## HTTP Service

`POST /lint` takes raw source. `POST /lint_base64` takes standard base64 and
`POST /lint_gzip` takes a gzip body. Each endpoint requires valid UTF-8 after
decoding and returns HTTP 400 for malformed source encoding. All accept `mode`,
`contract_name` and `whitelist_patterns` query parameters. An invalid contract
name returns HTTP 400. A nonempty comma-separated whitelist
replaces the profile's default list of names excluded from undefined-name
warnings.

```bash
curl -X POST http://127.0.0.1:8000/lint --data-binary @contract.py
```

The local bind default is `127.0.0.1:8000`. Use `XIAN_LINTER_HOST` and
`XIAN_LINTER_PORT` to change it. Set `XIAN_LINTER_HOST=::1` for IPv6 loopback.
CORS permits local origins by default. Set `XIAN_LINTER_CORS_ORIGINS` to
replace them with a comma-separated allowlist.

Requests are capped at 1,000,000 bytes. Gzip is capped before and after
decompression and may expand by at most 100 times. The compiler limits
contract source to 128 KiB and reports admission limits as `xian.limit.*`.

## Python API

```bash
pip install xian-tech-linter
```

```python
from xian_linter import lint_code_inline, lint_code_sync

diagnostics = lint_code_sync("@export\ndef transfer():\n    return 1\n")
all_names = lint_code_inline(source, whitelist_patterns=[])
named = lint_code_sync(source, contract_name="con_token")
```

`contract_name` works with `lint_code_sync`, `lint_code_inline` and the async
`lint_code`; an invalid name raises `ValueError`. The Rust API takes the same
name as an optional `ContractName` argument to `lint`.

The package preserves the existing models and inline functions. It also
installs a service launcher named `xian-linter`, which takes no argument but
`serve`. Use the standalone executable for the `check` command or to run the
service without Python.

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

Python compiler parity tests use the fixtures in a sibling
`xian-contracting` checkout. CI uses the commit pinned in
`release-manifest.json`.

## Related Docs

- [AGENTS.md](AGENTS.md) for contributor guidance
- [Architecture](docs/ARCHITECTURE.md) for component boundaries
- [Backlog](docs/BACKLOG.md) for follow-ups
- [Releasing](docs/RELEASING.md) for build and publication gates
