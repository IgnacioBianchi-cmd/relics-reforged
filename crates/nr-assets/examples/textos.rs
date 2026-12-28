//! Vuelca los textos del juego en un idioma, para usar sus términos oficiales al traducir el menú.
//! Una línea por texto: archivo FMG, ID y texto (tabuladores entre medio).
//!
//! cargo run -p nr-assets --example textos -- <carpeta Game> <idioma: engus, zhocn...> <salida.tsv>

use std::fmt::Write as _;
use std::path::Path;

fn u32_at(b: &[u8], o: usize) -> usize {
    u32::from_le_bytes(b[o..o + 4].try_into().unwrap()) as usize
}

fn u64_at(b: &[u8], o: usize) -> usize {
    u64::from_le_bytes(b[o..o + 8].try_into().unwrap()) as usize
}

/// FMG versión 2 (el mismo formato que lee `msg.rs` de la memoria).
fn fmg(b: &[u8]) -> Vec<(usize, String)> {
    let (groups, table) = (u32_at(b, 0x0C), u64_at(b, 0x18));
    let mut out = Vec::new();
    for g in 0..groups {
        let gb = 0x28 + g * 16;
        let (index, first, last) = (u32_at(b, gb), u32_at(b, gb + 4), u32_at(b, gb + 8));
        for k in 0..=(last - first) {
            let off = u64_at(b, table + (index + k) * 8);
            if off == 0 {
                continue;
            }
            let units: Vec<u16> = b[off..]
                .chunks_exact(2)
                .map(|c| u16::from_le_bytes([c[0], c[1]]))
                .take_while(|&u| u != 0)
                .collect();
            out.push((first + k, String::from_utf16_lossy(&units)));
        }
    }
    out
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let files = nr_assets::GameFiles::open(Path::new(&args[0])).expect("abrir el juego");
    let mut out = String::new();
    for bnd in ["menu", "item", "menu_dlc01", "item_dlc01"] {
        let path = format!("/msg/{}/{bnd}.msgbnd.dcx", args[1]);
        let data = match files.read_dcx(&path) {
            Ok(d) => d,
            Err(e) => {
                eprintln!("{path}: {e:?}");
                continue;
            }
        };
        for (name, file) in relic_rules::regulation::bnd4_files(&data).expect("BND4") {
            let name = name.rsplit(['\\', '/']).next().unwrap_or(&name);
            for (id, text) in fmg(file) {
                let text = text.replace(['\r', '\t'], "").replace('\n', "\\n");
                let _ = writeln!(out, "{bnd}/{name}\t{id}\t{text}");
            }
        }
    }
    std::fs::write(&args[2], out).expect("escribir la salida");
}
