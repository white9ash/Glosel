"""C23 从锁定的 Windows 构建和本地许可文件生成可离线阅读的第三方声明。"""

import csv
import hashlib
import html
import io
from pathlib import Path
import re
import subprocess


ROOT = Path(__file__).resolve().parents[1]
DOCS = ROOT / "docs"
INVENTORY = DOCS / "windows-dependencies.csv"
REGISTRY = "registry+https://github.com/rust-lang/crates.io-index"
BADGE = ROOT / "crates/glosel/assets/google-translate.png"
BADGE_HASH = "13ba2624dd65b0bd00b41cf775df73f5a1d6c898c78ea7675485dc8b10715380"
NOTICE = re.compile(r"^(licen[cs]e|copying|copyright|notice|authors|patents|unlicense)(?:[._-]|$)", re.I)
# 以下归档没有独立许可文件。允许二选一的按 Apache-2.0 收录。只适用于核对过的版本。
APACHE = {
    "accesskit": "0.24.1", "accesskit_consumer": "0.38.0", "accesskit_windows": "0.34.0",
    "lyon_geom": "1.0.20", "lyon_path": "1.0.19", "svg_fmt": "0.4.5",
    "profiling": "1.0.18", "profiling-procmacros": "1.0.18", "zune-inflate": "0.2.54",
}


def read(path: Path) -> str:
    text = path.read_text(encoding="utf-8-sig").strip()
    if not text or "\0" in text:
        raise ValueError(f"许可文件为空或格式错误 {path.name}")
    return text


def license_files(package: dict, apache: str, mit_terms: str) -> dict[str, str]:
    name, version = package["name"], package["version"]
    base = Path(package["manifest_path"]).parent
    result = {}
    for f in sorted(base.rglob("*")):
        path = f.relative_to(base)
        if path.parts[0] in ("tests", "examples", "test-data", "benches"):
            continue
        if NOTICE.match(f.name) and f.is_file():
            result[path.as_posix()] = read(f)
    if any(Path(f).name.lower().startswith(("license", "licence", "copying", "unlicense"))
           for f in result):
        return result
    license_id = package["license"]
    if APACHE.get(name) == version and "Apache-2.0" in license_id and "AND" not in license_id:
        result["Apache-2.0 (standard)"] = apache
        if name == "zune-inflate":
            result["src/lib.rs"] = read(base / "src/lib.rs").split("*/", 1)[0] + "*/"
    elif (name, version, license_id) == ("taffy", "0.16.1", "MIT"):
        result["MIT (upstream)"] = ("Copyright (c) 2018 Visly Inc.\n"
                                    "Copyright (c) 2026 Taffy Authors\n\n" + mit_terms)
    elif (name, version, license_id) == ("seahash", "4.1.0", "MIT"):
        result["MIT (Cargo authors)"] = "Authors: ticki, Tom Almeida\n\n" + mit_terms
    else:
        raise ValueError(f"缺少许可原文，请核对 {name} {version}")
    return result


def artifact_roles(messages: list[dict], target: str) -> dict[str, str]:
    # 交叉目标目录下的库是目标侧产物。同一包同时用于构建和目标时归目标侧。
    roles = {}
    for msg in messages:
        if msg["reason"] == "compiler-artifact":
            key = msg["package_id"]
            roles.setdefault(key, "host")
            if ("custom-build" not in msg["target"]["kind"]
                    and any(target in Path(f).parts for f in msg["filenames"])):
                roles[key] = "target"
    if "target" not in roles.values():
        raise ValueError("没有发现 Windows 目标构建产物")
    return roles


def check_inventory(expected: str, actual: str) -> None:
    if actual != expected:
        changes = sorted(set(actual.splitlines()) ^ set(expected.splitlines()))
        raise ValueError("依赖或许可发生变化，请复核 docs/windows-dependencies.csv\n"
                         + "\n".join(changes[:6]))


class Texts:
    """相同正文只收录一次，各组件仍分别列出来源、原文件名与编号。"""

    def __init__(self):
        self.numbers = {}

    def reference(self, text: str) -> str:
        return self.numbers.setdefault(text, f"[{len(self.numbers) + 1}]")

    def render(self) -> str:
        return "\n\n".join(f"{n}\n{text}" for text, n in self.numbers.items())


def rust_notices(folder: Path, texts: Texts) -> str:
    # 标准库包含独立的依赖与文件例外。保留索引和所有 pre 正文，仅移除 HTML 排版标签。
    source = read(folder / "COPYRIGHT-library.html")
    if "<pre>" not in source or "Rust Standard Library" not in source:
        raise ValueError("Rust 标准库声明格式已更改")
    source = re.sub(r"<pre>(.*?)</pre>",
                    lambda m: texts.reference(html.unescape(m[1]).strip()), source, flags=re.S)
    plain = html.unescape(re.sub(r"<[^>]+>", "", source))
    return "\n".join(line.strip() for line in plain.splitlines() if line.strip())


def generate(metadata: dict, roles: dict[str, str]) -> tuple[str, str]:
    packages = {p["id"]: p for p in metadata["packages"]}
    third = [packages[key] for key in roles if key not in metadata["workspace_members"]]
    if not third or any(p["source"] != REGISTRY or not p["license"] for p in third):
        raise ValueError("依赖来源或许可不明")
    if hashlib.sha256(BADGE.read_bytes()).hexdigest() != BADGE_HASH:
        raise ValueError("请复核 Google Translate 标识来源")
    rust = Path(subprocess.check_output(["rustc", "--print", "sysroot"], cwd=ROOT,
                                        encoding="utf-8").strip()) / "share/doc/rust"
    texts = Texts()
    apache = read(rust / "licenses/Apache-2.0.txt")
    mit = read(ROOT / "LICENSE")
    terms = mit[mit.index("Permission is hereby granted"):]
    table = io.StringIO()
    writer = csv.writer(table, lineterminator="\n")
    writer.writerow(["name", "version", "scope", "license", "source", "notices_sha256"])
    lines = [read(DOCS / "third-party.md"), read(DOCS / "nsis-zlib.txt"),
             "Windows Cargo dependencies / 依赖索引"]
    for p in sorted(third, key=lambda p: (p["name"], p["version"])):
        name, version = p["name"], p["version"]
        scope = roles[p["id"]]
        source = f"https://crates.io/crates/{name}/{version}"
        files = license_files(p, apache, terms)
        digest = hashlib.sha256()
        lines.append(f"{name} {version} ({scope}) | {p['license']}\n{source}")
        for path, text in files.items():
            digest.update(f"{path}\0{text}\0".encode())
            lines.append(f"  {path} {texts.reference(text)}")
        writer.writerow([name, version, scope, p["license"], source, digest.hexdigest()])
    lines.append(subprocess.check_output(["rustc", "--version"], cwd=ROOT, encoding="utf-8").strip())
    for license_id in ("Apache-2.0", "MIT", "Unicode-3.0", "BSD-2-Clause", "LLVM-exception"):
        lines.append(license_id + " " + texts.reference(read(rust / "licenses" / (license_id + ".txt"))))
    lines.extend([rust_notices(rust, texts), "License texts / 许可正文", texts.render()])
    return table.getvalue(), "\n\n".join(lines) + "\n"
