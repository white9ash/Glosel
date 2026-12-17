"""C19、C20 隔离测试。仅供 build-installer.py 编译专用路径的验收包后调用。"""

from contextlib import contextmanager
import os
from pathlib import Path
import subprocess
import time
import winreg

from windows_package import (
    WindowsRelease, digest, make_dictionary, move_after_exit, require, snapshot, verify_updates,
)


@contextmanager
def registry(test_id: str):
    # 唯一临时键，不重定向或写入 Windows 实际登录和卸载路径。
    root = winreg.HKEY_CURRENT_USER
    path = "Software\\Glosel_C19_" + test_id
    with winreg.CreateKeyEx(root, path, access=winreg.KEY_ALL_ACCESS) as key:
        try:
            with winreg.CreateKey(key, "Run") as run_key:
                yield key, run_key
        finally:
            for child in ("Uninstall", "Run"):
                try:
                    winreg.DeleteKey(key, child)
                except FileNotFoundError:
                    pass
            winreg.DeleteKey(root, path)


def verify(setup: Path, exe: bytes, test_id: str, release: WindowsRelease) -> None:
    work = setup.parent
    root = work / "验收 目录"
    home = root / "Programs" / "Glosel"
    app = home / "glosel.exe"
    un = home / "Uninstall.exe"
    link = root / "Glosel.lnk"
    profile = root / "profile"
    env = dict(os.environ, APPDATA=str(profile), TEMP=str(work), TMP=str(work))
    portable = root / "另一份" / "GloselData"
    portable.mkdir(parents=True)
    (portable.parent / "glosel.portable").touch()
    (portable / "config.toml").write_bytes(b"version=1")
    foreign = '"C:\\GloselSample\\other.exe"'

    def run(*args, expected=0):
        p = subprocess.run(args, cwd=work, timeout=40, env=env, capture_output=True)
        require(p.returncode == expected, f"{Path(args[0]).name} 退出码 {p.returncode}，预期 {expected}")
        return p.stdout + p.stderr

    def uninstall():
        # NSIS 默认在临时副本中完成卸载，父进程退出后继续观察实际结果。
        run(un, "/S")
        end = time.monotonic() + 15
        while un.exists() and time.monotonic() < end:
            time.sleep(0.1)
        require(not any(p.exists() for p in (app, un, link)), "卸载未清除安装文件")

    def reject_uninstall():
        # 尾参数不带引号，让卸载器直接在测试副本中返回失败码，避免异步误判。
        copy = work / "reject.exe"
        copy.write_bytes(un.read_bytes())
        result = subprocess.run(f'"{copy}" /S _?={home}', cwd=work, timeout=30, env=env)
        require(result.returncode == 1, "意外允许卸载")

    with registry(test_id) as (key, login):
        winreg.SetValueEx(login, "Glosel", 0, winreg.REG_SZ, foreign)
        home.mkdir(parents=True)
        app.write_bytes(b"unrelated")
        run(setup, "/S", expected=1)
        require(app.read_bytes() == b"unrelated", "拒绝覆盖失败")
        app.unlink()
        marker = home / "glosel.portable"
        marker.touch()
        run(setup, "/S", expected=1)
        require(marker.is_file() and not app.exists(), "接管了便携版目录")
        marker.unlink()
        home.rmdir()
        link.write_bytes(b"existing")
        run(setup, "/S", expected=1)
        require(link.read_bytes() == b"existing", "同名快捷方式被改写")
        link.unlink()
        with winreg.CreateKey(key, "Uninstall"):
            run(setup, "/S", expected=1)
        winreg.DeleteKey(key, "Uninstall")
        print("C19 同名文件、便携目录、快捷方式和空登记项冲突均被拒绝", flush=True)

        run(setup, "/S")
        require(app.read_bytes() == exe and un.is_file() and link.is_file(), "安装文件不符")
        require(not profile.exists(), "安装阶段提前写入配置")
        with winreg.OpenKey(key, "Uninstall") as arp:
            for name, value in (("InstallLocation", str(home)), ("UninstallString", f'"{un}"'),
                                ("DisplayName", "Glosel"), ("AppSHA256", digest(exe)),
                                ("LinkSHA256", digest(link.read_bytes())),
                                ("UninstallSHA256", digest(un.read_bytes()))):
                require(winreg.QueryValueEx(arp, name)[0] == value, "登记不符 " + name)
        run(app, "--check-config", expected=1)
        run(app, "--init-config")
        source = work / "source"
        make_dictionary(source)
        verify_updates(app, profile, source, release, portable=False)
        (work / "words.csv").write_text(
            "version,kind,original,definition,source,created_at_ms\n1,word,run,跑,user,42\n",
            encoding="utf-8")
        run(app, "--import-vocabulary", "words.csv")
        other = home / "ecdict-p03.sqlite"
        other.write_bytes(b"keep")
        before = snapshot(root)
        run(setup, "/S")
        require(snapshot(root) == before, "重复安装发生写入")
        require(winreg.QueryValueEx(login, "Glosel")[0] == foreign, "安装篡改登录项")
        print("C19 安装、离线初始化、生词本和同版重装通过", flush=True)

        # 子进程已退出，但 Windows 可能仍短暂占用映像。保留原件再放入异物，
        # 只在准备或还原样例时等待，后面的主动占用反例仍必须立即拒绝卸载。
        original = move_after_exit(app, work / "verified.exe")
        app.write_bytes(b"another program")
        run(setup, "/S", expected=1)
        reject_uninstall()
        require(app.read_bytes() == b"another program", "修改后的程序被覆盖")
        move_after_exit(original, app, replace=True)
        with link.open("rb"):
            reject_uninstall()
        with app.open("rb"):
            reject_uninstall()
        require(snapshot(root) == before, "占用期间误删程序")
        print("C19 外来程序、主程序和快捷方式占用均阻止卸载", flush=True)
        uninstall()
        for p in (app, un, link):
            del before[p.relative_to(root)]
        require(snapshot(root) == before, "卸载更改用户数据、便携副本或其他文件")
        require(winreg.QueryValueEx(login, "Glosel")[0] == foreign, "误删异路径登录项")
        require(winreg.QueryInfoKey(key)[0] == 1, "卸载登记残留")
        print("C19 卸载保留配置、收藏、手动文件、便携数据与异路径登录项", flush=True)

        run(setup, "/S")
        require(other.read_bytes() == b"keep", "重装覆写手动词库")
        require(b"count=1" in run(app, "--check-vocabulary"), "卸载后重装丢失收藏")
        winreg.SetValueEx(login, "Glosel", 0, winreg.REG_SZ, f'"{app}"')
        uninstall()
        require(winreg.QueryInfoKey(login)[1] == 0, "未移除归属匹配的测试登录项")
        require(winreg.QueryInfoKey(key)[0] == 1, "重复卸载登记残留")
        print("C19 卸载后重装沿用收藏，仅移除匹配的测试登录项")

        run(setup, "/S")
        extra = f'"{app}" --demo'
        winreg.SetValueEx(login, "Glosel", 0, winreg.REG_SZ, extra)
        with winreg.OpenKey(key, "Uninstall", access=winreg.KEY_SET_VALUE) as arp:
            winreg.SetValueEx(arp, "Other", 0, winreg.REG_SZ, "keep")
        uninstall()
        require(winreg.QueryValueEx(login, "Glosel")[0] == extra, "误删带参数登录项")
        with winreg.OpenKey(key, "Uninstall") as arp:
            require(winreg.QueryInfoKey(arp)[1] == 1 and
                    winreg.QueryValueEx(arp, "Other")[0] == "keep", "卸载更改其他登记值")
        print("C19 保留同路径带参数登录项和其他登记值")


