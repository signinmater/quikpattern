use crate::draft::eval;
use crate::model::*;
use kurbo::{
    BezPath, CubicBez, Line, ParamCurve, ParamCurveArclen, PathEl, PathSeg, Point, Shape, Vec2,
};

/// Flattening tolerance of the cut line, mm.
const TOL: f64 = 0.02;
const MAX_MM: f64 = 5000.0;

/// Turn piece definitions into millimetre geometry with seam allowance.
pub fn resolve(pattern: &Pattern, d: &Drafted) -> Result<Vec<Piece>> {
    let mut names = std::collections::BTreeSet::new();
    pattern
        .pieces
        .iter()
        .map(|def| {
            if !names.insert(&def.name) {
                return Err(Error::new(&def.name, "duplicate piece name"));
            }
            piece(def, d, pattern.units.mm())
        })
        .collect()
}

fn piece(def: &PieceDef, d: &Drafted, mm: f64) -> Result<Piece> {
    let fail = |m: String| Error::new(&def.name, m);
    let point = |id: &str| -> Result<Point> {
        let p = d
            .points
            .get(id)
            .ok_or_else(|| fail(format!("unknown point {id}")))?;
        Ok((p.to_vec2() * mm).to_point())
    };
    let allowance = |e: &Expr| -> Result<f64> {
        let v = eval(d, e, &def.name)?;
        if (0.0..=500.0).contains(&(v * mm)) {
            Ok(v * mm)
        } else {
            Err(fail(format!(
                "seam {e} gives {v}; it must be between 0 and 500 mm"
            )))
        }
    };

    // edges, starting at the first point so a leading curve closes the loop
    let first = def
        .path
        .iter()
        .position(|id| d.points.contains_key(id))
        .ok_or_else(|| fail("path has no points".into()))?;
    let n = def.path.len();
    let mut tokens = (1..=n).map(|i| def.path[(first + i) % n].as_str());
    let seam = def.seam.as_ref().map_or(Ok(0.0), allowance)?;
    let mut edges: Vec<Edge> = vec![];
    // (curve id, edge runs against the curve) for each edge
    let mut curves: Vec<Option<(&str, bool)>> = vec![];
    let mut from = def.path[first].as_str();
    while let Some(mut to) = tokens.next() {
        let mut curve = None;
        if !d.points.contains_key(to) {
            let c = d
                .curves
                .get(to)
                .ok_or_else(|| fail(format!("unknown id {to} in path")))?;
            curve = Some((to, c));
            to = tokens
                .next()
                .ok_or_else(|| fail("curve needs a point after it".into()))?;
            if !d.points.contains_key(to) {
                return Err(fail(format!("expected a point after curve, got {to}")));
            }
        }
        let (a, b) = (point(from)?, point(to)?);
        let mut reversed = false;
        let segs = match curve {
            None => vec![PathSeg::Line(Line::new(a, b))],
            Some((id, c)) => {
                let scale = |p: Point| (p.to_vec2() * mm).to_point();
                let mut segs: Vec<CubicBez> = c
                    .segs
                    .iter()
                    .map(|s| CubicBez::new(scale(s.p0), scale(s.p1), scale(s.p2), scale(s.p3)))
                    .collect();
                let (Some(s), Some(e)) = (segs.first().map(|s| s.p0), segs.last().map(|s| s.p3))
                else {
                    return Err(fail(format!("curve {id} is empty")));
                };
                let near = |p: Point, q: Point| p.distance(q) < 0.01;
                if near(s, b) && near(e, a) {
                    reversed = true;
                    segs.reverse();
                    for s in &mut segs {
                        *s = CubicBez::new(s.p3, s.p2, s.p1, s.p0);
                    }
                } else if !(near(s, a) && near(e, b)) {
                    return Err(fail(format!("curve {id} does not join {from} and {to}")));
                }
                segs.into_iter().map(PathSeg::Cubic).collect()
            }
        };
        if length(&segs) < 1e-6 {
            return Err(fail(format!("edge {from}-{to} has zero length")));
        }
        edges.push(Edge {
            from: from.into(),
            to: to.into(),
            segs,
            seam,
            fold: false,
        });
        curves.push(curve.map(|(id, _)| (id, reversed)));
        from = to;
    }

    // indices of the edges between two points, preferring the written direction
    let between = |edges: &[Edge], a: &str, b: &str| -> Result<Vec<usize>> {
        let find = |a: &str, b: &str| -> Vec<usize> {
            (0..edges.len())
                .filter(|&i| edges[i].from == a && edges[i].to == b)
                .collect()
        };
        let mut hit = find(a, b);
        if hit.is_empty() {
            hit = find(b, a);
        }
        if hit.is_empty() {
            return Err(fail(format!("{a}-{b} is not an edge of the path")));
        }
        Ok(hit)
    };

    let mut overridden = std::collections::BTreeSet::new();
    for o in &def.edges {
        for i in between(&edges, &o.from, &o.to)? {
            if !overridden.insert(i) {
                return Err(fail(format!(
                    "edge {}-{} is overridden twice",
                    o.from, o.to
                )));
            }
            let s = o.seam.as_ref().map(allowance).transpose()?;
            if o.fold && s.is_some_and(|s| s > 0.0) {
                return Err(fail(format!(
                    "fold edge {}-{} cannot have a seam",
                    o.from, o.to
                )));
            }
            edges[i].fold = o.fold;
            edges[i].seam = if o.fold { 0.0 } else { s.unwrap_or(seam) };
        }
    }

    let mut stitch = BezPath::new();
    stitch.move_to(edges[0].segs[0].start());
    for s in edges.iter().flat_map(|e| &e.segs) {
        match *s {
            PathSeg::Line(l) => stitch.line_to(l.p1),
            PathSeg::Quad(q) => stitch.quad_to(q.p1, q.p2),
            PathSeg::Cubic(c) => stitch.curve_to(c.p1, c.p2, c.p3),
        }
    }
    stitch.close_path();
    let size = stitch.bounding_box();
    // a units mistake would otherwise exhaust memory or time while offsetting and drawing
    if !(size.width() <= MAX_MM && size.height() <= MAX_MM) {
        return Err(fail(format!(
            "piece is {:.0} x {:.0} mm, over the {MAX_MM} mm limit; check units",
            size.width(),
            size.height()
        )));
    }
    let area = stitch.area();
    if area.abs() < 1e-3 {
        return Err(fail("outline encloses no area".into()));
    }
    let orient = area.signum(); // +1 counterclockwise

    let mut notches = vec![];
    for nd in &def.notches {
        let (i, flip) = if d.curves.contains_key(&nd.on) {
            curves
                .iter()
                .enumerate()
                .find_map(|(i, c)| c.filter(|c| c.0 == nd.on).map(|c| (i, c.1)))
                .ok_or_else(|| fail(format!("notch curve {} is not in the path", nd.on)))?
        } else {
            let (a, b) = nd
                .on
                .split_once('-')
                .ok_or_else(|| fail(format!("notch on {}: expected a curve or P-Q", nd.on)))?;
            let i = between(&edges, a, b)?[0];
            (i, edges[i].from != a)
        };
        let e = &edges[i];
        let total = length(&e.segs);
        let v = eval(d, &nd.dist, &def.name)?;
        let mut s = v * mm;
        if !(-1e-3..=total + 1e-3).contains(&s) {
            return Err(fail(format!(
                "notch on {}: dist {} = {v} is outside the edge (length {})",
                nd.on,
                nd.dist,
                total / mm
            )));
        }
        if flip {
            s = total - s;
        }
        let (at, tan) = walk(&e.segs, s.clamp(0.0, total));
        notches.push(Notch {
            at,
            dir: Vec2::new(tan.y, -tan.x).normalize() * orient,
            depth: e.seam,
        });
    }

    let mut darts = vec![];
    for dart in &def.darts {
        between(&edges, &dart.legs.0, &dart.legs.1)?;
        darts.push([
            point(&dart.legs.0)?,
            point(&dart.apex)?,
            point(&dart.legs.1)?,
        ]);
    }

    let grain = match &def.grain {
        Some((a, b)) => {
            let (p, q) = (point(a)?, point(b)?);
            if p.distance(q) < 1e-6 {
                return Err(fail(format!("grain {a}-{b} has zero length")));
            }
            Some((p, q))
        }
        None => None,
    };

    Ok(Piece {
        name: def.name.clone(),
        label: def.label.clone().unwrap_or_else(|| def.name.clone()),
        cut: def.cut.clone(),
        cut_line: cut_line(&edges, orient),
        edges,
        notches,
        darts,
        grain,
    })
}

