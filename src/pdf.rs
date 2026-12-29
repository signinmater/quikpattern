use crate::model::*;
use pdf_writer::{Content, Finish, Name, Pdf, Rect, Ref, Str};
use std::collections::HashMap;
use svg2pdf::usvg;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Page {
    A4,
    Letter,
    Full,
}

const PT_PER_MM: f32 = 72.0 / 25.4;
/// Unprintable border of the paper.
const MARGIN_MM: f32 = 10.0;
/// Strip repeated on neighbouring tiles.
const OVERLAP_MM: f32 = 10.0;

fn err(m: impl std::fmt::Display) -> Error {
    Error::new("pdf", m.to_string())
}

/// Convert a sheet from `svg::sheet` to PDF at true scale; A4/Letter are tiled.
pub fn write(svg: &str, page: Page) -> Result<Vec<u8>> {
    let mut options = usvg::Options::default();
    options.fontdb_mut().load_system_fonts();
    // usvg silently drops text when its generic families (Arial, Times) are not installed
    let db = options.fontdb_mut();
    let names: Vec<&str> = db
        .faces()
        .flat_map(|f| &f.families)
        .map(|f| f.0.as_str())
        .collect();
    let preferred = ["Arial", "Liberation Sans", "DejaVu Sans", "Noto Sans"];
    let fallback = preferred.into_iter().find(|p| names.contains(p));
    match fallback.or(names.first().copied()).map(str::to_owned) {
        Some(f) => {
            db.set_serif_family(f.as_str());
            db.set_sans_serif_family(f.as_str());
            db.set_monospace_family(f.as_str());
        }
        None if svg.contains("<text") => return Err(err("no system fonts found for the labels")),
        None => {}
    }
    let tree = usvg::Tree::from_str(svg, &options).map_err(err)?;
    // usvg sizes are CSS pixels
    let sheet_w = tree.size().width() * 25.4 / options.dpi;
    let sheet_h = tree.size().height() * 25.4 / options.dpi;

    let (paper_w, paper_h) = match page {
        Page::A4 => (210.0, 297.0),
        Page::Letter => (215.9, 279.4),
        Page::Full => (sheet_w, sheet_h),
    };
    let margin = if page == Page::Full { 0.0 } else { MARGIN_MM };
    let (w, h) = (paper_w - 2.0 * margin, paper_h - 2.0 * margin);
    let (step_x, step_y) = (w - OVERLAP_MM, h - OVERLAP_MM);
    let count = |sheet: f32, step: f32| match page {
        Page::Full => 1,
        // the 0.01 mm slack stops rounding noise from adding a blank page
        _ => ((sheet - OVERLAP_MM - 0.01) / step).ceil().max(1.0) as usize,
    };
    let (cols, rows) = (count(sheet_w, step_x), count(sheet_h, step_y));
    // PDF's page size limit; larger needs UserUnit, which many viewers ignore
    if paper_w.max(paper_h) * PT_PER_MM > 14400.0 {
        return Err(err("sheet is over 5080 mm, use --page a4 or letter"));
    }

    let (chunk, svg_ref) =
        svg2pdf::to_chunk(&tree, svg2pdf::ConversionOptions::default()).map_err(err)?;
    let mut alloc = Ref::new(1);
    let (catalog, pages, font) = (alloc.bump(), alloc.bump(), alloc.bump());
    let mut map = HashMap::new();
    let chunk = chunk.renumber(|old| *map.entry(old).or_insert_with(|| alloc.bump()));
    let svg_ref = map[&svg_ref];

    let mut pdf = Pdf::new();
    pdf.catalog(catalog).pages(pages);
    pdf.type1_font(font).base_font(Name(b"Helvetica"));
    let mut kids = Vec::new();
    for row in 0..rows {
        for col in 0..cols {
            let (id, content_id) = (alloc.bump(), alloc.bump());
            kids.push(id);
            let pt = |mm: f32| mm * PT_PER_MM;
            let mut c = Content::new();
            // sheet top-left sits at the printable top-left of the first tile
            let x = margin - col as f32 * step_x;
            let y = margin + h + row as f32 * step_y - sheet_h;
            c.save_state();
            c.rect(pt(margin), pt(margin), pt(w), pt(h))
                .clip_nonzero()
                .end_path();
            c.transform([pt(sheet_w), 0.0, 0.0, pt(sheet_h), pt(x), pt(y)]);
            c.x_object(Name(b"S"));
            c.restore_state();
            if page != Page::Full {
                c.set_line_width(0.5).set_stroke_gray(0.6);
                c.rect(pt(margin), pt(margin), pt(w), pt(h)).stroke();
                // crosses mid-overlap: each one coincides with a cross on the neighbouring page
                c.set_stroke_gray(0.0);
                let (near, arm) = (margin + OVERLAP_MM / 2.0, 4.0);
                for cx in [near, margin + w - OVERLAP_MM / 2.0] {
                    for cy in [near, margin + h - OVERLAP_MM / 2.0] {
                        c.move_to(pt(cx - arm), pt(cy))
                            .line_to(pt(cx + arm), pt(cy));
                        c.move_to(pt(cx), pt(cy - arm))
                            .line_to(pt(cx), pt(cy + arm));
                    }
                }
                c.stroke();
                let label = format!(
                    "Row {} of {}, column {} of {} - print at 100%",
                    row + 1,
                    rows,
                    col + 1,
                    cols
                );
                c.begin_text().set_font(Name(b"F"), 9.0);
                c.next_line(pt(margin), pt(margin / 2.0))
                    .show(Str(label.as_bytes()));
                c.end_text();
            }
            pdf.stream(content_id, &c.finish());

            let mut p = pdf.page(id);
            p.parent(pages)
                .media_box(Rect::new(0.0, 0.0, pt(paper_w), pt(paper_h)))
                .contents(content_id);
            let mut res = p.resources();
            res.x_objects().pair(Name(b"S"), svg_ref);
            res.fonts().pair(Name(b"F"), font);
            res.finish();
            p.finish();
        }
    }
    let n = kids.len() as i32;
    pdf.pages(pages).kids(kids).count(n);
    pdf.extend(&chunk);
    Ok(pdf.finish())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sheet(w: u32, h: u32) -> String {
        format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="{w}mm" height="{h}mm" viewBox="0 0 {w} {h}"><rect x="20" y="20" width="50" height="50" fill="none" stroke="black"/><text x="20" y="90" font-size="8">Front</text></svg>"#
        )
    }

    /// Numbers preceding each occurrence of `op`.
    fn operands(pdf: &str, op: &str, n: usize) -> Vec<Vec<f32>> {
        pdf.lines()
            .filter_map(|l| l.strip_suffix(op))
            .map(|l| {
                l.split_whitespace()
                    .filter_map(|t| t.parse().ok())
                    .collect::<Vec<f32>>()
            })
            .filter(|v| v.len() == n)
            .collect()
    }

    fn close(a: f32, mm: f32) -> bool {
        (a - mm * 72.0 / 25.4).abs() < 0.05
    }

    fn media(pdf: &str) -> Vec<f32> {
        let s = pdf.split("/MediaBox [").nth(1).unwrap();
        s.split(']')
            .next()
            .unwrap()
            .split_whitespace()
            .map(|t| t.parse().unwrap())
            .collect()
    }

    #[test]
    fn full_page_is_true_size() {
        let out = write(&sheet(400, 300), Page::Full).unwrap();
        let s = String::from_utf8_lossy(&out);
        assert!(s.contains("/Count 1"));
        assert!(s.contains("/Type0"), "label text was dropped");
        let m = media(&s);
        assert!(close(m[2], 400.0) && close(m[3], 300.0), "{m:?}");
        let cm = &operands(&s, " cm", 6)[0];
        assert!(
            close(cm[0], 400.0) && close(cm[3], 300.0) && cm[4] == 0.0 && cm[5].abs() < 0.05,
            "{cm:?}"
        );
    }

    #[test]
    fn a4_tiles_at_true_scale() {
        let out = write(&sheet(400, 300), Page::A4).unwrap();
        let s = String::from_utf8_lossy(&out);
        assert!(s.contains("/Count 6"));
        let m = media(&s);
        assert!(close(m[2], 210.0) && close(m[3], 297.0), "{m:?}");
        let cms = operands(&s, " cm", 6);
        assert_eq!(cms.len(), 6);
        assert!(cms.iter().all(|c| close(c[0], 400.0) && close(c[3], 300.0)));
        // neighbouring columns are one printable width minus overlap apart
        assert!(close(cms[0][4] - cms[1][4], 180.0));
        assert!(close(cms[3][5] - cms[0][5], 267.0));
        assert!(s.contains("Row 2 of 2, column 3 of 3"));
    }

    #[test]
    fn exact_fit_is_one_page_and_oversize_full_fails() {
        let out = write(&sheet(190, 277), Page::A4).unwrap();
        assert!(String::from_utf8_lossy(&out).contains("/Count 1"));
        assert!(write(&sheet(6000, 300), Page::Full).is_err());
    }
}
