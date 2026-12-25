# xian_linter

## Purpose

The Python package around the Rust linter in `src/`.

## Contents

- `__init__.py` — `lint_code_inline`, `lint_code_sync`, the diagnostic models and the profile
  constants
- `__main__.py` — `python -m xian_linter`

## Notes

- Import from the package root. The rules live in the Rust code, not here.
