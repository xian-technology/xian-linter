from __future__ import annotations

import sys
import tomllib
from copy import deepcopy
from pathlib import Path

import pytest

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT))

from scripts.release_context import (  # noqa: E402
    load_manifest,
    policy_for_root,
    python_dist_version,
    release_version_from_tag,
    validate_manifest,
    verify_component_lock,
    verify_self_versions,
)


def test_checked_in_release_manifest_and_lock_versions_agree() -> None:
    policy = policy_for_root(ROOT)
    component = validate_manifest(load_manifest(ROOT), policy)
    verify_component_lock(ROOT, policy, component)


def test_manifest_rejects_floating_component_ref() -> None:
    policy = policy_for_root(ROOT)
    manifest = deepcopy(load_manifest(ROOT))
    manifest["components"][policy["component"]]["ref"] = "main"
    with pytest.raises(RuntimeError, match="40-character commit SHA"):
        validate_manifest(manifest, policy)


def test_manifest_rejects_missing_component_package_authority() -> None:
    policy = policy_for_root(ROOT)
    manifest = deepcopy(load_manifest(ROOT))
    packages = manifest["components"][policy["component"]]["packages"]
    packages.pop(next(iter(packages)))
    with pytest.raises(RuntimeError, match="keys must be exactly"):
        validate_manifest(manifest, policy)


def test_release_tag_and_python_version_normalization_are_strict() -> None:
    assert release_version_from_tag("v1.2.3") == "1.2.3"
    assert release_version_from_tag("v1.2.3-beta.4") == "1.2.3-beta.4"
    assert python_dist_version("1.2.3-beta.4") == "1.2.3b4"
    with pytest.raises(RuntimeError, match="release tag must match"):
        release_version_from_tag("v1.2.3-preview.1")


def test_self_project_and_lock_versions_agree() -> None:
    version = tomllib.loads((ROOT / "pyproject.toml").read_text())["project"]["version"]
    verify_self_versions(ROOT, version)


def test_all_linter_platform_wheels_require_native_bindings(tmp_path):
    import io
    import tarfile
    import zipfile

    from scripts.release_context import verify_artifacts

    metadata = b"Name: xian-tech-linter\nVersion: 1.2.3\n"
    with tarfile.open(tmp_path / "source.tar.gz", "w:gz") as archive:
        info = tarfile.TarInfo("source/PKG-INFO")
        info.size = len(metadata)
        archive.addfile(info, io.BytesIO(metadata))

    def wheel(name, extension):
        with zipfile.ZipFile(tmp_path / name, "w") as archive:
            archive.writestr("xian_tech_linter.dist-info/METADATA", metadata)
            archive.writestr("xian_linter/__init__.py", "")
            if extension:
                archive.writestr(f"xian_linter/_native.{extension}", b"binding")

    wheel("linux.whl", "abi3.so")
    wheel("windows.whl", "pyd")
    verify_artifacts(ROOT, tmp_path, "v1.2.3")
    wheel("windows.whl", "")
    with pytest.raises(RuntimeError, match="missing the Rust extension"):
        verify_artifacts(ROOT, tmp_path, "v1.2.3")


@pytest.mark.parametrize("file", ["Cargo.toml", "Cargo.lock"])
@pytest.mark.parametrize("crate", ["xian-compiler-core", "xian-vm-core"])
def test_manifest_rejects_a_different_cargo_revision(tmp_path, file, crate):
    policy = policy_for_root(ROOT)
    component = validate_manifest(load_manifest(ROOT), policy)
    for name in ("Cargo.toml", "Cargo.lock"):
        contents = (ROOT / name).read_text()
        if name == file:
            # Transitive crates can use the same Git source before either direct dependency.
            entry = f"{crate} = " if file == "Cargo.toml" else f'name = "{crate}"'
            before, after = contents.split(entry, 1)
            contents = before + entry + after.replace(component["ref"], "0" * 40, 1)
        (tmp_path / name).write_text(contents)
    with pytest.raises(RuntimeError, match=f"{file} must pin {crate}"):
        verify_component_lock(tmp_path, policy, component)