fn length(segs: &[PathSeg]) -> f64 {
    segs.iter().map(|s| s.arclen(1e-4)).sum()
}

/// Point and direction of travel at arc length `s` along the segments.
fn walk(segs: &[PathSeg], mut s: f64) -> (Point, Vec2) {
    let mut i = 0;
    while i + 1 < segs.len() && s > segs[i].arclen(1e-4) {
        s -= segs[i].arclen(1e-4);
        i += 1;
    }
    let seg = segs[i];
    let t = seg.inv_arclen(s, 1e-4).clamp(0.0, 1.0);
    let tan = seg.eval((t + 1e-4).min(1.0)) - seg.eval((t - 1e-4).max(0.0));
    (seg.eval(t), tan)
}

/// Offset one edge outward and flatten it.
fn offset_edge(e: &Edge, orient: f64) -> Vec<Point> {
    // kurbo's positive offset is to the left of travel, which is inward when counterclockwise
    let dist = -e.seam * orient;
    let mut path = BezPath::new();
    for s in &e.segs {
        match *s {
            PathSeg::Line(l) => {
                let n = (l.p1 - l.p0).normalize().turn_90() * dist;
                path.move_to(l.p0 + n);
                path.line_to(l.p1 + n);
            }
            _ => {
                let mut part = BezPath::new();
                kurbo::offset::offset_cubic(s.to_cubic(), dist, TOL, &mut part);
                path.extend(part);
            }
        }
    }
    let mut pts: Vec<Point> = vec![];
    kurbo::flatten(path, TOL, |el| {
        if let PathEl::MoveTo(p) | PathEl::LineTo(p) = el
            && pts.last().is_none_or(|q| q.distance(p) > 1e-6)
        {
            pts.push(p);
        }
    });
    pts
}

