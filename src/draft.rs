use crate::formula;
use crate::model::*;
use kurbo::{Arc, CubicBez, ParamCurve, ParamCurveArclen, ParamCurveDeriv, Point, Vec2};

/// Evaluate measurements, variables and draft steps.
pub fn draft(pattern: &Pattern) -> Result<Drafted> {
    let mut d = Drafted {
        vars: pattern.measurements.clone(),
        ..Default::default()
    };
    for (name, v) in &d.vars {
        // a negative body measurement silently mirrors the pattern
        if !(v.is_finite() && *v >= 0.0) {
            return Err(Error::new(name, "measurement must be a number, 0 or more"));
        }
    }
    for v in &pattern.variables {
        check_id(&v.name)?;
        let value = eval(&d, &v.expr, &v.name)?;
        if d.vars.insert(v.name.clone(), value).is_some() {
            return Err(Error::new(
                &v.name,
                "name is already a measurement or variable",
            ));
        }
    }
    for s in &pattern.draft {
        step(&mut d, s)?;
    }
    Ok(d)
}

/// Evaluate an expression against a drafted pattern; `id` names the owner for errors.
pub fn eval(d: &Drafted, e: &Expr, id: &str) -> Result<f64> {
    let (value, src) = match e {
        Expr::Num(n) => (*n, n.to_string()),
        Expr::Str(s) => {
            let var = |name: &str| d.vars.get(name).copied();
            let len = |args: &[&str]| match args {
                [p, q] => Some(d.points.get(*p)?.distance(*d.points.get(*q)?)),
                [c] => Some(d.curves.get(*c)?.segs.iter().map(|s| s.arclen(1e-9)).sum()),
                _ => None,
            };
            let v = formula::eval(s, &var, &len)
                .map_err(|m| Error::new(id, format!("{m} in formula \"{s}\"")))?;
            (v, s.clone())
        }
    };
    if value.is_finite() {
        Ok(value)
    } else {
        Err(Error::new(
            id,
            format!("formula \"{src}\" is not a finite number"),
        ))
    }
}

fn check_id(id: &str) -> Result<()> {
    let ok = id.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
        && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
    if ok {
        Ok(())
    } else {
        Err(Error::new(id, "id must match [A-Za-z_][A-Za-z0-9_]*"))
    }
}

fn point(d: &Drafted, name: &str, id: &str) -> Result<Point> {
    d.points
        .get(name)
        .copied()
        .ok_or_else(|| Error::new(id, format!("unknown point \"{name}\"")))
}

fn polar(degrees: f64) -> Vec2 {
    Vec2::from_angle(degrees.to_radians())
}

fn unit(v: Vec2, id: &str, what: &str) -> Result<Vec2> {
    let h = v.hypot();
    if h > 1e-9 {
        Ok(v / h)
    } else {
        Err(Error::new(id, format!("{what}: points coincide")))
    }
}

fn ccw90(v: Vec2) -> Vec2 {
    Vec2::new(-v.y, v.x)
}

fn add_point(d: &mut Drafted, id: String, p: Point) -> Result<()> {
    if !p.x.is_finite() || !p.y.is_finite() {
        return Err(Error::new(id, "point is not finite"));
    }
    if d.curves.contains_key(&id) || d.points.insert(id.clone(), p).is_some() {
        return Err(Error::new(id, "duplicate id"));
    }
    Ok(())
}

fn add_curve(d: &mut Drafted, id: &str, curve: Curve) -> Result<()> {
    if d.points.contains_key(id) || d.curves.insert(id.into(), curve).is_some() {
        return Err(Error::new(id, "duplicate id"));
    }
    Ok(())
}

