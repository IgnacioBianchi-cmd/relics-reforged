//! Fuentes del menú, con las letras que hacen falta para el idioma del juego.
//!
//! ImGui solo dibuja las letras que se cargaron en su atlas y por defecto son las de Europa
//! occidental: lo demás sale como "?". Los nombres de reliquias y efectos vienen del juego, en
//! cualquiera de sus idiomas, así que se cargan justo las letras que aparecen en ellos y en los
//! textos del mod.
//!
//! La base es Palatino (parecida a la de los menús del juego), que trae latín, griego y cirílico.
//! Lo que le falta se completa con la fuente de Windows de esa escritura. El árabe se ve, pero sin
//! unir las letras ni de derecha a izquierda, y el tailandés sin acomodar los signos: ImGui no
//! sabe hacerlo.

use std::collections::BTreeSet;
use std::path::PathBuf;

use hudhook::imgui::{FontAtlas, FontConfig, FontGlyphRanges, FontId, FontSource};
use relic_rules::lang::{self, translations::TABLE};
use relic_rules::GameData;

/// Archivos de fuente alternativos: se usa el primero que exista.
type Candidates = &'static [&'static str];

const BASE: (Candidates, Candidates) = (
    &["pala.ttf", "georgia.ttf"],
    &["palab.ttf", "georgiab.ttf"],
);

/// Bloques que se cargan enteros si aparece alguna de sus letras (son chicos, y así también se ve
/// lo que se escriba en la búsqueda).
const BLOCKS: [(u32, u32); 6] = [
    (0x0100, 0x024F), // latín extendido
    (0x0400, 0x045F), // cirílico
    (0x0600, 0x06FF), // árabe
    (0x0E00, 0x0E7F), // tailandés
    (0x3000, 0x30FF), // puntuación, hiragana y katakana
    (0xFF01, 0xFF60), // formas de ancho completo
];
/// Siempre: ASCII y latín 1, y la puntuación general (comillas, rayas, puntos suspensivos).
const ALWAYS: [(u32, u32); 2] = [(0x20, 0xFF), (0x2010, 0x2027)];

/// Las fuentes de Windows (normal y negrita) para las letras que Palatino no tiene.
fn script_fonts(chars: &BTreeSet<char>) -> Vec<(Candidates, Candidates)> {
    let any = |a: char, b: char| chars.range(a..=b).next().is_some();
    let mut out: Vec<(Candidates, Candidates)> = Vec::new();
    let kana = any('ぁ', 'ヺ');
    // Un mismo ideograma se dibuja distinto en cada idioma: primero la fuente del que se usa.
    if kana {
        out.push((
            &["YuGothM.ttc", "meiryo.ttc", "msgothic.ttc"],
            &["YuGothB.ttc", "meiryob.ttc", "msgothic.ttc"],
        ));
    }
    if any('가', '힣') {
        out.push((&["malgun.ttf"], &["malgunbd.ttf"]));
    }
    if any('一', '鿿') && !kana {
        // 遗 (simplificado) contra 遺 (tradicional), de "reliquia".
        if chars.contains(&'遺') && !chars.contains(&'遗') {
            out.push((&["msjh.ttc"], &["msjhbd.ttc"]));
        }
        out.push((&["msyh.ttc", "simsun.ttc"], &["msyhbd.ttc", "simsun.ttc"]));
    }
    if any('\u{0E00}', '\u{0E7F}') {
        out.push((&["LeelawUI.ttf", "tahoma.ttf"], &["LeelaUIb.ttf", "tahomabd.ttf"]));
    }
    if any('\u{0600}', '\u{06FF}') {
        out.push((&["segoeui.ttf"], &["segoeuib.ttf"]));
    }
    out
}

/// Los rangos (inicio, fin) que cubren esas letras, terminados en 0, como los pide ImGui.
fn glyph_ranges(chars: &BTreeSet<char>) -> Vec<u32> {
    let mut codes: BTreeSet<u32> = chars
        .iter()
        .map(|&c| c as u32)
        .filter(|&c| c >= 0x20)
        .collect();
    for (a, b) in BLOCKS {
        if codes.range(a..=b).next().is_some() {
            codes.extend(a..=b);
        }
    }
    for (a, b) in ALWAYS {
        codes.extend(a..=b);
    }
    let mut out: Vec<u32> = Vec::new();
    for c in codes {
        match out.last_mut() {
            Some(end) if *end + 1 == c => *end = c,
            _ => out.extend([c, c]),
        }
    }
    out.push(0);
    out
}

/// Fuentes elegidas y leídas. ImGui las necesita mientras existan, y la DLL no se descarga: se
/// dejan en memoria para siempre.
#[derive(Default)]
pub struct Fonts {
    regular: Vec<&'static [u8]>,
    bold: Vec<&'static [u8]>,
    ranges: &'static [u32],
}

