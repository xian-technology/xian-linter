# Tests

`cargo test --locked` exercises the native lint API, command and HTTP
routes. `uv run --locked pytest -q` checks the Python compatibility package,
compiler fixtures and release validation. Compiler fixtures are read from
the sibling `xian-contracting` checkout.