fn step(d: &mut Drafted, s: &Step) -> Result<()> {
    let id = s.id.as_str();
    check_id(id)?;
    let fields: Vec<&str> = [
        ("at", s.at.is_some()),
        ("from", s.from.is_some()),
        ("angle", s.angle.is_some()),
        ("dist", s.dist.is_some()),
        ("along", s.along.is_some()),
        ("perp", s.perp.is_some()),
        ("bisect", s.bisect.is_some()),
        ("intersect", s.intersect.is_some()),
        ("circles", s.circles.is_some()),
        ("pick", s.pick.is_some()),
        ("curve", s.curve.is_some()),
        ("arc", s.arc.is_some()),
        ("radius", s.radius.is_some()),
        ("angles", s.angles.is_some()),
        ("handles", s.handles.is_some()),
    ]
    .iter()
    .filter_map(|&(name, set)| set.then_some(name))
    .collect();
    let ev = |e: &Expr| eval(d, e, id);

    let p = match fields[..] {
        ["at"] => {
            let (x, y) = s.at.as_ref().unwrap();
            Point::new(ev(x)?, ev(y)?)
        }
        ["from", "angle", "dist"] => {
            let from = point(d, s.from.as_ref().unwrap(), id)?;
            from + polar(ev(s.angle.as_ref().unwrap())?) * ev(s.dist.as_ref().unwrap())?
        }
        ["dist", "along"] => {
            let (a, b) = s.along.as_ref().unwrap();
            let (a, b) = (point(d, a, id)?, point(d, b, id)?);
            a + unit(b - a, id, "along")? * ev(s.dist.as_ref().unwrap())?
        }
        ["from", "dist", "perp"] => {
            let from = point(d, s.from.as_ref().unwrap(), id)?;
            let (a, b) = s.perp.as_ref().unwrap();
            let dir = unit(point(d, b, id)? - point(d, a, id)?, id, "perp")?;
            from + ccw90(dir) * ev(s.dist.as_ref().unwrap())?
        }
        ["from", "dist", "bisect"] => {
            let from = point(d, s.from.as_ref().unwrap(), id)?;
            let (a, b, c) = s.bisect.as_ref().unwrap();
            let b = point(d, b, id)?;
            let u = unit(point(d, a, id)? - b, id, "bisect")?;
            let v = unit(point(d, c, id)? - b, id, "bisect")?;
            let dir = unit(u + v, id, "bisect of a straight angle is undefined")?;
            from + dir * ev(s.dist.as_ref().unwrap())?
        }
        ["intersect"] | ["intersect", "pick"] => {
            let (a, b) = s.intersect.as_ref().unwrap();
            let hits = intersect(&object(d, a, id)?, &object(d, b, id)?);
            let pick = s.pick.unwrap_or(0);
            *hits.get(pick).ok_or_else(|| {
                let n = hits.len();
                Error::new(
                    id,
                    format!("\"{a}\" and \"{b}\" have {n} intersection(s), pick = {pick}"),
                )
            })?
        }
        ["circles"] | ["circles", "pick"] => {
            let ((a, r1), (b, r2)) = s.circles.as_ref().unwrap();
            let (a, b) = (point(d, a, id)?, point(d, b, id)?);
            let (r1, r2) = (ev(r1)?, ev(r2)?);
            let u = unit(b - a, id, "circles")?;
            let dist = a.distance(b);
            if r1 < 0.0 || r2 < 0.0 || dist > r1 + r2 + 1e-9 || dist < (r1 - r2).abs() - 1e-9 {
                return Err(Error::new(
                    id,
                    format!("circles r={r1} and r={r2}, centres {dist} apart, do not meet"),
                ));
            }
            let x = (r1 * r1 - r2 * r2 + dist * dist) / (2.0 * dist);
            let h = (r1 * r1 - x * x).max(0.0).sqrt();
            let side = match s.pick.unwrap_or(0) {
                0 => 1.0,
                1 => -1.0,
                n => {
                    return Err(Error::new(
                        id,
                        format!("circle pick must be 0 or 1, got {n}"),
                    ));
                }
            };
            a + u * x + ccw90(u) * (h * side)
        }
        ["curve", "angles"] | ["curve", "angles", "handles"] => {
            let (from, to) = s.curve.as_ref().unwrap();
            let (p0, p3) = (point(d, from, id)?, point(d, to, id)?);
            let (a0, a1) = s.angles.as_ref().unwrap();
            let third = p0.distance(p3) / 3.0;
            let (h0, h1) = match &s.handles {
                Some((h0, h1)) => (ev(h0)?, ev(h1)?),
                None => (third, third),
            };
            let seg = CubicBez::new(p0, p0 + polar(ev(a0)?) * h0, p3 + polar(ev(a1)?) * h1, p3);
            if p0.distance(p3) < 1e-9 && h0.abs() < 1e-9 && h1.abs() < 1e-9 {
                return Err(Error::new(id, "curve has zero length"));
            }
            let curve = Curve {
                from: from.clone(),
                to: to.clone(),
                segs: vec![seg],
            };
            return add_curve(d, id, curve);
        }
        ["arc", "radius", "angles"] => {
            let center = point(d, s.arc.as_ref().unwrap(), id)?;
            let r = ev(s.radius.as_ref().unwrap())?;
            let (a0, a1) = s.angles.as_ref().unwrap();
            let (a0, a1) = (ev(a0)?, ev(a1)?);
            let mut sweep = (a1 - a0).rem_euclid(360.0);
            if sweep == 0.0 && a1 != a0 {
                sweep = 360.0;
            }
            if r <= 0.0 || sweep == 0.0 {
                return Err(Error::new(
                    id,
                    format!("arc needs radius > 0 and a sweep, got radius {r}, angles {a0}..{a1}"),
                ));
            }
            let arc = Arc::new(center, (r, r), a0.to_radians(), sweep.to_radians(), 0.0);
            let start = center + polar(a0) * r;
            let mut last = start;
            let mut segs = Vec::new();
            arc.to_cubic_beziers(1e-5, |p1, p2, p3| {
                segs.push(CubicBez::new(last, p1, p2, p3));
                last = p3;
            });
            let (from, to) = (format!("{id}.start"), format!("{id}.end"));
            add_curve(
                d,
                id,
                Curve {
                    from: from.clone(),
                    to: to.clone(),
                    segs,
                },
            )?;
            add_point(d, from, start)?;
            return add_point(d, to, center + polar(a0 + sweep) * r);
        }
        _ => {
            return Err(Error::new(
                id,
                format!(
                    "fields {fields:?} match no step kind; use one of: at | from+angle+dist | along+dist | \
                     from+perp+dist | from+bisect+dist | intersect[+pick] | circles[+pick] | \
                     curve+angles[+handles] | arc+radius+angles"
                ),
            ));
        }
    };
    add_point(d, id.into(), p)
}

