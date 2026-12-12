# /// script
# requires-python = ">=3.9"
# dependencies = []
# ///
"""THIRD-PARTY-NOTICES.txt を作る. 写したrustyfilesの表記と, Windows向けのexeに入る
クレート(マクロは除く)とSQLiteのライセンスをまとめる.

使い方: uv run tools/make-notices.py  (リポジトリの直下で. cargoが要る)
"""
import json
import os
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
OUT = ROOT / "THIRD-PARTY-NOTICES.txt"
TARGET = "x86_64-pc-windows-gnu"
OWN = {"tana", "tana-core", "hikidashi-core"}
# 2つ以上から選べるときはMITを選ぶ(本文が短く, 著作権者の行がある)
PREFER = ["MIT", "Zlib", "Apache-2.0"]
RUSTYFILES = """========================================================================
rustyfiles (single_instance.rs, handover.rs, tray.rs, read_folder.rs, open_file.rs,
crates/core/src/address.rs, crates/app/src/win/address.rs, netprobe.rs,
ui_watch.rs, within.rs, watch_folder.rs, clipboard.rs, drag_out.rs, crates/app/src/win/fileops/,
crates/app/src/win/context_menu/{shell,sta,extpin}.rs)
========================================================================

MIT License

Copyright (c) 2026 Özer Güzel (gelenmedya)

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE."""


def cargo_metadata():
    cargo = os.environ.get("CARGO", str(Path.home() / ".cargo/bin/cargo"))
    out = subprocess.run(
        [cargo, "metadata", "--locked", "--format-version", "1", "--filter-platform", TARGET],
        cwd=ROOT, check=True, capture_output=True, text=True,
    ).stdout
    return json.loads(out)


def shipped_packages(meta):
    """exeに入るパッケージ. ビルド時だけ使うもの(build-dependencies, proc-macro)はたどらない"""
    pkgs = {p["id"]: p for p in meta["packages"]}
    nodes = {n["id"]: n for n in meta["resolve"]["nodes"]}
    root = next(p["id"] for p in meta["packages"] if p["name"] == "tana")
    seen, stack = set(), [root]
    while stack:
        i = stack.pop()
        if i in seen:
            continue
        p = pkgs[i]
        if any("proc-macro" in t["kind"] for t in p["targets"]):
            continue
        seen.add(i)
        for d in nodes[i]["deps"]:
            if any(k["kind"] is None for k in d["dep_kinds"]):
                stack.append(d["pkg"])
    return sorted((pkgs[i] for i in seen if pkgs[i]["name"] not in OWN), key=lambda p: (p["name"], p["version"]))


def choose(expr):
    names = [s.strip("() ") for s in expr.replace("/", " OR ").split(" OR ")]
    for want in PREFER:
        if want in names:
            return want
    return names[0]


def license_text(pkg, lic):
    d = Path(pkg["manifest_path"]).parent
    files = sorted(f for f in d.iterdir() if f.is_file() and f.name.upper().startswith(("LICENSE", "LICENCE", "COPYING")))
    key = {"MIT": "MIT", "Apache-2.0": "APACHE", "Zlib": "ZLIB"}.get(lic, lic.upper())
    hit = [f for f in files if key in f.name.upper()] or ([files[0]] if len(files) == 1 else [])
    if not hit:
        sys.exit(f"{pkg['name']}: {lic}のライセンスファイルが見つからない({[f.name for f in files]})")
    lines = hit[0].read_text(encoding="utf-8").strip().splitlines()
    return "\n".join(line.rstrip() for line in lines)


def main():
    pkgs = shipped_packages(cargo_metadata())
    groups = {}  # 本文 → [(名前 版, 選んだライセンス, 元のライセンス, リポジトリ)]
    for p in pkgs:
        lic = choose(p["license"])
        groups.setdefault(license_text(p, lic), []).append((f"{p['name']} {p['version']}", lic, p["license"], p.get("repository") or ""))

    bar = "=" * 72
    out = [
        "Third-party notices for Tana",
        "",
        RUSTYFILES,
        "",
        "Tana itself is under the MIT License (see LICENSE).",
        "Tana.exe contains the following software. When a crate offers the MIT License",
        "as one of its options, Tana uses that license.",
        "",
    ]
    for text, users in groups.items():
        out.append(bar)
        for name, lic, orig, repo in users:
            out.append(f"{name}  ({lic}; offered as {orig})  {repo}".rstrip())
        out += [bar, "", text, ""]

    if any(p["name"] == "libsqlite3-sys" for p in pkgs):
        out += [
            bar,
            "SQLite (bundled through libsqlite3-sys)  https://sqlite.org/",
            bar,
            "",
            "SQLite is in the public domain. See https://sqlite.org/copyright.html",
            "",
        ]
    OUT.write_text("\n".join(out), encoding="utf-8")
    print(f"{OUT.name}: {len(pkgs)} crates, {len(groups)} license texts")


if __name__ == "__main__":
    main()
