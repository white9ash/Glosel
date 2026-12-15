"""两种 Windows 分发格式共用的离线构建与检查。"""

import argparse
from contextlib import closing
from dataclasses import dataclass
import hashlib
import json
import os
from pathlib import Path
import re
import sqlite3
import subprocess
import time


ROOT = Path(__file__).resolve().parents[1]
MANUAL = "ecdict-p03.sqlite"
TARGET = "x86_64-pc-windows-msvc"
BUILD = ROOT / "target" / "portable-build"
DIST = ROOT / "target" / "dist"


def require(condition: bool, message: str) -> None:
    if not condition:
        raise RuntimeError(message)


def digest(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def move_after_exit(path: Path, destination: Path, *, replace: bool = False) -> Path:
    # Windows 子进程退出后文件有时仍短暂被占用。仅在明确等到退出的正向用例中重试。
    move = path.replace if replace else path.rename
    deadline = time.monotonic() + 2
    while True:
        try:
            return move(destination)
        except PermissionError as error:
            if error.winerror not in (5, 32) or time.monotonic() >= deadline:
                raise
            time.sleep(0.05)


def snapshot(folder: Path) -> dict[Path, str]:
    return {p.relative_to(folder): digest(p.read_bytes())
            for p in folder.rglob("*") if p.is_file()}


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


def add_upgrade_options(parser: argparse.ArgumentParser) -> None:
    parser.add_argument("--verify-upgrade-from", type=Path, metavar="EXE",
                        help="额外使用可信的上一版程序做 C20 隔离升级和恢复测试")
    parser.add_argument("--previous-sha256", help="上一版程序的已知 SHA-256")


def previous_binary(args: argparse.Namespace) -> bytes | None:
    previous = None
    if args.verify_upgrade_from is not None:
        previous = args.verify_upgrade_from.read_bytes()
        require(args.previous_sha256 and digest(previous) == args.previous_sha256.lower(),
                "请核对旧程序和 --previous-sha256")
    else:
        require(args.previous_sha256 is None, "缺少 --verify-upgrade-from")
    return previous


@dataclass(frozen=True)
class WindowsRelease:
    version: str
    prototype: bool

    @property
    def tag(self) -> str:
        return f"v{self.version}"

    def filename(self, *, portable: bool) -> str:
        kind, ext = ("portable", "zip") if portable else ("installer", "exe")
        suffix = "-prototype" if self.prototype else ""
        return f"Glosel-{self.tag}-windows-x86_64-{kind}{suffix}.{ext}"


def verify_updates(app: Path, profile: Path, source: Path, release: WindowsRelease,
                   *, portable: bool) -> None:
    """C22 只在隔离副本中运行，确认实际分发程序的版本和词库操作不触发应用检查。"""
    env = dict(os.environ, APPDATA=str(profile), GLOSEL_PERF="1")

    def run(*args: str) -> bytes:
        result = subprocess.run([app, *args], cwd=source.parent, env=env,
                                capture_output=True, timeout=30, check=True)
        output = result.stdout + result.stderr
        require(b"update_request" not in output, f"{args[0]} 意外检查应用更新")
        return output

    version = f"Glosel {release.version}"
    require(run("--version").strip() == version.encode("ascii"), "程序版本与包名不一致")
    require(f"portable={str(portable).lower()}".encode() in run("--check-config"),
            "未使用预期的数据目录")
    run("--check-dictionary-update", str(source))
    run("--update-dictionary", str(source))
    run("--check-dictionary")
    # 同一日志通道必须收到实测样本，避免未开启计时时将空日志误记为零次。
    samples = run("--measure-dictionary").count(b"dictionary_sample")
    require(samples == 130, "未采集到完整的本地查询样本")
    print(f"C22 {version} portable={portable} 本地查询 {samples} 次，应用更新请求 0 次",
          flush=True)


def release_info(metadata: dict, tag: str | None) -> WindowsRelease:
    members = [p for p in metadata["packages"] if p["id"] in metadata["workspace_members"]]
    versions = {p["version"] for p in members}
    require(len(versions) == 1 and any(p["name"] == "glosel" for p in members),
            "工作区版本不一致或缺少 glosel")
    version = versions.pop()
    parts = version.split(".")
    require(len(parts) == 3 and all(re.fullmatch(r"0|[1-9][0-9]{0,4}", v)
                                   and int(v) <= 65535 for v in parts),
            "正式渠道只打包三段式数字版本，每段不超过 65535")
    release = WindowsRelease(version, prototype=tag is None)
    require(tag is None or tag == release.tag, "发布标签与工作区版本不符")
    return release


def build(tag: str | None) -> tuple[bytes, WindowsRelease]:
    metadata = json.loads(subprocess.check_output(
        ["cargo", "metadata", "--no-deps", "--offline", "--locked", "--format-version=1"],
        cwd=ROOT,
    ))
    release = release_info(metadata, tag)
    # 独立构建缓存，避免把 Cargo、工具链和工作区的本机路径打入原型。
    paths = {Path(os.environ["USERPROFILE"]): "/user", ROOT: "/glosel"}
    for key in ("CARGO_HOME", "RUSTUP_HOME"):
        if os.environ.get(key):
            paths[Path(os.environ[key]).resolve()] = "/" + key.lower()
    flags = "\x1f".join(f"--remap-path-prefix={k}={v}" for k, v in paths.items())
    subprocess.run(
        ["cargo", "build", "--locked", "--offline", "--release", "-p", "glosel",
         "--bin", "glosel", "--target", TARGET, "--target-dir", BUILD],
        cwd=ROOT, env=dict(os.environ, CARGO_ENCODED_RUSTFLAGS=flags), check=True,
    )
    path = BUILD / TARGET / "release" / "glosel.exe"
    exe = path.read_bytes()
    offset = int.from_bytes(exe[60:64], "little")
    require(exe[:2] == b"MZ" and exe[offset:offset + 6] == b"PE\0\0\x64\x86",
            "程序不是 Windows AMD64 PE")
    lower = exe.lower()
    for folder in paths:
        for name in (str(folder), folder.as_posix()):
            for encoding in ("utf-8", "utf-16le"):
                require(name.encode(encoding).lower() not in lower, "程序仍含本机构建路径")
    product = subprocess.check_output([path, "--version"], cwd=ROOT, timeout=15)
    require(product.strip() == f"Glosel {release.version}".encode("ascii"),
            "关于窗口与工作区版本不一致")
    print(f"C21 {product.decode('ascii').strip()}  {release.tag}")
    return exe, release
