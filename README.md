# quikpattern
Ultra Light-Weight patterning software designed to be used by AI agents for fast efficient clothing pattern designing and revisions

The command is `seam`. Parametric sewing patterns from a text file, for AI agents. Write a TOML pattern, run it, read the JSON, look at the picture.
Format reference: [SPEC.md](SPEC.md). Worked examples: [skirt](examples/skirt.toml), [bodice](examples/bodice.toml).

```bash
cargo install --path .
```

```
seam check  FILE                    # {"ok":bool,"errors":[{"id","message"}]}
seam query  FILE                    # coordinates and lengths as JSON
seam render FILE -o out.png|out.svg
seam export FILE -o out.pdf|out.dxf [--page a4|letter|full]   # writes nothing if check fails
```

Every command takes `--set name=value` (repeatable) to override a measurement. Failures exit non-zero and print the same `errors` JSON.

## Loop

1. Edit the pattern file.
2. `seam check` until `ok` is true. Each error `id` names the object to fix.
3. `seam query` to verify lengths and positions.
4. `seam render FILE -o out.png` and look at it.
5. `seam export` for the person sewing. Print the PDF at 100% (no "fit to page") and measure the 50 mm test square before cutting.

Declare `[[match]]` for every pair of edges that get sewn together; `check` can only compare what is declared.

## Limits

- The cut line runs straight across a dart mouth (no dart cap).
- DXF is plain DXF in millimetres, not AAMA/ASTM.
- No layout/nesting, grading or `.sm2d` import.

`render` draws even when `check` fails; its JSON then has `"ok": false` and the errors.

## License

[MIT](LICENSE)