enum Object<'a> {
    /// infinite line
    Line(Point, Vec2),
    Curve(&'a [CubicBez]),
}

fn object<'a>(d: &'a Drafted, spec: &str, id: &str) -> Result<Object<'a>> {
    if let Some((p, q)) = spec.split_once('-') {
        let (p, q) = (point(d, p, id)?, point(d, q, id)?);
        unit(q - p, id, spec)?;
        return Ok(Object::Line(p, q - p));
    }
    d.curves
        .get(spec)
        .map(|c| Object::Curve(&c.segs))
        .ok_or_else(|| {
            Error::new(
                id,
                format!("unknown curve \"{spec}\" (lines are written P-Q)"),
            )
        })
}

/// Intersection points ordered along `a`.
fn intersect(a: &Object, b: &Object) -> Vec<Point> {
    // (position along a, point)
    let mut hits: Vec<(f64, Point)> = Vec::new();
    match (a, b) {
        (Object::Line(p, u), Object::Line(q, v)) => {
            let den = u.cross(*v);
            if den.abs() > 1e-9 * u.hypot() * v.hypot() {
                let t = (*q - *p).cross(*v) / den;
                hits.push((t, *p + *u * t));
            }
        }
        (Object::Line(p, u), Object::Curve(segs)) => {
            for s in *segs {
                for t in line_cubic(*p, *u, s) {
                    let x = s.eval(t);
                    hits.push(((x - *p).dot(*u) / u.hypot2(), x));
                }
            }
        }
        (Object::Curve(segs), Object::Line(p, u)) => {
            for (i, s) in segs.iter().enumerate() {
                for t in line_cubic(*p, *u, s) {
                    hits.push((i as f64 + t, s.eval(t)));
                }
            }
        }
        (Object::Curve(first), Object::Curve(second)) => {
            for (i, s) in first.iter().enumerate() {
                for o in *second {
                    hits.extend(
                        cubic_cubic(s, o)
                            .into_iter()
                            .map(|t| (i as f64 + t, s.eval(t))),
                    );
                }
            }
        }
    }
    hits.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut out: Vec<Point> = Vec::new();
    for (_, p) in hits {
        // joints and near-tangents report the same spot more than once
        if out.iter().all(|q| q.distance(p) > 1e-5) {
            out.push(p);
        }
    }
    out
}

