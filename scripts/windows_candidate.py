"""C24 从本次构建的两份 Windows 分发文件复核内容，不执行安装包。"""

import json
from pathlib import Path
import struct
import sys
import zipfile
import zlib

sys.path.insert(0, str(Path(__file__).resolve().parent))
from windows_package import (
    BUILD, DIST, ROOT, TARGET, WindowsRelease, digest, metadata_for_windows, release_info, require,
)


LIMIT = 30_000_000
# NSIS-Tool 3.13.0 的 Unicode System 插件和默认卸载图标补丁。工具变动时重新核对。
SYSTEM_SHA256 = "afe032f942e2ed0bf7494ec08ba813f5739fb522c640bde81d30ecaf9f894432"
ICON_SHA256 = "4d21aba623ef3df1657920682552ea9cda998f29e2e2db6dd08bc75ab6668651"
SIGNATURE = b"\xef\xbe\xad\xdeNullsoftInst"


def blocks(stream: bytes, uninstall: bool) -> list[bytes]:
    """仅接受当前 NSIS 的非固实 zlib 格式，逐块解出安装及卸载内容。"""
    require(len(stream) >= 32 and stream[4:20] == SIGNATURE, "NSIS 头错误")
    flags, header_size, total = struct.unpack_from("<I16xII", stream)
    require(flags == int(uninstall) and total == len(stream), "NSIS 标记或长度错误")
    offset, end = 28, total - 4  # 末尾四字节为 CRC
    result = []
    while offset < end:
        require(offset + 4 <= end, "NSIS 块头截断")
        size, = struct.unpack_from("<I", stream, offset)
        offset += 4
        stop = offset + (size & 0x7fffffff)
        require(offset < stop <= end, "NSIS 块长度错误")
        payload = stream[offset:stop]
        if size >> 31:
            decoder = zlib.decompressobj(-15)
            payload = decoder.decompress(payload)
            require(decoder.eof and not decoder.unused_data, "NSIS 压缩数据不完整或有尾随内容")
        result.append(payload)
        offset = stop
    require(result and len(result[0]) == header_size, "NSIS 指令头大小错误")
    return result


def verify_setup(setup: bytes, exe: bytes, version: str) -> None:
    """安装和升级共用一个主程序块，卸载器另含自己的指令头和插件。"""
    start = setup.find(SIGNATURE) - 4
    require(setup.startswith(b"MZ") and start >= 512, "安装器格式不符")
    require(zlib.crc32(setup[512:-4]) == int.from_bytes(setup[-4:], "little"), "安装器 CRC 不符")
    contents = blocks(setup[start:], False)
    require(len(contents) == 5, "安装包有额外或缺失的组件")
    header, plugin, program, icon, uninstaller = contents
    remove = blocks(uninstaller, True)
    require(len(remove) == 2 and remove[1] == plugin and digest(plugin) == SYSTEM_SHA256
            and digest(icon) == ICON_SHA256, "安装或卸载组件不符")
    require(program == exe, "安装包与便携包的主程序不同")
    transition = f"{version}/{digest(exe)}".encode("utf-16le")
    require(transition in header and "Glosel_C19_".encode("utf-16le") not in header + remove[0],
            "安装登记版本、摘要或目标环境不符")


def verify_zip(archive: Path, exe: bytes, notices: bytes) -> tuple[list[str], bytes]:
    """独立检查最终 ZIP，不信任打包前的暂存目录。"""
    files = {
        "LICENSE.txt": (ROOT / "LICENSE").read_bytes(),
        "THIRD-PARTY-NOTICES.txt": notices,
        "Glosel/glosel.exe": exe,
        "Glosel/glosel.portable": b"",
        "Glosel/README.txt": (ROOT / "docs/portable-readme.txt").read_bytes(),
    }
    with zipfile.ZipFile(archive) as zipped:
        require(sorted(zipped.namelist()) == sorted(files), "便携包清单不符")
        unpacked = zipped.read("Glosel/glosel.exe")
        for name, data in files.items():
            actual = unpacked if name == "Glosel/glosel.exe" else zipped.read(name)
            require(actual == data, f"便携包内容不符 {name}")
    return list(files), unpacked


def measure(name: str, data: bytes) -> dict:
    """以十进制 MB 统计，超出目标时保留实际偏差。"""
    return dict(name=name, bytes=len(data), sha256=digest(data),
                over_target_bytes=max(0, len(data) - LIMIT))


def inspect(folder: Path, release: WindowsRelease) -> dict:
    exe = (BUILD / TARGET / "release/glosel.exe").read_bytes()
    notices = (BUILD / "THIRD-PARTY-NOTICES.txt").read_bytes()
    archive = folder / release.filename(portable=True)
    setup = folder / release.filename(portable=False)
    names, unpacked = verify_zip(archive, exe, notices)
    installer = setup.read_bytes()
    verify_setup(installer, unpacked, release.version)
    return dict(
        version=release.version, target=TARGET, target_bytes=LIMIT,
        portable=measure(archive.name, archive.read_bytes()),
        installer=measure(setup.name, installer),
        executable=measure("Glosel/glosel.exe", unpacked),
        dictionary=None, zip_entries=names, notices_sha256=digest(notices),
        installer_components=["glosel.exe", "System.dll", "Uninstall.exe"],
    )


if __name__ == "__main__":
    metadata = metadata_for_windows()
    print(json.dumps(inspect(DIST, release_info(metadata, sys.argv[1]))))