/// Unit direction of travel at the start or end, skipping control points that sit on the endpoint.
fn tangent(s: PathSeg, end: bool) -> Vec2 {
    let c = s.to_cubic();
    let v = if end {
        [c.p2, c.p1, c.p0].map(|p| c.p3 - p)
    } else {
        [c.p1, c.p2, c.p3].map(|p| p - c.p0)
    };
    v.into_iter()
        .find(|v| v.hypot() > 1e-9)
        .unwrap_or_default()
        .normalize()
}

fn line_cross(a: Point, u: Vec2, b: Point, v: Vec2) -> Option<Point> {
    let den = u.cross(v);
    (den.abs() > 1e-9).then(|| a + u * ((b - a).cross(v) / den))
}

/// Cut both polylines back to where they cross, taking the crossing nearest the corner.
fn trim(p: &mut Vec<Point>, q: &mut Vec<Point>, corner: Point, reach: f64) -> bool {
    let mut best: Option<(f64, usize, usize, Point)> = None;
    for i in 0..p.len().saturating_sub(1) {
        for j in 0..q.len().saturating_sub(1) {
            let (u, v) = (p[i + 1] - p[i], q[j + 1] - q[j]);
            let den = u.cross(v);
            if den.abs() < 1e-12 {
                continue;
            }
            let t = (q[j] - p[i]).cross(v) / den;
            let w = (q[j] - p[i]).cross(u) / den;
            let inside = |x: f64| (-1e-9..=1.0 + 1e-9).contains(&x);
            if inside(t) && inside(w) {
                let x = p[i] + u * t;
                let dist = x.distance(corner);
                if dist <= reach && best.is_none_or(|b| dist < b.0) {
                    best = Some((dist, i, j, x));
                }
            }
        }
    }
    let Some((_, i, j, x)) = best else {
        return false;
    };
    p.truncate(i + 1);
    p.push(x);
    q.drain(..=j);
    q.insert(0, x);
    true
}

