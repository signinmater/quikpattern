use std::process::Command;

fn seam(name: &str, toml: &str, args: &[&str]) -> (bool, String) {
    let file = std::env::temp_dir().join(format!("seam_{name}_{}.toml", std::process::id()));
    std::fs::write(&file, toml).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_seam"))
        .arg(args[0])
        .arg(&file)
        .args(&args[1..])
        .output()
        .unwrap();
    std::fs::remove_file(&file).ok();
    (out.status.success(), String::from_utf8(out.stdout).unwrap())
}

const SQUARE: &str = "units='mm'
draft=[{id='A',at=[0,0]},{id='B',at=[100,0]},{id='C',at=[100,100]},{id='D',at=[0,100]},
{id='T',at=[50,-50]},{id='E',at=[40,100]},{id='F',at=[60,100]}]
[[piece]]
name='p'
path=['A','B','C','F','E','D']
darts=[{legs=['F','E'],apex='T'}]";

#[test]
fn export_refuses_a_bad_pattern() {
    let out = std::env::temp_dir().join(format!("seam_bad_{}.dxf", std::process::id()));
    let (ok, json) = seam("dart", SQUARE, &["export", "-o", out.to_str().unwrap()]);
    assert!(!ok && json.contains("dart apex is not inside"), "{json}");
    assert!(!out.exists());
}

#[test]
fn oversized_curve_is_rejected() {
    let toml =
        "draft=[{id='A',at=[0,0]},{id='B',at=[1e12,0]},{id='c',curve=['A','B'],angles=[90,90]}]
[[piece]]
name='p'
path=['A','B','c']";
    let (ok, json) = seam("huge", toml, &["check"]);
    assert!(!ok && json.contains("limit"), "{json}");
}

#[test]
fn shallow_bend_with_unequal_seams() {
    let toml = "units='mm'
draft=[{id='A',at=[0,0]},{id='B',at=[100,0]},{id='C',at=[200,20]},{id='D',at=[200,100]},{id='E',at=[0,100]}]
[[piece]]
name='p'
path=['A','B','C','D','E']
seam=10
edges=[{from='B',to='C',seam=30}]";
    let (ok, json) = seam("bend", toml, &["check"]);
    assert!(ok, "{json}");
}

#[test]
fn match_uses_the_written_direction() {
    let toml = "units='mm'
draft=[{id='A',at=[0,0]},{id='B',at=[100,0]},
{id='top',curve=['A','B'],angles=[90,90],handles=[80,80]},
{id='low',curve=['B','A'],angles=[270,270],handles=[20,20]}]
[[piece]]
name='p'
path=['A','top','B','low']
[[match]]
a=['p/A-B']
b=['p/B-A']";
    let (ok, json) = seam("lens", toml, &["check"]);
    assert!(!ok && json.contains("length mismatch"), "{json}");
}
