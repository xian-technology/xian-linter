# Releasing

A strict `vX.Y.Z` tag publishes the `xian-tech-linter` wheel and source
distribution to PyPI and attaches native executables to the GitHub release.
Prereleases may use `alpha.N`, `beta.N`, or `rc.N` suffixes.

1. Set the version in `Cargo.toml` and `pyproject.toml`.
2. Refresh `Cargo.lock` and `uv.lock`.
3. If updating Xian Contracting, set the same exact Git commit in both Cargo
   dependencies and in `release-manifest.json`. Update the manifest's crate
   versions and refresh `Cargo.lock`.
4. Run `python3 ../xian-meta/scripts/changelog.py release X.Y.Z`. It dates the
   entries in `CHANGELOG.md`, which become the release notes.
5. Run `uv run --locked python scripts/release_context.py validate-manifest`
   and the full validation from [AGENTS.md](../AGENTS.md).
6. Commit the release inputs and tag the clean commit.

CI verifies the source SHA, pinned crate versions and lockfiles. It tests
the binding and standalone tool, builds and smoke-tests platform wheels and
executables, and verifies the distributions before publishing to PyPI.