def verify_upgrade(legacy: Path, stop: Path, current: Path, previous: bytes, exe: bytes,
                   test_id: str) -> None:
    work = current.parent
    root = work / "验收 目录"
    profile = root / "profile"
    home = root / "Programs" / "Glosel"
    app = home / "glosel.exe"
    data = profile / "Glosel"
    config = data / "config.toml"
    env = dict(os.environ, APPDATA=str(profile), TEMP=str(work), TMP=str(work))
    source = work / "dictionary"
    make_dictionary(source)

    def run(*args, expected=0):
        p = subprocess.run(args, cwd=work, timeout=40, env=env, capture_output=True)
        require(p.returncode == expected, f"{Path(args[0]).name} 退出码 {p.returncode}，预期 {expected}")
        return p.stdout + p.stderr

    def registration():
        with winreg.OpenKey(key, "Uninstall") as arp:
            return dict(winreg.EnumValue(arp, i)[:2] for i in range(winreg.QueryInfoKey(arp)[1]))

    def check():
        log = run(app, "--check-config")
        require(all(s in log for s in (b"portable=false", b"provider=GoogleWeb",
                                        b"copy_upload_rules=1")), "安装版权限改变")
        run(app, "--check-dictionary")
        require(b"count=1" in run(app, "--check-vocabulary"), "安装升级丢失收藏")

    with registry(test_id) as (key, login):
        run(legacy, "/S")
        require(app.read_bytes() == previous, "旧包未安装预期程序")
        run(app, "--init-config")
        config.write_text("""version=1
translation.provider='google-web'
selection.copy_enabled=true
[[apps]]
path='C:/Sample/Sample.exe'
copy='edit'
allow_copy_upload=true
[[apps]]
path='C:/Sample/Restricted.exe'
selection='deny'
""", encoding="utf-8")
        run(app, "--update-dictionary", str(source))
        (work / "words.csv").write_text(
            "version,kind,original,definition,source,created_at_ms\n"
            "1,word,bilingual,双语的,user,1700000000123\n", encoding="utf-8")
        run(app, "--import-vocabulary", "words.csv")
        run(app, "--export-vocabulary", "before.json")
        check()
        original = snapshot(root)
        old = registration()
        require(old["DisplayVersion"] == "0.0.0", "未生成旧版登记样例")
        with winreg.OpenKey(key, "Uninstall", access=winreg.KEY_SET_VALUE) as arp:
            winreg.SetValueEx(arp, "DisplayVersion", 0, winreg.REG_SZ, "invalid")
            run(current, "/S", expected=1)
            winreg.SetValueEx(arp, "DisplayVersion", 0, winreg.REG_SZ, old["DisplayVersion"])
        with app.open("rb"):
            run(current, "/S", expected=1)
        require(snapshot(root) == original and registration() == old, "占用失败后未恢复")
        require(winreg.QueryInfoKey(login)[1] == 0, "升级引入登录项")
        print("C20 安装版占用拒绝，旧文件与登记完整", flush=True)

        command = f'"{app}"'
        winreg.SetValueEx(login, "Glosel", 0, winreg.REG_SZ, command)
        run(stop, "/S", expected=86)
        switched = {**original, app.relative_to(root): digest(exe)}
        pending = registration()
        require(snapshot(root) == switched and pending["DisplayVersion"] == "0.0.0"
                and "GloselUpgrade" in pending, "未复现文件已切换但登记尚未更新")
        run(legacy, "/S", expected=1)
        require(registration() == pending and snapshot(root) == switched, "其他包接管恢复")
        run(current, "/S")
        check()
        run(app, "--export-vocabulary", "after.json")
        require((work / "before.json").read_bytes() == (work / "after.json").read_bytes(),
                "升级后收藏导出发生变化")
        updated = registration()
        require(updated["DisplayVersion"] != old["DisplayVersion"]
                and updated["AppSHA256"].lower() == digest(exe) and "GloselUpgrade" not in updated,
                "恢复未完成登记")
        run(legacy, "/S", expected=1)
        run(current, "/S")
        require(snapshot(root) == switched and registration() == updated, "重试或降级保护失败")
        require(winreg.QueryValueEx(login, "Glosel")[0] == command, "登录项变化")
        print("C20 安装升级中断后原包恢复、降级保护及旧服务、权限、词库、收藏和登录项通过")
        run(home / "Uninstall.exe", "/S")
        end = time.monotonic() + 15
        while winreg.QueryInfoKey(key)[0] != 1 and time.monotonic() < end:
            time.sleep(0.1)
        require(winreg.QueryInfoKey(key)[0] == 1 and winreg.QueryInfoKey(login)[1] == 0
                and not app.exists(), "升级后未能卸载")
        print("C20 升级后仍能卸载，测试登录项已清除")

        # 正常升级也不得借机初始化坏配置或开启登录启动。
        run(legacy, "/S")
        saved_config = config.read_bytes()
        config.write_bytes(b"version=99")
        before = snapshot(root)
        run(current, "/S")
        run(app, "--check-config", expected=1)
        run(app, "--init-config", expected=1)
        require(snapshot(root) == {**before, app.relative_to(root): digest(exe)}
                and winreg.QueryInfoKey(login)[1] == 0, "普通升级改变用户文件或登录项")
        config.write_bytes(saved_config)
        check()
        require(registration()["DisplayVersion"] == updated["DisplayVersion"], "版本登记不一致")
        print("C20 普通升级未覆盖版本 99 配置，恢复后复查通过，未添加登录项")
