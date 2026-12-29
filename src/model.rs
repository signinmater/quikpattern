//! Shared types. Format semantics are documented in README.md.
use kurbo::{BezPath, CubicBez, PathSeg, Point, Vec2};
use serde::Deserialize;
use std::collections::BTreeMap;

#[derive(Debug, Clone)]
pub struct Error {
    pub id: String,
    pub message: String,
}
impl Error {
    pub fn new(id: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            message: message.into(),
        }
    }
}
impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.id, self.message)
    }
}
impl std::error::Error for Error {}
pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
pub enum Expr {
    Num(f64),
    Str(String),
}
impl std::fmt::Display for Expr {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Expr::Num(n) => write!(f, "{n}"),
            Expr::Str(s) => write!(f, "\"{s}\""),
        }
    }
}

#[derive(Debug, Clone, Copy, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Units {
    #[default]
    Cm,
    Mm,
    Inch,
}
impl Units {
    pub fn mm(self) -> f64 {
        match self {
            Units::Cm => 10.0,
            Units::Mm => 1.0,
            Units::Inch => 25.4,
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Pattern {
    #[serde(default)]
    pub units: Units,
    #[serde(default)]
    pub measurements: BTreeMap<String, f64>,
    #[serde(default)]
    pub variables: Vec<Variable>,
    #[serde(default)]
    pub draft: Vec<Step>,
    #[serde(default, rename = "piece")]
    pub pieces: Vec<PieceDef>,
    #[serde(default, rename = "match")]
    pub matches: Vec<Match>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Variable {
    pub name: String,
    pub expr: Expr,
}

/// One draft entry; which fields are set decides its kind.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Step {
    pub id: String,
    pub at: Option<(Expr, Expr)>,
    pub from: Option<String>,
    pub angle: Option<Expr>,
    pub dist: Option<Expr>,
    pub along: Option<(String, String)>,
    pub perp: Option<(String, String)>,
    pub bisect: Option<(String, String, String)>,
    pub intersect: Option<(String, String)>,
    pub circles: Option<((String, Expr), (String, Expr))>,
    pub pick: Option<usize>,
    pub curve: Option<(String, String)>,
    pub arc: Option<String>,
    pub radius: Option<Expr>,
    pub angles: Option<(Expr, Expr)>,
    pub handles: Option<(Expr, Expr)>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PieceDef {
    pub name: String,
    pub label: Option<String>,
    #[serde(default)]
    pub cut: String,
    pub path: Vec<String>,
    pub seam: Option<Expr>,
    #[serde(default)]
    pub edges: Vec<EdgeDef>,
    pub grain: Option<(String, String)>,
    #[serde(default)]
    pub notches: Vec<NotchDef>,
    #[serde(default)]
    pub darts: Vec<DartDef>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EdgeDef {
    pub from: String,
    pub to: String,
    pub seam: Option<Expr>,
    #[serde(default)]
    pub fold: bool,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NotchDef {
    pub on: String,
    pub dist: Expr,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DartDef {
    pub legs: (String, String),
    pub apex: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Match {
    pub a: Vec<String>,
    pub b: Vec<String>,
    #[serde(default)]
    pub ease: f64,
    pub tolerance: Option<f64>,
}

/// A curve or arc, in file units, running from its first point to its second.
#[derive(Debug, Clone)]
pub struct Curve {
    pub from: String,
    pub to: String,
    pub segs: Vec<CubicBez>,
}

/// Result of drafting, in file units.
#[derive(Debug, Clone, Default)]
pub struct Drafted {
    pub points: BTreeMap<String, Point>,
    pub curves: BTreeMap<String, Curve>,
    /// measurements and variables
    pub vars: BTreeMap<String, f64>,
}

/// One stitch-line edge between adjacent path points, in path direction. Millimetres.
#[derive(Debug, Clone)]
pub struct Edge {
    pub from: String,
    pub to: String,
    pub segs: Vec<PathSeg>,
    pub seam: f64,
    pub fold: bool,
}

#[derive(Debug, Clone, Copy)]
pub struct Notch {
    /// on the stitch line
    pub at: Point,
    /// unit normal pointing out of the piece
    pub dir: Vec2,
    /// seam allowance of that edge
    pub depth: f64,
}

/// Resolved piece, millimetres, y up.
#[derive(Debug, Clone)]
pub struct Piece {
    pub name: String,
    pub label: String,
    pub cut: String,
    /// closed loop of stitch edges (includes dart mouths)
    pub edges: Vec<Edge>,
    /// closed cutting outline (stitch line offset by each edge's seam)
    pub cut_line: BezPath,
    pub notches: Vec<Notch>,
    /// [leg, apex, leg]
    pub darts: Vec<[Point; 3]>,
    pub grain: Option<(Point, Point)>,
}

impl Piece {
    pub fn stitch_line(&self) -> BezPath {
        let mut p = BezPath::new();
        for (i, s) in self.edges.iter().flat_map(|e| &e.segs).enumerate() {
            if i == 0 {
                p.move_to(kurbo::ParamCurve::start(s));
            }
            match *s {
                PathSeg::Line(l) => p.line_to(l.p1),
                PathSeg::Quad(q) => p.quad_to(q.p1, q.p2),
                PathSeg::Cubic(c) => p.curve_to(c.p1, c.p2, c.p3),
            }
        }
        p.close_path();
        p
    }
}

/// Side of the print-scale test square drawn by every exporter.
pub const TEST_SQUARE_MM: f64 = 50.0;
pub const GAP_MM: f64 = 20.0;

/// Shared sheet layout for all exporters: one row under the test square.
/// Returns (offset to add to each piece, sheet width, sheet height), y up, sheet origin bottom-left.
pub fn layout(pieces: &[Piece]) -> (Vec<Vec2>, f64, f64) {
    use kurbo::Shape;
    let boxes: Vec<_> = pieces.iter().map(|p| p.cut_line.bounding_box()).collect();
    let tallest = boxes.iter().map(|b| b.height()).fold(0.0, f64::max);
    let height = tallest + TEST_SQUARE_MM + 3.0 * GAP_MM;
    let mut x = GAP_MM;
    let offsets = boxes
        .iter()
        .map(|b| {
            let off = Vec2::new(x - b.x0, GAP_MM + tallest - b.y1);
            x += b.width() + GAP_MM;
            off
        })
        .collect();
    (offsets, x.max(TEST_SQUARE_MM + 2.0 * GAP_MM), height)
}

/// Hand-built 200x300 mm piece (10 mm seam, fold on the left) so exporters can be tested alone.
pub fn fixture() -> Vec<Piece> {
    let p = |x: f64, y: f64| Point::new(x, y);
    let pts = [
        ("A", p(0., 0.)),
        ("B", p(200., 0.)),
        ("C", p(200., 300.)),
        ("D", p(0., 300.)),
    ];
    let edges = (0..4)
        .map(|i| {
            let (a, b) = (pts[i], pts[(i + 1) % 4]);
            Edge {
                from: a.0.into(),
                to: b.0.into(),
                segs: vec![PathSeg::Line(kurbo::Line::new(a.1, b.1))],
                seam: if i == 3 { 0.0 } else { 10.0 },
                fold: i == 3,
            }
        })
        .collect();
    let mut cut_line = BezPath::new();
    cut_line.move_to(p(0., -10.));
    cut_line.line_to(p(210., -10.));
    cut_line.line_to(p(210., 310.));
    cut_line.line_to(p(0., 310.));
    cut_line.close_path();
    vec![Piece {
        name: "front".into(),
        label: "Front".into(),
        cut: "1 on fold".into(),
        edges,
        cut_line,
        notches: vec![Notch {
            at: p(200., 150.),
            dir: Vec2::new(1., 0.),
            depth: 10.0,
        }],
        darts: vec![[p(80., 300.), p(100., 200.), p(120., 300.)]],
        grain: Some((p(100., 50.), p(100., 180.))),
    }]
}
