"""Stage the v10 controller trial while preserving the verified v9 Sunshine tree."""
import hashlib
import json
from pathlib import Path
import shutil
import subprocess
import sys
import zipfile

ROOT = Path(__file__).resolve().parents[1]
WORK = ROOT / ".work/package-current"
STAGE = WORK / "v10"
RECORD = "docs/validation/0.1.20-performance-v10.json"
MOON = "engines/Moonlight/Moonlight.exe"


def digest(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def read(path):
    return json.loads(path.read_text(encoding="utf-8-sig"))


def save(path, obj):
    path.write_text(json.dumps(obj, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")


def update_sources():
    folder = STAGE / "notices/sources"
    archive = folder / "Moonlight-v6.2.0-LLRemote.zip"
    roots = {
        archive.stem: ROOT / "third-party/sources/moonlight",
        "LLRemote-extension": ROOT / "third-party/moonlight-extension",
    }
    # Retain the v9 source file list so build outputs cannot enter this package.
    with zipfile.ZipFile(archive) as previous:
        files = previous.namelist()
    with zipfile.ZipFile(archive, "w", zipfile.ZIP_DEFLATED) as package:
        for name in files:
            prefix, relative = name.split("/", 1)
            package.write(roots[prefix] / relative, name)
    index = folder / "manifest.json"
    entries = read(index)
    for entry in entries:
        if entry["file"] == archive.name:
            entry.update(bytes=archive.stat().st_size, sha256=digest(archive))
        if digest(folder / entry["file"]) != entry["sha256"]:
            raise ValueError(entry["file"])
    save(index, entries)


def main():
    pin = read(ROOT / RECORD)
    base = ROOT / "release/v9.zip"
    if digest(base) != pin["baseArchiveSha256"]:
        raise ValueError("Unexpected v9 package")
    if WORK.exists() or WORK.resolve() != WORK:
        raise FileExistsError("Use a fresh .work/package-current directory")
    WORK.mkdir()
    with zipfile.ZipFile(base) as package:
        package.extractall(WORK)
    (WORK / "v9").rename(STAGE)
    shutil.copyfile(ROOT / "src-tauri/target/release/LLRemote.exe", STAGE / "LLRemote.exe")
    shutil.copyfile(ROOT / ".work/moonlight-build/app/release/Moonlight.exe", STAGE / MOON)
    for name, expected in pin["sha256"].items():
        if digest(STAGE / name) != expected:
            raise ValueError(f"Unexpected build for {name}")
    engines = STAGE / "engines/manifest.json"
    manifest = read(engines)
    manifest["moonlight"]["sha256"] = digest(STAGE / MOON)
    save(engines, manifest)
    components = STAGE / "component-manifest.json"
    save(components, dict(read(components), components=manifest, candidate="v10", verification=RECORD))
    update_sources()
    for name in [RECORD, "docs/AI接手指南.md", "docs/validation/0.1.20-sunshine-startup-v9-delivery.json"]:
        shutil.copyfile(ROOT / name, STAGE / name)
    readme = STAGE / "README.md"
    note = "**试用包 v10** 在 Moonlight 画面内显示性能监测。请完整更新控制端，已使用 v9 的被控端可继续使用。保留 v9 的 Sunshine 启动优化。"
    readme.write_text(readme.read_text(encoding="utf-8").replace("# LL远程\n", "# LL远程\n\n" + note + "\n", 1), encoding="utf-8")
    subprocess.run([sys.executable, ROOT / "scripts/verify-bundle.py", STAGE, "--require-clean-data"], check=True)
    print(STAGE)


if __name__ == "__main__":
    main()
