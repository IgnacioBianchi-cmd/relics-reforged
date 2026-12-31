//! Dibuja la forja en una imagen, sin el juego abierto, para revisar la interfaz:
//!
//! ```text
//! cargo test --release -p relics-reforged pantallas -- --ignored
//! ```
//!
//! Deja `target/ui/*.ppm`. Usa las reliquias del save exportado (`data/save`, `data/export`) y los
//! íconos del juego instalado (`NIGHTREIGN_GAME`, o la carpeta de Steam de esta PC).

use std::path::Path;

use hudhook::imgui::{Context, DrawCmd, DrawCmdParams, DrawData};
use relic_rules::lang::{self, Lang};

use relic_rules::{FilterCategory, FilterFamily, FilterGroup};

use super::*;

struct Texture {
    size: [usize; 2],
    rgba: Vec<u8>,
}

impl Texture {
    /// Muestra bilineal, de 0 a 1.
    fn sample(&self, u: f32, v: f32) -> [f32; 4] {
        let [w, h] = self.size;
        let (x, y) = (u * w as f32 - 0.5, v * h as f32 - 0.5);
        let (fx, fy) = (x - x.floor(), y - y.floor());
        let mut out = [0.0; 4];
        for (dx, dy, k) in [
            (0, 0, (1.0 - fx) * (1.0 - fy)),
            (1, 0, fx * (1.0 - fy)),
            (0, 1, (1.0 - fx) * fy),
            (1, 1, fx * fy),
        ] {
            let px = (x.floor() as i64 + dx).clamp(0, w as i64 - 1) as usize;
            let py = (y.floor() as i64 + dy).clamp(0, h as i64 - 1) as usize;
            for (c, o) in out.iter_mut().enumerate() {
                *o += self.rgba[(py * w + px) * 4 + c] as f32 / 255.0 * k;
            }
        }
        out
    }
}

/// Triángulos de ImGui sobre una imagen RGB.
fn rasterize(data: &DrawData, textures: &[Texture], w: usize, h: usize) -> Vec<f32> {
    let mut img = [0.03, 0.04, 0.08].repeat(w * h);
    for list in data.draw_lists() {
        let (vtx, idx) = (list.vtx_buffer(), list.idx_buffer());
        for cmd in list.commands() {
            let DrawCmd::Elements { count, cmd_params } = cmd else {
                continue;
            };
            let DrawCmdParams {
                clip_rect: clip,
                texture_id,
                vtx_offset,
                idx_offset,
                ..
            } = cmd_params;
            let tex = &textures[texture_id.id()];
            for tri in idx[idx_offset..idx_offset + count].chunks(3) {
                let v = [0, 1, 2].map(|k| &vtx[vtx_offset + tri[k] as usize]);
                let p = v.map(|v| v.pos);
                let area = (p[1][0] - p[0][0]) * (p[2][1] - p[0][1])
                    - (p[1][1] - p[0][1]) * (p[2][0] - p[0][0]);
                if area == 0.0 {
                    continue;
                }
                let lo = |c: usize| p.iter().map(|p| p[c]).fold(f32::MAX, f32::min);
                let hi = |c: usize| p.iter().map(|p| p[c]).fold(f32::MIN, f32::max);
                let x0 = lo(0).max(clip[0]).max(0.0) as usize;
                let y0 = lo(1).max(clip[1]).max(0.0) as usize;
                let x1 = hi(0).min(clip[2]).min(w as f32).ceil().max(0.0) as usize;
                let y1 = hi(1).min(clip[3]).min(h as f32).ceil().max(0.0) as usize;
                for y in y0..y1 {
                    for x in x0..x1 {
                        let (cx, cy) = (x as f32 + 0.5, y as f32 + 0.5);
                        let edge = |a: [f32; 2], b: [f32; 2]| {
                            ((b[0] - a[0]) * (cy - a[1]) - (b[1] - a[1]) * (cx - a[0])) / area
                        };
                        let k = [edge(p[1], p[2]), edge(p[2], p[0]), edge(p[0], p[1])];
                        // El borde compartido por dos triángulos se pinta una sola vez.
                        if k[0] < 0.0 || k[1] < 0.0 || k[2] <= 0.0 {
                            continue;
                        }
                        let mix =
                            |f: &dyn Fn(usize) -> f32| k[0] * f(0) + k[1] * f(1) + k[2] * f(2);
                        let t = tex.sample(mix(&|i| v[i].uv[0]), mix(&|i| v[i].uv[1]));
                        let c: [f32; 4] =
                            std::array::from_fn(|c| mix(&|i| v[i].col[c] as f32 / 255.0) * t[c]);
                        for ch in 0..3 {
                            let o = &mut img[(y * w + x) * 3 + ch];
                            *o += (c[ch] - *o) * c[3];
                        }
                    }
                }
            }
        }
    }
    img
}

