"""Marcus7z's own art, out of face.txt and digits.txt: themes/marcus7z.png (the player, blinking), themes/marcus7z-still.png
(the same, still) and themes/fonts/Marcus7z.woff2 (the block numbers). From mac/:
uv run --with pillow --with fonttools --with brotli scripts/marcus7z/build.py"""
import pathlib
from fontTools.fontBuilder import FontBuilder
from fontTools.pens.ttGlyphPen import TTGlyphPen
from PIL import Image

here = pathlib.Path(__file__).parent
themes = here.parent.parent / 'Resources/web/themes'

# ---- the player ----
rows = [l for l in (here / 'face.txt').read_text().splitlines() if l and not l.startswith('# ')]
N = 28
assert len(rows) == N and all(len(r) == N for r in rows)
INK = {'#': (34, 31, 32), 'w': (255, 255, 255), 'W': (255, 255, 255), 'k': (18, 17, 18), 's': (239, 212, 182), 'd': (164, 145, 122),
       'D': (180, 157, 133), 'e': (240, 220, 182)}
# the sky: magenta low on the left, teal high on the right, violet and slate blue between them
SKY = [(0.0, (231, 24, 143)), (0.34, (192, 66, 150)), (0.52, (141, 96, 160)), (0.66, (94, 131, 158)), (0.82, (47, 180, 172)), (1.0, (25, 226, 196))]


def sky(x, y):
    t = max(0.0, min(1.0, 0.5 + ((x - y) / (N - 1)) * 0.56))
    for (a, ca), (b, cb) in zip(SKY, SKY[1:]):
        if t <= b:
            k = (t - a) / (b - a)
            return tuple(round(p + (q - p) * k) for p, q in zip(ca, cb))


def frame(shut):
    im = Image.new('RGB', (N, N))
    for y, r in enumerate(rows):
        for x, c in enumerate(r):
            # an eye is two rows: shut, its first is skin and its second the lashes
            if shut and c in 'Wk' and y in (9, 10, 11):
                c = 'k' if y == 10 and c in 'Wk' and x in (14, 15, 17, 18) else 's' if x < 19 else c
            im.putpixel((x, y), sky(x, y) if c == '.' else INK[c])
    return im


opened, shut = frame(False), frame(True)
opened.save(themes / 'marcus7z-still.png', optimize=True)
opened.save(themes / 'marcus7z.png', save_all=True, append_images=[shut, opened, shut], duration=[3400, 130, 2300, 110], loop=0, optimize=True)

# ---- the numbers ----
glyphs, codes, name = {}, {}, None
for line in (here / 'digits.txt').read_text().splitlines():
    if not line or line.startswith('# '):
        continue
    if line.startswith('= '):
        name, *chars = line[2:].split()
        glyphs[name] = []
        codes.update({ord(c): name for c in chars})
    else:
        glyphs[name].append(line)
for n, g in glyphs.items():
    assert len(g) == 7 and all(len(r) == 5 for r in g), n
U = 100  # font units a block: the em is ten of them, so 10, 20, 30px draw on whole pixels
fb = FontBuilder(1000, isTTF=True)
order = ['.notdef', 'space', *glyphs]
fb.setupGlyphOrder(order)
fb.setupCharacterMap({32: 'space', 160: 'space', **codes})
# a point, a comma and a colon take less room, as in a game's score
NARROW = {'period': 200, 'comma': 200, 'colon': 200}
drawn = {}
for n in order:
    pen = TTGlyphPen(None)
    for y, row in enumerate(glyphs.get(n, [])):
        x = 0
        while x < 5:
            w = len(row[x:]) - len(row[x:].lstrip('#'))
            if w:
                left = 50 - NARROW.get(n, 0) // 2
                l, r, t, b = left + x * U, left + (x + w) * U, (7 - y) * U, (6 - y) * U
                pen.moveTo((l, b)); pen.lineTo((l, t)); pen.lineTo((r, t)); pen.lineTo((r, b)); pen.closePath()
            x += w or 1
    drawn[n] = pen.glyph()
fb.setupGlyf(drawn)
fb.setupHorizontalMetrics({n: (600 - NARROW.get(n, 0), 0) for n in order})
fb.setupHorizontalHeader(ascent=900, descent=-100)
fb.setupNameTable({'familyName': 'Marcus7z Numbers', 'styleName': 'Regular'})
fb.setupOS2(sTypoAscender=900, sTypoDescender=-100, usWinAscent=900, usWinDescent=100, sCapHeight=700, sxHeight=500)
fb.setupPost()
fb.font.flavor = 'woff2'
fb.save(themes / 'fonts/Marcus7z.woff2')
print(len(glyphs), 'numbers;', *(f'{p.name} {p.stat().st_size} B' for p in (themes / 'marcus7z.png', themes / 'marcus7z-still.png', themes / 'fonts/Marcus7z.woff2')))
