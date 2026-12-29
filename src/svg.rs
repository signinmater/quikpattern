use crate::model::*;
use kurbo::{Affine, BezPath, ParamCurve, ParamCurveArclen, Point, Shape};
use resvg::{tiny_skia, usvg};
use std::fmt::Write;

fn esc(s: &str) -> String {
    s.chars()
        .filter(|c| !c.is_control())
        .map(|c| match c {
            '&' => "&amp;".into(),
            '<' => "&lt;".into(),
            '>' => "&gt;".into(),
            '"' => "&quot;".into(),
            c => c.to_string(),
        })
        .collect()
}

fn path(out: &mut String, p: &BezPath, style: &str) {
    let _ = writeln!(out, r#"<path d="{}" {style}/>"#, p.to_svg());
}

fn polyline(pts: &[Point]) -> BezPath {
    let mut p = BezPath::new();
    p.move_to(pts[0]);
    pts[1..].iter().for_each(|q| p.line_to(*q));
    p
}

fn text(out: &mut String, at: Point, size: f64, angle: f64, s: &str) {
    let _ = writeln!(
        out,
        r#"<text x="{x:.3}" y="{y:.3}" font-family="sans-serif" font-size="{size}" text-anchor="middle" fill="black" transform="rotate({angle:.3} {x:.3} {y:.3})">{}</text>"#,
        esc(s),
        x = at.x,
        y = at.y,
    );
}

/// True-scale sheet (1 user unit = 1 mm) using `model::layout`, with test square.
pub fn sheet(pieces: &[Piece]) -> String {
    let (offsets, w, h) = layout(pieces);
    let mut o = String::new();
    let _ = writeln!(
        o,
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{w:.3}mm" height="{h:.3}mm" viewBox="0 0 {w:.3} {h:.3}">"#
    );
    const THIN: &str = r#"fill="none" stroke="black" stroke-width="0.3""#;

    let s = TEST_SQUARE_MM;
    let _ = writeln!(
        o,
        r#"<rect x="{GAP_MM}" y="{GAP_MM}" width="{s}" height="{s}" {THIN}/>"#
    );
    let mid = Point::new(GAP_MM + s / 2.0, GAP_MM + s / 2.0);
    text(&mut o, mid, 5.0, 0.0, &format!("TEST {s} mm"));

    for (piece, off) in pieces.iter().zip(offsets) {
        // model is y up, SVG is y down
        let t = Affine::new([1.0, 0.0, 0.0, -1.0, off.x, h - off.y]);
        let cut = t * piece.cut_line.clone();
        let center = cut.bounding_box().center();

        path(
            &mut o,
            &cut,
            r#"fill="none" stroke="black" stroke-width="0.5""#,
        );
        path(
            &mut o,
            &(t * piece.stitch_line()),
            &format!(r#"{THIN} stroke-dasharray="4 2""#),
        );

        for e in piece.edges.iter().filter(|e| e.fold && !e.segs.is_empty()) {
            let line = t * BezPath::from_path_segments(e.segs.iter().copied());
            path(
                &mut o,
                &line,
                r#"fill="none" stroke="black" stroke-width="1" stroke-dasharray="10 3 2 3""#,
            );
            // label the middle of the edge, nudged toward the inside of the piece
            let seg = line
                .segments()
                .max_by(|a, b| a.arclen(0.1).total_cmp(&b.arclen(0.1)));
            if let Some(seg) = seg {
                let m = seg.eval(0.5);
                let d = seg.end() - seg.start();
                let mut n = kurbo::Vec2::new(-d.y, d.x) / d.hypot().max(1e-9);
                if n.dot(center - m) < 0.0 {
                    n = -n;
                }
                let mut a = d.atan2().to_degrees();
                if !(-90.0..90.0).contains(&a) {
                    a -= 180.0f64.copysign(a);
                }
                text(&mut o, m + n * 6.0, 5.0, a, "FOLD");
            }
        }

        for n in &piece.notches {
            // a zero allowance has no room outside, so mark inward
            let len = if n.depth > 0.0 { n.depth } else { -5.0 };
            let line = polyline(&[n.at, n.at + n.dir * len]);
            path(
                &mut o,
                &(t * line),
                r#"fill="none" stroke="black" stroke-width="0.5""#,
            );
        }

        for d in &piece.darts {
            path(&mut o, &(t * polyline(d)), THIN);
        }

        if let Some((a, b)) = piece.grain {
            let u = (b - a) / (b - a).hypot().max(1e-9);
            let side = kurbo::Vec2::new(-u.y, u.x) * 3.0;
            let mut g = polyline(&[a, b]);
            for (tip, back) in [(a, u * 8.0), (b, u * -8.0)] {
                g.move_to(tip + back + side);
                g.line_to(tip);
                g.line_to(tip + back - side);
            }
            path(&mut o, &(t * g), THIN);
        }

        text(&mut o, center, 8.0, 0.0, &piece.label);
        if !piece.cut.is_empty() {
            text(
                &mut o,
                center + kurbo::Vec2::new(0.0, 10.0),
                5.0,
                0.0,
                &format!("Cut {}", piece.cut),
            );
        }
    }
    o.push_str("</svg>\n");
    o
}

/// Parse options with system fonts loaded and `sans-serif` mapped to an installed family.
/// Errors if no font exists, because usvg would otherwise drop all text silently.
pub fn usvg_options() -> Result<usvg::Options<'static>> {
    use usvg::fontdb::{Family, Query};
    let mut opts = usvg::Options::default();
    let db = opts.fontdb_mut();
    db.load_system_fonts();
    let has_sans = db
        .query(&Query {
            families: &[Family::SansSerif],
            ..Query::default()
        })
        .is_some();
    if !has_sans {
        let installed = [
            "DejaVu Sans",
            "Liberation Sans",
            "Noto Sans",
            "Helvetica",
            "FreeSans",
        ]
        .into_iter()
        .find(|n| {
            db.query(&Query {
                families: &[Family::Name(n)],
                ..Query::default()
            })
            .is_some()
        })
        .map(String::from)
        .or_else(|| {
            db.faces()
                .find(|f| !f.monospaced)
                .or_else(|| db.faces().next())?
                .families
                .first()
                .map(|f| f.0.clone())
        })
        .ok_or_else(|| Error::new("font", "no system fonts found; install e.g. DejaVu Sans"))?;
        db.set_sans_serif_family(installed);
    }
    Ok(opts)
}

const MAX_PIXELS: f32 = 40e6;

/// Rasterise an SVG string at `px_per_mm`, or coarser for very large sheets.
pub fn png(svg: &str, px_per_mm: f32) -> Result<Vec<u8>> {
    let err = |m: String| Error::new("png", m);
    let mut opts = usvg_options()?;
    opts.dpi = 25.4; // makes 1 mm = 1 px before scaling
    let tree = usvg::Tree::from_str(svg, &opts).map_err(|e| err(e.to_string()))?;
    let size = tree.size();
    // huge sheets get a coarser preview instead of gigabytes of pixels
    let px_per_mm = px_per_mm.min((MAX_PIXELS / (size.width() * size.height())).sqrt());
    let (w, h) = (
        (size.width() * px_per_mm).ceil() as u32,
        (size.height() * px_per_mm).ceil() as u32,
    );
    let mut pix = tiny_skia::Pixmap::new(w, h)
        .ok_or_else(|| err(format!("image size {w}x{h} px not supported")))?;
    pix.fill(tiny_skia::Color::WHITE);
    resvg::render(
        &tree,
        tiny_skia::Transform::from_scale(px_per_mm, px_per_mm),
        &mut pix.as_mut(),
    );
    pix.encode_png().map_err(|e| err(e.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sheet_is_true_scale_and_escaped() {
        let mut p = fixture();
        p[0].label = "A<&\"B".into();
        let (_, w, h) = layout(&p);
        let s = sheet(&p);
        assert!(s.contains(&format!(
            r#"width="{w:.3}mm" height="{h:.3}mm" viewBox="0 0 {w:.3} {h:.3}""#
        )));
        assert!(s.contains("A&lt;&amp;&quot;B"));
        assert!(s.contains(r#"width="50" height="50""#));
        usvg::Tree::from_str(&s, &usvg_options().unwrap()).unwrap();
    }

    #[test]
    fn png_size_and_text_renders() {
        let p = fixture();
        let (_, w, h) = layout(&p);
        let with = png(&sheet(&p), 2.0).unwrap();
        let pix = tiny_skia::Pixmap::decode_png(&with).unwrap();
        assert_eq!(
            (pix.width(), pix.height()),
            ((w * 2.0).ceil() as u32, (h * 2.0).ceil() as u32)
        );
        let mut blank = p.clone();
        blank[0].label.clear();
        assert_ne!(
            with,
            png(&sheet(&blank), 2.0).unwrap(),
            "label did not render"
        );
    }

    #[test]
    #[ignore = "writes a preview to $SEAM_PNG"]
    fn preview() {
        std::fs::write(
            std::env::var("SEAM_PNG").unwrap(),
            png(&sheet(&fixture()), 3.0).unwrap(),
        )
        .unwrap();
    }
}
