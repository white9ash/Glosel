"""C21 离线用例。只核对版本和命名，不运行安装器。"""

from pathlib import Path
import sys
import unittest


sys.path.insert(0, str(Path(__file__).resolve().parent))
from windows_package import release_info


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


if __name__ == "__main__":
    unittest.main()