/// Las reliquias del save, con forjas, favoritas y usos inventados para ver todas las marcas.
fn sample_relics(data: &GameData, raw: &str) -> Vec<RelicView> {
    // {"item": 1, "effects": [..], "curses": [..], ...}: solo hacen falta esos números.
    let numbers = |obj: &str, key: &str| -> Vec<u32> {
        let rest = &obj[obj.find(&format!("\"{key}\"")).unwrap() + key.len() + 3..];
        let end = if rest.trim_start().starts_with('[') {
            rest.find(']').unwrap()
        } else {
            rest.find([',', '}']).unwrap()
        };
        rest[..end]
            .split(|c: char| !c.is_ascii_digit())
            .filter_map(|n| n.parse().ok())
            .collect()
    };
    let mut out = Vec::new();
    for obj in raw.split('{').skip(1) {
        let item_id = numbers(obj, "item")[0];
        let four = |key| -> [u32; 4] { numbers(obj, key).try_into().unwrap() };
        let relic = Relic::from_raw(item_id, four("effects"), four("curses"));
        let RelicKind::Random { deep, size } = relic_kind(data, item_id) else {
            continue;
        };
        let kind = &data.relic_types[&item_id];
        let slots: Vec<_> = relic
            .slots
            .iter()
            .filter_map(|s| Some((s.effect?, s.curse)))
            .collect();
        let i = out.len();
        let (in_use, use_icon) = match i % 5 {
            0 => (Some("equipped, vessel"), Some(ICON_EQUIPPED)),
            2 => (Some("vessel"), Some(ICON_VESSEL)),
            4 => (Some("preset \"prueba\""), None),
            _ => (None, None),
        };
        let forge_count = [2, 0, 1][i % 3].min(size.saturating_sub(1));
        out.push(RelicView {
            handle: 0xC080_0000 + i as u32,
            item_id,
            effect_ids: slots.iter().map(|s| s.0).collect(),
            name: kind.name.clone(),
            size: Some(size),
            deep,
            color: kind.color,
            icon: kind.icon_id,
            effects: slots
                .iter()
                .map(|&(e, c)| effect_text(data, e, c))
                .collect(),
            effect_icons: slots.iter().map(|s| data.effects[&s.0].icon_id).collect(),
            families: Vec::new(),
            forged: (0..slots.len()).map(|s| s < forge_count).collect(),
            forge_count,
            in_use: in_use.map(String::from),
            use_icon,
            unverified: false,
            order: i as u32,
            favorite: i % 2 == 0,
        });
    }
    out
}

/// Los CSV no traen los textos del filtro por efecto: unos pocos, inventados.
fn sample_filters(data: &mut GameData) {
    let f = &mut data.effect_filters;
    f.categories = vec![FilterCategory {
        id: 1,
        text_id: 0,
        order: 0,
        name: "General".into(),
    }];
    f.groups = ["Attributes", "Attack Power", "Restoration"]
        .into_iter()
        .zip(1..)
        .map(|(name, id)| FilterGroup {
            id,
            text_id: 0,
            category: 1,
            order: 0,
            event_flag: 0,
            name: name.into(),
        })
        .collect();
    let mut families: Vec<i32> = data.effects.values().map(|e| e.filter_id).collect();
    families.retain(|&id| id >= 0);
    families.sort();
    families.dedup();
    f.families = families
        .into_iter()
        .take(12)
        .map(|id| FilterFamily {
            id,
            text_id: 0,
            group: 1,
            order: 0,
            name: format!("Effect family {id}"),
        })
        .collect();
}

