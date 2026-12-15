"""C21 和 C23 离线用例。核对版本、命名和声明，不运行安装器。"""

from pathlib import Path
import sys
from tempfile import TemporaryDirectory
import unittest


sys.path.insert(0, str(Path(__file__).resolve().parent))
from windows_package import release_info
import windows_notices as notices


def workspace(version: str, core: str | None = None) -> dict:
    return {
        "workspace_members": ["app", "core"],
        "packages": [
            {"name": "glosel", "id": "app", "version": version},
            {"name": "glosel-core", "id": "core", "version": core or version},
            {"name": "dependency", "id": "other", "version": "9.9.9"},
        ],
    }


class ReleaseTests(unittest.TestCase):
    def test_names_follow_tag_and_distinguish_prototypes(self):
        data = workspace("1.10.0")
        stable = release_info(data, "v1.10.0")
        prototype = release_info(data, None)
        self.assertEqual(stable.tag, prototype.tag)
        self.assertEqual(stable.filename(portable=True), "Glosel-v1.10.0-windows-x86_64-portable.zip")
        self.assertEqual(stable.filename(portable=False), "Glosel-v1.10.0-windows-x86_64-installer.exe")
        self.assertTrue(prototype.filename(portable=True).endswith("-portable-prototype.zip"))
        self.assertTrue(prototype.filename(portable=False).endswith("-installer-prototype.exe"))

    def test_rejects_inconsistent_builds(self):
        with self.assertRaises(RuntimeError):
            release_info(workspace("1.0.0", "1.0.1"), None)
        for wrong in ["v1.0.1", "1.0.0", "v1.0.0-rc.1", ""]:
            with self.assertRaises(RuntimeError):
                release_info(workspace("1.0.0"), wrong)

    def test_only_stable_windows_versions_can_be_packaged(self):
        self.assertEqual(release_info(workspace("65535.0.0"), None).tag, "v65535.0.0")
        for version in ["1.0", "01.0.0", "1.0.0+sha", "1.0.0-rc.1", "1.65536.0", "1.0.０"]:
            with self.assertRaises(RuntimeError):
                release_info(workspace(version), None)


class NoticeTests(unittest.TestCase):
    def test_target_wins_over_host_and_build_scripts(self):
        def artifact(key, path, kind="lib"):
            return dict(reason="compiler-artifact", package_id=key, filenames=[path],
                        target=dict(kind=[kind]))
        messages = [
            artifact("one", "target/release/tool"),
            artifact("one", "target/win64/release/app"),
            artifact("two", "target/win64/release/script", "custom-build"),
            artifact("three", "target/release/macro", "proc-macro"),
            dict(reason="build-finished"),
        ]
        roles = {"one": "target", "two": "host", "three": "host"}
        self.assertEqual(notices.artifact_roles(messages, "win64"), roles)
        self.assertEqual(notices.artifact_roles(messages[::-1], "win64"), roles)
        with self.assertRaises(ValueError):
            notices.artifact_roles(messages, "other")

    def test_reviewed_inventory_rejects_version_scope_and_text_changes(self):
        reviewed = "example,1.0.0,target,MIT,source,abc\n"
        notices.check_inventory(reviewed, reviewed)
        for value in ("example", "1.0.0", "target", "MIT", "abc"):
            with self.assertRaises(ValueError):
                notices.check_inventory(reviewed, reviewed.replace(value, "changed"))

    def test_nested_notices_and_missing_text(self):
        with TemporaryDirectory() as directory:
            base = Path(directory)
            p = dict(name="unreviewed", version="1", license="MIT",
                     manifest_path=base / "Cargo.toml")
            (base / "AUTHORS").write_text("Authors", encoding="utf-8")
            with self.assertRaises(ValueError):
                notices.license_files(p, "Apache", "MIT")
            for folder in ("src", "tests"):
                (base / folder).mkdir()
                (base / folder / "LICENSE").write_text(folder, encoding="utf-8")
            self.assertEqual(notices.license_files(p, "Apache", "MIT"),
                             {"AUTHORS": "Authors", "src/LICENSE": "src"})
            (base / "LICENSE").write_bytes(b"")
            with self.assertRaises(ValueError):
                notices.license_files(p, "Apache", "MIT")

    def test_missing_archive_license_exception_is_version_specific(self):
        with TemporaryDirectory() as directory:
            p = dict(name="taffy", version="0.16.1", license="MIT",
                     manifest_path=Path(directory) / "Cargo.toml")
            self.assertIn("Taffy Authors", notices.license_files(p, "", "terms")["MIT (upstream)"])
            p["version"] = "0.16.2"
            with self.assertRaises(ValueError):
                notices.license_files(p, "", "terms")

    def test_standard_library_preserves_text_and_shares_identical_notices(self):
        with TemporaryDirectory() as directory:
            folder = Path(directory)
            (folder / "COPYRIGHT-library.html").write_text(
                "<p>Rust Standard Library</p><pre>A &amp; B &lt;C&gt;</pre>" * 2,
                encoding="utf-8")
            texts = notices.Texts()
            self.assertEqual(notices.rust_notices(folder, texts).count("[1]"), 2)
            self.assertEqual(texts.render(), "[1]\nA & B <C>")


if __name__ == "__main__":
    unittest.main()
