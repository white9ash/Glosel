"""C21、C23 和 C24 离线用例。核对版本、命名、声明和分发内容，不运行安装器。"""

from pathlib import Path
import runpy
import struct
import sys
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch
import zipfile
import zlib


sys.path.insert(0, str(Path(__file__).resolve().parent))
from windows_package import release_info
import windows_candidate as candidate
import windows_notices as notices
import windows_package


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
    def test_preview_is_distinct_and_portable_only(self):
        preview = release_info(workspace("0.1.0"), None)
        self.assertEqual(preview.filename(portable=True, preview=True),
                         "Glosel-v0.1.0-windows-x86_64-portable-preview.zip")
        with self.assertRaises(RuntimeError):
            preview.filename(portable=False, preview=True)
        with self.assertRaises(RuntimeError):
            release_info(workspace("0.1.0"), "v0.1.0").filename(portable=True, preview=True)

    def test_only_preview_adds_offline_demo_launcher(self):
        with TemporaryDirectory() as directory:
            folder = Path(directory)
            (folder / "THIRD-PARTY-NOTICES.txt").write_bytes(b"licenses")
            with patch.object(windows_package, "BUILD", folder):
                package = runpy.run_path(str(Path(__file__).with_name("build-portable.py")))["package"]
            normal, preview = folder / "normal.zip", folder / "preview.zip"
            package(normal, b"program")
            package(preview, b"program", preview=True)
            candidate.verify_zip(normal, b"program", b"licenses")
            with self.assertRaises(RuntimeError):
                candidate.verify_zip(preview, b"program", b"licenses")
            with zipfile.ZipFile(normal) as base, zipfile.ZipFile(preview) as demo:
                self.assertEqual(demo.namelist(), base.namelist() + ["Glosel/Demo.cmd"])
                for name in base.namelist():
                    self.assertEqual(demo.read(name), base.read(name))
                self.assertEqual(demo.read("Glosel/Demo.cmd").splitlines(),
                                 [b"@echo off", b"setlocal DisableDelayedExpansion",
                                  b'"%~dp0glosel.exe" --demo'])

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


class CandidateTests(unittest.TestCase):
    def test_final_zip_rejects_extra_files_and_replacements(self):
        files = {
            "Glosel/glosel.exe": b"program",
            "Glosel/glosel.portable": b"",
            "Glosel/README.txt": (candidate.ROOT / "docs/portable-readme.txt").read_bytes(),
            "LICENSE.txt": (candidate.ROOT / "LICENSE").read_bytes(),
            "THIRD-PARTY-NOTICES.txt": b"licenses",
        }
        with TemporaryDirectory() as directory:
            path = Path(directory) / "sample.zip"
            for change in ({}, {"Glosel/GloselData/config.toml": b"test"},
                           {"Glosel/glosel.exe": b"other"}, {"THIRD-PARTY-NOTICES.txt": b""}):
                with zipfile.ZipFile(path, "w") as out:
                    for name, data in (files | change).items():
                        out.writestr(name, data)
                if change:
                    with self.assertRaises(RuntimeError):
                        candidate.verify_zip(path, b"program", b"licenses")
                else:
                    names, program = candidate.verify_zip(path, b"program", b"licenses")
                    self.assertEqual(set(names), set(files))
                    self.assertEqual(program, b"program")

    def test_setup_requires_identical_program_and_known_components(self):
        # 用合成块验证解包逻辑。固定工具链和实际插件在完整候选构建中核验。
        def stream(header, entries, uninstall=False):
            compressed = zlib.compress(header)[2:-4]
            body = struct.pack("<I", len(compressed) | 0x80000000) + compressed
            for entry in entries:
                body += struct.pack("<I", len(entry)) + entry
            return struct.pack("<I16sII", int(uninstall), candidate.SIGNATURE,
                               len(header), len(body) + 32) + body + bytes(4)

        def installer(extra=None, prefix=""):
            header = (prefix + "1.0.0/" + candidate.digest(b"app")).encode("utf-16le")
            remove = stream(b"uninstall", [b"dll"], True)
            data = stream(header, [b"dll", b"app", b"icon", remove] + (extra or []))
            return b"MZ" + bytes(510) + data[:-4] + struct.pack("<I", zlib.crc32(data[:-4]))

        with patch.object(candidate, "SYSTEM_SHA256", candidate.digest(b"dll")), \
                patch.object(candidate, "ICON_SHA256", candidate.digest(b"icon")):
            good = installer()
            candidate.verify_setup(good, b"app", "1.0.0")
            for bad in (good[:-1], good + b"extra", installer([b"other"]),
                        installer(prefix="Glosel_C19_")):
                with self.assertRaises(RuntimeError):
                    candidate.verify_setup(bad, b"app", "1.0.0")
            with self.assertRaises(RuntimeError):
                candidate.verify_setup(good, b"other", "1.0.0")
            with self.assertRaises(RuntimeError):
                candidate.verify_setup(good, b"app", "1.0.1")

    def test_size_deviation_is_in_bytes(self):
        self.assertEqual(candidate.LIMIT, 30_000_000)
        with patch.object(candidate, "LIMIT", 3):
            for size, over in ((2, 0), (3, 0), (4, 1)):
                item = candidate.measure("test", bytes(size))
                self.assertEqual((item["bytes"], item["over_target_bytes"]), (size, over))


if __name__ == "__main__":
    unittest.main()
