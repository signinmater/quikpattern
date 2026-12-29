use crate::model::*;
use dxf::entities::{Entity, EntityType, Line, LwPolyline, Text};
use dxf::enums::{AcadVersion, DrawingUnits, HorizontalTextJustification, Units as DxfUnits};
use dxf::{Drawing, LwPolylineVertex, tables::Layer};
use kurbo::{BezPath, PathEl, Point, Shape, Vec2};

const FLATTEN_MM: f64 = 0.1;
const TEXT_MM: f64 = 5.0;

fn add(d: &mut Drawing, layer: &str, specific: EntityType) {
    let mut e = Entity::new(specific);
    e.common.layer = layer.into();
    d.add_entity(e);
}

fn pt(p: Point) -> dxf::Point {
    dxf::Point::new(p.x, p.y, 0.0)
}

fn line(d: &mut Drawing, layer: &str, a: Point, b: Point) {
    add(d, layer, EntityType::Line(Line::new(pt(a), pt(b))));
}

fn text(d: &mut Drawing, layer: &str, at: Point, value: &str) {
    let t = Text {
        location: pt(at),
        second_alignment_point: pt(at),
        horizontal_text_justification: HorizontalTextJustification::Center,
        text_height: TEXT_MM,
        value: value.into(),
        ..Default::default()
    };
    add(d, layer, EntityType::Text(t));
}

/// One LWPOLYLINE per subpath, curves flattened.
fn polyline(d: &mut Drawing, layer: &str, path: &BezPath, off: Vec2) {
    let mut pts: Vec<Point> = vec![];
    let mut flush = |pts: &mut Vec<Point>, closed: bool| {
        if closed && pts.len() > 1 && pts[0].distance(pts[pts.len() - 1]) < 1e-6 {
            pts.pop();
        }
        if pts.len() > 1 {
            let mut p = LwPolyline::default();
            p.set_is_closed(closed);
            p.vertices = pts
                .iter()
                .map(|q| LwPolylineVertex {
                    x: q.x + off.x,
                    y: q.y + off.y,
                    ..Default::default()
                })
                .collect();
            add(d, layer, EntityType::LwPolyline(p));
        }
        pts.clear();
    };
    kurbo::flatten(path, FLATTEN_MM, |el| match el {
        PathEl::MoveTo(p) => {
            flush(&mut pts, false);
            pts.push(p);
        }
        PathEl::LineTo(p) => pts.push(p),
        PathEl::ClosePath => flush(&mut pts, true),
        _ => unreachable!("flatten only emits lines"),
    });
    flush(&mut pts, false);
}

/// Millimetre DXF using `model::layout`; layers CUT, STITCH, FOLD, GRAIN, NOTCH, DART, TEXT, TEST.
pub fn write(pieces: &[Piece]) -> Result<Vec<u8>> {
    let mut d = Drawing::new();
    // R2000 is the first version with $INSUNITS
    d.header.version = AcadVersion::R2000;
    d.header.default_drawing_units = DxfUnits::Millimeters;
    d.header.drawing_units = DrawingUnits::Metric;
    for name in [
        "CUT", "STITCH", "FOLD", "GRAIN", "NOTCH", "DART", "TEXT", "TEST",
    ] {
        d.add_layer(Layer {
            name: name.into(),
            ..Default::default()
        });
    }

    let (offsets, _, height) = layout(pieces);
    for (piece, off) in pieces.iter().zip(offsets) {
        polyline(&mut d, "CUT", &piece.cut_line, off);
        polyline(&mut d, "STITCH", &piece.stitch_line(), off);
        if let Some((a, b)) = piece.grain {
            line(&mut d, "GRAIN", a + off, b + off);
        }
        for n in &piece.notches {
            // no allowance (fold/zero seam): tick inward so the notch stays visible
            let reach = if n.depth > 0.0 { n.depth } else { -TEXT_MM };
            line(&mut d, "NOTCH", n.at + off, n.at + off + n.dir * reach);
        }
        for [a, apex, b] in &piece.darts {
            let mut p = BezPath::new();
            p.move_to(*a);
            p.line_to(*apex);
            p.line_to(*b);
            polyline(&mut d, "DART", &p, off);
        }
        let centre = piece.cut_line.bounding_box().center();
        for e in piece.edges.iter().filter(|e| e.fold) {
            // without this a fold edge looks like a zero-allowance cut
            let (Some(first), Some(last)) = (e.segs.first(), e.segs.last()) else {
                continue;
            };
            let (a, b) = (
                kurbo::ParamCurve::start(first),
                kurbo::ParamCurve::end(last),
            );
            line(&mut d, "FOLD", a + off, b + off);
            let mid = a.midpoint(b);
            let inward = (centre - mid).normalize();
            text(&mut d, "FOLD", mid + inward * (3.0 * TEXT_MM) + off, "FOLD");
        }
        let at = centre + off;
        text(&mut d, "TEXT", at, &piece.label);
        if !piece.cut.is_empty() {
            text(
                &mut d,
                "TEXT",
                at - Vec2::new(0.0, 1.6 * TEXT_MM),
                &format!("Cut {}", piece.cut),
            );
        }
    }

    let square = kurbo::Rect::new(
        GAP_MM,
        height - GAP_MM - TEST_SQUARE_MM,
        GAP_MM + TEST_SQUARE_MM,
        height - GAP_MM,
    );
    polyline(&mut d, "TEST", &square.to_path(FLATTEN_MM), Vec2::ZERO);
    let at = Point::new(square.x0 + TEXT_MM, square.y0 + TEXT_MM);
    text(&mut d, "TEST", at, &format!("{TEST_SQUARE_MM} mm"));

    let mut out = vec![];
    d.save(&mut out)
        .map_err(|e| Error::new("dxf", e.to_string()))?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_back_at_true_scale() {
        let mut pieces = fixture();
        pieces[0].label = "Front\nbodice".into();
        let bytes = write(&pieces).unwrap();
        let d = Drawing::load(&mut &bytes[..]).unwrap();
        assert_eq!(d.header.default_drawing_units, DxfUnits::Millimeters);
        for l in [
            "CUT", "STITCH", "FOLD", "GRAIN", "NOTCH", "DART", "TEXT", "TEST",
        ] {
            assert!(d.entities().any(|e| e.common.layer == l), "nothing on {l}");
        }
        let size = |layer: &str| {
            let v = d
                .entities()
                .filter(|e| e.common.layer == layer)
                .find_map(|e| match &e.specific {
                    EntityType::LwPolyline(p) => {
                        assert!(p.is_closed());
                        Some(p.vertices.clone())
                    }
                    _ => None,
                })
                .unwrap();
            let span = |f: fn(&LwPolylineVertex) -> f64| {
                let lo = v.iter().map(f).fold(f64::MAX, f64::min);
                (lo, v.iter().map(f).fold(f64::MIN, f64::max))
            };
            (v.len(), span(|p| p.x), span(|p| p.y))
        };
        // fixture cut line is (0,-10)..(210,310), placed at the 20 mm gap
        assert_eq!(size("CUT"), (4, (20.0, 230.0), (20.0, 340.0)));
        let (_, x, y) = size("TEST");
        assert_eq!((x.1 - x.0, y.1 - y.0), (50.0, 50.0));
        // a newline in a label must not break the group-code structure
        assert!(
            d.entities()
                .any(|e| matches!(&e.specific, EntityType::Text(t) if t.value == "Front\nbodice"))
        );
    }
}
