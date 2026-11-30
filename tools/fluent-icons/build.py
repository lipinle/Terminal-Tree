#!/usr/bin/env python3
"""Generate the Terminal Tree icon font from local Fluent source fonts."""
import argparse
import json
from pathlib import Path
from fontTools.fontBuilder import FontBuilder
from fontTools.ttLib import TTFont
from fontTools.pens.boundsPen import BoundsPen
from fontTools.pens.t2CharStringPen import T2CharStringPen
from fontTools.pens.transformPen import TransformPen

HERE = Path(__file__).resolve().parent

def build(source, output):
    catalog = json.loads((HERE / "catalog.json").read_text(encoding="utf-8"))
    fonts, mappings = {}, {}
    for style in ("filled", "regular"):
        prefix = "FluentSystemIcons-" + style.title()
        fonts[style] = TTFont(source / (prefix + ".ttf"))
        mappings[style] = json.loads((source / (prefix + ".json")).read_text(encoding="utf-8"))
    glyph_order = [".notdef"]
    cmap, chars, metrics = {}, {}, {}
    pen = T2CharStringPen(1000, None)
    chars[".notdef"] = pen.getCharString()
    metrics[".notdef"] = (1000, 0)
    for row in catalog:
        cp, key, style = row["codepoint"], row["key"], row["style"]
        if not 0xE100 <= cp <= 0xE15F or cp in cmap or key in chars:
            raise ValueError("invalid or duplicate catalog entry: " + key)
        font = fonts[style]
        upstream = mappings[style][row["source"]]
        original = font.getBestCmap()[upstream]
        glyphs = font.getGlyphSet()
        bounds = BoundsPen(glyphs)
        glyphs[original].draw(bounds)
        x0, y0, x1, y1 = bounds.bounds
        scale = 860 / max(x1-x0, y1-y0)
        dx = 500 - (x0+x1)*scale/2
        dy = 350 - (y0+y1)*scale/2
        pen = T2CharStringPen(1000, glyphs)
        glyphs[original].draw(TransformPen(pen, (scale, 0, 0, scale, dx, dy)))
        chars[key] = pen.getCharString()
        metrics[key] = (1000, round(x0*scale+dx))
        glyph_order.append(key)
        cmap[cp] = key
    fb = FontBuilder(1000, isTTF=False)
    fb.setupGlyphOrder(glyph_order)
    fb.setupCharacterMap(cmap)
    fb.setupCFF("TerminalTreeIcons-Regular", {"FullName": "Terminal Tree Icons Regular", "FamilyName": "Terminal Tree Icons", "Weight": "Regular"}, chars, {})
    fb.setupHorizontalMetrics(metrics)
    fb.setupHorizontalHeader(ascent=850, descent=-150)
    fb.setupNameTable({"familyName":"Terminal Tree Icons","styleName":"Regular","uniqueFontIdentifier":"TerminalTreeIcons-1.0","fullName":"Terminal Tree Icons Regular","psName":"TerminalTreeIcons-Regular","version":"Version 1.0","copyright":"Copyright (c) 2020 Microsoft Corporation; MIT","licenseDescription":"MIT License","licenseInfoURL":"https://github.com/microsoft/fluentui-system-icons/blob/main/LICENSE"})
    fb.setupOS2(sTypoAscender=850,sTypoDescender=-150,usWinAscent=850,usWinDescent=150)
    fb.setupPost(isFixedPitch=1)
    fb.save(output)
    with TTFont(output) as result:
        if result.getBestCmap() != cmap:
            raise ValueError("generated cmap mismatch")
    for font in fonts.values():
        font.close()
    print(f"Built {len(cmap)} icon glyphs")

if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("source", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    build(args.source, args.output)
