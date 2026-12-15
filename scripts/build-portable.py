"""离线构建并验证 Windows x86_64 便携原型。仅使用 Python 3.10+ 标准库。"""

import argparse
from contextlib import closing
import json
import os
from pathlib import Path
import sqlite3
import subprocess
import sys
import tempfile
import zipfile


# -I 模式只额外信任本脚本所在目录。
sys.path.insert(0, str(Path(__file__).resolve().parent))
from windows_package import DIST, ROOT, build, digest, require, snapshot


NAME = "Glosel-windows-x86_64-portable-prototype.zip"
MARKER = "glosel.portable"
MANUAL = "ecdict-p03.sqlite"


def package(archive: Path, exe: bytes) -> None:
    # 只加入固定的三项，不能递归复制构建目录或使用过的便携目录。
    files = {
        "Glosel/glosel.exe": exe,
        "Glosel/" + MARKER: b"",
        "Glosel/README.txt": (ROOT / "docs" / "portable-readme.txt").read_bytes(),
    }
    with zipfile.ZipFile(archive, "x") as out:
        for name, data in files.items():
            entry = zipfile.ZipInfo(name, (1980, 1, 1, 0, 0, 0))
            out.writestr(entry, data, compress_type=zipfile.ZIP_DEFLATED, compresslevel=9)
    with zipfile.ZipFile(archive) as zipped:
        require(zipped.namelist() == list(files), "ZIP 清单含缺项、重复项或额外文件")
        for name, data in files.items():
            require(zipped.read(name) == data, f"ZIP 内容或校验不符 {name}")


def make_dictionary(source: Path) -> None:
    # 使用合成小库，不依赖开发机的完整 ECDICT，也不把样例库打入包。
    source.mkdir()
    with closing(sqlite3.connect(source / MANUAL)) as db:
        db.executescript("""
            CREATE TABLE entries(word TEXT PRIMARY KEY COLLATE NOCASE, translation TEXT);
            CREATE TABLE forms(form TEXT PRIMARY KEY, lemma TEXT);
            INSERT INTO entries VALUES ('bilingual','双语的'), ('action','行动');
            INSERT INTO forms VALUES ('actioned','action');
        """)
    data = (source / MANUAL).read_bytes()
    manifest = dict(version=1, bytes=len(data), sha256=digest(data))
    (source / "manifest.json").write_text(json.dumps(manifest), encoding="utf-8")


def verify(archive: Path, work: Path) -> None:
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
    run("--update-dictionary", str(source))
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
    folder = old.rename(parent / "Glosel")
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
    parser.add_argument("--verify-upgrade-from", type=Path, metavar="EXE",
                        help="额外使用可信的上一版程序做 C20 隔离升级和恢复测试")
    parser.add_argument("--previous-sha256", help="上一版程序的已知 SHA-256")
    args = parser.parse_args()
    require(os.name == "nt", "请在 Windows 上构建与验收")
    previous = None
    if args.verify_upgrade_from is not None:
        previous = args.verify_upgrade_from.read_bytes()
        require(args.previous_sha256 and digest(previous) == args.previous_sha256.lower(),
                "请核对旧程序和 --previous-sha256")
    else:
        require(args.previous_sha256 is None, "缺少 --verify-upgrade-from")
    exe = build()
    DIST.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix="c18-", dir=DIST) as temp:
        archive = Path(temp) / NAME
        package(archive, exe)
        verify(archive, Path(temp))
        if previous is not None:
            from verify_portable_upgrade import verify_upgrade

            verify_upgrade(archive, previous, Path(temp) / "source")
        checksum = digest(archive.read_bytes())
        sidecar = archive.with_suffix(".zip.sha256")
        sidecar.write_text(f"{checksum}  {NAME}\n", encoding="ascii", newline="\n")
        # 验收失败时保留此前原型。成功后只替换本脚本的两个输出文件。
        archive.replace(DIST / NAME)
        sidecar.replace(DIST / sidecar.name)
    print("C18 解压、跨目录启动、词库、移动和覆盖检查通过")
    print(f"EXE {len(exe)} bytes  {digest(exe)}")
    print(f"ZIP {(DIST / NAME).stat().st_size} bytes  {checksum}  target/dist/{NAME}")


if __name__ == "__main__":
    main()
