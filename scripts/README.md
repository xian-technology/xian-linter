# Scripts

## Contents

- `release_context.py` — checks the release manifest, resolves a tag to an immutable commit,
  checks the pinned sibling source and lockfile versions, and verifies the metadata of the
  Python distribution

## Notes

- The SDKs carry the same helper. `check_release_helper_parity.py` in `xian-meta` checks that
  the copies stay identical.
