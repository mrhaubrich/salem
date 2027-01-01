"""Audit stable release contracts and, when supplied, the exact release artifacts."""
import argparse
import hashlib
import json
import io
from pathlib import Path
import re
import tarfile
import tempfile
import tomllib
import zipfile

ROOT = Path(__file__).resolve().parents[1]
PLATFORMS = ("linux-x86_64", "macos-arm64", "macos-x86_64", "windows-x86_64")
DOCS = ("README.md", "BENCHMARKS.md", "GUIDE.md", "MONOREPO.md", "TELEMETRY.md",
        "CHANGELOG.md", "LICENSE", "SECURITY.md", "dependencies.json",
        "skills/salem/SKILL.md")


def sha(data):
    return hashlib.sha256(data).hexdigest()


def require(condition, message):
    if not condition:
        raise ValueError(message)


def contracts():
    version = tomllib.loads((ROOT / "Cargo.toml").read_text())["package"]["version"]
    require(version == "1.0.0", "Unexpected stable version")
    lock = tomllib.loads((ROOT / "Cargo.lock").read_text())
    require([p["version"] for p in lock["package"] if p["name"] == "salem"] == [version],
            "Lockfile version mismatch")
    require(f"version={version}" in (ROOT / "scripts/install.sh").read_text(), "Shell installer version")
    require(f"$version = '{version}'" in (ROOT / "scripts/install.ps1").read_text(), "PowerShell version")
    require(f"## {version}" in (ROOT / "CHANGELOG.md").read_text(), "Missing release notes")
    workflow = (ROOT / ".github/workflows/check.yml").read_text()
    for token in ("needs: [check, desktop]", "refs/heads/main", "gh release create v" + version,
                  "stable_readiness.py --release-dir release", "SALEM_TELEMETRY_VALIDATED_011"):
        require(token in workflow, "Missing release gate: " + token)
    for platform in PLATFORMS:
        require(platform in workflow, "Missing platform: " + platform)
    for name in DOCS[:-2]:
        require((ROOT / name).is_file(), "Missing source document: " + name)
    return version


def safe_names(names):
    return all(name.startswith("salem/") and "\\" not in name and
               all(part not in ("", ".", "..") for part in name.split("/")) for name in names)


def audit_archive(path, report, lock_hash, version, platform):
    expected_name = "salem-" + platform + (".zip" if platform.startswith("windows") else ".tar.gz")
    require(path.name == expected_name and report["artifact"] == expected_name, "Artifact name mismatch")
    require(report["target"] == platform and report["version"] == version, "Artifact identity mismatch")
    require(report["sha256"] == sha(path.read_bytes()), "Archive digest mismatch")
    require(report["lock_sha256"] == lock_hash, "Lockfile digest mismatch")
    require(report["installation"] == "passed" and report["repeated_pack"] is True
            and report["dependencies"] > 0, "Missing package verification")
    if platform.startswith("linux"):
        require(report["rollback"] == "passed" and re.fullmatch(r"[0-9a-f]{64}", report["previous_sha256"]),
                "Missing previous binary verification")
    exe = "salem.exe" if platform.startswith("windows") else "salem"
    if path.suffix == ".zip":
        with zipfile.ZipFile(path) as archive:
            names = archive.namelist()
            require(len(names) == len(set(names)) and safe_names(names), "Unsafe archive entries")
            read = archive.read
            for name in (*DOCS, exe):
                require("salem/" + name in names, "Missing archive entry: " + name)
            payload = {name: read("salem/" + name) for name in (exe, *DOCS)}
    else:
        with tarfile.open(path, "r:gz") as archive:
            members = archive.getmembers()
            names = [m.name for m in members]
            require(len(names) == len(set(names)) and safe_names(names) and all(m.isfile() for m in members), "Unsafe archive entries")
            for name in (*DOCS, exe):
                require("salem/" + name in names, "Missing archive entry: " + name)
            payload = {name: archive.extractfile("salem/" + name).read() for name in (exe, *DOCS)}
    for name in DOCS:
        if name != "dependencies.json":
            require(payload[name] == (ROOT / name).read_bytes(), "Source document mismatch: " + name)
    require(sha(payload[exe]) == report["executable_sha256"], "Executable digest mismatch")
    require(sha(payload["dependencies.json"]) == report["inventory_sha256"], "Inventory digest mismatch")
    require(len(json.loads(payload["dependencies.json"])) == report["dependencies"], "Inventory count mismatch")


