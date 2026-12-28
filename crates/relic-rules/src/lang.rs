//! Idioma de los textos que ve el jugador, según el idioma del juego. El mod lo fija al arrancar
//! ([`set`]); por defecto, inglés.
//!
//! El español y el inglés están en el código, en cada [`tr`]; los demás, en [`translations`].

use std::collections::HashMap;
use std::fmt::Display;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::LazyLock;

pub mod translations;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum Lang {
    Es,
    En,
    /// Chino simplificado.
    Zh,
    Ja,
    Ko,
    Ru,
    /// Portugués de Brasil.
    Pt,
}

impl Lang {
    pub const ALL: [Lang; 7] = [
        Lang::Es,
        Lang::En,
        Lang::Zh,
        Lang::Ja,
        Lang::Ko,
        Lang::Ru,
        Lang::Pt,
    ];

    /// Su columna en [`translations::TABLE`].
    fn column(self) -> Option<usize> {
        match self {
            Lang::Es | Lang::En => None,
            Lang::Zh => Some(0),
            Lang::Ja => Some(1),
            Lang::Ko => Some(2),
            Lang::Ru => Some(3),
            Lang::Pt => Some(4),
        }
    }
}

static LANG: AtomicU8 = AtomicU8::new(Lang::En as u8);

pub fn set(lang: Lang) {
    LANG.store(lang as u8, Ordering::Relaxed);
}

pub fn get() -> Lang {
    let current = LANG.load(Ordering::Relaxed);
    Lang::ALL
        .into_iter()
        .find(|l| *l as u8 == current)
        .unwrap_or(Lang::En)
}

/// El idioma del juego, por cómo se llama el efecto "Strength +3" en sus textos. Los idiomas sin
/// traducción (francés, polaco, chino tradicional...) usan inglés.
pub fn from_strength(name: &str) -> Lang {
    [
        ("Fuerza", Lang::Es),
        ("力气", Lang::Zh),
        ("筋力", Lang::Ja),
        ("근력", Lang::Ko),
        ("Сила", Lang::Ru),
        ("Força", Lang::Pt),
    ]
    .into_iter()
    .find(|(prefix, _)| name.starts_with(prefix))
    .map_or(Lang::En, |(_, lang)| lang)
}

/// Un número con separador de miles: `152.440` en español y portugués, `152 440` en ruso,
/// `152,440` en los demás.
pub fn number(n: u32) -> String {
    let sep = match get() {
        Lang::Es | Lang::Pt => '.',
        Lang::Ru => '\u{A0}',
        Lang::En | Lang::Zh | Lang::Ja | Lang::Ko => ',',
    };
    let digits = n.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(sep);
        }
        out.push(c);
    }
    out
}

/// La traducción de un texto en inglés. `None` en español e inglés, o si falta.
pub fn translation(lang: Lang, en: &str) -> Option<&'static str> {
    static INDEX: LazyLock<HashMap<&'static str, &'static [&'static str; 5]>> =
        LazyLock::new(|| translations::TABLE.iter().map(|(k, v)| (*k, v)).collect());
    INDEX.get(en).map(|row| row[lang.column().unwrap_or(0)]).filter(|_| lang.column().is_some())
}

/// El texto en el idioma actual.
pub fn tr<'a>(es: &'a str, en: &'a str) -> &'a str {
    match get() {
        Lang::Es => es,
        Lang::En => en,
        lang => translation(lang, en).unwrap_or(en),
    }
}

/// Como [`tr`], con datos: cada `{nombre}` del texto se reemplaza por su valor.
pub fn trf(es: &str, en: &str, args: &[(&str, &dyn Display)]) -> String {
    let mut rest = tr(es, en);
    let mut out = String::new();
    while let Some(start) = rest.find('{') {
        let Some(len) = rest[start..].find('}') else {
            break;
        };
        out.push_str(&rest[..start]);
        let name = &rest[start + 1..start + len];
        match args.iter().find(|(k, _)| *k == name) {
            Some((_, value)) => out.push_str(&value.to_string()),
            None => out.push_str(&rest[start..=start + len]),
        }
        rest = &rest[start + len + 1..];
    }
    out + rest
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn separador_de_miles() {
        // Ningún test cambia el idioma: queda el de por defecto (inglés).
        assert_eq!(number(0), "0");
        assert_eq!(number(999), "999");
        assert_eq!(number(2_500), "2,500");
        assert_eq!(number(152_440), "152,440");
        assert_eq!(number(1_000_000), "1,000,000");
    }

    #[test]
    fn reemplaza_los_datos() {
        let args: &[(&str, &dyn Display)] = &[("a", &"{b}"), ("b", &2)];
        // Un valor con llaves (el nombre de un preset, por ejemplo) no se vuelve a reemplazar.
        assert_eq!(trf("", "x {a} y {b} z {c}", args), "x {b} y 2 z {c}");
    }

    #[test]
    fn idioma_del_juego() {
        for (name, lang) in [
            ("Strength +3", Lang::En),
            ("Fuerza +3", Lang::Es),
            ("力气＋３", Lang::Zh),
            ("力氣＋３", Lang::En), // chino tradicional: sin traducción
            ("筋力＋３", Lang::Ja),
            ("근력+3", Lang::Ko),
            ("Сила +3", Lang::Ru),
            ("Força +3", Lang::Pt),
        ] {
            assert_eq!(from_strength(name), lang, "{name}");
        }
    }
}
