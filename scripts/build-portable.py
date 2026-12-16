"""离线构建并验证 Windows x86_64 便携包。仅使用 Python 3.10+ 标准库。"""

import argparse
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import zipfile


# -I 模式只额外信任本脚本所在目录。
sys.path.insert(0, str(Path(__file__).resolve().parent))
from windows_package import (
    BUILD, DIST, MANUAL, ROOT, add_upgrade_options, build, digest, make_dictionary,
    WindowsRelease, move_after_exit, previous_binary, require, snapshot, verify_updates,
)


MARKER = "glosel.portable"


def package(archive: Path, exe: bytes, *, preview: bool = False) -> None:
    """按固定清单创建 ZIP，只有开发预览包附带双击演示入口。"""
    # 声明放在归档根目录，程序自身也嵌入同样的文本，单独替换程序时随版本更新。
    files = {
        "LICENSE.txt": (ROOT / "LICENSE").read_bytes(),
        "THIRD-PARTY-NOTICES.txt": (BUILD / "THIRD-PARTY-NOTICES.txt").read_bytes(),
        "Glosel/glosel.exe": exe,
        "Glosel/" + MARKER: b"",
        "Glosel/README.txt": (ROOT / "docs" / "portable-readme.txt").read_bytes(),
    }
    if preview:
        # 只调用同一目录的程序，不依赖工作目录或 PATH，也不转发额外参数。
        files["Glosel/Demo.cmd"] = (
            b'@echo off\r\nsetlocal DisableDelayedExpansion\r\n"%~dp0glosel.exe" --demo\r\n'
        )
    with zipfile.ZipFile(archive, "x") as out:
        for name, data in files.items():
            entry = zipfile.ZipInfo(name, (1980, 1, 1, 0, 0, 0))
            out.writestr(entry, data, compress_type=zipfile.ZIP_DEFLATED, compresslevel=9)
    with zipfile.ZipFile(archive) as zipped:
        require(zipped.namelist() == list(files), "ZIP 清单含缺项、重复项或额外文件")
        for name, data in files.items():
            require(zipped.read(name) == data, f"ZIP 内容或校验不符 {name}")


