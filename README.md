<div align="center">

# quikpattern

**Ultra Light-Weight patterning software designed to be used by AI agents for fast efficient clothing pattern designing and revisions**

[![License: GPL-3.0](https://img.shields.io/badge/license-GPL--3.0-blue.svg)](LICENSE)
![Built with Rust](https://img.shields.io/badge/built_with-Rust-orange.svg)

<img src="docs/bodice.png" alt="Front and back bodice block with seam allowances, darts, grainlines and a 50 mm test square" width="640">

</div>

Describe what you want to your AI agent. It writes a short text file, quikpattern turns it into sewing pattern pieces, and you print them at full size. Change a measurement and the whole pattern redraws.

## Features

- **Parametric:** points and curves are formulas based on body measurements
- **Complete pieces:** seam allowances, fold lines, darts, notches, grainlines and labels
- **Self-checking:** finds self-crossing outlines and seams that don't match in length
- **Printable:** true-scale PDF tiled for A4 or Letter, plus DXF, SVG and PNG
- **Small and fast:** one program of about 9 MB; the bodice above checks in a few milliseconds

## Installation

Tested on Linux. macOS and Windows have not been tried.

**1. Install Rust** from [rustup.rs](https://rustup.rs). On Debian or Ubuntu you also need a C linker: `sudo apt install build-essential`.

**2. Install quikpattern:**

```bash
cargo install --git https://github.com/signinmater/quikpattern --locked
```

The command it installs is called `seam`. Text in PNG and PDF output uses your system fonts.

**3. Check it works:**

```bash
seam --help
```

## Quick start

```bash
git clone https://github.com/signinmater/quikpattern
```

```bash
cd quikpattern
```

Make a printable skirt with your own measurements, in centimetres:

```bash
seam export examples/skirt.toml -o skirt.pdf --set waist=80 --set hip=104
```

Use `--page letter` for Letter paper. Print at **100%** (not "fit to page") and measure the 50 mm test square before cutting.

The included [skirt](examples/skirt.toml) and [bodice](examples/bodice.toml) are basic blocks that have not been test-sewn. Make a test garment before cutting good fabric.

## Using it with an AI agent

Point your agent at this repository and say something like:

> Read the "For AI agents" section of the quikpattern README, then draft me an A-line skirt for a 72 cm waist and 96 cm hip.

## License

[GPL-3.0](LICENSE), copyright 2026 quikpattern contributors. You may use, change, share and sell quikpattern, but anyone you give it to must also get the source code under the same license. It comes with no warranty.

---

## For AI agents

Write a TOML pattern, run it, read the JSON, look at the picture. Everything needed to write a pattern is below.

### Commands

```
seam check  FILE                    # {"ok":bool,"errors":[{"id","message"}]}
seam query  FILE                    # coordinates and lengths as JSON
seam render FILE -o out.png|out.svg
seam export FILE -o out.pdf|out.dxf [--page a4|letter|full]   # writes nothing if check fails
```

Every command takes `--set name=value` (repeatable) to override a measurement. Failures exit non-zero and print the same `errors` JSON. `render` draws even when `check` fails; its JSON then has `"ok": false` and the errors.

### Workflow

1. Edit the pattern file.
2. `seam check` until `ok` is true. Each error `id` names the object to fix.
3. `seam query` to verify lengths and positions.
4. `seam render FILE -o out.png` and look at it. `check` does not judge shape or fit.
5. `seam export` for the person sewing, and tell them to measure the test square.

Declare `[[match]]` for every pair of edges that get sewn together; `check` can only compare what is declared.

### Limits

- The cut line runs straight across a dart mouth (no dart cap).
- A seam allowance wider than a tight inward curve or narrow slit is reported as an error.
- DXF is plain DXF in millimetres, not AAMA/ASTM.
- No layout/nesting, grading or `.sm2d` import.

### Pattern format

This block shows every construct; it is not a runnable file. For runnable ones see [examples/](examples/).

```toml
units = "cm"                                   # "cm" | "mm" | "inch"
measurements = { waist = 72, hip = 96 }        # override with --set waist=80
variables = [ { name = "qw", expr = "waist/4" } ]   # evaluated in order, before draft

draft = [                                      # evaluated in order
  { id = "A", at = [0, 0] },
  { id = "B", from = "A", angle = 270, dist = "waist_hip" },
  { id = "M", along = ["A", "B"], dist = "len(A,B)/2" },          # from along[0] toward along[1]
  { id = "N", from = "M", perp = ["A", "B"], dist = 2 },          # direction A->B rotated +90 (CCW)
  { id = "Q", from = "B", bisect = ["A", "B", "C"], dist = 3 },   # along bisector of angle ABC (interior, < 180)
  { id = "X", intersect = ["A-B", "side"], pick = 0 },            # "P-Q" = infinite line, else curve id (finite). pick: order along the FIRST object
  { id = "Y", circles = [["A", 10], ["B", "hip/8"]], pick = 0 },  # 0 = solution left of A->B, 1 = right
  { id = "side", curve = ["C", "H"], angles = [270, 90], handles = [5, 5] },
  { id = "neck", arc = "O", radius = 7, angles = [180, 270] },    # CCW from angles[0] to angles[1]; also creates points neck.start, neck.end
]

[[piece]]
name = "skirt_front"
label = "Skirt front"                          # default: name
cut = "1 on fold"                              # free text
path = ["A", "C", "side", "H", "B"]            # closed implicitly; a curve id joins the points before and after it (either direction)
seam = 1.0                                     # default allowance, file units
edges = [ { from = "A", to = "B", seam = 0, fold = true } ]   # override for the edge between two adjacent path points (either order)
grain = ["P", "Q"]                             # two point ids
notches = [ { on = "side", dist = 5 }, { on = "A-B", dist = "len(A,B)/2" } ]  # dist from the start of the curve / first point
darts = [ { legs = ["D1", "D2"], apex = "T" } ]  # D1,D2 adjacent in path; stitch lines D1-T and T-D2

[[match]]                                      # check: summed stitch-edge lengths must agree
a = ["skirt_front/C-H"]                        # "piece/P-Q", P,Q adjacent path points
b = ["skirt_back/C2-H2"]
ease = 0                                       # expected len(a) - len(b), file units
tolerance = 0.1                                # file units; default 1 mm
```

**Formulas:** number literal or string. + - * / ( ), unary minus, names (measurements, variables), sqrt abs min max, sin cos tan (degrees), len(P,Q) distance, len(curve_id) arc length.

**Conventions**

- Angles CCW degrees, 0 = right, 90 = up. Y up.
- `angles` on a curve: direction from each endpoint toward its own control point. `handles`: control distance, default chord/3.
- Ids match [A-Za-z_][A-Za-z0-9_]* (plus the generated .start/.end).
- Measurements must be 0 or more. Pieces are limited to 5000 mm, seams to 500 mm.
- `len()` is not available in `variables` (they are evaluated before the draft).
- `query` reports values in file units.
- In an error, `id` names the failing object and `message` includes the formula.
