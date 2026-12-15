"""构建 Windows 当前用户安装原型。显式传入 --verify-isolated 才运行隔离安装。"""

import argparse
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import zipfile


sys.path.insert(0, str(Path(__file__).resolve().parent))
from windows_package import (
    DIST, ROOT, WindowsRelease, add_upgrade_options, build, digest, previous_binary, require,
)


PACKAGE = ROOT / "target" / "nsis-tool.3.13.0.nupkg"
PACKAGE_SHA256 = "11b9880836e6d25389a63d2d3f547fd8638c094e5bed4b7ae436e252f8511e3c"


def compile_setup(work: Path, exe: bytes, release: WindowsRelease, test_id: str | None,
                  *, interrupt: bool = False) -> Path:
    # 只在临时目录解包核验过的编译工具。禁止自动载入机器上的 nsisconf.nsh。
    with PACKAGE.open("rb") as package:
        require(digest(package.read()) == PACKAGE_SHA256, "NSIS 工具包摘要不符")
        with zipfile.ZipFile(package) as archive:
            copying = archive.read("tools/COPYING").decode("utf-8").replace("\r\n", "\n")
            require(copying.split("BZIP2 LICENSE")[0].strip()
                    == (ROOT / "docs/nsis-zlib.txt").read_text(encoding="utf-8").strip(),
                    "安装组件许可与 NSIS 归档不符")
            archive.extractall(work / "compiler")
    compiler = work / "compiler" / "tools" / "Bin" / "makensis.exe"
    name = release.filename(portable=False)
    (work / "glosel.exe").write_bytes(exe)
    (work / "glosel.nsi").write_bytes((ROOT / "scripts/glosel.nsi").read_bytes())
    args = [compiler, "/V2", "/WX", "/NOCONFIG", "/INPUTCHARSET", "UTF8",
            f"/DVERSION={release.version}", f"/DOUTPUT={name}", f"/DSHA256={digest(exe)}"]
    if test_id:
        require(not any(c in str(work) for c in '$!@"'), "验收临时路径包含脚本保留字符")
        args.extend([f"/DC19_ROOT={work / '验收 目录'}", f"/DC19_ID={test_id}"])
        if interrupt:
            args.append("/DC20_STOP")
    subprocess.run([*args, "glosel.nsi"], cwd=work, check=True)
    setup = work / name
    require(setup.read_bytes()[:2] == b"MZ", "安装包生成失败")
    return setup


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--release-tag", help="校验正式发布标签，未指定时生成原型")
    parser.add_argument("--verify-isolated", action="store_true",
                        help="单独编译并运行写入临时目录和 HKCU 测试子键的测试包")
    add_upgrade_options(parser)
    args = parser.parse_args()
    require(os.name == "nt", "需要 Windows x86_64")
    require(PACKAGE.is_file(), "请按分发文档准备 target/nsis-tool.3.13.0.nupkg")
    previous = previous_binary(args)
    require(previous is None or args.verify_isolated, "安装升级测试需要 --verify-isolated")
    exe, release = build(args.release_tag)
    DIST.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix="c19-", dir=DIST) as temp:
        work = Path(temp)
        if args.verify_isolated:
            import uuid
            from verify_installer import verify, verify_upgrade

            test_id = uuid.uuid4().hex
            setup = compile_setup(work, exe, release, test_id)
            verify(setup, exe, test_id, release)
            if previous is not None:
                require(previous != exe, "新旧程序必须是不同构建")
                upgrade = work / "upgrade"
                upgrade.mkdir()
                test_id = uuid.uuid4().hex
                # 仅修改测试安装包及其登记版本，不改动旧程序。
                legacy = compile_setup(upgrade, previous, WindowsRelease("0.0.0", True), test_id)
                legacy = legacy.rename(upgrade / "previous.exe")
                stop = compile_setup(upgrade, exe, release, test_id, interrupt=True)
                stop = stop.rename(upgrade / "interrupt.exe")
                current = compile_setup(upgrade, exe, release, test_id)
                verify_upgrade(legacy, stop, current, previous, exe, test_id)
            return
        setup = compile_setup(work, exe, release, None)
        name = setup.name
        checksum = digest(setup.read_bytes())
        sidecar = work / (name + ".sha256")
        sidecar.write_text(f"{checksum}  {name}\n", encoding="ascii", newline="\n")
        setup.replace(DIST / name)
        sidecar.replace(DIST / sidecar.name)
        print(f"EXE {digest(exe)}")
        print(f"SETUP {checksum}  target/dist/{name}")


if __name__ == "__main__":
    main()