/// Offset every edge and join neighbours: miter convex corners, trim concave ones.
fn cut_line(edges: &[Edge], orient: f64) -> BezPath {
    let mut polys: Vec<Vec<Point>> = edges.iter().map(|e| offset_edge(e, orient)).collect();
    let n = edges.len();
    let mut joins: Vec<Vec<Point>> = vec![vec![]; n];
    for i in 0..n {
        let j = (i + 1) % n;
        let (last, next) = (edges[i].segs[edges[i].segs.len() - 1], edges[j].segs[0]);
        let t_in = tangent(last, true);
        let t_out = tangent(next, false);
        let turn = t_in.cross(t_out) * orient;
        if turn.abs() < 1e-6 && t_in.dot(t_out) > 0.0 {
            continue; // smooth: a straight step covers any change of allowance
        }
        let corner = last.end();
        let widest = edges[i].seam.max(edges[j].seam);
        if widest == 0.0 {
            continue;
        }
        let mut p = std::mem::take(&mut polys[i]);
        let mut q = std::mem::take(&mut polys[j]);
        let (a, b) = (p[p.len() - 1], q[0]);
        let miter = line_cross(a, t_in, b, t_out)
            .filter(|&x| (x - a).dot(t_in) >= -1e-6 && (b - x).dot(t_out) >= -1e-6);
        match miter {
            Some(x) if turn > 0.0 && x.distance(corner) <= 4.0 * widest => joins[i].push(x),
            _ => {
                // lengthen convex ends so lines that meet past an edge's end (e.g. at a fold) still cross
                let reach = 4.0 * widest;
                if turn > 0.0 {
                    p.push(a + t_in * reach);
                    q.insert(0, b - t_out * reach);
                }
                if !trim(&mut p, &mut q, corner, 20.0 * widest) {
                    if turn > 0.0 {
                        p.pop();
                        q.remove(0);
                    }
                    if t_in.dot(t_out) > 0.0 {
                        // shallow bend: a straight step
                    } else if turn > 0.0 {
                        // very sharp point: square it off so the allowance never narrows
                        joins[i].extend([a + t_in * widest, b - t_out * widest]);
                    } else {
                        joins[i].extend(
                            line_cross(a, t_in, b, t_out)
                                .filter(|x| x.distance(corner) <= 4.0 * widest),
                        );
                    }
                }
            }
        }
        polys[i] = p;
        polys[j] = q;
    }
    let mut path = BezPath::new();
    let mut prev: Option<Point> = None;
    let mut start = Point::ZERO;
    for p in polys
        .iter()
        .zip(&joins)
        .flat_map(|(a, b)| a.iter().chain(b))
    {
        match prev {
            None => {
                path.move_to(*p);
                start = *p;
            }
            Some(q) if q.distance(*p) > 1e-6 => path.line_to(*p),
            _ => continue,
        }
        prev = Some(*p);
    }
    // the closing element supplies the last side
    if path.elements().len() > 1 && prev.is_some_and(|q| q.distance(start) <= 1e-6) {
        path.pop();
    }
    path.close_path();
    path
}

#[cfg(test)]
mod tests {
    use super::*;
    use kurbo::ParamCurveNearest;

    fn drafted(pts: &[(&str, f64, f64)]) -> Drafted {
        Drafted {
            points: pts
                .iter()
                .map(|&(n, x, y)| (n.to_string(), Point::new(x, y)))
                .collect(),
            ..Default::default()
        }
    }
    fn run(toml: &str, d: &Drafted) -> Result<Vec<Piece>> {
        resolve(&toml::from_str(toml).unwrap(), d)
    }

    const ELL: [(&str, f64, f64); 6] = [
        ("A", 0., 0.),
        ("B", 20., 0.),
        ("C", 20., 10.),
        ("D", 10., 10.),
        ("E", 10., 20.),
        ("F", 0., 20.),
    ];

