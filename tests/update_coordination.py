"""Local-only staging checks. Run after building the debug binary."""
import os
from pathlib import Path
import tempfile

from updates import Profile

# BLAKE3 test vector for the three bytes "abc".
ABC = "6437b3ac38465133ffb63b75273a8db548c558465d79db03fd359c6cd5bd9d85"


def main():
    with tempfile.TemporaryDirectory() as directory:
        profile = Profile(directory)
        artifact = Path(directory).resolve() / "candidate"
        artifact.write_bytes(b"abc")
        manifest = dict(version="1.2.1", blake3=ABC, cli="1.2.1", skill="1.2.1",
                        mcp="2025-06-18", schema=11, daemon=1)
        stage = dict(path=str(artifact), manifest=manifest)

        assert profile.call("staged")["staged"] is None
        profile.call("stage", stage=stage, ok=False)
        profile.release("1.2.1")
        profile.call("configure", policy="manual")
        profile.call("check")
        profile.call("stage", stage=stage, mcp=True, ok=False)
        for key, value in (("version", "1.2.2"), ("cli", "1.2.0"),
                           ("skill", "1.2.0"), ("mcp", "unknown"),
                           ("schema", 12), ("daemon", 2), ("blake3", "0" * 64)):
            invalid = dict(stage, manifest=dict(manifest, **{key: value}))
            profile.call("stage", stage=invalid, ok=False)
            assert profile.call("staged")["staged"] is None

        if os.name == "posix":
            link = artifact.with_name("linked")
            link.symlink_to(artifact)
            profile.call("stage", stage=dict(stage, path=str(link)), ok=False)

        result = profile.call("stage", stage=stage)
        assert result["staged"] == manifest and result["install_automatic"] is False
        staged = Path(result["artifact"])
        assert staged.read_bytes() == b"abc"
        # Windows may return a canonical extended-length path for the same file.
        assert Path(profile.call("stage", stage=stage)["artifact"]).samefile(staged)
        assert profile.call("staged")["staged"] == manifest
        staged.write_bytes(b"tampered")
        profile.call("staged", ok=False)
        profile.call("stage", stage=stage, ok=False)
        profile.call("configure", policy="disabled")
        profile.call("stage", stage=stage, ok=False)


if __name__ == "__main__":
    main()
