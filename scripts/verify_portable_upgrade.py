"""在打包脚本的临时目录演练便携升级。禁止将实际用户目录作为试验对象。"""

from contextlib import closing
import os
from pathlib import Path
import shutil
import sqlite3
import subprocess
import sys
import zipfile

from windows_package import digest, move_after_exit, require, snapshot


def verify_upgrade(archive: Path, previous: bytes, source: Path) -> None:
    work = archive.parent / "升级 演练"
    live = work / "Glosel"
    live.mkdir(parents=True)
    app = live / "glosel.exe"
    app.write_bytes(previous)
    (live / "glosel.portable").touch()
    profile = work / "profile"
    env = dict(os.environ, APPDATA=str(profile))
    data = live / "GloselData"
    config = data / "config.toml"
    db = data / "vocabulary.sqlite"
    backup = work / "backup"
    stage = work / "stage"
    candidate = stage / "Glosel" / app.name

    def run(*args: str, success: bool = True) -> bytes:
        result = subprocess.run([app, *args], cwd=work, env=env, timeout=30, capture_output=True)
        require(result.returncode == (0 if success else 1), f"C20 退出状态异常 {args[0]}")
        return result.stdout + result.stderr

    def check():
        output = run("--check-config")
        require(all(s in output for s in (b"portable=true", b"provider=GoogleWeb",
                                           b"copy_upload_rules=1", b"enabled_services=1")),
                "旧版服务或权限语义发生改变")
        require(b"count=2" in run("--check-vocabulary"), "旧版收藏数量错误")
        run("--check-dictionary")

    # 仅验证解析结果，不启动监听、模拟复制、读取凭据或联网。
    run("--init-config")
    config.write_text("""version=1
translation.provider='google-web'
selection.copy_enabled=true
[[apps]]
path='C:/Sample/Code.exe'
copy='vscode'
allow_copy_upload=true
[[apps]]
path='C:/Sample/Restricted.exe'
selection='deny'
""", encoding="utf-8")
    (work / "words.csv").write_text(
        'version,kind,original,definition,source,created_at_ms\n'
        '1,word,bilingual,"双语, ""样例""\n第二行",user,1700000000123\n'
        '1,phrase,take into account,考虑到,ecdict,42\n', encoding="utf-8")
    run("--import-vocabulary", "words.csv")
    run("--update-dictionary", str(source))
    check()
    run("--export-vocabulary", "before.json")
    shutil.copytree(live, backup)
    before = snapshot(backup)
    require(snapshot(live) == before, "旧版备份不完整")

    # 中断发生在解压新程序期间，子进程以约定的非零状态退出，留下半份文件。
    stage.mkdir()
    result = subprocess.run([sys.executable, "-I", "-c", """
import os, pathlib, sys, zipfile
with zipfile.ZipFile(sys.argv[1]) as z:
    payload = z.read("Glosel/glosel.exe")
    partial = pathlib.Path(sys.argv[2])
    partial.parent.mkdir()
    partial.write_bytes(payload[:len(payload)//2])
    os._exit(86)
""", archive, candidate], timeout=30)
    with zipfile.ZipFile(archive) as zipped:
        payload = zipped.read("Glosel/glosel.exe")
        require(payload != previous, "请选择不同构建的旧版 EXE")
        require(result.returncode == 86 and candidate.stat().st_size == len(payload) // 2,
                "未复现解压中断")
        require(snapshot(live) == before, "解压中断污染原目录")
        candidate.parent.rename(work / "incomplete")
        zipped.extractall(stage)
    require(candidate.read_bytes() == payload, "重新解压后的程序不完整")
    # 用户在替换前取消，暂存目录移走后原程序可再次运行。
    stage.rename(work / "cancelled")
    check()
    require(snapshot(live) == before, "取消后数据改变")
    (work / "cancelled").rename(stage)

    def blocked():
        try:
            candidate.replace(app)
        except PermissionError:
            require(candidate.read_bytes() == payload and app.read_bytes() == previous,
                    "占用失败后文件不完整")
        else:
            raise RuntimeError("程序被占用时仍允许替换")

    with app.open("rb"):
        blocked()
    # 短暂持有生词本写锁，复测时只运行旧版离线检查进程。
    with closing(sqlite3.connect(db)) as conn:
        conn.execute("BEGIN EXCLUSIVE")
        with subprocess.Popen([app, "--check-vocabulary"], cwd=work, env=env,
                              stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL) as proc:
            try:
                require(proc.poll() is None, "旧进程已退出")
                blocked()
                require(proc.poll() is None, "未在进程运行期间完成替换检查")
            finally:
                conn.rollback()
            require(proc.wait(timeout=10) == 0, "释放锁后旧进程未恢复")
    require(snapshot(live) == before, "占用试验改变旧目录")
    print("C20 便携解压中断、替换前取消、文件占用及旧程序运行中拒绝覆盖通过")

    move_after_exit(candidate, app, replace=True)
    check()
    run("--export-vocabulary", "after.json")
    require((work / "before.json").read_bytes() == (work / "after.json").read_bytes(),
            "收藏内容或时间改变")
    upgraded = {**before, Path(app.name): digest(payload)}
    require(snapshot(live) == upgraded, "升级修改了程序以外的文件")

    # 在升级后的临时副本分别模拟配置、词库清单和生词本损坏，按备份逐项恢复。
    manifest = data / "dictionaries" / "active.json"
    for path, invalid, flag in ((config, b"version=99", "--check-config"),
                                (config, b"version=[", "--check-config"),
                                (manifest, b"{", "--check-dictionary"),
                                (db, db.read_bytes()[:100], "--check-vocabulary")):
        path.write_bytes(invalid)
        damaged = snapshot(live)
        run(flag, success=False)
        if path == config:
            run("--init-config", success=False)
        require(snapshot(live) == damaged, "损坏数据未保留")
        shutil.copyfile(backup / path.relative_to(live), path)
        check()
    require(snapshot(live) == upgraded and snapshot(backup) == before and not profile.exists(),
            "恢复、备份或安装版隔离检查失败")
    print(f"C20 服务、权限、两条收藏与时间、词库、损坏保护和备份恢复通过 OLD {digest(previous)}")
