# Junta las licencias de las bibliotecas de Rust que entran en rustyviewer.exe. Uso: python licencias.py
import json, os, pathlib, subprocess
os.chdir(os.path.dirname(os.path.abspath(__file__)))
meta = json.loads(subprocess.check_output(["cargo", "metadata", "--format-version", "1", "--filter-platform", "x86_64-pc-windows-msvc"]))
used = {n["id"] for n in meta["resolve"]["nodes"]}
out, sin_texto = [], []
for p in sorted(meta["packages"], key=lambda p: (p["name"], p["version"])):
    if p["id"] not in used or p["name"] == "rustyviewer":
        continue
    folder = pathlib.Path(p["manifest_path"]).parent
    # vendor/: el código en C que algunas bibliotecas traen dentro (libwebp) lleva su propia licencia.
    carpetas = [folder, folder / "vendor"] if (folder / "vendor").is_dir() else [folder]
    files = sorted(f for c in carpetas for f in c.iterdir() if f.is_file() and f.name.upper().startswith(("LICENSE", "LICENCE", "COPYING", "COPYRIGHT", "NOTICE", "PATENTS")))
    out.append(f"\n{'=' * 78}\n{p['name']} {p['version']} ({p['license']})\n{p.get('repository') or ''}\n")
    out += [f"\n--- {f.name}\n{f.read_text(encoding='utf-8', errors='replace')}" for f in files]
    if not files:
        sin_texto.append(p["name"])
pathlib.Path("LICENCIAS-RUST.txt").write_text("".join(out), encoding="utf-8", newline="\n")
print("sin archivo de licencia en su paquete:", ", ".join(sin_texto) or "ninguna")
