"""Build the v9 Sunshine trial from the clean 0.1.20 release in an isolated stage."""
import hashlib
import json
from pathlib import Path
import shutil
import subprocess
import sys
import urllib.request
import zipfile

ROOT = Path(__file__).resolve().parents[1]
BASE = "LLRemote-Portable-x64-0.1.20"
BASE_SHA = "5bff1bdf0baf1a4cf105bfef6b571f2a0242114bc7488fdd3a3ddae9e3e2a011"
RECORD = Path("docs/validation/0.1.20-sunshine-startup-v9.json")
PIN = json.loads((ROOT / RECORD).read_text(encoding="utf-8"))["sunshine"]
VERSION = PIN["version"]
WORK = ROOT / ".work/package-current"
STAGE = WORK / "v9"


def verify(path, expected):
    with path.open("rb") as stream:
        if hashlib.file_digest(stream, "sha256").hexdigest() != expected:
            raise ValueError(f"SHA-256 mismatch for {path.name}")


def fetch(name, url, expected):
    path = ROOT / ".work/sunshine-init-study" / name
    path.parent.mkdir(parents=True, exist_ok=True)
    if not path.exists():
        with urllib.request.urlopen(url, timeout=120) as response:
            data = response.read()
        if hashlib.sha256(data).hexdigest() != expected:
            raise ValueError(f"Download SHA-256 mismatch for {name}")
        path.write_bytes(data)
    verify(path, expected)
    return path


def save(path, data):
    path.write_text(json.dumps(data, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")


def main():
    base = ROOT / "release" / (BASE + ".zip")
    verify(base, BASE_SHA)
    runtime = fetch("lite.zip", f"https://github.com/SunshineStream/Sunshine/releases/download/v{VERSION}/Sunshine-Windows-AMD64-lite.zip", PIN["archiveSha256"])
    source = fetch("source.zip", f"https://codeload.github.com/SunshineStream/Sunshine/zip/refs/tags/v{VERSION}", PIN["sourceArchiveSha256"])
    if WORK.exists() or WORK.resolve() != WORK:
        raise FileExistsError("Use a fresh .work/package-current directory")
    WORK.mkdir()
    with zipfile.ZipFile(base) as package:
        # Keep the bundled VC runtime, replace all other Sunshine files as a set.
        crt = {p.name for p in (ROOT / "runtimes/VC/x64").glob("*.dll")}
        for item in package.infolist():
            rel = Path(item.filename).relative_to(BASE)
            if rel.parts[:2] == ("engines", "Sunshine") and rel.name not in crt:
                continue
            if rel.name.startswith("Sunshine-v") and rel.suffix == ".zip":
                continue
            package.extract(item, WORK)
    (WORK / BASE).rename(STAGE)
    with zipfile.ZipFile(runtime) as package:
        package.extractall(STAGE / "engines")
    exe = STAGE / "engines" / PIN["executable"]
    verify(exe, PIN["upstreamSha256"])
    # Apply the existing Unicode manifest conversion only inside the trial.
    script = STAGE / "scripts/prepare-sunshine-unicode.py"
    script.parent.mkdir()
    shutil.copyfile(ROOT / "scripts" / script.name, script)
    subprocess.run([sys.executable, script], check=True)
    verify(exe, PIN["sha256"])
    (STAGE / ".work/sunshine-upstream-original.exe").rename(WORK / "upstream.exe")
    (STAGE / ".work").rmdir()
    script.unlink()
    script.parent.rmdir()

    engines = STAGE / "engines/manifest.json"
    manifest = json.loads(engines.read_text(encoding="utf-8"))
    old = manifest["sunshine"]["version"]
    manifest["sunshine"]["version"] = VERSION
    save(engines, manifest)
    components = STAGE / "component-manifest.json"
    metadata = json.loads(components.read_text(encoding="utf-8-sig"))
    metadata.update(components=manifest, candidate="v9", verification=RECORD.as_posix())
    save(components, metadata)
    notice = STAGE / "notices/THIRD-PARTY-NOTICES.md"
    notice.write_text(notice.read_text(encoding="utf-8").replace(old, VERSION), encoding="utf-8")
    archive = STAGE / PIN["sourceArchive"]
    shutil.copyfile(source, archive)
    index = archive.parent / "manifest.json"
    entries = json.loads(index.read_text(encoding="utf-8"))
    for entry in entries:
        if entry["file"] == f"Sunshine-v{old}.zip":
            entry.update(file=archive.name, bytes=archive.stat().st_size, sha256=PIN["sourceArchiveSha256"])
        verify(index.parent / entry["file"], entry["sha256"])
    save(index, entries)
    shutil.copyfile(ROOT / RECORD, STAGE / RECORD)
    subprocess.run([sys.executable, ROOT / "scripts/verify-bundle.py", STAGE, "--require-clean-data"], check=True)
    print(STAGE)


if __name__ == "__main__":
    main()
