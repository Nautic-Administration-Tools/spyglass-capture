"""Writes the licence texts of every library in the shipped programs. Usage: licences.py OUTPUT"""
import json, pathlib, subprocess, sys

PROGRAMS = ["spyglass-resident", "spyglass-app", "spyglass-recorder", "spyglass-ai",
            "spyglass-plugin-worker"]
TARGET = "x86_64-pc-windows-msvc"

shipped = set()
for program in PROGRAMS:
    tree = subprocess.run(
        ["cargo", "tree", "--locked", "--offline", "-p", program, "-e", "normal", "--target", TARGET,
         "--prefix", "none", "--format", "{p}"], check=True, capture_output=True, text=True, encoding="utf-8").stdout
    shipped |= {tuple(line.split()[:2]) for line in tree.splitlines() if line.strip()}

data = json.loads(subprocess.run(
    ["cargo", "metadata", "--locked", "--offline", "--format-version", "1", "--filter-platform", TARGET],
    check=True, capture_output=True, encoding="utf-8").stdout)
texts, missing, count = {}, [], 0
for package in sorted(data["packages"], key=lambda p: p["name"]):
    if package["source"] is None or (package["name"], "v" + package["version"]) not in shipped:
        continue
    count += 1
    title = f'{package["name"]} {package["version"]} ({package["license"] or "see text"})'
    folder = pathlib.Path(package["manifest_path"]).parent
    files = [f for f in sorted(folder.iterdir()) if f.is_file()
             and f.name.upper().startswith(("LICENSE", "LICENCE", "COPYING", "NOTICE", "UNLICENSE", "COPYRIGHT"))]
    if not files:
        missing.append(title + "  " + (package["repository"] or ""))
    for file in files:
        text = file.read_text(encoding="utf-8", errors="replace").replace("\r\n", "\n").strip()
        texts.setdefault(text, []).append(title)

out = ["Libraries in Spyglass Capture and their licences.", ""]
for text, users in sorted(texts.items(), key=lambda item: item[1][0]):
    out += ["=" * 80, *dict.fromkeys(users), "-" * 80, text, ""]
if missing:
    out += ["=" * 80, "These packages name their licence but include no text:", *missing, ""]
pathlib.Path(sys.argv[1]).write_text("\n".join(out), encoding="utf-8", newline="\n")
print(f"{count} libraries, {len(texts)} texts, {len(missing)} without a text")
