//! The 3D view's shaders, taken from the web client's TypeScript sources
//! (`ui/src/shared/map3d/shaders`), so both clients draw a map with the same
//! ones. Every template marked `/* glsl */` becomes a string constant.
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::PathBuf;

const SOURCES: &str = "../ui/src/shared/map3d/shaders";
const MARK: &str = "/* glsl */ `";

pub fn generate() {
    println!("cargo:rerun-if-changed=build/shaders.rs");
    println!("cargo:rerun-if-changed={SOURCES}");
    let mut raw = BTreeMap::new();
    let mut files: Vec<PathBuf> = std::fs::read_dir(SOURCES)
        .unwrap_or_else(|e| panic!("{SOURCES}: {e}"))
        .map(|entry| entry.expect("a shader file").path())
        .filter(|path| {
            path.extension().is_some_and(|end| end == "ts")
                && !path.to_string_lossy().contains(".test.")
        })
        .collect();
    files.sort();
    for path in files {
        println!("cargo:rerun-if-changed={}", path.display());
        let source = std::fs::read_to_string(&path)
            .unwrap_or_else(|e| panic!("{}: {e}", path.display()))
            .replace("\r\n", "\n");
        templates(&source, &mut raw);
    }
    let mut output = String::new();
    for name in raw.keys() {
        let text = resolve(name, &raw, 0);
        let name = constant(name);
        // Some are only there for others to include.
        writeln!(
            output,
            "#[allow(dead_code)]\npub const {name}: &str = {text:?};"
        )
        .unwrap();
    }
    let out = PathBuf::from(std::env::var_os("OUT_DIR").expect("set by Cargo"));
    std::fs::write(out.join("map3d_shaders.rs"), output).expect("write the shaders");
}

fn templates(source: &str, raw: &mut BTreeMap<String, String>) {
    let mut at = 0;
    while let Some(found) = source[at..].find(MARK) {
        let start = at + found;
        let line = source[..start].rfind('\n').map_or(0, |end| end + 1);
        let name: String = source[line..start]
            .split_once("const ")
            .unwrap_or_else(|| panic!("a shader without a name: {}", &source[line..start]))
            .1
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
            .collect();
        let body = start + MARK.len();
        let end = body + source[body..].find('`').expect("an open shader template");
        let text = source[body..end].to_owned();
        assert!(!text.contains('\\'), "{name}: escapes are not understood");
        assert!(
            raw.insert(name.clone(), text).is_none(),
            "two shaders are called {name}"
        );
        at = end + 1;
    }
}

/// The text of `name` with the templates it includes. What a function of the
/// page fills in is left as `@PASS@` and `@FAMILY@`.
fn resolve(name: &str, raw: &BTreeMap<String, String>, depth: usize) -> String {
    assert!(depth < 8, "{name} includes itself");
    let mut rest = raw[name].as_str();
    let mut out = String::new();
    while let Some(open) = rest.find("${") {
        out.push_str(&rest[..open]);
        let close = open + rest[open..].find('}').expect("an open placeholder");
        match &rest[open + 2..close] {
            "DECAL_PASSES[pass].trim()" => out.push_str("@PASS@"),
            "FAMILIES[family]" => out.push_str("@FAMILY@"),
            other if raw.contains_key(other) => out.push_str(&resolve(other, raw, depth + 1)),
            other => panic!("{name} includes {other}, which is not a shader"),
        }
        rest = &rest[close + 1..];
    }
    out.push_str(rest);
    out
}

/// `decalColour` as `DECAL_COLOUR`.
fn constant(name: &str) -> String {
    if name.chars().all(|c| !c.is_ascii_lowercase()) {
        return name.to_owned();
    }
    name.chars().fold(String::new(), |mut out, c| {
        if c.is_ascii_uppercase() {
            out.push('_');
        }
        out.push(c.to_ascii_uppercase());
        out
    })
}
