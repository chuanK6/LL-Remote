"""Import 13 numbered images and prepare native PNGs and matching UI previews."""
import argparse
import hashlib
import json
from pathlib import Path

from PIL import Image, ImageOps

root = Path(__file__).resolve().parent.parent
parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument('--source', type=Path, default=root / 'component-tools/privacy-wallpapers')
args = parser.parse_args()
source = args.source.resolve()
inputs = []
for index in range(1, 14):
    matches = [path for path in source.iterdir() if path.is_file() and path.stem == str(index)
               and path.suffix.lower() in {'.png', '.webp', '.jpg', '.jpeg'}]
    if len(matches) != 1:
        raise ValueError(f'Expected exactly one image numbered {index}')
    with Image.open(matches[0]) as image:
        image.verify()
    inputs.append(matches[0])

wallpapers = root / 'component-tools/privacy-wallpapers'
previews = root / 'src/assets/privacy-previews'
wallpapers.mkdir(parents=True, exist_ok=True)
previews.mkdir(parents=True, exist_ok=True)
records = []
for index, path in enumerate(inputs, 1):
    with Image.open(path) as original:
        image = ImageOps.exif_transpose(original)
        image.load()
        png = wallpapers / f'{index}.png'
        image.save(png, format='PNG', optimize=True)
        preview = image.convert('RGB')
        preview.thumbnail((640, 640), Image.Resampling.LANCZOS)
        preview.save(previews / f'{index}.jpg', format='JPEG', quality=80, optimize=True)
        records.append({'index': index, 'source': path.name, 'size': image.size,
                        'pngBytes': png.stat().st_size, 'pngSha256': hashlib.sha256(png.read_bytes()).hexdigest()})
print(json.dumps({'count': len(records), 'nativeFormat': 'png', 'originalResolutionPreserved': True,
                  'wallpaperBytes': sum(item['pngBytes'] for item in records), 'images': records}))
