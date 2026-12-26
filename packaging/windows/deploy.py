#!/usr/bin/env python3
"""Puts Qt next to a Windows build of Hyperbox, as windeployqt does, from Linux.

windeployqt is a Windows program. This copies the same parts: the Qt DLLs that the binary and
every plugin need (found through their import tables with llvm-readobj), the platform and image
plugins, and the QML modules the app imports. Debug builds of Qt's DLLs and the PDB files stay
out. A `qt.conf` tells Qt where the plugins and the QML modules are. With a runtime folder
(vc-runtime.py), the Microsoft C++ runtime DLLs that the folder needs go in too, so the portable
zip starts on a PC that does not have the runtime installed.

Usage: deploy.py <hyperbox.exe> <Qt for Windows, e.g. ~/qt-win/msvc2022_64> <out folder>
                 [<runtime folder, e.g. ~/qt-win/vc-runtime>]
"""

import re
import shutil
import subprocess
import sys
from pathlib import Path

# Plugin folders that the app loads: the Windows platform, images (jpeg, gif, webp, svg icons),
# and QtMultimedia's backend.
PLUGINS = ["platforms", "imageformats", "iconengines", "multimedia"]
# QML modules the app imports (`import QtQuick`, `QtCore`, `QtMultimedia`, `Qt.labs.platform`,
# `QtWebEngine`, …).
QML = [
    "QML", "Qt", "QtCore", "QtMultimedia", "QtQml", "QtQuick",
    "QtWebChannel", "QtWebEngine", "QtWebEngineCore", "QtWebEngineQuick", "QtPositioning",
]
# Parts of those that the app never loads (paths in the Qt folder). Only the Fusion controls
# style (crates/app/src/platform/windows.rs) and Basic, which it builds on. QtMultimedia plays
# media through Windows Media Foundation (the common formats), not FFmpeg's 60 MB of DLLs.
SKIP = [
    "qml/QtQuick/Controls/FluentWinUI3",
    "qml/QtQuick/Controls/Imagine",
    "qml/QtQuick/Controls/Material",
    "qml/QtQuick/Controls/Universal",
    "qml/QtQuick/Controls/Windows",
    "qml/QtQuick/Controls/Native",
    "qml/QtQuick/NativeStyle",
    "plugins/multimedia/ffmpegmediaplugin.dll",
]
# DLLs that Qt loads at run time with no import: the software OpenGL fallback and the shader
# compiler of the Direct3D backend. Qt for arm64 ships neither; Windows has d3dcompiler_47.
EXTRA = ["opengl32sw.dll", "d3dcompiler_47.dll"]

QT_CONF = """[Paths]
Prefix = .
Plugins = plugins
QmlImports = qml
"""


def imports(binary: Path) -> list[str]:
    out = subprocess.run(
        ["llvm-readobj", "--coff-imports", str(binary)],
        check=True,
        capture_output=True,
        text=True,
    ).stdout
    return re.findall(r"^\s*Name: (\S+\.dll)$", out, re.IGNORECASE | re.MULTILINE)


def is_debug_twin(path: Path) -> bool:
    """A Qt debug DLL: `<name>d.dll` beside its release `<name>.dll`."""
    return path.stem.endswith("d") and path.with_name(path.stem[:-1] + path.suffix).exists()


def copy_tree(qt: Path, src: Path, dst: Path) -> None:
    skip = [qt / s for s in SKIP]
    for item in src.rglob("*"):
        if item.is_dir() or item.suffix == ".pdb" or is_debug_twin(item):
            continue
        if any(item == s or s in item.parents for s in skip):
            continue
        target = dst / item.relative_to(src)
        target.parent.mkdir(parents=True, exist_ok=True)
        shutil.copy2(item, target)


def main() -> None:
    exe, qt, out = (Path(a).resolve() for a in sys.argv[1:4])
    runtime = Path(sys.argv[4]).resolve() if len(sys.argv) > 4 else None
    # The output folder is removed first: it must not hold the binary or Qt.
    if exe.is_relative_to(out) or qt.is_relative_to(out):
        sys.exit(f"the output folder {out} holds {exe} or {qt}")
    if out.exists():
        shutil.rmtree(out)
    out.mkdir(parents=True)
    shutil.copy2(exe, out / exe.name)
    for folder in PLUGINS:
        copy_tree(qt, qt / "plugins" / folder, out / "plugins" / folder)
    for module in QML:
        source = qt / "qml" / module
        if source.exists():
            copy_tree(qt, source, out / "qml" / module)
    for name in EXTRA:
        if (qt / "bin" / name).exists():
            shutil.copy2(qt / "bin" / name, out / name)
    # Qt WebEngine runs its helper process from the app folder and loads its data beside it.
    for name in ["QtWebEngineProcess.exe"]:
        source = qt / "bin" / name
        if source.exists():
            shutil.copy2(source, out / name)
    for name in ["resources", "translations/qtwebengine_locales"]:
        source = qt / name
        if source.exists():
            copy_tree(qt, source, out / name)
    (out / "qt.conf").write_text(QT_CONF)

    # Qt's and the runtime's DLLs that anything in the folder needs, until no new one comes.
    qt_bin = {p.name.lower(): p for p in (qt / "bin").glob("*.dll")}
    if runtime:
        qt_bin |= {p.name.lower(): p for p in runtime.glob("*.dll")}
    done: set[Path] = set()
    while True:
        pending = [p for p in out.rglob("*") if p.suffix in (".exe", ".dll") and p not in done]
        if not pending:
            break
        for binary in pending:
            done.add(binary)
            for name in imports(binary):
                source = qt_bin.get(name.lower())
                if source and not (out / source.name).exists():
                    shutil.copy2(source, out / source.name)
    size = sum(p.stat().st_size for p in out.rglob("*") if p.is_file())
    print(f"{out}: {size / 1e6:.0f} MB")


if __name__ == "__main__":
    main()
