# Rust linter

`lib.rs` combines compiler and VM diagnostics with the warnings in
`warnings.rs`. The binary in `main.rs`, HTTP transport in `server.rs`, and
optional Python binding in `python.rs` call the same lint function.
