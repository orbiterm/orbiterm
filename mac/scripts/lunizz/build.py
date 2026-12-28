"""LuNiZz's icons, out of glyphs.txt and icons.map: themes/fonts/LunizzGlyphs.woff2 (codicon's places),
themes/lunizz-icons.css (the SVG icons' places) and LunizzGlyphs.swift (the native views'). From mac/:  uv run --with fonttools --with brotli scripts/lunizz/build.py"""
import pathlib
from fontTools.fontBuilder import FontBuilder
from fontTools.pens.ttGlyphPen import TTGlyphPen

here = pathlib.Path(__file__).parent
themes = here.parent.parent / 'Resources/web/themes'
glyphs, codes, name = {}, {}, None
for line in (here / 'glyphs.txt').read_text().splitlines():
    if not line or line.startswith('# '):
        continue
    if line.startswith('= '):
        name, *cps = line[2:].split()
        glyphs[name] = []
        codes.update({int(c, 16): name for c in cps})
    else:
        glyphs[name].append(line)
for n, rows in glyphs.items():
    assert len(rows) == 8 and all(len(r) == 8 for r in rows), n


def runs(rows):
    """Each row's lit stretches: x, y, width."""
    for y, row in enumerate(rows):
        x = 0
        while x < 8:
            if row[x] != '#':
                x += 1
                continue
            w = len(row[x:]) - len(row[x:].lstrip('#'))
            yield x, y, w
            x += w


U = 125  # font units a cell: the em is the 8x8 cell
fb = FontBuilder(1000, isTTF=True)
order = ['.notdef', *sorted(set(codes.values()))]
fb.setupGlyphOrder(order)
fb.setupCharacterMap(codes)
drawn = {}
for n in order:
    pen = TTGlyphPen(None)
    for x, y, w in runs(glyphs.get(n, [])):
        l, r, t, b = x * U, (x + w) * U, 1000 - y * U, 1000 - (y + 1) * U
        pen.moveTo((l, b)); pen.lineTo((l, t)); pen.lineTo((r, t)); pen.lineTo((r, b)); pen.closePath()
    drawn[n] = pen.glyph()
fb.setupGlyf(drawn)
fb.setupHorizontalMetrics({n: (1000, 0) for n in order})
fb.setupHorizontalHeader(ascent=1000, descent=0)
fb.setupNameTable({'familyName': 'Lunizz Glyphs', 'styleName': 'Regular'})
fb.setupOS2(sTypoAscender=1000, sTypoDescender=0, usWinAscent=1000, usWinDescent=0)
fb.setupPost()
fb.font.flavor = 'woff2'
fb.save(themes / 'fonts/LunizzGlyphs.woff2')


def mask(n):
    d = ''.join(f'M{x} {y}h{w}v1h-{w}z' for x, y, w in runs(glyphs[n]))
    return f"url(\"data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 8 8' shape-rendering='crispEdges'%3E%3Cpath d='{d}'/%3E%3C/svg%3E\")"


places = {}
for line in (here / 'icons.map').read_text().splitlines():
    if not line or line.startswith('# '):
        continue
    n, rest = line.split(':', 1)
    for p in rest.split(';'):
        p = p.strip()
        places.setdefault(n, []).append('> ' + p[1:] if p.startswith('@') else f'> path[d^="{p}"]')
every = ', '.join(s for l in places.values() for s in l)
out = ['/* LuNiZz\'s icons, made by scripts/lunizz/build.py from glyphs.txt and icons.map: every icon drawn in one 8x8 character',
       '   cell. Change those, not this file. Loaded only while LuNiZz is the theme (sheet.js). */',
       "@font-face { font-family: 'Lunizz Glyphs'; src: url('fonts/LunizzGlyphs.woff2') format('woff2'); font-display: block; }",
       f'svg:has({every}) {{ background: currentColor; stroke: none; -webkit-mask: var(--g) center / contain no-repeat; mask: var(--g) center / contain no-repeat; }}']
for n, sel in places.items():
    out.append(f'svg:has({", ".join(sel)}) {{ --g: {mask(n)}; }}')
# for the icons a rule of lunizz.css draws itself
out.append(':root, body, #app, .sl-root { ' + ' '.join(f'--g-{n}: {mask(n)};' for n in ('star-o', 'hex-on', 'mute')) + ' }')
(themes / 'lunizz-icons.css').write_text('\n'.join(out) + '\n')
swift = ['/// LuNiZz\'s icons for the native views, made by scripts/lunizz/build.py from glyphs.txt: 8 x 8 cells, a bit each, row by',
         '/// row from the top. Change that file, not this one.', 'enum LunizzGlyphs {', '    static let rows: [String: UInt64] = [']
for n, rows in sorted(glyphs.items()):
    swift.append(f'        "{n}": 0x{int("".join(rows).replace(".", "0").replace("#", "1"), 2):016x},')
(here.parent.parent / 'Sources/AtalayTerminal/LunizzGlyphs.swift').write_text('\n'.join([*swift, '    ]', '}']) + '\n')
print(len(glyphs), 'icons,', len(codes), 'code points,', sum(map(len, places.values())), 'svg places')
