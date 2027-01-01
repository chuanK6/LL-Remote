"""Regenerate the Tauri, tray and web icons from the original transparent logo."""
from pathlib import Path
from PIL import Image

root = Path(__file__).resolve().parent.parent / 'src-tauri' / 'icons'
with Image.open(root / 'logo.png') as source:
    if source.width != source.height or source.width < 256:
        raise ValueError('Expected a square logo of at least 256 x 256 pixels')
    icon = source.convert('RGBA')

for size in (32, 128):
    icon.resize((size, size), Image.Resampling.LANCZOS).save(root / f'{size}x{size}.png')
icon.save(root / 'icon.ico', sizes=[(s, s) for s in (16, 20, 24, 32, 40, 48, 64, 96, 128, 256)])
