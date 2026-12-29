# Pattern format (contract for all modules)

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

Formulas: number literal or string. + - * / ( ), unary minus, names (measurements, variables), sqrt abs min max, sin cos tan (degrees), len(P,Q) distance, len(curve_id) arc length.

Conventions
- Angles CCW degrees, 0 = right, 90 = up. Y up.
- `angles` on a curve: direction from each endpoint toward its own control point. `handles`: control distance, default chord/3.
- Ids match [A-Za-z_][A-Za-z0-9_]* (plus the generated .start/.end).
- Measurements must be 0 or more. Pieces are limited to 5000 mm, seams to 500 mm.
- `len()` is not available in `variables` (they are evaluated before the draft).
- Drafted values are in file units. Resolved `Piece` geometry is in millimetres, y up.
- Errors are `model::Error { id, message }`; id names the failing object, message includes the formula.
- v1 dart: cut line runs straight across the dart mouth (no dart cap).