impl Fonts {
    /// Las que hacen falta para estos textos.
    pub fn load(chars: &BTreeSet<char>) -> Fonts {
        let dir = std::env::var("WINDIR")
            .map_or(PathBuf::from(r"C:\Windows"), PathBuf::from)
            .join("Fonts");
        let read = |names: Candidates| -> Option<&'static [u8]> {
            let bytes = names.iter().find_map(|n| std::fs::read(dir.join(n)).ok());
            if bytes.is_none() {
                crate::log_event(&format!("Menú: no encontré ninguna de estas fuentes: {names:?}"));
            }
            Some(Box::leak(bytes?.into_boxed_slice()))
        };
        let (mut regular, mut bold) = (Vec::new(), Vec::new());
        for (r, b) in std::iter::once(BASE).chain(script_fonts(chars)) {
            regular.extend(read(r));
            bold.extend(read(b));
        }
        Fonts {
            regular,
            bold,
            ranges: Box::leak(glyph_ranges(chars).into_boxed_slice()),
        }
    }

    /// Agrega la fuente al atlas en ese tamaño. `None` si no hay ninguna (ImGui usa la suya).
    pub fn add(&self, atlas: &mut FontAtlas, bold: bool, size_pixels: f32) -> Option<FontId> {
        let files = if bold { &self.bold } else { &self.regular };
        // La primera fuente que tiene una letra gana; las demás completan.
        let sources: Vec<FontSource> = files
            .iter()
            .enumerate()
            .map(|(i, data)| FontSource::TtfData {
                data,
                size_pixels,
                config: Some(FontConfig {
                    // Más nitidez para el latín; con miles de ideogramas, el atlas sería enorme.
                    oversample_h: if i == 0 { 2 } else { 1 },
                    glyph_ranges: FontGlyphRanges::from_slice(self.ranges),
                    ..Default::default()
                }),
            })
            .collect();
        (!sources.is_empty()).then(|| atlas.add_font(&sources))
    }
}

/// Las letras de los textos del mod en el idioma actual.
pub fn mod_chars() -> BTreeSet<char> {
    let lang = lang::get();
    TABLE
        .iter()
        .filter_map(|(en, _)| lang::translation(lang, en))
        .flat_map(str::chars)
        .collect()
}

/// Las letras de todo lo que muestra el menú: los textos del mod y los nombres del juego.
pub fn menu_chars(data: &GameData) -> BTreeSet<char> {
    let filters = &data.effect_filters;
    let mut chars = mod_chars();
    chars.extend(
        data.effects
            .values()
            .map(|e| &e.name)
            .chain(data.relic_types.values().map(|r| &r.name))
            .chain(filters.categories.iter().map(|c| &c.name))
            .chain(filters.groups.iter().map(|g| &g.name))
            .chain(filters.families.iter().map(|f| &f.name))
            .flat_map(|name| name.chars()),
    );
    chars
}

#[cfg(test)]
mod tests {
    use super::*;
    use hudhook::imgui::{sys, Context};
    use relic_rules::lang::Lang;

    #[test]
    fn rangos_juntos_y_terminados_en_cero() {
        let r = glyph_ranges(&"aЖ\n遗".chars().collect());
        assert_eq!(r.last(), Some(&0));
        assert!(r.len() % 2 == 1);
        assert!(r.starts_with(&[0x20, 0xFF, 0x0400, 0x045F]));
        assert!(!r.contains(&0x0A));
        assert!(r.windows(2).all(|w| w[1] == 0 || w[0] <= w[1]));
    }

    /// Con las fuentes de Windows de esta PC, ninguna letra de las traducciones queda como "?".
    #[test]
    fn se_ven_todas_las_letras() {
        // Un solo test usa ImGui: solo puede haber un contexto activo.
        let mut ctx = Context::create();
        for lang in Lang::ALL {
            let chars: BTreeSet<char> = TABLE
                .iter()
                .filter_map(|(en, _)| lang::translation(lang, en))
                .flat_map(str::chars)
                .filter(|c| !c.is_control())
                .collect();
            let fonts = Fonts::load(&chars);
            if fonts.regular.len() != 1 + script_fonts(&chars).len() {
                eprintln!("{lang:?}: faltan fuentes en esta PC, no se prueba");
                continue;
            }
            for bold in [false, true] {
                ctx.fonts().clear();
                fonts.add(ctx.fonts(), bold, 24.0).unwrap();
                let t = ctx.fonts().build_rgba32_texture();
                assert!(t.height <= 8192, "{lang:?}: atlas de {}x{}", t.width, t.height);
                let missing: String = chars
                    .iter()
                    .filter(|&&c| unsafe {
                        let atlas = (*sys::igGetIO()).Fonts;
                        let font = *(*atlas).Fonts.Data;
                        sys::ImFont_FindGlyphNoFallback(font, c as _).is_null()
                    })
                    .collect();
                assert!(missing.is_empty(), "{lang:?} (negrita: {bold}): faltan {missing}");
            }
        }
    }
}
