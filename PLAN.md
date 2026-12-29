# seam: parametric sewing patterns for AI agents (v1)

Rust CLI. The agent writes a TOML pattern file, runs it, and gets coordinates, errors and a picture back.

## Pattern file

```toml
units = "cm"
measurements = { waist = 72, hip = 96, waist_hip = 20 }

draft = [
  { id = "A", at = [0, 0] },
  { id = "B", from = "A", angle = 270, dist = "waist_hip" },
  { id = "C", from = "A", angle = 0, dist = "waist/4 + 1" },
  { id = "H", from = "B", angle = 0, dist = "hip/4 + 1" },
  { id = "side", curve = ["C", "H"], angles = [270, 90] },
]

[[piece]]
name = "skirt_front"
path = ["A", "C", "side", "H", "B"]
seam = 1.0
cut = "1 on fold"
```

Angles are counterclockwise, 0 = right, 90 = up. Y is up internally and flipped on export.

## Scope

- Points: fixed, distance/angle, along a line, perpendicular, bisector, line/curve intersections, circle intersections.
- Curves: Bezier and arcs.
- Formulas: measurements, variables, `len(...)` of lines and curves, basic math (own small parser).
- Pieces: seam allowance, grainline, notches, labels, cut quantity.
- Commands:
  - `check`: errors naming the failing object; open or self-crossing pieces; seam length mismatches.
  - `query`: coordinates, lengths, angles as JSON.
  - `render`: true-scale SVG (with test square) and PNG.
  - `export -o FILE.pdf`: tiled for home printers (A4 or Letter, overlap, registration marks, page labels) or single full-size page.
  - `export -o FILE.dxf`: cut line, stitch line, grainline, notches and labels on separate layers.

## Libraries

kurbo 0.13, serde, serde_json, toml, resvg, svg2pdf 0.13, dxf 0.6.
Pin resvg to 0.45 so it shares `usvg` with svg2pdf (latest 0.51 pulls a second copy).

## Build order

1. Points, formulas, `query`.
2. Curves and pieces.
3. Seam allowance (riskiest: kurbo offsets curves, corner joins are ours).
4. SVG/PNG render, `check`.
5. PDF tiling and DXF export.

## Done when

A basic skirt block (front and back with darts) drafts at two sizes, with known-coordinate tests, and SVG, PDF and DXF all come out at true scale.

## Not in v1

GUI, fabric layout, multi-size grading, MCP server, `.sm2d`. No Seamly2D code is ported (it is GPL-3.0).

## Open

- DXF flavour: plain DXF planned. AAMA/ASTM (apparel cutter convention) is not included.
