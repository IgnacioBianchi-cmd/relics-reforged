//! Todo texto que el mod le muestra al jugador tiene que estar en la tabla de traducciones, con los
//! mismos datos (`{nombre}`) en todos los idiomas.

use std::collections::BTreeSet;
use std::path::Path;

use relic_rules::lang::translations::TABLE;

/// Lee un literal de Rust que empieza en `s` (después de espacios). Devuelve el texto y el resto.
fn literal(s: &str) -> Option<(String, &str)> {
    let s = s.trim_start().strip_prefix('"')?;
    let mut out = String::new();
    let mut chars = s.char_indices();
    while let Some((i, c)) = chars.next() {
        match c {
            '"' => return Some((out, &s[i + 1..])),
            '\\' => match chars.next()?.1 {
                'n' => out.push('\n'),
                '\n' | '\r' => {
                    // Continuación de línea: se saltea la sangría.
                    while chars.clone().next().is_some_and(|(_, c)| c.is_whitespace()) {
                        chars.next();
                    }
                }
                c => out.push(c),
            },
            c => out.push(c),
        }
    }
    None
}

/// Los pares (español, inglés) de cada `tr(...)` y `trf(...)` del código.
fn used(dir: &Path, out: &mut Vec<(String, String)>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            used(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            let code = std::fs::read_to_string(&path).unwrap();
            for call in ["tr(", "trf("] {
                for (i, _) in code.match_indices(call) {
                    if code[..i].ends_with(|c: char| c.is_alphanumeric() || c == '_') {
                        continue;
                    }
                    if let Some((es, rest)) = literal(&code[i + call.len()..]) {
                        if let Some((en, _)) = rest.trim_start().strip_prefix(',').and_then(literal) {
                            out.push((es, en));
                        }
                    }
                }
            }
        }
    }
}

fn placeholders(s: &str) -> BTreeSet<&str> {
    s.split('{').skip(1).filter_map(|p| p.split('}').next()).collect()
}

#[test]
fn todos_los_textos_estan_traducidos() {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let mut pairs = Vec::new();
    used(&crates.join("relic-rules/src"), &mut pairs);
    used(&crates.join("relics-reforged/src"), &mut pairs);
    pairs.retain(|(es, _)| !es.is_empty()); // el test de `trf`
    assert!(pairs.len() > 150, "solo encontré {} textos", pairs.len());

    let keys: BTreeSet<&str> = TABLE.iter().map(|(k, _)| *k).collect();
    assert_eq!(keys.len(), TABLE.len(), "hay claves repetidas");
    let english: BTreeSet<&str> = pairs.iter().map(|(_, en)| en.as_str()).collect();
    let missing: Vec<_> = english.difference(&keys).collect();
    assert!(missing.is_empty(), "sin traducir: {missing:#?}");
    let unused: Vec<_> = keys.difference(&english).collect();
    assert!(unused.is_empty(), "traducciones que nadie usa: {unused:#?}");

    for (es, en) in &pairs {
        assert_eq!(placeholders(es), placeholders(en), "{en}");
    }
    for (en, row) in TABLE {
        for text in row {
            assert!(!text.trim().is_empty(), "traducción vacía de {en}");
            assert_eq!(placeholders(en), placeholders(text), "{text}");
        }
    }
}