/// Parameters where the cubic meets the infinite line through `p` with direction `u`.
fn line_cubic(p: Point, u: Vec2, c: &CubicBez) -> Vec<f64> {
    let n = ccw90(u) / u.hypot();
    let [d0, d1, d2, d3] = [c.p0, c.p1, c.p2, c.p3].map(|q| (q - p).dot(n));
    let k = [
        d0,
        3.0 * (d1 - d0),
        3.0 * (d0 - 2.0 * d1 + d2),
        d3 - d0 + 3.0 * (d1 - d2),
    ];
    let mut ts: Vec<f64> = kurbo::common::solve_cubic(k[0], k[1], k[2], k[3]).to_vec();
    // endpoints exactly on the line can fall a rounding error outside [0, 1]
    ts.extend(
        [(d0, 0.0), (d3, 1.0)]
            .iter()
            .filter(|(d, _)| d.abs() < 1e-7)
            .map(|&(_, t)| t),
    );
    ts.retain(|t| (-1e-9..=1.0 + 1e-9).contains(t));
    ts.iter().map(|t| t.clamp(0.0, 1.0)).collect()
}

/// Parameters on `a` where it crosses `b`.
// shortcut: sampled chords + Newton, so curves that only touch (no crossing) can be missed.
fn cubic_cubic(a: &CubicBez, b: &CubicBez) -> Vec<f64> {
    const N: usize = 128;
    let samples =
        |c: &CubicBez| -> Vec<Point> { (0..=N).map(|i| c.eval(i as f64 / N as f64)).collect() };
    let (pa, pb) = (samples(a), samples(b));
    let (da, db) = (a.deriv(), b.deriv());
    let mut out = Vec::new();
    for i in 0..N {
        let u = pa[i + 1] - pa[i];
        for j in 0..N {
            let v = pb[j + 1] - pb[j];
            let den = u.cross(v);
            if den == 0.0 {
                continue;
            }
            let w = pb[j] - pa[i];
            let (s, t) = (w.cross(v) / den, w.cross(u) / den);
            if !(-0.01..=1.01).contains(&s) || !(-0.01..=1.01).contains(&t) {
                continue;
            }
            let (mut s, mut t) = ((i as f64 + s) / N as f64, (j as f64 + t) / N as f64);
            for _ in 0..8 {
                let f = b.eval(t) - a.eval(s);
                let (ds, dt) = (da.eval(s).to_vec2(), db.eval(t).to_vec2());
                let den = ds.cross(dt);
                if den == 0.0 {
                    break;
                }
                s += f.cross(dt) / den;
                t += f.cross(ds) / den;
            }
            let in_range = |x: f64| (-1e-7..=1.0 + 1e-7).contains(&x);
            if in_range(s) && in_range(t) && a.eval(s).distance(b.eval(t)) < 1e-6 {
                out.push(s.clamp(0.0, 1.0));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(src: &str) -> Result<Drafted> {
        draft(&toml::from_str(src).unwrap())
    }

    fn at(d: &Drafted, id: &str, x: f64, y: f64) {
        let p = d.points[id];
        assert!(
            p.distance(Point::new(x, y)) < 1e-4,
            "{id} = {p:?}, expected ({x}, {y})"
        );
    }

    #[test]
    fn point_kinds() {
        let d = run(r#"draft = [
          { id = "A", at = [0, 0] },
          { id = "B", from = "A", angle = 270, dist = 10 },
          { id = "C", from = "A", angle = 0, dist = 10 },
          { id = "M", along = ["A", "C"], dist = 4 },
          { id = "N", from = "M", perp = ["A", "C"], dist = 2 },
          { id = "Q", from = "A", bisect = ["C", "A", "B"], dist = 2 },
          { id = "X", intersect = ["A-C", "M-N"] },
          { id = "L", circles = [["A", 5], ["C", 8.06225774829855]], pick = 0 },
          { id = "R", circles = [["A", 5], ["C", 8.06225774829855]], pick = 1 },
        ]"#)
        .unwrap();
        at(&d, "B", 0.0, -10.0);
        at(&d, "M", 4.0, 0.0);
        at(&d, "N", 4.0, 2.0);
        at(&d, "Q", 2f64.sqrt(), -(2f64.sqrt()));
        at(&d, "X", 4.0, 0.0);
        at(&d, "L", 3.0, 4.0);
        at(&d, "R", 3.0, -4.0);
    }

    #[test]
    fn curves_arcs_and_intersections() {
        let d = run(r#"draft = [
          { id = "A", at = [0, 0] },
          { id = "B", at = [9, 0] },
          { id = "up", curve = ["A", "B"], angles = [90, 90], handles = [4, 4] },
          { id = "P", at = [-1, 1.5] },
          { id = "Q", at = [10, 1.5] },
          { id = "X", intersect = ["P-Q", "up"], pick = 1 },
          { id = "Y", intersect = ["up", "P-Q"], pick = 0 },
          { id = "E", intersect = ["A-B", "up"], pick = 1 },
          { id = "O", at = [0, 0] },
          { id = "neck", arc = "O", radius = 7, angles = [180, 270] },
          { id = "S", at = [-8, -8] },
          { id = "diag", curve = ["S", "O"], angles = [45, 225] },
          { id = "Z", intersect = ["neck", "diag"] },
        ]"#)
        .unwrap();
        assert!((d.points["X"].y - 1.5).abs() < 1e-9 && d.points["X"].x > 4.5);
        assert!((d.points["Y"].x + d.points["X"].x - 9.0).abs() < 1e-9);
        at(&d, "E", 9.0, 0.0);
        at(&d, "neck.start", -7.0, 0.0);
        at(&d, "neck.end", 0.0, -7.0);
        let r = 7.0 / 2f64.sqrt();
        at(&d, "Z", -r, -r);
        let len = eval(&d, &Expr::Str("len(neck)".into()), "t").unwrap();
        assert!((len - 7.0 * std::f64::consts::FRAC_PI_2).abs() < 1e-2);
    }

    #[test]
    fn formulas_and_errors() {
        let d = run(r#"
          measurements = { waist = 72 }
          variables = [ { name = "qw", expr = "waist/4" } ]
          draft = [ { id = "A", at = ["qw", 0] } ]"#)
        .unwrap();
        at(&d, "A", 18.0, 0.0);
        let err = |s: &str| run(s).unwrap_err();
        assert!(
            err(r#"draft = [ { id = "A", at = ["nope", 0] } ]"#)
                .message
                .contains("nope")
        );
        assert_eq!(
            err(r#"draft = [ { id = "A", from = "Z", angle = 0, dist = 1 } ]"#).id,
            "A"
        );
        assert_eq!(
            err(r#"draft = [ { id = "A", at = [0,0] }, { id = "A", at = [1,1] } ]"#).message,
            "duplicate id"
        );
        assert!(
            err(r#"draft = [ { id = "A", at = [0,0], dist = 1 } ]"#)
                .message
                .contains("no step kind")
        );
        assert!(
            err(r#"draft = [ { id = "A-1", at = [0,0] } ]"#)
                .message
                .contains("id must match")
        );
    }
}
