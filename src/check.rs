use crate::model::*;
use kurbo::{
    BezPath, Line, ParamCurve, ParamCurveArclen, ParamCurveNearest, PathEl, PathSeg, Point, Shape,
};
use serde_json::{Value, json};

/// Gap below which two points are the same, mm.
const EPS: f64 = 1e-6;

/// Problems in resolved pieces: open or self-crossing outlines, seam match mismatches.
pub fn check(pattern: &Pattern, pieces: &[Piece]) -> Vec<Error> {
    let mut errors = vec![];
    if pieces.is_empty() {
        errors.push(Error::new("pattern", "no [[piece]] to check"));
    }
    for p in pieces {
        let ends = |e: &Edge| Some((e.segs.first()?.start(), e.segs.last()?.end()));
        let closed = !p.edges.is_empty()
            && p.edges.iter().zip(p.edges.iter().cycle().skip(1)).all(|(a, b)| {
                matches!((ends(a), ends(b)), (Some(a), Some(b)) if a.1.distance(b.0) < 1e-3)
            });
        if !closed {
            errors.push(Error::new(&p.name, "stitch line is not closed"));
        } else if let Some(at) = self_crossing(&p.stitch_line()) {
            errors.push(crossing(p, "stitch line", at, pattern.units));
        }

        if closed {
            let outline = p.stitch_line();
            let on_edge = |at: Point| {
                outline
                    .segments()
                    .any(|s| s.nearest(at, 1e-6).distance_sq < 0.25)
            };
            if p.darts
                .iter()
                .any(|d| !outline.contains(d[1]) || on_edge(d[1]))
            {
                errors.push(Error::new(&p.name, "dart apex is not inside the piece"));
            }
        }

        let els = p.cut_line.elements();
        let subpaths = els
            .iter()
            .filter(|e| matches!(e, PathEl::MoveTo(_)))
            .count();
        if subpaths != 1 || !matches!(els.last(), Some(PathEl::ClosePath)) {
            errors.push(Error::new(
                &p.name,
                "cut line is not a single closed outline",
            ));
        } else if let Some(at) = self_crossing(&p.cut_line) {
            errors.push(crossing(p, "cut line", at, pattern.units));
        }
    }

    for (i, m) in pattern.matches.iter().enumerate() {
        let id = format!("match[{i}] {} = {}", m.a.join("+"), m.b.join("+"));
        let bad_tolerance = m.tolerance.is_some_and(|t| !(t.is_finite() && t >= 0.0));
        if m.a.is_empty() || m.b.is_empty() || bad_tolerance || !m.ease.is_finite() {
            errors.push(Error::new(
                &id,
                "match needs non-empty a and b, a finite ease and a tolerance of 0 or more",
            ));
            continue;
        }
        let mut sum = |refs: &[String]| {
            let mut total = Some(0.0);
            for r in refs {
                match edge_length(pieces, r) {
                    Ok(mm) => total = total.map(|t| t + mm / pattern.units.mm()),
                    Err(why) => {
                        errors.push(Error::new(&id, format!("bad edge ref \"{r}\": {why}")));
                        total = None;
                    }
                }
            }
            total
        };
        let (a, b) = (sum(&m.a), sum(&m.b));
        let (Some(a), Some(b)) = (a, b) else { continue };
        let tolerance = m.tolerance.unwrap_or(1.0 / pattern.units.mm());
        let off = a - b - m.ease;
        // written so that a NaN length or ease fails
        if off.is_nan() || off.abs() > tolerance {
            errors.push(Error::new(
                &id,
                format!(
                    "length mismatch: a = {a:.3}, b = {b:.3}, a - b = {:.3}, expected ease {} (tolerance {tolerance})",
                    a - b,
                    m.ease
                ),
            ));
        }
    }
    errors
}

fn crossing(p: &Piece, what: &str, at: Point, units: Units) -> Error {
    let at = (at.to_vec2() / units.mm()).to_point();
    Error::new(
        &p.name,
        format!(
            "{what} crosses or touches itself near ({:.2}, {:.2})",
            at.x, at.y
        ),
    )
}

fn length(segs: &[PathSeg]) -> f64 {
    segs.iter().map(|s| s.arclen(1e-4)).sum()
}

/// Stitch length in mm of "piece/P-Q".
fn edge_length(pieces: &[Piece], r: &str) -> std::result::Result<f64, &'static str> {
    let (name, edge) = r.split_once('/').ok_or("expected piece/P-Q")?;
    let (a, b) = edge.split_once('-').ok_or("expected piece/P-Q")?;
    let piece = pieces
        .iter()
        .find(|p| p.name == name)
        .ok_or("no such piece")?;
    // written direction first: two curves can join the same pair of points
    let find = |from: &str, to: &str| piece.edges.iter().find(|e| e.from == from && e.to == to);
    find(a, b)
        .or_else(|| find(b, a))
        .map(|e| length(&e.segs))
        .ok_or("points are not adjacent in that piece's path")
}

/// First place two non-neighbouring parts of a closed outline meet.
// shortcut: O(n²) on the flattened outline and blind to a neighbour folding back on itself; sweep-line if pieces get huge.
fn self_crossing(path: &BezPath) -> Option<Point> {
    let mut pts: Vec<Point> = vec![];
    kurbo::flatten(path.iter(), 0.1, |el| {
        if let PathEl::MoveTo(p) | PathEl::LineTo(p) = el
            && pts.last().is_none_or(|l| l.distance(p) > EPS)
        {
            pts.push(p);
        }
    });
    if pts.len() > 1 && pts[0].distance(pts[pts.len() - 1]) <= EPS {
        pts.pop();
    }
    let n = pts.len();
    let seg = |i: usize| Line::new(pts[i], pts[(i + 1) % n]);
    for i in 0..n {
        for j in i + 2..n {
            if i == 0 && j == n - 1 {
                continue;
            }
            let (a, b) = (seg(i), seg(j));
            let side = |l: Line, p: Point| (l.p1 - l.p0).cross(p - l.p0);
            if side(a, b.p0) * side(a, b.p1) < 0.0 && side(b, a.p0) * side(b, a.p1) < 0.0 {
                return a.crossing_point(b);
            }
            let touch = [(a, b.p0), (a, b.p1), (b, a.p0), (b, a.p1)]
                .into_iter()
                .find(|&(l, p)| l.nearest(p, EPS).distance_sq < EPS * EPS);
            if let Some((_, p)) = touch {
                return Some(p);
            }
        }
    }
    None
}

