use seam::{check, draft, dxf_out, model::*, offset, pdf, svg};
use std::process::ExitCode;

const USAGE: &str = "usage:
  seam check  FILE [--set name=value]...
  seam query  FILE [--set name=value]...
  seam render FILE -o OUT.svg|OUT.png [--set name=value]...
  seam export FILE -o OUT.pdf|OUT.dxf [--page a4|letter|full] [--set name=value]...";

/// println! panics when the reader closes the pipe early.
macro_rules! say {
    ($($t:tt)*) => {{
        use std::io::Write;
        let _ = writeln!(std::io::stdout(), $($t)*);
    }};
}

fn run(args: &[String]) -> Result<bool> {
    let bad = |m: String| Error::new("cli", format!("{m}\n{USAGE}"));
    let (mut pos, mut sets, mut out, mut page) = (vec![], vec![], None, pdf::Page::A4);
    let mut it = args.iter();
    while let Some(a) = it.next() {
        let mut val = || it.next().ok_or_else(|| bad(format!("{a} needs a value")));
        match a.as_str() {
            "--set" => {
                let v = val()?;
                let parsed = v
                    .split_once('=')
                    .and_then(|(k, n)| Some((k.to_string(), n.parse::<f64>().ok()?)));
                sets.push(parsed.ok_or_else(|| bad(format!("bad --set {v}")))?);
            }
            "-o" => out = Some(val()?.clone()),
            "--page" => {
                page = match val()?.as_str() {
                    "a4" => pdf::Page::A4,
                    "letter" => pdf::Page::Letter,
                    "full" => pdf::Page::Full,
                    p => return Err(bad(format!("unknown page {p}"))),
                }
            }
            _ if a.starts_with('-') => return Err(bad(format!("unknown option {a}"))),
            _ => pos.push(a.as_str()),
        }
    }
    let [cmd, file] = pos[..] else {
        return Err(bad("expected COMMAND FILE".into()));
    };
    if !["check", "query", "render", "export"].contains(&cmd) {
        return Err(bad(format!("unknown command {cmd}")));
    }

    let text = std::fs::read_to_string(file).map_err(|e| Error::new(file, e.to_string()))?;
    let mut pattern: Pattern =
        toml::from_str(&text).map_err(|e| Error::new(file, e.to_string()))?;
    for (k, v) in sets {
        // a typo must not silently draft the default size
        *pattern
            .measurements
            .get_mut(&k)
            .ok_or_else(|| bad(format!("no measurement {k}")))? = v;
    }
    let drafted = draft::draft(&pattern)?;
    let pieces = offset::resolve(&pattern, &drafted)?;

    if cmd == "query" {
        say!("{}", check::query(&pattern, &drafted, &pieces));
        return Ok(true);
    }
    let errors: Vec<_> = check::check(&pattern, &pieces)
        .iter()
        .map(|e| serde_json::json!({"id": e.id, "message": e.message}))
        .collect();
    let ok = errors.is_empty();
    // never write a printable file from a bad pattern; render still draws it for debugging
    if cmd == "check" || (cmd == "export" && !ok) {
        say!("{}", serde_json::json!({"ok": ok, "errors": errors}));
        return Ok(ok);
    }
    let out = out.ok_or_else(|| bad("-o is required".into()))?;
    if pieces.is_empty() {
        return Err(Error::new(file, "no [[piece]] to draw"));
    }
    let bytes = match (cmd, out.rsplit('.').next()) {
        ("render", Some("svg")) => svg::sheet(&pieces).into_bytes(),
        ("render", Some("png")) => svg::png(&svg::sheet(&pieces), 3.0)?,
        ("export", Some("pdf")) => pdf::write(&svg::sheet(&pieces), page)?,
        ("export", Some("dxf")) => dxf_out::write(&pieces)?,
        _ => return Err(bad(format!("{cmd} cannot write {out}"))),
    };
    std::fs::write(&out, bytes).map_err(|e| Error::new(&out, e.to_string()))?;
    say!(
        "{}",
        serde_json::json!({"ok": ok, "wrote": out, "errors": errors})
    );
    Ok(ok)
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "-h" || a == "--help") {
        say!("{USAGE}");
        return ExitCode::SUCCESS;
    }
    match run(&args) {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(e) => {
            say!(
                "{}",
                serde_json::json!({"ok": false, "errors": [{"id": e.id, "message": e.message}]})
            );
            ExitCode::FAILURE
        }
    }
}
