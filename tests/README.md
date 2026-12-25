# Tests

## Purpose

Tests of the Rust linter and its Python package.

## Contents

- `native_lint.rs`, `native_cli.rs`, `native_http.rs` — lint API, command and HTTP routes;
  run them with `cargo test --locked`
- `test_linter.py` — Python package and compiler fixtures; run it with
  `uv run --locked pytest -q`
- `test_release_context.py` — release checks

## Notes

- Compiler fixtures are read from a sibling checkout of `xian-contracting`.
