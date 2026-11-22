//! Lista los sprites del menú del juego (nombre, atlas y tamaño) cuyo nombre contenga un texto.
//!
//! cargo run -p nr-assets --example sprites -- <carpeta Game> [texto]

use std::path::Path;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let filter = args.get(1).map(|s| s.to_lowercase()).unwrap_or_default();
    let files = nr_assets::GameFiles::open(Path::new(&args[0])).expect("abrir el juego");
    let bnd = files
        .read_dcx("/menu/01_common_h.sblytbnd.dcx")
        .expect("leer layouts");
    let mut sprites: Vec<_> = nr_assets::layout_sprites(&bnd)
        .into_iter()
        .filter(|(n, _)| n.to_lowercase().contains(&filter))
        .collect();
    sprites.sort_by(|a, b| a.0.cmp(&b.0));
    for (name, s) in sprites {
        println!("{name}  {} {}x{}", s.atlas, s.w, s.h);
    }
}
