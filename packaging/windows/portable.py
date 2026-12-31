#!/usr/bin/env python3
"""Makes AudioDeckPortable_….paf.exe: portable.py <program folder> <version> <unpacked PortableApps.com Installer> <NSIS> <out folder>

Does what the PortableApps.com Installer wizard does, on Linux: its installer script is used unchanged,
only the PortableApps.comInstallerConfig.nsh that the wizard would write comes from here.
"""
import configparser, os, shutil, subprocess, sys, tempfile, time
from pathlib import Path

prog, version, tool, nsis, out = Path(sys.argv[1]), sys.argv[2], Path(sys.argv[3]), Path(sys.argv[4]), Path(sys.argv[5]).resolve()
here = Path(__file__).resolve().parent
icon = here.parent.parent / "assets/icon.ico"
y, m, d, h, i = map(int, version.split("."))
numbers = f"{y}.{m * 100 + d}.{h * 100 + i}.0"
if not (tool / "App/installer/PortableApps.comInstaller.nsi").is_file():
    sys.exit(f"error: unpack PortableApps.comInstaller_….paf.exe in {tool} (see packaging/windows/README.md)")
own = (nsis / "bin/makensis").is_file()
env = dict(os.environ, **({"NSISDIR": str((nsis / "share/nsis").resolve())} if own else {}))
makensis = str((nsis / "bin/makensis").resolve()) if own else "makensis"


def compile(script, *args):
    r = subprocess.run([makensis, "-V2", *args, script.name], cwd=script.parent, env=env, capture_output=True, text=True)
    if r.returncode:
        sys.exit(f"error: {script.name}\n{r.stdout[-3000:]}{r.stderr[-1500:]}")


with tempfile.TemporaryDirectory() as t:
    app = Path(t) / "AudioDeckPortable"
    info, src = app / "App/AppInfo", app / "Other/Source"
    shutil.copytree(prog, app / "App/AudioDeck")
    info.mkdir()
    src.mkdir(parents=True)
    text = (here / "portable/appinfo.ini").read_text().replace("@NUMBERS@", numbers).replace("@VERSION@", version)
    (info / "appinfo.ini").write_text(text, newline="\r\n")
    (info / "installer.ini").write_text((here / "portable/installer.ini").read_text(), newline="\r\n")
    shutil.copy(icon, info / "appicon.ico")
    for p in (here / "portable").glob("appicon_*.png"):
        shutil.copy(p, info)
    shutil.copy(here / "portable/help.html", app)
    for n in ("LICENSE", "NOTICE"):
        shutil.copy(here.parent.parent / n, src / f"{n}.txt")
    shutil.copy(here / "portable/launcher.nsi", src / "AudioDeckPortable.nsi")
    compile(src / "AudioDeckPortable.nsi", f"-DVERSION={version}", f"-DNUMBERS={numbers}", f"-DICON={icon}", f"-DOUT={app / 'AudioDeckPortable.exe'}")

    ini = configparser.ConfigParser(interpolation=None)
    ini.optionxform = str
    ini.read_string(text)
    ins = configparser.ConfigParser(interpolation=None)
    ins.read(here / "portable/installer.ini")
    det, name = ini["Details"], f"{ini['Details']['AppID']}_{version}_{ini['Details']['Language']}"
    config = {
        "PORTABLEAPPNAME": det["Name"], "PORTABLEAPPNAMEDOUBLEDAMPERSANDS": det["Name"].replace("&", "&&"), "APPID": det["AppID"],
        "VERSION": numbers, "FILENAME": name, "REQUIRESADMIN": "no", "FINISHPAGERUN": ini["Control"]["Start"],
        "CHECKRUNNING": ins["CheckRunning"]["CloseEXE"], "CLOSENAME": ins["CheckRunning"]["CloseName"], "ADDONSDIRECTORYPRESERVE": "NONE",
        "INSTALLERCOMMENTS": "For additional details, visit PortableApps.com", "INSTALLERADDITIONALTRADEMARKS": "",
        "INSTALLERLANGUAGE": det["Language"], "REMOVEAPPDIRECTORY": "true", "REMOVEOTHERDIRECTORY": "true",
    }
    shutil.copytree(tool / "App/installer", src, dirs_exist_ok=True)
    # the app's icon at the top of the pages, as their own tool (MakeHeader.exe, Windows only) puts it there; all else stays theirs
    shutil.copy(here / "portable/header.bmp", src / "PortableApps.comInstallerHeader.bmp")
    shutil.copy(here / "portable/header_rtl.bmp", src / "PortableApps.comInstallerHeaderRTL.bmp")
    (src / "PortableApps.comInstallerConfig.nsh").write_text("".join(f'!define {k} "{v}"\n' for k, v in config.items()), encoding="utf-8-sig")
    now = time.localtime()
    (info / "pac_installer_log.ini").write_text(
        "[PortableApps.comInstaller]\nInfo1=Do not delete or modify this file. It may be necessary for this app to function correctly.\n"
        f"Run=false\nPackagingDate={time.strftime('%Y-%m-%d', now)}\nPackagingTime={time.strftime('%H:%M:%S', now)}\n", newline="\r\n")
    inc = tool / "App/nsis/Include"
    compile(src / "PortableApps.comInstaller.nsi", f"-X!addincludedir \"{inc}\"", f"-X!addplugindir /x86-unicode \"{tool / 'App/nsis/Plugins/x86-unicode'}\"")
    shutil.move(Path(t) / f"{name}.paf.exe", out / f"{name}.paf.exe")
