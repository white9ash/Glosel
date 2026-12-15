"""两种 Windows 分发格式共用的离线构建与检查。"""

import hashlib
import os
from pathlib import Path
import subprocess


ROOT = Path(__file__).resolve().parents[1]
TARGET = "x86_64-pc-windows-msvc"
BUILD = ROOT / "target" / "portable-build"
DIST = ROOT / "target" / "dist"


def require(condition: bool, message: str) -> None:
    if not condition:
        raise RuntimeError(message)


def digest(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def snapshot(folder: Path) -> dict[Path, str]:
    return {p.relative_to(folder): digest(p.read_bytes())
            for p in folder.rglob("*") if p.is_file()}


def build() -> bytes:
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
    exe = (BUILD / TARGET / "release" / "glosel.exe").read_bytes()
    offset = int.from_bytes(exe[60:64], "little")
    require(exe[:2] == b"MZ" and exe[offset:offset + 6] == b"PE\0\0\x64\x86",
            "程序不是 Windows AMD64 PE")
    lower = exe.lower()
    for folder in paths:
        for name in (str(folder), folder.as_posix()):
            for encoding in ("utf-8", "utf-16le"):
                require(name.encode(encoding).lower() not in lower, "程序仍含本机构建路径")
    return exe
