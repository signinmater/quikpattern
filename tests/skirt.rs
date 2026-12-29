//! Skirt block end to end. Expected numbers are worked out by hand from the formulas.
//! Side curve: C=(x,0), G=(x+4,-h), handles h/3, so y = -h*t and x = Cx + 4(3t^2 - 2t^3).
use kurbo::{ParamCurve, ParamCurveArclen, Point, Shape};
use seam::{check, draft, dxf_out, model::*, offset, pdf, svg};

const FILE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/examples/skirt.toml");
const SIZE_10: [(&str, f64); 4] = [
    ("waist", 72.),
    ("hip", 96.),
    ("waist_hip", 20.),
    ("length", 60.),
];
const SIZE_14: [(&str, f64); 4] = [
    ("waist", 80.),
    ("hip", 104.),
    ("waist_hip", 21.),
    ("length", 65.),
];

fn build(size: [(&str, f64); 4]) -> (Pattern, Drafted, Vec<Piece>) {
    let mut p: Pattern = toml::from_str(&std::fs::read_to_string(FILE).unwrap()).unwrap();
    for (k, v) in size {
        *p.measurements.get_mut(k).unwrap() = v;
    }
    let d = draft::draft(&p).unwrap();
    let pieces = offset::resolve(&p, &d).unwrap();
    (p, d, pieces)
}

#[track_caller]
fn near(got: Point, x: f64, y: f64, tol: f64) {
    assert!(
        got.distance(Point::new(x, y)) < tol,
        "got {got:?}, want ({x}, {y})"
    );
}

#[test]
fn points_at_two_sizes() {
    let (_, d, _) = build(SIZE_10);
    for (id, x, y) in [
        ("C", 21., 0.),
        ("G", 25., -20.),
        ("F", 25., -60.),
        ("D1", 9., 0.),
        ("D2", 11., 0.),
        ("T", 10., -10.),
        ("C2", 20., 0.),
        ("G2", 24., -20.),
        ("D3", 8.5, 0.),
        ("D4", 11.5, 0.),
        ("T2", 10., -13.),
    ] {
        near(d.points[id], x, y, 1e-9);
    }
    let (_, d, _) = build(SIZE_14);
    for (id, x, y) in [
        ("C", 23., 0.),
        ("G", 27., -21.),
        ("F", 27., -65.),
        ("D1", 10., 0.),
        ("T", 11., -10.),
        ("C2", 22., 0.),
        ("G2", 26., -21.),
        ("D4", 12.5, 0.),
        ("T2", 11., -13.),
    ] {
        near(d.points[id], x, y, 1e-9);
    }
}

#[test]
fn side_curve() {
    let (_, d, _) = build(SIZE_10);
    let segs = &d.curves["side"].segs;
    assert_eq!(segs.len(), 1);
    near(segs[0].p1, 21., -20. / 3., 1e-9);
    near(segs[0].p2, 25., -40. / 3., 1e-9);
    near(segs[0].eval(0.5), 23., -10., 1e-9);
    // longer than the chord sqrt(4^2+20^2), shorter than the control polygon
    let len = segs[0].arclen(1e-9);
    assert!(len > 416f64.sqrt() && len < 21.1, "{len}");
}

#[test]
fn pieces_in_millimetres() {
    // (size, front right, back right, hem bottom, notch)
    for (size, front_x, back_x, bottom, notch) in [
        (SIZE_10, 265., 255., -630., (230., -100.)),
        (SIZE_14, 285., 275., -680., (250., -105.)),
    ] {
        let (_, _, pieces) = build(size);
        assert_eq!(pieces.len(), 2);
        for (piece, x0, x1) in [(&pieces[0], 0., front_x), (&pieces[1], -20., back_x)] {
            let b = piece.cut_line.bounding_box();
            near(Point::new(b.x0, b.y0), x0, bottom, 0.5);
            near(Point::new(b.x1, b.y1), x1, 15., 0.5);
        }
        near(pieces[0].notches[0].at, notch.0, notch.1, 0.1);
    }

    let (_, _, pieces) = build(SIZE_10);
    let front = &pieces[0];
    let edge = |a: &str, b: &str| {
        front
            .edges
            .iter()
            .find(|e| e.from == a && e.to == b)
            .unwrap_or_else(|| panic!("no edge {a}-{b}"))
    };
    for (a, b, len, seam) in [
        ("A", "D1", 90., 15.),
        ("D1", "D2", 20., 15.),
        ("F", "E", 250., 30.),
        ("E", "A", 600., 0.),
    ] {
        let e = edge(a, b);
        let got: f64 = e.segs.iter().map(|s| s.arclen(1e-6)).sum();
        assert!((got - len).abs() < 1e-3, "{a}-{b} length {got}");
        assert!((e.seam - seam).abs() < 1e-9, "{a}-{b} seam {}", e.seam);
    }
    assert!(edge("E", "A").fold);
    let [l1, apex, l2] = front.darts[0];
    near(l1, 90., 0., 1e-6);
    near(apex, 100., -100., 1e-6);
    near(l2, 110., 0., 1e-6);
    // outward normal of the side seam at its midpoint: tangent is (6, -20)
    let n = front.notches[0].dir;
    near(n.to_point(), 20. / 436f64.sqrt(), 6. / 436f64.sqrt(), 1e-2);
}

#[test]
fn check_passes_and_catches_a_bad_match() {
    for size in [SIZE_10, SIZE_14] {
        let (p, _, pieces) = build(size);
        let errors = check::check(&p, &pieces);
        assert!(errors.is_empty(), "{errors:?}");
    }
    let (mut p, _, pieces) = build(SIZE_10);
    p.matches[0].b = vec!["skirt_back/F2-E".into()];
    assert!(!check::check(&p, &pieces).is_empty());
}

#[test]
fn every_export_format() {
    let (_, _, pieces) = build(SIZE_10);
    let sheet = svg::sheet(&pieces);
    assert!(sheet.contains("<svg") && sheet.contains("mm\""));
    assert!(svg::png(&sheet, 1.0).unwrap().starts_with(b"\x89PNG"));
    for page in [pdf::Page::A4, pdf::Page::Letter, pdf::Page::Full] {
        assert!(
            pdf::write(&sheet, page).unwrap().starts_with(b"%PDF"),
            "{page:?}"
        );
    }
    let dxf = String::from_utf8_lossy(&dxf_out::write(&pieces).unwrap()).into_owned();
    assert!(dxf.contains("CUT") && dxf.contains("STITCH"));
}

#[test]
fn cli() {
    let run = |args: &[&str]| {
        let out = std::process::Command::new(env!("CARGO_BIN_EXE_seam"))
            .args(args)
            .output()
            .unwrap();
        (out.status.success(), String::from_utf8(out.stdout).unwrap())
    };
    let (ok, text) = run(&["check", FILE, "--set", "waist=80", "--set", "hip=104"]);
    assert!(ok && text.contains("\"ok\":true"), "{text}");
    let (ok, text) = run(&["check", FILE, "--set", "wiast=80"]);
    assert!(!ok && text.contains("wiast"), "{text}");
}
