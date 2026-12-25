# Rust Linter

## Purpose

The lint engine. Every way to call it ends in the same lint function.

## Contents

- `lib.rs` — the lint function, which combines compiler and VM diagnostics with warnings
- `warnings.rs` — the warnings
- `main.rs` — command line
- `server.rs` — HTTP server
- `python.rs` — optional Python binding