    #[test]
    fn concave_corner_both_windings() {
        for path in [
            r#"["A","B","C","D","E","F"]"#,
            r#"["F","E","D","C","B","A"]"#,
        ] {
            let p = run(
                &format!("[[piece]]\nname='l'\nseam=1\npath={path}"),
                &drafted(&ELL),
            )
            .unwrap();
            // area + perimeter*s + 5 convex squares - 1 concave square
            assert!(
                (p[0].cut_line.area().abs() - 38400.0).abs() < 1e-3,
                "{}",
                p[0].cut_line.area()
            );
        }
    }

    #[test]
    fn fold_edge_notch_dart() {
        let d = drafted(&[
            ("A", 0., 0.),
            ("B", 20., 0.),
            ("C", 20., 30.),
            ("D", 0., 30.),
            ("T", 10., 20.),
            ("E", 8., 30.),
            ("F", 12., 30.),
        ]);
        let p = run(
            "[[piece]]\nname='r'\nseam=1\npath=['A','B','C','F','E','D']\n\
             edges=[{from='A',to='D',fold=true}]\nnotches=[{on='C-B',dist=5}]\n\
             darts=[{legs=['E','F'],apex='T'}]",
            &d,
        )
        .unwrap();
        let b = p[0].cut_line.bounding_box();
        assert_eq!((b.x0, b.y0, b.x1, b.y1), (0.0, -10.0, 210.0, 310.0));
        assert!((p[0].cut_line.area().abs() - 210.0 * 320.0).abs() < 1e-3);
        let n = p[0].notches[0];
        assert!(
            n.at.distance(Point::new(200., 250.)) < 0.01
                && (n.dir - Vec2::new(1., 0.)).hypot() < 1e-6
        );
        assert_eq!(n.depth, 10.0);
        assert_eq!(p[0].darts[0][1], Point::new(100., 200.));
        assert!(
            run(
                "[[piece]]\nname='r'\npath=['A','B','C']\nnotches=[{on='A-B',dist=99}]",
                &d
            )
            .is_err()
        );
        assert!(run("[[piece]]\nname='r'\npath=['A','B','Z']", &d).is_err());
    }

    #[test]
    fn cut_line_never_crosses_a_slanted_fold() {
        let d = drafted(&[
            ("A", 0., 0.),
            ("B", 10., 0.),
            ("C", 10., 20.),
            ("D", 0., 8.),
        ]);
        for path in ["['A','B','C','D']", "['D','C','B','A']"] {
            let toml = format!(
                "[[piece]]\nname='f'\nseam=1\npath={path}\nedges=[{{from='D',to='A',fold=true}}]"
            );
            let x0 = run(&toml, &d).unwrap()[0].cut_line.bounding_box().x0;
            assert!(x0 > -1e-6, "{x0}");
        }
    }

    #[test]
    fn reversed_curve_keeps_allowance() {
        let mut d = drafted(&[("A", 0., 0.), ("B", 20., 0.)]);
        d.curves.insert(
            "c".into(),
            Curve {
                from: "A".into(),
                to: "B".into(),
                segs: vec![CubicBez::new((0., 0.), (0., 10.), (20., 10.), (20., 0.))],
            },
        );
        let p = &run(
            "[[piece]]\nname='c'\nseam=1\npath=['A','B','c']\nnotches=[{on='c',dist=0}]",
            &d,
        )
        .unwrap()[0];
        assert!(p.notches[0].at.distance(Point::ZERO) < 0.01);
        let stitch: Vec<PathSeg> = p.stitch_line().segments().collect();
        kurbo::flatten(p.cut_line.clone(), 0.01, |el| {
            if let PathEl::MoveTo(q) | PathEl::LineTo(q) = el {
                let near = stitch
                    .iter()
                    .map(|s| s.nearest(q, 1e-6).distance_sq)
                    .fold(f64::MAX, f64::min);
                assert!(near.sqrt() > 9.9, "{q:?} {near}");
            }
        });
    }
}
