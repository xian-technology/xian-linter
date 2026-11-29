# Architecture

- `src/lib.rs` compiles contract source through `xian-compiler-core` and
  validates the resulting IR through `xian-vm-core`. The two dependencies are
  pinned to the same Xian Contracting commit and loaded as Rust libraries.
  Validation uses the VM crate without its Python or storage features.
- `src/warnings.rs` adapts Ruff's stable PyFlakes rules to the existing
  `W001` format. It applies profile or caller whitelists to undefined names
  and reports positions in Unicode code points. Compiler syntax and limit
  diagnostics take precedence.
- `src/main.rs` and `src/server.rs` expose the same lint pipeline as a command
  and HTTP API.
- `src/python.rs` exposes the native engine with PyO3. `xian_linter/` adapts
  the native results to the public Python models and function signatures.
