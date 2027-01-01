# Changelog

The headings set the next version, see the
[changelog rules](https://github.com/xian-technology/xian-meta/blob/main/docs/REPO_CONVENTIONS.md#changelog).
Earlier releases are on [GitHub](https://github.com/xian-technology/xian-linter/releases).

## Unreleased

## 0.7.1 - 2027-01-01

### Fixed

- Contract loading and IR validation use `xian-vm-core` 0.5.0, matching
  the node. Diagnostic codes and command-line options are unchanged.

## 0.7.0 - 2026-12-28

### Added

- A contract whose code outside its functions fails is reported as `XVM003`. A
  network with execution revision 23 refuses such a contract. Code that needs
  other contracts, stored values, the caller, the time or the chain, or a long
  calculation is not judged.

### Changed

- Contracts are checked with the rules of `xian-tech-compiler-core` 0.4.0. It
  refuses some contracts that passed before, as a network with execution
  revision 23 does. The changelog of that package lists the new rules.

### Fixed

- The `xian-linter` command of the Python package answers `--help` and refuses
  unknown arguments. It started a server for both.
- `lint_code` can be imported from `xian_linter`, as the README says.