def audit_release(directory, version):
    lines = (directory / "SHA256SUMS").read_text().splitlines()
    sums = {}
    for line in lines:
        match = re.fullmatch(r"([0-9a-f]{64})  ([A-Za-z0-9_.-]+)", line)
        require(match is not None, "Malformed checksum line")
        digest, name = match.groups()
        require(name not in sums, "Duplicate checksum")
        sums[name] = digest
    artifacts = {"install.sh", "install.ps1"}
    for platform in PLATFORMS:
        artifacts.add(platform + ".json")
        artifacts.add("salem-" + platform + (".zip" if platform.startswith("windows") else ".tar.gz"))
    require(set(sums) == artifacts, "Unexpected or missing release files")
    require({p.name for p in directory.iterdir()} == artifacts | {"SHA256SUMS"}, "Unexpected release directory entries")
    for name, digest in sums.items():
        require(sha((directory / name).read_bytes()) == digest, "Checksum mismatch: " + name)
    for name in ("install.sh", "install.ps1"):
        require((directory / name).read_bytes() == (ROOT / "scripts" / name).read_bytes(), "Installer mismatch")
    lock_hash = sha((ROOT / "Cargo.lock").read_bytes())
    for platform in PLATFORMS:
        name = "salem-" + platform + (".zip" if platform.startswith("windows") else ".tar.gz")
        report = json.loads((directory / (platform + ".json")).read_text())
        audit_archive(directory / name, report, lock_hash, version, platform)
    return sums


def test_artifact_audit(version):
    # Small synthetic archives test the verifier without executing package contents.
    with tempfile.TemporaryDirectory() as tmp:
        directory = Path(tmp)
        lock_hash = sha((ROOT / "Cargo.lock").read_bytes())
        for platform in PLATFORMS:
            exe = "salem.exe" if platform.startswith("windows") else "salem"
            inventory = b'[{"name":"fixture"}]'
            data = {name: (ROOT / name).read_bytes() for name in DOCS if name != "dependencies.json"}
            data["dependencies.json"] = inventory
            data.update({exe: b"binary", "dependencies.json": inventory})
            name = "salem-" + platform + (".zip" if platform.startswith("windows") else ".tar.gz")
            path = directory / name
            if path.suffix == ".zip":
                with zipfile.ZipFile(path, "w") as archive:
                    for key, value in data.items():
                        archive.writestr("salem/" + key, value)
            else:
                with tarfile.open(path, "w:gz") as archive:
                    for key, value in data.items():
                        member = tarfile.TarInfo("salem/" + key)
                        member.size = len(value)
                        archive.addfile(member, io.BytesIO(value))
            report = dict(target=platform, version=version, artifact=name,
                          sha256=sha(path.read_bytes()), executable_sha256=sha(data[exe]),
                          inventory_sha256=sha(inventory), lock_sha256=lock_hash,
                          dependencies=1, installation="passed", repeated_pack=True,
                          rollback="passed", previous_sha256="a" * 64)
            (directory / (platform + ".json")).write_text(json.dumps(report))
        for name in ("install.sh", "install.ps1"):
            (directory / name).write_bytes((ROOT / "scripts" / name).read_bytes())
        def manifest():
            files = sorted(p for p in directory.iterdir() if p.name != "SHA256SUMS")
            (directory / "SHA256SUMS").write_text(
                "".join(sha(p.read_bytes()) + "  " + p.name + "\n" for p in files))
        manifest()
        audit_release(directory, version)
        archive = directory / "salem-linux-x86_64.tar.gz"
        archive.write_bytes(archive.read_bytes() + b"tampered")
        for update_manifest in (False, True):
            if update_manifest:
                manifest()
            try:
                audit_release(directory, version)
            except ValueError:
                continue
            raise AssertionError("Tampered archive accepted")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--release-dir", type=Path)
    args = parser.parse_args()
    version = contracts()
    test_artifact_audit(version)
    result = dict(version=version, contracts="passed", platforms=list(PLATFORMS),
                  manual_review="not performed by this checker")
    if args.release_dir:
        result["artifacts"] = audit_release(args.release_dir, version)
    print(json.dumps(result, indent=2))