#[test]
#[ignore = "para mirar la interfaz: deja imágenes en target/ui"]
fn pantallas() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut data = GameData::from_csv_dir(root.join("data/export")).expect("data/export");
    sample_filters(&mut data);
    let raw = std::fs::read_to_string(root.join("data/save/relics.json")).expect("relics.json");
    let game_dir = std::env::var("NIGHTREIGN_GAME")
        .unwrap_or_else(|_| r"B:\SteamLibrary\steamapps\common\ELDEN RING NIGHTREIGN\Game".into());
    let relics = sample_relics(&data, &raw);
    let pending = Arc::new(Mutex::new(None));
    load_icons(&data, pending.clone(), PathBuf::from(game_dir))
        .join()
        .unwrap();
    let atlas = pending.lock().unwrap().take().expect("íconos del juego");
    let out = root.join("target/ui");
    std::fs::create_dir_all(&out).unwrap();

    let mut ctx = Context::create();
    ctx.set_ini_filename(None);
    let mut menu = Menu::new(Game::detached(), Arc::new(data), PathBuf::new());
    apply_theme(ctx.style_mut());
    menu.base_style = Some(*ctx.style());
    menu.visible.store(true, Ordering::Relaxed);
    menu.icons = Some(Icons {
        texture: imgui::TextureId::new(1),
        size: [atlas.width as f32, atlas.height as f32],
        rects: atlas.rects,
    });
    menu.shared().relics = relics.clone();
    menu.shared().murk = 87_000;
    let mut textures = vec![
        Texture {
            size: [0, 0],
            rgba: Vec::new(),
        },
        Texture {
            size: [atlas.width as usize, atlas.height as usize],
            rgba: atlas.rgba,
        },
    ];

    type Setup = fn(&mut Menu, &[RelicView]);
    let screens: [(&str, Lang, [usize; 2], Setup); 14] = [
        ("lista", Lang::En, [1920, 1080], |_, _| {}),
        ("donantes", Lang::En, [1920, 1080], |m, r| {
            m.target = r
                .iter()
                .find(|r| r.size == Some(3) && !r.at_forge_limit())
                .map(|r| r.handle);
        }),
        ("sacrificios", Lang::Es, [1920, 1080], |m, r| {
            let mut free = r.iter().filter(|r| !r.locked()).map(|r| r.handle);
            m.donor = r
                .iter()
                .find(|r| Some(r.handle) != m.target && r.favorite)
                .map(|r| r.handle);
            m.sacrifices = free.by_ref().take(2).collect();
        }),
        ("filtro", Lang::En, [1920, 1080], |m, _| {
            m.reset_selection();
            m.show_filters = true;
            m.filters.colors[0] = true;
            m.filters.sizes[2] = true;
            m.filters.favorites = [false, true];
        }),
        ("filtro_ru", Lang::Ru, [1920, 1080], |m, _| {
            m.filter = "a".into()
        }),
        ("filtro_es_720", Lang::Es, [1280, 720], |_, _| {}),
        ("lista_pt_720", Lang::Pt, [1280, 720], |m, _| {
            m.show_filters = false;
            m.filter.clear();
            m.filters = Filters::default();
        }),
        ("condicion", Lang::En, [1920, 1080], |m, _| {
            m.show_filters = true;
            m.picking = Some(0);
        }),
        ("condicion_grupo", Lang::En, [1920, 1080], |m, _| {
            m.entered = Some(1)
        }),
        ("resultado_es", Lang::Es, [1920, 1080], |m, r| {
            m.show_filters = false;
            m.picking = None;
            let all = || r.iter().filter(|r| r.size == Some(3) && !r.deep);
            let target = all().find(|r| !r.at_forge_limit()).unwrap().handle;
            m.target = Some(target);
            m.donor = all()
                .find(|r| r.favorite && r.handle != target)
                .map(|r| r.handle);
            let free = all().filter(|r| !r.locked() && r.handle != target);
            m.sacrifices = free.take(3).map(|r| r.handle).collect();
            m.confirm = false;
            let (t, d) = (r.iter().find(|r| r.handle == target).unwrap(), m.donor.unwrap());
            let d = r.iter().find(|r| r.handle == d).unwrap();
            let done = forge::Done {
                name: t.name.clone(),
                color: t.color,
                icon: t.icon,
                effects: (0..3)
                    .map(|i| (if i == 0 { d } else { t }, i))
                    .map(|(r, i)| forge::DoneEffect {
                        text: r.effects[i].clone(),
                        icon: r.effect_icons[i],
                        moved: i == 0,
                    })
                    .collect(),
                murk: 87_000,
                new_murk: 80_000,
                cost: 7_000,
                forges: "2/2".into(),
                notes: Vec::new(),
                warnings: Vec::new(),
            };
            let key = m.selection_key().unwrap();
            m.shared().preview = Some((key, Ok(done)));
        }),
        ("confirmar_es", Lang::Es, [1920, 1080], |m, _| {
            m.confirm = true;
            m.confirm_at = Some(std::time::Instant::now());
        }),
        ("confirmar_ru_720", Lang::Ru, [1280, 720], |_, _| {}),
        ("sin_iconos_forja", Lang::En, [1920, 1080], |m, _| {
            m.confirm = false;
            m.icons = None;
        }),
        ("sin_iconos", Lang::En, [1920, 1080], |m, _| {
            m.reset_selection();
        }),
    ];
    for (name, language, [w, h], setup) in screens {
        lang::set(language);
        setup(&mut menu, &relics);
        // Fila resaltada: la segunda de la derecha.
        *menu.nav() = Nav {
            active: true,
            panel: 1,
            ..Nav::default()
        };
        let chars = crate::fonts::menu_chars(&menu.data);
        menu.fonts = Fonts::load(&chars);
        menu.build_fonts(&mut ctx, h as f32 / 1080.0);
        let t = ctx.fonts().build_rgba32_texture();
        textures[0] = Texture {
            size: [t.width as usize, t.height as usize],
            rgba: t.data.to_vec(),
        };
        ctx.io_mut().display_size = [w as f32, h as f32];
        // Varios cuadros: ImGui y el cursor de teclado se acomodan con el anterior.
        for frame in 0..4 {
            // Sin releer la memoria del juego, que acá no hay.
            *menu.last_refresh.lock().unwrap() = Some(std::time::Instant::now());
            let ui = ctx.new_frame();
            if frame == 1 {
                menu.nav().index[1] = 1;
            }
            menu.draw(ui);
            let draw = ctx.render();
            if frame == 3 {
                let img = rasterize(draw, &textures, w, h);
                let mut ppm = format!("P6 {w} {h} 255\n").into_bytes();
                ppm.extend(img.iter().map(|c| (c.clamp(0.0, 1.0) * 255.0) as u8));
                std::fs::write(out.join(format!("{name}.ppm")), ppm).unwrap();
            }
        }
    }
    lang::set(Lang::En);
}