def verify(archive: Path, work: Path, release: WindowsRelease) -> None:
    # 只运行本轮已逐项核对的归档。工作目录与两份数据目录互不重叠。
    cwd = work / "运行 目录"
    cwd.mkdir()
    appdata = work / "profile"
    standard = appdata / "Glosel"
    standard.mkdir(parents=True)
    (standard / "config.toml").write_text("version=99", encoding="utf-8")
    baseline = snapshot(appdata)
    source = work / "source"
    make_dictionary(source)
    csv = "version,kind,original,definition,source,created_at_ms\n1,word,run,跑,user,42\n"
    (cwd / "sample.csv").write_text(csv, encoding="utf-8")
    with zipfile.ZipFile(archive) as zipped:
        zipped.extractall(work)
    require((work / "LICENSE.txt").read_bytes() == (ROOT / "LICENSE").read_bytes()
            and (work / "THIRD-PARTY-NOTICES.txt").read_bytes()
            == (BUILD / "THIRD-PARTY-NOTICES.txt").read_bytes(), "解压后的许可文本不符")
    folder = work / "Glosel"
    data = folder / "GloselData"

    def run(*args: str, success: bool = True) -> str:
        result = subprocess.run(
            [folder / "glosel.exe", *args], cwd=cwd, timeout=30,
            env=dict(os.environ, APPDATA=str(appdata)), capture_output=True,
        )
        require(result.returncode == (0 if success else 1), f"退出状态异常 {args[0]}")
        return (result.stdout + result.stderr).decode("utf-8")

    run("--check-config", success=False)
    require(not data.exists(), "只读检查意外创建了数据")
    run("--init-config")
    config = data / "config.toml"
    require("portable=true" in run("--check-config"), "未使用便携配置")
    config.write_text("version=1\nicon.enabled=false\ntranslation.provider='offline'\n",
                      encoding="utf-8")
    run("--import-vocabulary", "sample.csv")
    run("--export-vocabulary", "before.json")
    run("--check-dictionary", success=False)
    manual_data = (source / MANUAL).read_bytes()
    (folder / MANUAL).write_bytes(manual_data)
    run("--check-dictionary")
    verify_updates(folder / "glosel.exe", appdata, source, release, portable=True)
    # 移走手动库，保证托管库能单独重开，再放回以核对覆盖后的保留情况。
    manual = (folder / MANUAL).rename(work / MANUAL)
    run("--check-dictionary")
    manual.rename(folder / MANUAL)
    saved = snapshot(data)
    require(all(Path(p) in saved for p in
                ("config.toml", "vocabulary.sqlite", "dictionaries/active.json")),
            "便携数据位置错误")
    managed = Path("dictionaries") / f"ecdict-1-{digest(manual_data)}.sqlite"
    require(saved.get(managed) == digest(manual_data), "托管词库摘要错误")

    old = folder
    parent = work / "移动 后"
    parent.mkdir()
    folder = move_after_exit(old, parent / "Glosel")
    data = folder / "GloselData"
    require("portable=true" in run("--check-config"), "移动后未使用便携配置")
    require("count=1" in run("--check-vocabulary"), "移动后收藏数量错误")
    run("--check-dictionary")
    # 只在临时副本中模拟旧程序文件，确认整包覆盖确实替换它且未覆盖用户数据。
    (folder / "glosel.exe").write_bytes(b"old executable placeholder")
    with zipfile.ZipFile(archive) as zipped:
        zipped.extractall(parent)
        require((folder / "glosel.exe").read_bytes() == zipped.read("Glosel/glosel.exe"),
                "程序未替换")
    require("portable=true" in run("--check-config"), "替换后未使用便携配置")
    run("--check-dictionary")
    run("--export-vocabulary", "after.json")
    require((cwd / "before.json").read_bytes() == (cwd / "after.json").read_bytes(),
            "覆盖后导出内容发生变化")
    require(saved == snapshot(data) and (folder / MANUAL).read_bytes() == manual_data,
            "移动或替换后便携数据发生变化")
    require(not old.exists() and not (cwd / "GloselData").exists()
            and snapshot(appdata) == baseline, "发生跨目录写入")


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    channel = parser.add_mutually_exclusive_group()
    channel.add_argument("--release-tag", help="校验正式发布标签，默认生成原型")
    channel.add_argument("--preview", action="store_true", help="生成含离线演示入口的开发预览包")
    add_upgrade_options(parser)
    args = parser.parse_args()
    require(os.name == "nt", "请在 Windows 上构建与验收")
    previous = previous_binary(args)
    exe, release = build(args.release_tag)
    name = release.filename(portable=True, preview=args.preview)
    DIST.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix="c18-", dir=DIST) as temp:
        archive = Path(temp) / name
        package(archive, exe, preview=args.preview)
        verify(archive, Path(temp), release)
        if previous is not None:
            from verify_portable_upgrade import verify_upgrade

            verify_upgrade(archive, previous, Path(temp) / "source")
        checksum = digest(archive.read_bytes())
        sidecar = archive.with_suffix(".zip.sha256")
        sidecar.write_text(f"{checksum}  {name}\n", encoding="ascii", newline="\n")
        # 验收失败时保留此前原型。成功后只替换本脚本的两个输出文件。
        archive.replace(DIST / name)
        sidecar.replace(DIST / sidecar.name)
    print("C18 解压、跨目录启动、词库、移动和覆盖检查通过")
    print(f"EXE {len(exe)} bytes  {digest(exe)}")
    print(f"ZIP {(DIST / name).stat().st_size} bytes  {checksum}  target/dist/{name}")


if __name__ == "__main__":
    main()
