"""Regenerate native shell icons with Inkscape and Pillow after editing sigil.svg."""
import io
import subprocess
from pathlib import Path

from PIL import Image

assets = Path(__file__).resolve().parents[1] / 'assets'


def render(size):
    png = subprocess.check_output([
        'inkscape', str(assets / 'sigil.svg'), '--export-type=png',
        '--export-filename=-', f'--export-width={size}',
    ])
    with Image.open(io.BytesIO(png)) as image:
        return image.convert('RGBA')


def main():
    sizes = (16, 24, 32, 48, 64, 128, 256)
    windows = assets / 'sigil.ico'
    render(256).save(windows, sizes=[(n, n) for n in sizes],
                     append_images=[render(n) for n in sizes[:-1]])
    with Image.open(windows) as icon:
        assert icon.ico.sizes() == {(n, n) for n in sizes}
        for size in icon.ico.sizes():
            icon.ico.getimage(size).load()

    apple = assets / 'sigil.icns'
    render(1024).save(apple, append_images=[render(n) for n in (16, 32, 64, 128, 256, 512)])
    with Image.open(apple) as icon:
        assert icon.size == (1024, 1024)
        for size in icon.info['sizes']:
            icon.icns.getimage(size).load()


if __name__ == '__main__':
    main()