#[test]
fn filtro_de_favoritas() {
    let relic = |favorite| RelicView {
        handle: 1,
        item_id: 0,
        effect_ids: Vec::new(),
        name: String::new(),
        size: None,
        deep: false,
        color: 0,
        icon: -1,
        effects: Vec::new(),
        effect_icons: Vec::new(),
        families: Vec::new(),
        forged: Vec::new(),
        forge_count: 0,
        in_use: None,
        use_icon: None,
        unverified: false,
        order: 0,
        favorite,
    };
    // (casillas, pasa una favorita, pasa una que no lo es)
    for (favorites, yes, no) in [
        ([false, false], true, true),
        ([true, false], true, false),
        ([false, true], false, true),
        ([true, true], true, true),
    ] {
        let f = Filters {
            favorites,
            ..Filters::default()
        };
        assert_eq!(f.accepts(&relic(true), &HashMap::new()), yes, "{favorites:?}");
        assert_eq!(f.accepts(&relic(false), &HashMap::new()), no, "{favorites:?}");
    }
}

#[test]
fn cursor_en_filas() {
    // Una fila sola, tres en columnas y dos en columnas.
    let at = [
        [0.0, 0.0],
        [0.0, 10.0],
        [50.0, 10.0],
        [100.0, 10.0],
        [0.0, 20.0],
        [75.0, 20.0],
    ];
    assert_eq!(nav_step(&at, 0, 1, 0), Some(1));
    assert_eq!(nav_step(&at, 3, 1, 0), Some(5));
    assert_eq!(nav_step(&at, 4, -1, 0), Some(1));
    assert_eq!(nav_step(&at, 2, -1, 0), Some(0));
    assert_eq!(nav_step(&at, 0, -1, 0), None);
    assert_eq!(nav_step(&at, 5, 1, 0), None);
    assert_eq!(nav_step(&at, 1, 0, 1), Some(2));
    assert_eq!(nav_step(&at, 3, 0, 1), None);
    assert_eq!(nav_step(&at, 1, 0, -1), None);
    assert_eq!(nav_step(&[], 0, 1, 0), None);
}