fn round(v: f64) -> f64 {
    (v * 1e4).round() / 1e4
}

/// Direction a->b, degrees CCW from the x axis, in [0, 360).
fn angle(a: Point, b: Point) -> f64 {
    round((b - a).atan2().to_degrees().rem_euclid(360.0)) % 360.0
}

/// Coordinates and curve lengths (file units), piece edge lengths, as JSON.
pub fn query(pattern: &Pattern, d: &Drafted, pieces: &[Piece]) -> Value {
    let mm = pattern.units.mm();
    let xy = |p: &Point| json!([round(p.x), round(p.y)]);
    let points: serde_json::Map<_, _> = d.points.iter().map(|(k, p)| (k.clone(), xy(p))).collect();
    let curves: serde_json::Map<_, _> = d
        .curves
        .iter()
        .map(|(k, c)| {
            let len: f64 = c.segs.iter().map(|s| s.arclen(1e-6)).sum();
            // same convention as `angles` in the source: from each end toward its control point
            let ends = c
                .segs
                .first()
                .zip(c.segs.last())
                .map(|(a, b)| [angle(a.p0, a.p1), angle(b.p3, b.p2)]);
            (
                k.clone(),
                json!({"from": c.from, "to": c.to, "length": round(len), "angles": ends}),
            )
        })
        .collect();
    let pieces: serde_json::Map<_, _> = pieces
        .iter()
        .map(|p| {
            let edges: Vec<_> = p
                .edges
                .iter()
                .map(|e| {
                    let chord = e
                        .segs
                        .first()
                        .zip(e.segs.last())
                        .map(|(a, b)| angle(a.start(), b.end()));
                    json!({
                        "from": e.from, "to": e.to,
                        "length": round(length(&e.segs) / mm),
                        "angle": chord,
                        "seam": round(e.seam / mm),
                        "fold": e.fold,
                    })
                })
                .collect();
            let size = p.cut_line.bounding_box();
            let size = [round(size.width() / mm), round(size.height() / mm)];
            (
                p.name.clone(),
                json!({"cut": p.cut, "cut_size": size, "edges": edges}),
            )
        })
        .collect();
    let units = match pattern.units {
        Units::Cm => "cm",
        Units::Mm => "mm",
        Units::Inch => "inch",
    };
    json!({"units": units, "vars": d.vars, "points": points, "curves": curves, "pieces": pieces})
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pattern(extra: &str) -> Pattern {
        toml::from_str(extra).unwrap()
    }

    fn matched(a: &str, b: &str, ease: f64) -> Vec<Error> {
        let p = pattern(&format!(
            "[[match]]\na = [\"{a}\"]\nb = [\"{b}\"]\nease = {ease}"
        ));
        check(&p, &fixture())
    }

    #[test]
    fn fixture_is_clean_and_matches_compare_lengths() {
        assert!(check(&pattern(""), &fixture()).is_empty());
        assert!(matched("front/A-B", "front/D-C", 0.0).is_empty()); // reversed ref
        // A-B is 20 cm, B-C is 30 cm
        assert!(matched("front/B-C", "front/A-B", 10.0).is_empty());
        let e = matched("front/A-B", "front/B-C", 0.0);
        assert!(
            e.len() == 1 && e[0].message.contains("a = 20.000, b = 30.000"),
            "{e:?}"
        );
        for bad in ["front/A-C", "back/A-B", "front", "front/AB"] {
            let e = matched(bad, "front/A-B", 0.0);
            assert!(
                e.len() == 1 && e[0].message.contains("bad edge ref"),
                "{bad}: {e:?}"
            );
        }
    }

    #[test]
    fn open_and_self_crossing_outlines() {
        let mut open = fixture();
        open[0].edges.pop();
        open[0].cut_line = BezPath::from_vec(open[0].cut_line.elements()[..4].to_vec());
        let e = check(&pattern(""), &open);
        assert_eq!(e.len(), 2, "{e:?}");

        let mut bowtie = fixture();
        let p = Point::new;
        let mut cut = BezPath::new();
        cut.move_to(p(0., 0.));
        cut.line_to(p(100., 100.));
        cut.line_to(p(100., 0.));
        cut.line_to(p(0., 100.));
        cut.close_path();
        bowtie[0].cut_line = cut;
        let e = check(&pattern(""), &bowtie);
        assert!(
            e.len() == 1 && e[0].message.contains("cut line crosses"),
            "{e:?}"
        );
        assert!(e[0].message.contains("(5.00, 5.00)"), "{e:?}");
    }

    #[test]
    fn query_reports_file_units() {
        let mut d = Drafted::default();
        d.points.insert("A".into(), Point::new(1.0, 2.0));
        let q = query(&pattern(""), &d, &fixture());
        assert_eq!(q["points"]["A"], json!([1.0, 2.0]));
        let edge = &q["pieces"]["front"]["edges"][1];
        assert_eq!(
            (&edge["length"], &edge["angle"], &edge["seam"]),
            (&json!(30.0), &json!(90.0), &json!(1.0))
        );
    }
}
