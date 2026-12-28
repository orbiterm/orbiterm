"""Marcus7z's own art, out of digits.txt and glyphs.txt: themes/fonts/Marcus7z.woff2 (the block numbers) and the icons:
themes/fonts/Marcus7zGlyphs.woff2, themes/marcus7z-icons.css, windows/pages/marcus7z-icons.css and Marcus7zGlyphs.swift.
They stand where LuNiZz's do (scripts/lunizz: run its build.py first if its icons changed). From mac/:
uv run --with fonttools --with brotli scripts/marcus7z/build.py"""
import pathlib
import re
from fontTools.fontBuilder import FontBuilder
from fontTools.pens.ttGlyphPen import TTGlyphPen

here = pathlib.Path(__file__).parent
themes = here.parent.parent / 'Resources/web/themes'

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
print(len(glyphs), 'numbers;', 'Marcus7z.woff2', (themes / 'fonts/Marcus7z.woff2').stat().st_size, 'B')

# ---- the icons ----
LZ = here.parent / 'lunizz'


def read(path):
    out, name = {}, None
    for line in path.read_text().splitlines():
        if not line or line.startswith('# '):
            continue
        if line.startswith('= '):
            name = line[2:].split()[0]
            out[name] = [[int(c, 16) for c in line[2:].split()[1:]]]
        else:
            out[name].append(line)
    return out


icons, eights = read(here / 'glyphs.txt'), read(LZ / 'glyphs.txt')
assert icons.keys() == eights.keys(), icons.keys() ^ eights.keys()
for n, (_, *g) in icons.items():
    assert len(g) == 16 and all(len(r) == 16 for r in g), n


def runs(rows):
    for y, row in enumerate(rows):
        for m in re.finditer('#+', row):
            yield m.start(), y, m.end() - m.start()


def mask(rows):
    d = ''.join(f'M{x} {y}h{w}v1h-{w}z' for x, y, w in runs(rows))
    return f"url(\"data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 {len(rows)} {len(rows)}' shape-rendering='crispEdges'%3E%3Cpath d='{d}'/%3E%3C/svg%3E\")"


fb = FontBuilder(1024, isTTF=True)
codes = {c: n for n, (cs, *_) in icons.items() for c in cs}
order = ['.notdef', *sorted(set(codes.values()))]
fb.setupGlyphOrder(order)
fb.setupCharacterMap(codes)
drawn = {}
for n in order:
    pen = TTGlyphPen(None)
    for x, y, w in runs(icons[n][1:] if n in icons else []):
        l, r, t, b = x * 64, (x + w) * 64, 1024 - y * 64, 960 - y * 64
        pen.moveTo((l, b)); pen.lineTo((l, t)); pen.lineTo((r, t)); pen.lineTo((r, b)); pen.closePath()
    drawn[n] = pen.glyph()
fb.setupGlyf(drawn)
fb.setupHorizontalMetrics({n: (1024, 0) for n in order})
fb.setupHorizontalHeader(ascent=1024, descent=0)
fb.setupNameTable({'familyName': 'Marcus7z Glyphs', 'styleName': 'Regular'})
fb.setupOS2(sTypoAscender=1024, sTypoDescender=0, usWinAscent=1024, usWinDescent=0)
fb.setupPost()
fb.font.flavor = 'woff2'
fb.save(themes / 'fonts/Marcus7zGlyphs.woff2')

# wherever a sheet of LuNiZz's puts one of its icons, this one's own
own = {mask(g[1:]): mask(icons[n][1:]) for n, g in eights.items()}


def lit(url):
    return {(int(x) + i, int(y)) for x, y, w in re.findall(r'M(\d+) (\d+)h(\d+)', url) for i in range(int(w))}


def ours(url):
    # an icon LuNiZz's font has drawn a little otherwise since: the nearest one's
    return own.get(url) or own[min(own, key=lambda k: len(lit(k) ^ lit(url)))]


windows = here.parent.parent.parent / 'windows/pages'
NOTE = "/* Marcus7z's icons over LuNiZz's, made by scripts/marcus7z/build.py from glyphs.txt: every icon drawn in 16x16 blocks, in lines.\n   Change that, not this file. Loaded only while Marcus7z is the theme. */\n"
FACE = "@font-face { font-family: 'Lunizz Glyphs'; src: url('fonts/Marcus7zGlyphs.woff2') format('woff2'); font-display: block; }\n"
for src, out, top in ((themes / 'lunizz-icons.css', themes / 'marcus7z-icons.css', FACE), (windows / 'lunizz.css', windows / 'marcus7z-icons.css', '')):
    rules = []
    for sel, body in re.findall(r'^([^\n{}/][^{}\n]*)\{([^{}\n]*--g[\w-]*: url[^\n]*)\}$', src.read_text(), re.M):
        decl = re.findall(r'(--g[\w-]*): (url\("[^"]*"\))', body)
        rules.append(f'{sel}{{ ' + ' '.join(f'{k}: {ours(v)};' for k, v in decl) + ' }')
    # the magnifier for the fields to search in; drawn in the colour of what it stands in, or a picture in magenta
    find = mask(icons['search'][1:])
    rules.append(f":root, body, .pk, .wt, .sl-root {{ --g-search: {find}; --g-find: {find.replace("%3Cpath d", "%3Cpath fill='%23ff4fae' d")}; }}")
    out.write_text(NOTE + top + '\n'.join(rules) + '\n')
    print(out.name, len(rules), 'places,', out.stat().st_size, 'B')
swift = ["/// Marcus7z's icons for the native views, made by scripts/marcus7z/build.py from glyphs.txt: 16 x 16 blocks, a row each from",
         '/// the top, a bit a block. Change that file, not this one.', 'enum Marcus7zGlyphs {', '    static let rows: [String: [UInt16]] = [']
for n, (_, *g) in sorted(icons.items()):
    swift.append(f'        "{n}": [' + ', '.join(f'0x{int(r.replace(".", "0").replace("#", "1"), 2):04x}' for r in g) + '],')
(here.parent.parent / 'Sources/AtalayTerminal/Marcus7zGlyphs.swift').write_text('\n'.join([*swift, '    ]', '}']) + '\n')
