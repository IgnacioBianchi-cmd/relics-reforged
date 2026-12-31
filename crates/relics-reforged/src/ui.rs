//! Menú dentro del juego (Dear ImGui sobre DirectX 12, con hudhook).
//!
//! Se abre y se cierra con F7 (R2 en el mando), o lo que diga la [configuración](crate::config). Mientras está abierto, el teclado, el mouse y el
//! mando no le llegan al juego; se maneja con el mouse o con un cursor de teclado y mando ([`Nav`]).
//! El menú corre en el hilo de render: todo lo que lee o escribe datos del juego se hace en hilos
//! aparte (la forja, a su vez, en el hilo principal), para no trabar el frame.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use hudhook::hooks::dx12::ImguiDx12Hooks;
use hudhook::imgui::{self, Condition, Key, Ui};
use hudhook::windows::Win32::Foundation::HINSTANCE;
use hudhook::{Hudhook, ImguiRenderLoop, MessageFilter};
use relic_rules::lang::{tr, trf};
use relic_rules::{relic_kind, EffectId, GameData, Relic, RelicKind};

use nr_assets::IconAtlas;

use crate::fonts::Fonts;
use crate::forge::{self, Order};
use crate::game::{is_favorite, Game, RefPlace};

/// La tecla y el botón que abren la forja, para el log.
pub fn toggle_key_name() -> String {
    let c = ctrl_toggle();
    format!(
        "{} ({} / {} en el mando)",
        c.key_name,
        pad::glyph(c.pad, pad::Kind::PlayStation).1,
        pad::glyph(c.pad, pad::Kind::Xbox).1
    )
}

/// Cuántos sacrificios pide cada forja.
fn sacrifice_count() -> usize {
    crate::config::get().rules.sacrifice_count
}

const RED: [f32; 4] = [1.0, 0.45, 0.4, 1.0];
const GOLD: [f32; 4] = [0.95, 0.8, 0.45, 1.0];
/// Texto de los efectos en las listas: más apagado que los nombres.
const EFFECT: [f32; 4] = [0.72, 0.71, 0.66, 1.0];
/// Lo mismo, apagado: una reliquia que no se puede elegir.
const EFFECT_DIM: [f32; 4] = [0.46, 0.46, 0.44, 1.0];
/// Texto de lo elegido.
const SELECTED_TEXT: [f32; 4] = [0.96, 0.96, 0.94, 1.0];
const GOLD_DIM: [f32; 4] = [0.58, 0.50, 0.32, 1.0];

/// Arranca el overlay en un hilo propio.
pub fn start(module: usize, game: Game, data: Arc<GameData>, data_dir: PathBuf) {
    let pending: Arc<Mutex<Option<IconAtlas>>> = Arc::default();
    if let Some(dir) = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(PathBuf::from))
    {
        load_icons(&data, pending.clone(), dir);
    }
    std::thread::spawn(move || {
        let mut menu = Menu::new(game, data, data_dir);
        menu.pending_icons = pending;
        let result = Hudhook::builder()
            .with::<ImguiDx12Hooks>(menu)
            .with_hmodule(HINSTANCE(module as *mut _))
            .build()
            .apply();
        match result {
            Ok(()) => crate::log_event("Menú instalado (DirectX 12)"),
            Err(e) => crate::log_event(&format!("ERROR: no pude instalar el menú: {e:?}")),
        }
    });
}

/// Fondo de panel con bordes difuminados y la línea blanca con brillo de arriba de los paneles
/// de Relic Rites; una línea fina para separar secciones.
const PANEL_BG: &str = "MENU_In_bg_05";
const PANEL_LINE: &str = "MENU_In_Line_02";
const SEP_LINE: &str = "MENU_In_Line_00";

// Íconos con los que el juego marca lo mismo en Relic Rites.
/// Favorita: esquina de arriba a la derecha de la reliquia.
const ICON_FAVORITE: &str = "MENU_MenuIcon_40037";
/// Equipada, o en un recipiente: esquina de arriba a la izquierda.
const ICON_EQUIPPED: &str = "MENU_MenuIcon_40112";
const ICON_VESSEL: &str = "MENU_MenuIcon_40394";
const ICON_FILTER: &str = "MENU_MenuIcon_40402";
const ICON_SORT: &str = "MENU_MenuIcon_40404";
/// Forjas: el yunque del juego (Relic Rites no lo usa).
const ICON_FORGE: &str = "MENU_MenuIcon_40913";
/// Rombos de color, en el orden de `relicColor`: rojo, azul, amarillo, verde.
const ICON_COLORS: [&str; 4] = [
    "MENU_MenuIcon_40480",
    "MENU_MenuIcon_40481",
    "MENU_MenuIcon_40483",
    "MENU_MenuIcon_40482",
];

/// Un control propio: la tecla (con su glifo del atlas del juego) y el botón del mando (su glifo
/// sale de [`pad::glyph`], de Xbox o de PlayStation según el mando).
struct Control {
    glyph: &'static str,
    key_name: &'static str,
    key: Key,
    /// Botón con los bits de XInput (`pad::*`).
    pad: u16,
}

const fn control(glyph: &'static str, key_name: &'static str, key: Key, pad: u16) -> Control {
    Control {
        glyph,
        key_name,
        key,
        pad,
    }
}

use crate::pad;

// Botones del mando como en Relic Rites: confirmar con A/cruz, volver con B/círculo, filtro con
// L3. La forja se abre con R2/RT (o L2/LT, según la configuración), que Relic Rites no usa (R3
// guarda un preset).
/// Abre la forja desde Relic Rites (y la cierra). Sale de la configuración.
fn ctrl_toggle() -> &'static Control {
    static CTRL: std::sync::OnceLock<Control> = std::sync::OnceLock::new();
    CTRL.get_or_init(|| {
        let c = crate::config::get();
        let (name, key, glyph) = c.open_key;
        control(glyph, name, key, c.open_button)
    })
}
const CTRL_BACK: Control = control("KG_Key_Q", "Q", Key::Q, pad::B);
const CTRL_REFRESH: Control = control("KG_Key_R", "R", Key::R, pad::START);
const CTRL_CLEAR: Control = control("KG_Key_C", "C", Key::C, pad::Y);
const CTRL_FILTER: Control = control("KG_Key_4", "4", Key::Alpha4, pad::LEFT_THUMB);
const CTRL_SORT: Control = control("KG_Key_5", "5", Key::Alpha5, pad::RIGHT_THUMB);
/// Dentro del filtro.
const CTRL_RESET: Control = control("KG_Key_1", "1", Key::Alpha1, pad::X);
const CTRL_REMOVE: Control = control("KG_Key_2", "2", Key::Alpha2, pad::Y);
/// Fuera del filtro, el 2 (o X/cuadrado) borra el texto buscado.
const CTRL_CLEAR_SEARCH: Control = control("KG_Key_2", "2", Key::Alpha2, pad::X);
/// Los controles fijos (el de abrir la forja sale de la configuración: [`ctrl_toggle`]).
const CONTROLS: [&Control; 8] = [
    &CTRL_BACK,
    &CTRL_REFRESH,
    &CTRL_CLEAR,
    &CTRL_FILTER,
    &CTRL_SORT,
    &CTRL_RESET,
    &CTRL_REMOVE,
    &CTRL_CLEAR_SEARCH,
];
/// Puntos de sacrificio: azul claro.
const POINTS: [f32; 4] = [0.62, 0.76, 1.0, 1.0];

/// Texto de los controles: un blanco apagado, como el del juego.
const PROMPT_TEXT: [f32; 4] = [0.74, 0.74, 0.72, 1.0];

fn status_icon(id: i32) -> String {
    format!("MENU_StatusIcon_{id}")
}

fn item_icon(id: i32) -> String {
    format!("MENU_ItemIcon_{id}")
}

/// Saca del juego instalado los íconos de efectos y reliquias (y el de la tecla F7), en un hilo
/// aparte: tarda unos segundos y lee ~70 MB. Mientras tanto, el menú se dibuja sin íconos.
fn load_icons(
    data: &GameData,
    out: Arc<Mutex<Option<IconAtlas>>>,
    game_dir: PathBuf,
) -> std::thread::JoinHandle<()> {
    let mut wanted: Vec<String> = data
        .effects
        .values()
        .filter(|e| e.icon_id >= 0)
        .map(|e| status_icon(e.icon_id))
        .chain(
            data.relic_types
                .values()
                .filter(|t| t.icon_id >= 0)
                .map(|t| item_icon(t.icon_id)),
        )
        .chain([PANEL_BG, PANEL_LINE, SEP_LINE].map(String::from))
        .chain(
            [
                ICON_FAVORITE,
                ICON_EQUIPPED,
                ICON_VESSEL,
                ICON_FILTER,
                ICON_SORT,
                ICON_FORGE,
            ]
            .into_iter()
            .chain(ICON_COLORS)
            .map(String::from),
        )
        .chain(
            CONTROLS
                .iter()
                .copied()
                .chain([ctrl_toggle()])
                .flat_map(|c| {
                    [
                        c.glyph,
                        pad::glyph(c.pad, pad::Kind::Xbox).0,
                        pad::glyph(c.pad, pad::Kind::PlayStation).0,
                    ]
                })
                .map(String::from),
        )
        .collect();
    wanted.sort();
    wanted.dedup();
    std::thread::spawn(move || {
        let start = std::time::Instant::now();
        match nr_assets::load_menu_icons(&game_dir, &wanted) {
            Ok(atlas) => {
                crate::log_event(&format!(
                    "Íconos: {} de {} leídos del juego en {:.1} s ({}x{})",
                    atlas.rects.len(),
                    wanted.len(),
                    start.elapsed().as_secs_f32(),
                    atlas.width,
                    atlas.height
                ));
                *out.lock().unwrap_or_else(|e| e.into_inner()) = Some(atlas);
            }
            Err(e) => crate::log_event(&format!(
                "Íconos: no pude leerlos del juego ({e}); el menú sigue sin íconos"
            )),
        }
    })
}

/// El atlas de íconos ya subido a la GPU.
struct Icons {
    texture: imgui::TextureId,
    size: [f32; 2],
    rects: HashMap<String, [u32; 4]>,
}

impl Icons {
    /// Dibuja el ícono `name` en el rectángulo dado. `false` si no existe.
    fn draw(&self, ui: &Ui, name: &str, min: [f32; 2], size: [f32; 2]) -> bool {
        let Some(&[x, y, w, h]) = self.rects.get(name) else {
            return false;
        };
        let [aw, ah] = self.size;
        ui.get_window_draw_list()
            .add_image(self.texture, min, [min[0] + size[0], min[1] + size[1]])
            .uv_min([x as f32 / aw, y as f32 / ah])
            .uv_max([(x + w) as f32 / aw, (y + h) as f32 / ah])
            .build();
        true
    }

    /// Como [`draw`](Self::draw), sin deformarlo: centrado y lo más grande que entre.
    fn draw_fit(&self, ui: &Ui, name: &str, min: [f32; 2], size: [f32; 2]) -> bool {
        let aspect = self.aspect(name);
        let w = size[0].min(size[1] * aspect);
        let h = w / aspect;
        let at = [min[0] + (size[0] - w) * 0.5, min[1] + (size[1] - h) * 0.5];
        self.draw(ui, name, at, [w, h])
    }

    fn has(&self, name: &str) -> bool {
        self.rects.contains_key(name)
    }

    /// Relación ancho/alto del ícono.
    fn aspect(&self, name: &str) -> f32 {
        self.rects
            .get(name)
            .map_or(1.0, |&[_, _, w, h]| w as f32 / h.max(1) as f32)
    }
}

/// Una reliquia tal como la muestra el menú.
#[derive(Clone, PartialEq)]
struct RelicView {
    handle: u32,
    /// Tipo de reliquia (`EquipParamAntique`).
    item_id: u32,
    /// Efectos, en el mismo orden que `effects`.
    effect_ids: Vec<u32>,
    name: String,
    /// `None` si no es aleatoria (no sirve para forjar).
    size: Option<usize>,
    deep: bool,
    /// `relicColor`: 0 Burning, 1 Drizzly, 2 Luminous, 3 Tranquil.
    color: u8,
    /// Ícono de la reliquia (`iconId` de `EquipParamAntique`).
    icon: i32,
    effects: Vec<String>,
    /// Ícono de cada efecto (`statusIconId`), en el mismo orden que `effects`. -1 = sin ícono.
    effect_icons: Vec<i32>,
    /// Familia de cada efecto para el filtro por efecto (`attachFilterParamId`, sin los -1).
    families: Vec<i32>,
    /// Por slot: si ese efecto ya fue forjado por el mod.
    forged: Vec<bool>,
    /// Cuántas veces se forjó la reliquia.
    forge_count: usize,
    /// Dónde está en uso (equipada, preset, recipiente), sin contar si es favorita. Como donante
    /// sí sirve, con un aviso: la forja la saca de esos lugares.
    in_use: Option<String>,
    /// La marca del juego para ese uso ([`ICON_EQUIPPED`] o [`ICON_VESSEL`]). `None` si no está en
    /// uso o si solo está en un preset, que el juego no marca.
    use_icon: Option<&'static str>,
    /// No se pudo leer dónde está en uso: tampoco sirve como donante (no se la podría sacar).
    unverified: bool,
    /// Orden en que se encontró (el del inventario del juego); `u32::MAX` si no se sabe.
    order: u32,
    favorite: bool,
}

impl RelicView {
    /// No se puede sacrificar: es favorita o está en uso.
    fn locked(&self) -> bool {
        self.favorite || self.in_use.is_some()
    }

    /// Lo que va escrito al lado del nombre. Con íconos, la favorita y el uso ya están marcados
    /// sobre la imagen: el detalle ("en uso: preset ...") va solo en la fila resaltada, o siempre
    /// si el juego no tiene una marca para eso.
    fn lock_tag(&self, marked: bool, highlighted: bool) -> Option<String> {
        let fav = tr("favorita", "favorite");
        let use_ = tr("en uso", "in use");
        let favorite = self.favorite && !marked;
        let places = self
            .in_use
            .as_ref()
            .filter(|_| !marked || highlighted || self.use_icon.is_none());
        match (favorite, places) {
            (false, None) => None,
            (true, None) => Some(fav.to_string()),
            (false, Some(p)) => Some(format!("{use_}: {p}")),
            (true, Some(p)) => Some(format!("{fav} · {use_}: {p}")),
        }
    }
}

/// Una línea de efecto de la lista: sangría, altura dentro de la fila, color, texto e ícono.
type EffectLine = (f32, f32, [f32; 4], String, Option<i32>);

/// Qué lista muestra `relic_list`: cambia las etiquetas de cada reliquia.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ListKind {
    /// Límite de forjas y dónde está en uso.
    Targets,
    /// Dónde está en uso (forjar la saca de ahí).
    Donors,
    /// Puntos que aporta.
    Sacrifices,
}

impl RelicView {
    fn label(&self) -> String {
        format!("{}  ·  {}", self.name, self.effects.join("  |  "))
    }

    /// Cuántas veces se forjó (cuenta para el límite, aunque se haya pisado un efecto forjado).
    fn forged_count(&self) -> usize {
        self.forge_count
    }

    fn forge_limit(&self) -> Option<usize> {
        crate::config::get().rules.forge_limit_for(self.size?)
    }

    /// Ya no se puede forjar como receptora (sí sirve como donante o sacrificio).
    fn at_forge_limit(&self) -> bool {
        self.forge_limit()
            .is_some_and(|limit| self.forge_count >= limit)
    }

    /// Forjas hechas y máximo: "1/2" (o "1", sin límite).
    fn forges_text(&self) -> String {
        match self.forge_limit() {
            Some(limit) => format!("{}/{limit}", self.forge_count),
            None => self.forge_count.to_string(),
        }
    }
}

/// Área 16:9 donde el juego dibuja su interfaz. Con otra proporción el juego agrega franjas
/// negras (arriba y abajo en 16:10 o 5:4; a los costados en ultrawide) y escala su interfaz con
/// esa área, no con la pantalla entera.
#[derive(Debug, Clone, Copy)]
pub(crate) struct View {
    pub x0: f32,
    pub y0: f32,
    pub w: f32,
    pub h: f32,
    /// Escala respecto de 1920x1080.
    pub s: f32,
}

impl View {
    pub(crate) fn of(ui: &Ui) -> Self {
        let [w, h] = ui.io().display_size;
        let vw = w.min(h * 16.0 / 9.0);
        let vh = h.min(w * 9.0 / 16.0);
        View {
            x0: (w - vw) * 0.5,
            y0: (h - vh) * 0.5,
            w: vw,
            h: vh,
            s: vh / 1080.0,
        }
    }

    /// Una x medida en una captura a 1920x1080, en la pantalla actual.
    pub(crate) fn x(&self, px: f32) -> f32 {
        self.x0 + px * self.s
    }

    /// Una y medida en una captura a 1920x1080, en la pantalla actual.
    pub(crate) fn y(&self, px: f32) -> f32 {
        self.y0 + px * self.s
    }

    /// Borde de abajo del área del juego.
    pub(crate) fn bottom(&self) -> f32 {
        self.y0 + self.h
    }
}

/// Escala de la interfaz para una pantalla (la de `View`), con un mínimo para que el texto se lea.
pub(crate) fn ui_scale(display: [f32; 2]) -> f32 {
    let [w, h] = display;
    (h.min(w * 9.0 / 16.0) / 1080.0).max(0.5)
}

/// Escala con la que se generaron las fuentes y el estilo (bits de un `f32`). La usan las medidas
/// fijas del contenido de la forja (ver [`px`]).
static UI_SCALE: AtomicU32 = AtomicU32::new(0x3F80_0000); // 1.0

/// Una medida en píxeles a 1080p, en la resolución actual.
fn px(v: f32) -> f32 {
    v * f32::from_bits(UI_SCALE.load(Ordering::Relaxed))
}

/// Un control al estilo del juego: la tecla (su glifo, si está en los íconos) y el texto al
/// lado, en la posición del cursor. Usa la fuente actual. Devuelve `true` si se hizo clic.
fn key_prompt(
    ui: &Ui,
    icons: Option<&Icons>,
    key_icon: &str,
    key: &str,
    label_icon: Option<&str>,
    label: &str,
    s: f32,
) -> bool {
    // Con ícono, como el filtro y el orden del juego: la tecla, el ícono y el texto, sin ":".
    let label_icon = label_icon.filter(|n| icons.is_some_and(|i| i.has(n)));
    let label = match label_icon {
        Some(_) => label.to_string(),
        None => format!(":{label}"),
    };
    let key_size = ui.calc_text_size(key);
    let label_size = ui.calc_text_size(&label);
    let glyph = icons.filter(|i| i.has(key_icon));
    // Medido a 1080p: el recuadro de la tecla del juego mide ~33 px y su texto queda un poco por
    // debajo del centro (la línea base cae ~8 px sobre el borde de abajo).
    let box_h = label_size[1] + 10.0 * s;
    let box_w = match glyph {
        Some(i) => box_h * i.aspect(key_icon),
        None => (key_size[0] + 12.0 * s).max(box_h),
    };
    let icon_w = if label_icon.is_some() { box_h } else { 0.0 };
    let gap = 3.0 * s + icon_w + if label_icon.is_some() { 5.0 * s } else { 0.0 };
    let p = ui.cursor_screen_pos();
    let clicked = ui.invisible_button(
        format!("##prompt_{key}"),
        [box_w + gap + label_size[0], box_h],
    );
    let text = if ui.is_item_hovered() {
        GOLD
    } else {
        PROMPT_TEXT
    };
    // Sombra difusa alrededor del texto (varias copias corridas), como los controles del juego.
    let shadow = [0.0, 0.0, 0.0, 0.16];
    let label_at = [p[0] + box_w + gap, p[1] + (box_h - label_size[1]) * 0.5 + 3.0 * s];
    let mut texts = vec![(label_at, label.as_str())];
    if !glyph.is_some_and(|i| i.draw(ui, key_icon, p, [box_w, box_h])) {
        ui.get_window_draw_list()
            .add_rect(p, [p[0] + box_w, p[1] + box_h], [0.80, 0.80, 0.78, 0.9])
            .rounding(3.0 * s)
            .thickness(1.5 * s)
            .build();
        let key_at = [
            p[0] + (box_w - key_size[0]) * 0.5,
            p[1] + (box_h - key_size[1]) * 0.5,
        ];
        texts.push((key_at, key));
    }
    if let (Some(icons), Some(name)) = (icons, label_icon) {
        icons.draw_fit(ui, name, [p[0] + box_w + 3.0 * s, p[1]], [icon_w, box_h]);
    }
    let draw = ui.get_window_draw_list();
    for (at, t) in texts {
        // Un anillo de copias oscuras a 1 y 2,5 px: un halo, no un borde marcado.
        for r in [1.0, 2.5] {
            for (dx, dy) in [
                (1.0, 0.0),
                (0.7, 0.7),
                (0.0, 1.0),
                (-0.7, 0.7),
                (-1.0, 0.0),
                (-0.7, -0.7),
                (0.0, -1.0),
                (0.7, -0.7),
            ] {
                draw.add_text([at[0] + dx * r * s, at[1] + dy * r * s], shadow, t);
            }
        }
        draw.add_text(at, text, t);
    }
    clicked
}

/// Control "F7 :Forge relics" mientras Relic Rites está abierto. Con el juego en inglés y el
/// panel conocido, va en la barra de controles del juego, justo después de "M:All Presets" (la
/// barra es más larga con el cursor en los slots que en la grilla). Si no, va una fila arriba
/// del grupo de abajo a la derecha, donde no tapa nada. Devuelve `true` si se hizo clic.
fn draw_hint(
    ui: &Ui,
    font: Option<TitleFont>,
    icons: Option<&Icons>,
    panel: Option<crate::relic_menu::Panel>,
    pad_mode: Option<pad::Kind>,
) -> bool {
    use crate::relic_menu::Panel;
    // Las medidas salen de capturas a 1920x1080 (ver `View`).
    let v = View::of(ui);
    let s = v.s;
    let x = |px: f32| v.x(px);
    let y = |px: f32| v.y(px);
    // Fin de la barra de abajo a la izquierda, medido en capturas a 1080p: con el cursor en los
    // slots termina en "M:All Presets" / "M:Todos los preajustes"; en la grilla, en
    // "1:Swap screen" / "1:Cambiar pantalla". Eligiendo la reliquia para un slot la barra es la
    // de la grilla, pero no se distingue de recorrerla: ahí el botón queda en la misma barra.
    // Con el mando de PlayStation la barra en español termina en el mismo lugar (los glifos
    // miden casi lo mismo que las teclas).
    let after_presets = match (relic_rules::lang::get(), panel) {
        (relic_rules::lang::Lang::En, Some(Panel::Slots)) => Some(1010.0),
        (relic_rules::lang::Lang::En, Some(Panel::Right)) => Some(527.0),
        (relic_rules::lang::Lang::Es, Some(Panel::Slots)) => Some(1322.0),
        (relic_rules::lang::Lang::Es, Some(Panel::Right)) => Some(262.0),
        _ => None,
    };
    // `y` es el centro del recuadro de la tecla (el del juego, a 1080p: 998-1030).
    let (pos, pivot) = match after_presets {
        Some(px) => ([x(px), y(1014.0)], [0.0, 0.5]),
        None => ([x(1790.0), y(970.0)], [1.0, 0.5]),
    };
    let mut clicked = false;
    let _pad = ui.push_style_var(imgui::StyleVar::WindowPadding([0.0, 0.0]));
    // Sin el mínimo de 32 px de ImGui: a resoluciones bajas el control mide menos, quedaba arriba
    // dentro de una ventana más alta y el centrado lo subía.
    let _min = ui.push_style_var(imgui::StyleVar::WindowMinSize([1.0, 1.0]));
    ui.window("##relics_reforged_hint")
        .position(pos, Condition::Always)
        .position_pivot(pivot)
        .no_decoration()
        .draw_background(false)
        .no_nav()
        .focus_on_appearing(false)
        .always_auto_resize(true)
        .build(|| {
            let _f = font.map(|f| ui.push_font(f.0));
            clicked = control_prompt(
                ui,
                icons,
                ctrl_toggle(),
                pad_mode,
                None,
                tr("Forjar reliquias", "Forge relics"),
                s,
            );
        });
    clicked
}

/// Se usó el mouse en este frame: un clic, la rueda o un movimiento de más de unos píxeles (un
/// temblor no cuenta).
fn mouse_used(ui: &Ui) -> bool {
    let io = ui.io();
    let [dx, dy] = io.mouse_delta;
    dx * dx + dy * dy > 9.0
        || io.mouse_down.iter().any(|&d| d)
        || io.mouse_wheel != 0.0
}

/// [`key_prompt`] con la tecla o el botón del mando del control, según lo último que se usó
/// (`pad_mode`: el mando, si fue él).
fn control_prompt(
    ui: &Ui,
    icons: Option<&Icons>,
    c: &Control,
    pad_mode: Option<pad::Kind>,
    label_icon: Option<&str>,
    label: &str,
    s: f32,
) -> bool {
    let (glyph, name) = match pad_mode {
        Some(kind) => pad::glyph(c.pad, kind),
        None => (c.glyph, c.key_name),
    };
    key_prompt(ui, icons, glyph, name, label_icon, label, s)
}

/// El texto, recortado con "..." si no entra en `width`.
fn fit_text(ui: &Ui, text: &str, width: f32) -> String {
    if ui.calc_text_size(text)[0] <= width {
        return text.to_string();
    }
    let mut out = text.to_string();
    while out.pop().is_some() {
        let cut = format!("{}...", out.trim_end());
        if ui.calc_text_size(&cut)[0] <= width {
            return cut;
        }
    }
    String::new()
}

/// Parte un texto en líneas que entren en `width` (corta por palabras).
fn wrap_text(ui: &Ui, text: &str, width: f32) -> Vec<String> {
    let fits = |s: &str| ui.calc_text_size(s)[0] <= width;
    let mut lines = Vec::new();
    let mut current = String::new();
    for word in text.split(' ') {
        let candidate = if current.is_empty() {
            word.to_string()
        } else {
            format!("{current} {word}")
        };
        if fits(&candidate) {
            current = candidate;
        } else if fits(word) {
            lines.push(std::mem::replace(&mut current, word.to_string()));
        } else {
            // Chino y japonés no separan las palabras con espacios: se corta por letra.
            if !current.is_empty() {
                current.push(' ');
            }
            for c in word.chars() {
                current.push(c);
                if !fits(&current) {
                    current.pop();
                    if !current.is_empty() {
                        lines.push(std::mem::take(&mut current).trim_end().to_string());
                    }
                    current.push(c);
                }
            }
        }
    }
    lines.push(current);
    lines
}

/// Texto apagado que baja de línea si no entra.
fn hint(ui: &Ui, text: &str) {
    let color = ui.style_color(imgui::StyleColor::TextDisabled);
    colored_wrapped(ui, color, text);
}

/// Texto en color que baja de línea si no entra.
fn colored_wrapped(ui: &Ui, color: [f32; 4], text: &str) {
    let _c = ui.push_style_color(imgui::StyleColor::Text, color);
    ui.text_wrapped(text);
}

#[derive(Default)]
struct Shared {
    relics: Vec<RelicView>,
    murk: u32,
    loading: bool,
    load_error: Option<String>,
    /// Vista previa de la selección actual: (clave de la selección, resultado de `forge?`).
    preview: Option<(SelectionKey, Result<forge::Done, String>)>,
    preview_busy: bool,
    /// Resultado de la última forja, y cuándo llegó (el de una forja hecha se va solo).
    last: Option<Result<forge::Done, String>>,
    last_at: Option<std::time::Instant>,
    forging: bool,
    /// Una forja cambió el inventario: Relic Rites tiene su lista vieja (las reliquias borradas
    /// siguen ahí, vacías, hasta reabrirlo). Al salir de la forja se cierra (ver `CloseRites`).
    inventory_changed: bool,
}

/// Después de forjar, al salir de la forja, el mod cierra Relic Rites apretando Q por el juego.
/// Relic Rites arma su lista de reliquias al abrirse y no la rehace sola: las que la forja borró
/// quedan como reliquias vacías (con el contador viejo) hasta reabrirlo, y elegir una apunta a
/// una reliquia que ya no existe. Lo único que rehace la lista sin cerrar (ordenar, o activar y
/// desactivar un filtro) depende del estado del filtro del juego, que el mod no puede leer.
struct CloseRites {
    presses: u32,
    next_at: std::time::Instant,
    started: std::time::Instant,
}

impl CloseRites {
    /// Q de a una, hasta 3 (desde la grilla, la primera vuelve a los slots), con tiempo para
    /// ver si Relic Rites se cerró antes de la siguiente (`relic_menu` tarda 300 ms en darlo
    /// por cerrado).
    const MAX_PRESSES: u32 = 3;
    const EVERY: std::time::Duration = std::time::Duration::from_millis(700);
    const GIVE_UP: std::time::Duration = std::time::Duration::from_secs(6);
}

/// `FontId` es un puntero a la fuente dentro del atlas de ImGui; solo se usa en el hilo de render.
#[derive(Clone, Copy)]
struct TitleFont(imgui::FontId);
// SAFETY: el atlas vive tanto como el contexto de ImGui y el id solo se usa al dibujar.
unsafe impl Send for TitleFont {}
unsafe impl Sync for TitleFont {}

type SelectionKey = (u32, usize, u32, usize, Vec<u32>);

/// Filtro de la lista, como el de Relic Rites: se marca lo que se quiere ver. En cada grupo, sin
/// nada marcado no se filtra; con algo marcado, solo pasa lo marcado.
#[derive(Clone, PartialEq, Default)]
struct Filters {
    /// Hasta 3 condiciones de efecto, como en Relic Rites. Cada una es una lista de grupos y
    /// familias de efectos: la reliquia cumple la condición si tiene algún efecto de alguno; tiene
    /// que cumplir todas las condiciones que no están vacías.
    effects: [Vec<EffectCond>; 3],
    /// Favorita, no favorita (para ocultar las favoritas).
    favorites: [bool; 2],
    /// Por `relicColor`: rojo (Burning), azul (Drizzly), amarillo (Luminous), verde (Tranquil).
    colors: [bool; 4],
    /// Chica, mediana, grande.
    sizes: [bool; 3],
    /// Reliquia normal, reliquia de las profundidades (Deep).
    kinds: [bool; 2],
}

/// Ícono de una casilla del filtro. Medidas en alturas de línea: el tamaño con que se dibuja y el
/// ancho que ocupa (los rombos del juego tienen mucho margen transparente alrededor).
struct RowIcon {
    name: String,
    draw: f32,
    slot: f32,
    /// Tachado: lo contrario de lo que muestra.
    struck: bool,
}

impl RowIcon {
    fn new(name: impl Into<String>, draw: f32, slot: f32) -> Self {
        RowIcon {
            name: name.into(),
            draw,
            slot,
            struck: false,
        }
    }

    fn struck(self) -> Self {
        RowIcon {
            struck: true,
            ..self
        }
    }
}

/// Qué se clickeó en una fila de [`Menu::check_row`].
#[derive(Clone, Copy, PartialEq)]
enum RowClick {
    None,
    Toggle,
    Arrow,
}

/// Algo elegido en una condición de efecto.
#[derive(Clone, Copy, PartialEq)]
enum EffectCond {
    /// Un grupo entero ("Attack Power", "Wylder"...): fila de `AttachEffectFilterSubCategoryParam`.
    Group(i32),
    /// Una familia de efectos ("Strength", con todas sus variantes): fila de
    /// `AttachEffectFilterParam`.
    Family(i32),
}

/// ¿Pasa por un grupo del filtro? Sin nada marcado, todo pasa.
fn passes(group: &[bool], index: Option<usize>) -> bool {
    !group.iter().any(|b| *b) || index.and_then(|i| group.get(i)).copied().unwrap_or(false)
}

impl Filters {
    /// Cuántas opciones están marcadas.
    fn active(&self) -> usize {
        let on = |v: &[bool]| v.iter().filter(|b| **b).count();
        self.effects.iter().filter(|c| !c.is_empty()).count()
            + on(&self.favorites)
            + on(&self.colors)
            + on(&self.sizes)
            + on(&self.kinds)
    }

    /// `group_of`: familia → grupo.
    fn accepts(&self, r: &RelicView, group_of: &HashMap<i32, i32>) -> bool {
        let meets = |cond: &Vec<EffectCond>| {
            cond.is_empty()
                || r.families.iter().any(|f| {
                    cond.iter().any(|c| match c {
                        EffectCond::Family(id) => id == f,
                        EffectCond::Group(id) => group_of.get(f) == Some(id),
                    })
                })
        };
        self.effects.iter().all(meets)
            && passes(&self.favorites, Some(!r.favorite as usize))
            && passes(&self.colors, Some(r.color as usize))
            && passes(&self.sizes, r.size.map(|n| n.wrapping_sub(1)))
            && passes(&self.kinds, Some(r.deep as usize))
    }
}

/// Orden de la lista.
#[derive(Clone, Copy, PartialEq)]
enum SortBy {
    Found,
    Name,
    Color,
    Size,
}

impl SortBy {
    fn label(self) -> &'static str {
        match self {
            SortBy::Found => tr("por hallazgo", "order found"),
            SortBy::Name => tr("nombre", "name"),
            SortBy::Color => tr("color", "color"),
            SortBy::Size => tr("tamaño", "size"),
        }
    }

    fn next(self) -> SortBy {
        match self {
            SortBy::Found => SortBy::Name,
            SortBy::Name => SortBy::Color,
            SortBy::Color => SortBy::Size,
            SortBy::Size => SortBy::Found,
        }
    }

    fn sort(self, list: &mut [&RelicView]) {
        match self {
            SortBy::Found => list.sort_by_key(|r| (r.order, r.handle)),
            SortBy::Name => list.sort_by(|a, b| a.name.cmp(&b.name).then(a.order.cmp(&b.order))),
            SortBy::Color => list.sort_by_key(|r| (r.color, r.order)),
            // Las grandes primero.
            SortBy::Size => list.sort_by_key(|r| (std::cmp::Reverse(r.size), r.order)),
        }
    }
}

/// Cursor de teclado y mando. Es propio: la navegación de ImGui no cruza bien entre paneles con
/// listas que se desplazan. Cada elemento navegable se anota al dibujarse ([`Menu::nav_item`]);
/// arriba/abajo recorren los de un panel en el orden en que se dibujan, izquierda/derecha cambian
/// de panel y Enter, Espacio o A activan el elemento con el cursor.
#[derive(Default)]
struct Nav {
    /// El cursor se ve (lo último que se usó fue el teclado o el mando); con el mouse se esconde.
    active: bool,
    /// Panel con el cursor: 0 izquierda, 1 derecha.
    panel: usize,
    index: [usize; 2],
    /// Elementos que se dibujaron en cada panel en el frame anterior y en el actual.
    counts: [usize; 2],
    seen: [usize; 2],
    /// Esquina de cada uno, para moverse entre los que están en una misma fila.
    at: [Vec<[f32; 2]>; 2],
    at_seen: [Vec<[f32; 2]>; 2],
    /// Panel que se está dibujando.
    drawing: usize,
    /// Qué muestra cada panel: si cambia (otra lista, otro grupo), el cursor vuelve arriba.
    scope: [String; 2],
    /// En este frame: el cursor se movió (hay que traerlo a la vista) y se pidió activar.
    moved: bool,
    activate: bool,
    /// Derecha con el cursor ya en el panel derecho: abre el grupo de efectos con "»".
    push_right: bool,
    /// El elemento con este id toma el cursor cuando se dibuja.
    focus_request: Option<String>,
}

/// A dónde va el cursor desde `i`: `row` cambia de fila (al más cercano en horizontal) y `col` se
/// mueve dentro de la fila. `None` si no hay nada en esa dirección.
fn nav_step(at: &[[f32; 2]], i: usize, row: i32, col: i32) -> Option<usize> {
    let from = *at.get(i)?;
    let step = |j: usize, d: i32| j.checked_add_signed(d as isize).filter(|&j| j < at.len());
    let same = |j: usize, y: f32| (at[j][1] - y).abs() < 2.0;
    if col != 0 {
        return step(i, col).filter(|&j| same(j, from[1]));
    }
    // El primero de la fila de al lado, y de esa fila el más cercano.
    let mut j = step(i, row)?;
    while same(j, from[1]) {
        j = step(j, row)?;
    }
    let y = at[j][1];
    let mut best = j;
    while let Some(next) = step(j, row).filter(|&n| same(n, y)) {
        j = next;
        if (at[j][0] - from[0]).abs() < (at[best][0] - from[0]).abs() {
            best = j;
        }
    }
    Some(best)
}

/// Direcciones del cursor: arriba, abajo, izquierda, derecha.
const NAV_DIRS: [u16; 4] = [pad::DPAD_UP, pad::DPAD_DOWN, pad::DPAD_LEFT, pad::DPAD_RIGHT];
/// Mantener apretada una dirección repite, como en los menús del juego.
const REPEAT_DELAY: std::time::Duration = std::time::Duration::from_millis(350);
const REPEAT_EVERY: std::time::Duration = std::time::Duration::from_millis(90);

struct Menu {
    visible: AtomicBool,
    nav: Mutex<Nav>,
    /// Botones del mando en este frame y en el anterior (para detectar cuándo se aprietan).
    pad_now: u16,
    pad_prev: u16,
    /// Desde cuándo y última repetición de cada dirección del mando.
    pad_repeat: [Option<(std::time::Instant, std::time::Instant)>; 4],
    /// Lo último que se usó fue el mando (y cuál): los controles muestran sus botones.
    pad_mode: Option<pad::Kind>,
    game: Game,
    data: Arc<GameData>,
    data_dir: PathBuf,
    shared: Arc<Mutex<Shared>>,
    filter: String,
    target: Option<u32>,
    target_slot: usize,
    donor: Option<u32>,
    donor_slot: usize,
    sacrifices: Vec<u32>,
    confirm: bool,
    /// Cuándo se pidió la confirmación.
    confirm_at: Option<std::time::Instant>,
    /// Reliquias de la última selección completa que se trajo a la vista.
    scrolled_for: Vec<u32>,
    /// Fuente de los títulos de sección (Palatino en negrita), si se pudo cargar.
    title_font: Option<TitleFont>,
    prompt_font: Option<TitleFont>,
    /// Archivos de las fuentes (Palatino o Georgia, normal y negrita), para regenerarlas.
    fonts: Fonts,
    /// Escala con la que están generadas las fuentes y el estilo (ver `View`).
    font_scale: f32,
    /// Estilo a 1080p, antes de escalarlo.
    base_style: Option<imgui::Style>,
    /// Atlas leído del juego, esperando que el hilo de render lo suba a la GPU.
    pending_icons: Arc<Mutex<Option<IconAtlas>>>,
    icons: Option<Icons>,
    filters: Filters,
    sort: SortBy,
    /// El panel izquierdo muestra el filtro en vez de la selección (tecla 4).
    show_filters: bool,
    /// Condición de efecto que se está editando (0 a 2): el panel izquierdo muestra el selector.
    picking: Option<usize>,
    /// Grupo abierto en el selector de efectos (como "Attributes »" en el juego).
    entered: Option<i32>,
    effect_search: String,
    /// Familia de efectos → grupo, para el filtro por efecto.
    group_of: HashMap<i32, i32>,
    /// Familia de efectos → ícono (el de algún efecto de la familia).
    family_icon: HashMap<i32, i32>,
    /// Lo que está bajo el mouse en este frame y en el anterior (un hash por elemento): al cambiar,
    /// suena "mover el cursor".
    hover_now: AtomicU64,
    hover_prev: AtomicU64,
    /// Si la forja estaba abierta en el frame anterior (para los sonidos de abrir y cerrar).
    was_visible: AtomicBool,
    /// Última relectura de las reliquias.
    last_refresh: Mutex<Option<std::time::Instant>>,
    /// Cerrando Relic Rites después de forjar.
    closing_rites: Option<CloseRites>,
    /// El cursor del juego, ya en la GPU. Con `None` (no se pudo leer), ImGui dibuja el suyo.
    cursor: Option<GameCursor>,
    /// Ya se intentó leer y subir el cursor del juego.
    cursor_tried: bool,
    /// Si el cursor de Windows se veía la última vez que se miró con la forja abierta (para el
    /// log).
    windows_cursor: Option<bool>,
}

/// El cursor del juego subido a la GPU.
struct GameCursor {
    texture: imgui::TextureId,
    size: [f32; 2],
    hotspot: [f32; 2],
}

impl GameCursor {
    /// Lo dibuja encima de todo, con la punta en `pos`, del tamaño de los cursores de Windows.
    fn draw(&self, ui: &Ui, pos: [f32; 2]) {
        let k = crate::cursor::system_size() / self.size[0].max(1.0);
        let min = [pos[0] - self.hotspot[0] * k, pos[1] - self.hotspot[1] * k];
        let max = [min[0] + self.size[0] * k, min[1] + self.size[1] * k];
        ui.get_foreground_draw_list()
            .add_image(self.texture, min, max)
            .build();
    }
}

impl Menu {
    /// Regenera las fuentes y el estilo a la escala `s` (1.0 = 1080p). No sube la textura.
    fn build_fonts(&mut self, ctx: &mut imgui::Context, s: f32) {
        let fonts = ctx.fonts();
        fonts.clear();
        self.prompt_font = None;
        self.title_font = None;
        // La primera es la fuente por defecto (sin ninguna, ImGui usa la suya).
        self.fonts.add(fonts, false, 21.0 * s);
        // Para los controles ("F7 :Forge relics"), del tamaño de los del juego.
        self.prompt_font = self.fonts.add(fonts, false, 24.0 * s).map(TitleFont);
        self.title_font = self.fonts.add(fonts, true, 24.0 * s).map(TitleFont);
        if let Some(base) = self.base_style {
            let style = ctx.style_mut();
            *style = base;
            style.scale_all_sizes(s);
        }
        self.font_scale = s;
        UI_SCALE.store(s.to_bits(), Ordering::Relaxed);
    }

    fn new(game: Game, data: Arc<GameData>, data_dir: PathBuf) -> Menu {
        let group_of = data
            .effect_filters
            .families
            .iter()
            .map(|f| (f.id, f.group))
            .collect();
        let mut family_icon = HashMap::new();
        for e in data.effects.values() {
            if e.filter_id >= 0 && e.icon_id >= 0 {
                family_icon.entry(e.filter_id).or_insert(e.icon_id);
            }
        }
        Menu {
            visible: AtomicBool::new(false),
            nav: Mutex::new(Nav::default()),
            pad_now: 0,
            pad_prev: 0,
            pad_repeat: [None; 4],
            pad_mode: None,
            game,
            data,
            data_dir,
            shared: Arc::new(Mutex::new(Shared::default())),
            filter: String::new(),
            target: None,
            target_slot: 0,
            donor: None,
            donor_slot: 0,
            sacrifices: Vec::new(),
            confirm: false,
            confirm_at: None,
            scrolled_for: Vec::new(),
            title_font: None,
            prompt_font: None,
            fonts: Fonts::default(),
            font_scale: 0.0,
            base_style: None,
            pending_icons: Arc::default(),
            icons: None,
            filters: Filters::default(),
            sort: SortBy::Found,
            show_filters: false,
            picking: None,
            entered: None,
            effect_search: String::new(),
            group_of,
            family_icon,
            hover_now: AtomicU64::new(0),
            hover_prev: AtomicU64::new(0),
            was_visible: AtomicBool::new(false),
            last_refresh: Mutex::new(None),
            closing_rites: None,
            cursor: None,
            cursor_tried: false,
            windows_cursor: None,
        }
    }

    /// Con la forja abierta: el cursor del juego donde está el mouse, salvo que lo último que se
    /// usó sea el teclado o el mando (como en los menús del juego). El de Windows se esconde (ver
    /// [`crate::cursor::hide_windows_cursor`]); el log anota si igual se ve.
    fn draw_cursor(&mut self, ui: &Ui) {
        let showing = crate::cursor::windows_cursor_showing();
        if showing.is_some() && showing != self.windows_cursor {
            let pos = ui.io().mouse_pos;
            crate::log_event(&format!(
                "Forja: el cursor de Windows {} (mouse en {:.0}, {:.0}; el de la forja: {})",
                if showing == Some(true) { "se ve" } else { "está escondido" },
                pos[0],
                pos[1],
                if self.cursor.is_some() { "el del juego" } else { "el de ImGui" },
            ));
            self.windows_cursor = showing;
        }
        let Some(cursor) = &self.cursor else {
            return;
        };
        let pos = ui.io().mouse_pos;
        let valid = pos.iter().all(|v| v.is_finite() && *v > -1e6);
        if valid && !self.nav().active {
            cursor.draw(ui, pos);
        }
    }

    /// Marca el elemento bajo el mouse (ver `hover_now`).
    fn hover(&self, key: &str) {
        let h = key.bytes().fold(0xCBF2_9CE4_8422_2325u64, |h, b| {
            (h ^ b as u64).wrapping_mul(0x100_0000_01B3)
        });
        self.hover_now.store(h | 1, Ordering::Relaxed);
    }

    /// Al final del frame: si cambió el elemento bajo el mouse, suena "mover el cursor".
    fn hover_sound(&self) {
        let now = self.hover_now.swap(0, Ordering::Relaxed);
        if now != 0 && now != self.hover_prev.load(Ordering::Relaxed) {
            crate::sound::cursor();
        }
        self.hover_prev.store(now, Ordering::Relaxed);
    }

    fn nav(&self) -> std::sync::MutexGuard<'_, Nav> {
        self.nav.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Lee el mando y decide si los controles muestran teclas o botones: gana lo último que se
    /// tocó (el mouse y el teclado vuelven a las teclas).
    fn read_input(&mut self, ui: &Ui) {
        self.pad_prev = self.pad_now;
        let pad = pad::read();
        self.pad_now = pad.map_or(0, |p| p.buttons);
        if let Some(p) = pad.filter(|p| p.touched) {
            self.pad_mode = Some(p.kind);
        }
        if mouse_used(ui) || Key::VARIANTS.iter().any(|&k| ui.is_key_pressed_no_repeat(k)) {
            self.pad_mode = None;
        }
    }

    /// Se apretó el botón (o alguno de los botones) del mando en este frame.
    fn pad_pressed(&self, bits: u16) -> bool {
        self.pad_now & bits & !self.pad_prev != 0
    }

    /// Se apretó la tecla o el botón del control (la tecla no cuenta mientras se escribe).
    fn pressed(&self, ui: &Ui, c: &Control) -> bool {
        (!ui.io().want_text_input && ui.is_key_pressed(c.key)) || self.pad_pressed(c.pad)
    }

    fn prompt(&self, ui: &Ui, c: &Control, label: &str, s: f32) -> bool {
        control_prompt(ui, self.icons.as_ref(), c, self.pad_mode, None, label, s)
    }

    /// Un control con un ícono del juego antes del texto.
    fn icon_prompt(&self, ui: &Ui, c: &Control, icon: &str, label: &str) -> bool {
        control_prompt(
            ui,
            self.icons.as_ref(),
            c,
            self.pad_mode,
            Some(icon),
            label,
            px(1.0),
        )
    }

    /// Al empezar el frame de la forja: mueve el cursor con flechas, D-pad o stick izquierdo
    /// (con repetición) y anota si se pidió activar. El mouse lo esconde.
    fn nav_begin(&mut self, ui: &Ui) {
        let typing = ui.io().want_text_input;
        let keys = [Key::UpArrow, Key::DownArrow, Key::LeftArrow, Key::RightArrow];
        let mut dirs = [false; 4];
        let now = std::time::Instant::now();
        for i in 0..4 {
            dirs[i] = !typing && ui.is_key_pressed(keys[i]);
            if self.pad_now & NAV_DIRS[i] == 0 {
                self.pad_repeat[i] = None;
                continue;
            }
            match self.pad_repeat[i] {
                None => {
                    dirs[i] = true;
                    self.pad_repeat[i] = Some((now, now));
                }
                Some((since, last))
                    if now - since > REPEAT_DELAY && now - last > REPEAT_EVERY =>
                {
                    dirs[i] = true;
                    self.pad_repeat[i] = Some((since, now));
                }
                Some(_) => {}
            }
        }
        let activate = (!typing
            && [Key::Enter, Key::KeypadEnter, Key::Space]
                .iter()
                .any(|&k| ui.is_key_pressed_no_repeat(k)))
            || self.pad_pressed(pad::A);
        let mouse = mouse_used(ui);

        let mut n = self.nav();
        n.counts = n.seen;
        n.seen = [0, 0];
        n.at = std::mem::take(&mut n.at_seen);
        n.moved = false;
        n.activate = false;
        n.push_right = false;
        if mouse {
            n.active = false;
        }
        let any = dirs.iter().any(|&d| d) || activate;
        if !any {
            return;
        }
        if !n.active {
            // La primera tecla solo muestra el cursor donde estaba.
            n.active = true;
            n.moved = true;
            return;
        }
        let p = n.panel;
        let [up, down, left, right] = dirs;
        for (pressed, row) in [(up, -1), (down, 1)] {
            if let Some(i) = nav_step(&n.at[p], n.index[p], row, 0).filter(|_| pressed) {
                n.index[p] = i;
                n.moved = true;
            }
        }
        // Izquierda y derecha: primero dentro de la fila; en la punta, al otro panel.
        for (pressed, col) in [(left, -1), (right, 1)] {
            if !pressed {
                continue;
            }
            let other = if col < 0 { 0 } else { 1 };
            if let Some(i) = nav_step(&n.at[p], n.index[p], 0, col) {
                n.index[p] = i;
                n.moved = true;
            } else if p != other && n.counts[other] > 0 {
                n.panel = other;
                n.moved = true;
            } else if p == 1 && col > 0 {
                n.push_right = true;
            }
        }
        n.activate = activate;
    }

    /// Antes de dibujar un panel: lo que muestra (si cambió, el cursor de ese panel vuelve
    /// arriba). Lo que se dibuja después cuenta para ese panel.
    fn nav_panel(&self, panel: usize, scope: &str) {
        let mut n = self.nav();
        n.drawing = panel;
        if n.scope[panel] != scope {
            n.scope[panel] = scope.to_string();
            n.index[panel] = 0;
            if n.panel == panel {
                n.moved = true;
            }
        }
        // El panel con el cursor quedó vacío (o le sobra el índice): se ajusta con lo que se
        // dibujó en el frame anterior.
        let count = n.counts[panel];
        if count > 0 && n.index[panel] >= count {
            n.index[panel] = count - 1;
        }
        if n.panel == panel && count == 0 && n.counts[1 - panel] > 0 && !n.moved {
            n.panel = 1 - panel;
        }
    }

    /// Anota un elemento navegable recién dibujado (el último item de ImGui). Devuelve si tiene
    /// el cursor y si se activó. Con el cursor recién llegado, lo trae a la vista.
    fn nav_item(&self, ui: &Ui, id: &str) -> (bool, bool) {
        let mut n = self.nav();
        let p = n.drawing;
        let i = n.seen[p];
        n.seen[p] += 1;
        n.at_seen[p].push(ui.item_rect_min());
        if n.focus_request.as_deref() == Some(id) {
            n.focus_request = None;
            n.panel = p;
            n.index[p] = i;
            n.moved = true;
        }
        if !(n.active && n.panel == p && n.index[p] == i) {
            return (false, false);
        }
        if n.moved {
            let (min, max) = (ui.item_rect_min(), ui.item_rect_max());
            let (top, h) = (ui.window_pos()[1], ui.window_size()[1]);
            let margin = 12.0;
            if min[1] < top + margin {
                ui.set_scroll_y(ui.scroll_y() - (top + margin - min[1]));
            } else if max[1] > top + h - margin {
                ui.set_scroll_y(ui.scroll_y() + (max[1] - (top + h - margin)));
            }
        }
        (true, std::mem::take(&mut n.activate))
    }

    /// Para un elemento recién dibujado: si está resaltado (mouse encima o, con el cursor de
    /// teclado y mando a la vista, el cursor) y si se lo eligió (clic o activado).
    fn interact(&self, ui: &Ui, id: &str, clicked: bool) -> (bool, bool) {
        let (focused, activated) = self.nav_item(ui, id);
        let hovered = if self.nav().active {
            focused
        } else {
            ui.is_item_hovered()
        };
        (hovered, clicked || activated)
    }

    /// Derecha sobre el elemento con el cursor (abre un grupo de efectos).
    fn take_push_right(&self) -> bool {
        std::mem::take(&mut self.nav().push_right)
    }

    /// El elemento `id` toma el cursor cuando se dibuje.
    fn request_focus(&self, id: &str) {
        self.nav().focus_request = Some(id.to_string());
    }

    fn shared(&self) -> std::sync::MutexGuard<'_, Shared> {
        self.shared.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Vuelve a leer las reliquias del juego en un hilo aparte.
    fn refresh(&self) {
        {
            let mut s = self.shared();
            if s.loading {
                return;
            }
            s.loading = true;
        }
        let (game, data, dir, shared) = (
            self.game,
            self.data.clone(),
            self.data_dir.clone(),
            self.shared.clone(),
        );
        std::thread::spawn(move || {
            let result = load(&game, &data, &dir);
            let mut s = shared.lock().unwrap_or_else(|e| e.into_inner());
            match result {
                // Solo si algo cambió: así la relectura periódica no rehace la vista previa.
                Ok((relics, murk)) if relics != s.relics || murk != s.murk => {
                    s.relics = relics;
                    s.murk = murk;
                    s.load_error = None;
                    s.preview = None;
                }
                Ok(_) => s.load_error = None,
                Err(e) => s.load_error = Some(e),
            }
            s.loading = false;
        });
    }

    fn reset_selection(&mut self) {
        self.target = None;
        self.donor = None;
        self.sacrifices.clear();
        self.target_slot = 0;
        self.donor_slot = 0;
        self.confirm = false;
    }

    fn selection_key(&self) -> Option<SelectionKey> {
        let (target, donor) = (self.target?, self.donor?);
        if self.sacrifices.len() != sacrifice_count() {
            return None;
        }
        Some((
            donor,
            self.donor_slot,
            target,
            self.target_slot,
            self.sacrifices.clone(),
        ))
    }

    fn order(key: SelectionKey, dry_run: bool) -> Order {
        let (donor, donor_slot, target, target_slot, sacrifices) = key;
        Order {
            donor,
            donor_slot: donor_slot + 1,
            target,
            target_slot: target_slot + 1,
            sacrifices,
            dry_run,
        }
    }

    /// Pide la vista previa (`forge?`) si la selección está completa y cambió.
    fn update_preview(&self) {
        let Some(key) = self.selection_key() else {
            return;
        };
        {
            let mut s = self.shared();
            if s.preview_busy || s.forging || s.preview.as_ref().is_some_and(|(k, _)| *k == key) {
                return;
            }
            s.preview_busy = true;
        }
        let (game, data, dir, shared) = (
            self.game,
            self.data.clone(),
            self.data_dir.clone(),
            self.shared.clone(),
        );
        std::thread::spawn(move || {
            let result = forge::forge(game, &data, &dir, Menu::order(key.clone(), true))
                .map(|o| o.done);
            let mut s = shared.lock().unwrap_or_else(|e| e.into_inner());
            s.preview = Some((key, result));
            s.preview_busy = false;
        });
    }

    fn start_forge(&mut self, key: SelectionKey) {
        {
            let mut s = self.shared();
            if s.forging {
                return;
            }
            s.forging = true;
            s.last = None;
        }
        let (game, data, dir, shared) = (
            self.game,
            self.data.clone(),
            self.data_dir.clone(),
            self.shared.clone(),
        );
        std::thread::spawn(move || {
            // Antes de la primera forja de la sesión, una copia del save. Si no se puede, se forja
            // igual, pero el mensaje lo avisa.
            let backup_warning = match crate::userdata::backup_save_once() {
                Ok(Some(path)) => {
                    crate::log_event(&format!("Save respaldado en {}", path.display()));
                    None
                }
                Ok(None) => None,
                Err(e) => {
                    crate::log_event(&format!("ERROR: no pude respaldar el save: {e}"));
                    Some(format!(
                        "{}: {e}",
                        tr(
                            "Atención: no se pudo hacer la copia de seguridad del save",
                            "Warning: the save backup could not be made"
                        )
                    ))
                }
            };
            let close_note = tr(
                "Al salir de la forja se cierra Ritos de reliquias, para que el juego actualice su lista.",
                "Leaving the forge closes Relic Rites, so the game updates its list.",
            );
            let result = forge::forge(game, &data, &dir, Menu::order(key, false));
            match &result {
                Ok(o) => crate::log_event(&format!("[menú] {}", o.text)),
                Err(e) => crate::log_event(&format!("[menú] ERROR: {e}")),
            }
            let result = result.map(|o| {
                let mut done = o.done;
                done.notes.push(close_note.to_string());
                done.warnings.extend(backup_warning);
                done
            });
            let ok = result.is_ok();
            {
                let mut s = shared.lock().unwrap_or_else(|e| e.into_inner());
                if result.is_err() {
                    crate::sound::error();
                }
                s.last = Some(result);
                s.last_at = Some(std::time::Instant::now());
                s.forging = false;
                s.preview = None;
            }
            // Las reliquias cambiaron (también si la forja quedó a medias): se vuelven a leer, y
            // Relic Rites tiene que rehacer su lista.
            let reloaded = load(&game, &data, &dir);
            let mut s = shared.lock().unwrap_or_else(|e| e.into_inner());
            match reloaded {
                Ok((relics, murk)) => {
                    s.inventory_changed |= ok || relics.len() != s.relics.len();
                    s.relics = relics;
                    s.murk = murk;
                }
                Err(_) => s.inventory_changed |= ok,
            }
        });
        self.reset_selection();
    }

    /// Un paso del cierre de Relic Rites después de forjar (ver `CloseRites`): espera a que se
    /// suelten las teclas con que se cerró la forja y aprieta Q, de a una.
    fn close_rites_step(&mut self) {
        if self.visible.load(Ordering::Relaxed) {
            return;
        }
        let Some(c) = self.closing_rites.as_mut() else {
            return;
        };
        let now = std::time::Instant::now();
        let out_of_presses = c.presses >= CloseRites::MAX_PRESSES && now >= c.next_at;
        if out_of_presses || now.duration_since(c.started) > CloseRites::GIVE_UP {
            crate::log_event(&format!(
                "ERROR: no pude cerrar Relic Rites después de forjar ({} Q)",
                c.presses
            ));
            self.closing_rites = None;
            return;
        }
        if now < c.next_at || crate::input_block::blocked() {
            return;
        }
        crate::input_block::press_key(crate::input_block::DIK_Q);
        c.presses += 1;
        c.next_at = now + CloseRites::EVERY;
    }

    /// El menú ocupa la pantalla de Relic Rites (salvo su encabezado), como si fuera una sección
    /// más del mismo menú. Abajo lleva su propia barra de controles, como la del juego.
    fn draw(&mut self, ui: &Ui) {
        self.nav_begin(ui);
        // El fondo cubre todo el ancho; el menú va dentro del área 16:9 del juego (ver `View`).
        let w = ui.io().display_size[0];
        let v = View::of(ui);
        let s = v.s;
        let h = v.bottom();
        // Encabezado del juego ("Relic Rites", arriba a la izquierda): queda a la vista.
        let top = v.y(118.0).round();
        let bg = ui.get_background_draw_list();
        bg.add_rect_filled_multicolor(
            [0.0, top],
            [w, h],
            [0.05, 0.06, 0.10, 0.94],
            [0.05, 0.06, 0.10, 0.94],
            [0.02, 0.03, 0.05, 0.96],
            [0.02, 0.03, 0.05, 0.96],
        );
        // La barra de controles del juego (más larga en español) se transparentaba detrás de la
        // nuestra: abajo el fondo se oscurece casi del todo, con un degradé para no marcar un corte.
        let band = v.y(995.0).round();
        let fade = (45.0 * s).round();
        let clear = [0.02, 0.03, 0.05, 0.0];
        let dark = [0.02, 0.03, 0.05, 0.85];
        bg.add_rect_filled_multicolor([0.0, band - fade], [w, band], clear, clear, dark, dark);
        bg.add_rect_filled_multicolor([0.0, band], [w, h], dark, dark, dark, dark);
        // Arriba se transparentaba el encabezado de la grilla del juego ("All Relics", "Order
        // Found", a y ≈ 170-200 a 1080p): más oscuro hasta ahí y un degradé después.
        let head = v.y(215.0).round();
        let head_dark = [0.05, 0.06, 0.10, 0.6];
        let head_clear = [0.05, 0.06, 0.10, 0.0];
        bg.add_rect_filled_multicolor([0.0, top], [w, head], head_dark, head_dark, head_dark, head_dark);
        bg.add_rect_filled_multicolor([0.0, head], [w, head + fade], head_dark, head_dark, head_clear, head_clear);
        bg.add_line([0.0, top], [w, top], [0.80, 0.82, 0.90, 0.18])
            .thickness(1.0)
            .build();
        // Título de la sección al lado del del juego, que termina en x ≈ 263 ("Relic Rites") o
        // ≈ 338 ("Ritos de reliquias") a 1080p.
        {
            let _f = self.prompt_font.map(|f| ui.push_font(f.0));
            let title = tr("Forja de reliquias", "Forge Relics");
            // En los demás idiomas, sin captura: calculado con el ancho del título del juego en
            // esta fuente (la proporción sale de los dos medidos) y un margen.
            use relic_rules::lang::Lang;
            let slash_x = match relic_rules::lang::get() {
                Lang::Es => 365.0,
                Lang::En | Lang::Zh | Lang::Ja => 290.0,
                Lang::Ko => 295.0,
                Lang::Ru => 480.0,
                Lang::Pt => 400.0,
            };
            let at = [v.x(slash_x), v.y(67.0) - ui.text_line_height() * 0.5];
            bg.add_text(at, [0.55, 0.54, 0.50, 1.0], "/");
            bg.add_text([at[0] + 22.0 * s, at[1]], GOLD, title);
        }
        drop(bg);

        let mut close = false;
        let _pad = ui.push_style_var(imgui::StyleVar::WindowPadding([0.0, 0.0]));
        ui.window("##relics_reforged")
            .position([v.x0, top], Condition::Always)
            .size([v.w, h - top], Condition::Always)
            .no_decoration()
            .draw_background(false)
            .movable(false)
            .bring_to_front_on_focus(false)
            .build(|| {
                // Mismos márgenes que los paneles de Relic Rites.
                let margin = 45.0 * s;
                let bar = 80.0 * s;
                ui.set_cursor_screen_pos([v.x0 + margin, top + 16.0 * s]);
                ui.child_window("contenido")
                    .size([v.w - margin * 2.0, h - top - 16.0 * s - bar])
                    .build(|| self.draw_contents(ui));
                // Barra de controles, a la altura de la del juego.
                let _f = self.prompt_font.map(|f| ui.push_font(f.0));
                ui.set_cursor_screen_pos([v.x(48.0), h - 80.0 * s]);
                // Un solo "volver": F7 y Esc hacen lo mismo que Q, pero no se muestran. Con el filtro
                // abierto, Q lo cierra y 1 lo limpia (como en Relic Rites).
                let (mut back, mut refresh, mut clear, mut reset) = (false, false, false, false);
                let mut remove = false;
                if self.show_filters {
                    back |= self.prompt(ui, &CTRL_BACK, tr("Volver", "Back"), s);
                    ui.same_line_with_spacing(0.0, 14.0 * s);
                    reset |= self.prompt(ui, &CTRL_RESET, tr("Limpiar", "Reset"), s);
                    ui.same_line_with_spacing(0.0, 14.0 * s);
                    remove |= self.prompt(
                        ui,
                        &CTRL_REMOVE,
                        tr("Quitar condiciones", "Remove conditions"),
                        s,
                    );
                } else {
                    back |= self.prompt(
                        ui,
                        &CTRL_BACK,
                        tr("Volver a Ritos de reliquias", "Back to Relic Rites"),
                        s,
                    );
                    ui.same_line_with_spacing(0.0, 14.0 * s);
                    refresh |= self.prompt(ui, &CTRL_REFRESH, tr("Refrescar", "Refresh"), s);
                    ui.same_line_with_spacing(0.0, 14.0 * s);
                    clear |= self.prompt(ui, &CTRL_CLEAR, tr("Empezar de nuevo", "Start over"), s);
                }
                if back && !self.filter_back() {
                    close = true;
                }
                if refresh {
                    crate::sound::decide();
                    self.refresh();
                }
                if clear {
                    crate::sound::decide();
                    self.reset_selection();
                }
                if reset {
                    crate::sound::decide();
                    self.filter_reset();
                }
                if remove {
                    crate::sound::decide();
                    self.filters.effects = Default::default();
                    self.picking = None;
                    self.entered = None;
                }
            });
        // Teclas y botones del mando (las teclas no, mientras se escribe en el filtro: ahí las
        // usa ImGui).
        let typing = ui.io().want_text_input;
        if ((!typing && ui.is_key_pressed(Key::Escape)) || self.pressed(ui, &CTRL_BACK))
            && !self.filter_back()
        {
            close = true;
        }
        if self.show_filters && self.pressed(ui, &CTRL_RESET) {
            crate::sound::decide();
            self.filter_reset();
        }
        if self.show_filters && self.pressed(ui, &CTRL_REMOVE) {
            crate::sound::decide();
            self.filters.effects = Default::default();
            self.picking = None;
            self.entered = None;
        }
        if !self.show_filters && self.pressed(ui, &CTRL_REFRESH) {
            crate::sound::decide();
            self.refresh();
        }
        if !self.show_filters && !self.filter.is_empty() && self.pressed(ui, &CTRL_CLEAR_SEARCH) {
            crate::sound::cancel();
            self.filter.clear();
        }
        if !self.show_filters && self.pressed(ui, &CTRL_CLEAR) {
            crate::sound::decide();
            self.reset_selection();
        }
        if self.pressed(ui, &CTRL_FILTER) {
            self.show_filters = !self.show_filters;
            if self.show_filters {
                crate::sound::decide();
            } else {
                crate::sound::cancel();
            }
            self.picking = None;
            self.entered = None;
        }
        if self.pressed(ui, &CTRL_SORT) {
            crate::sound::tab();
            self.sort = self.sort.next();
        }
        self.hover_sound();
        if close {
            self.visible.store(false, Ordering::Relaxed);
        }
    }

    /// Título de sección, en dorado y con la fuente grande si se pudo cargar.
    fn section(&self, ui: &Ui, title: &str) {
        let _f = self.title_font.map(|f| ui.push_font(f.0));
        ui.text_colored(GOLD, title);
        drop(_f);
        // Línea fina del juego en vez del separador de ImGui.
        let p = ui.cursor_screen_pos();
        let w = ui.content_region_avail()[0];
        if self
            .icons
            .as_ref()
            .is_some_and(|i| i.draw(ui, SEP_LINE, [p[0], p[1] + px(1.0)], [w, px(3.0)]))
        {
            ui.dummy([w, px(8.0)]);
        } else {
            ui.separator();
        }
    }

    fn draw_contents(&mut self, ui: &Ui) {
        let (relics, murk, loading, load_error, preview, preview_busy, last, forging) = {
            let s = self.shared();
            (
                s.relics.clone(),
                s.murk,
                s.loading,
                s.load_error.clone(),
                s.preview.clone(),
                s.preview_busy,
                s.last.clone(),
                s.forging,
            )
        };
        let by_handle: HashMap<u32, &RelicView> = relics.iter().map(|r| (r.handle, r)).collect();

        // Columnas, como Relic Rites: la selección a la izquierda y la lista a la derecha.
        let [x0, y0] = ui.cursor_screen_pos();
        let avail = ui.content_region_avail();
        let gap = px(24.0);
        let left_w = (avail[0] * 0.42).max(px(340.0));
        let right_x = x0 + left_w + gap;
        let right_w = avail[0] - left_w - gap;

        // Encabezado izquierdo: murk y cantidad.
        ui.text_colored(GOLD, format!("{}  {}", tr("Murk", "Murk"), relic_rules::lang::number(murk)));
        ui.same_line_with_spacing(0.0, px(28.0));
        ui.text_disabled(format!("{}: {}", tr("Reliquias", "Relics"), relics.len()));
        // Encabezado derecho, arriba de la lista (como el de la grilla del juego): texto a
        // buscar, filtros (4) y orden (5).
        ui.same_line();
        ui.set_cursor_screen_pos([right_x, y0]);
        ui.set_next_item_width(right_w * 0.42);
        ui.input_text("##filtro", &mut self.filter)
            .hint(tr("Buscar por nombre o efecto", "Search by name or effect"))
            .build();
        let n = self.filters.active();
        let filter_label = match n {
            0 => tr("Filtrar", "Filter").to_string(),
            n => format!("{} ({n})", tr("Filtrar", "Filter")),
        };
        // Como en el juego: con el ícono, solo el criterio.
        let sort_label = match self.icons.as_ref().is_some_and(|i| i.has(ICON_SORT)) {
            true => self.sort.label().to_string(),
            false => format!("{}: {}", tr("Ordenar", "Sort"), self.sort.label()),
        };
        let (mut open, mut next, mut clear_search) = (false, false, false);
        if !self.filter.is_empty() && !self.show_filters {
            ui.same_line_with_spacing(0.0, px(12.0));
            clear_search |= self.prompt(ui, &CTRL_CLEAR_SEARCH, tr("Borrar", "Clear"), px(1.0));
        }
        ui.same_line_with_spacing(0.0, 20.0);
        open |= self.icon_prompt(ui, &CTRL_FILTER, ICON_FILTER, &filter_label);
        ui.same_line_with_spacing(0.0, 20.0);
        next |= self.icon_prompt(ui, &CTRL_SORT, ICON_SORT, &sort_label);
        if open {
            if self.show_filters {
                crate::sound::cancel();
            } else {
                crate::sound::decide();
            }
            self.show_filters = !self.show_filters;
            self.picking = None;
            self.entered = None;
        }
        if next {
            crate::sound::tab();
            self.sort = self.sort.next();
        }
        if clear_search {
            crate::sound::cancel();
            self.filter.clear();
        }

        if loading && relics.is_empty() {
            hint(ui, tr("Leyendo reliquias...", "Reading relics..."));
        }
        // Relectura cada 2 s: si el jugador equipó o marcó algo, la lista lo refleja.
        let due = self
            .last_refresh
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .is_none_or(|t| t.elapsed() > std::time::Duration::from_secs(2));
        if due && !forging {
            *self.last_refresh.lock().unwrap_or_else(|e| e.into_inner()) =
                Some(std::time::Instant::now());
            self.refresh();
        }
        // Lo elegido que ya no existe o pasó a estar en uso sale de la selección.
        if !relics.is_empty() && !forging {
            let usable = |h: &u32| {
                by_handle
                    .get(h)
                    .is_some_and(|r| !r.locked())
            };
            if self.target.is_some_and(|h| !by_handle.contains_key(&h)) {
                self.reset_selection();
            }
            // La donante puede estar en uso (se avisa al confirmar), pero no sin verificar.
            let donor_usable = |h: &u32| by_handle.get(h).is_some_and(|r| !r.unverified);
            if self.donor.is_some_and(|h| !donor_usable(&h)) {
                self.donor = None;
                self.sacrifices.clear();
                self.confirm = false;
            }
            let before = self.sacrifices.len();
            self.sacrifices.retain(usable);
            if self.sacrifices.len() != before {
                self.confirm = false;
            }
        }
        if let Some(e) = &load_error {
            colored_wrapped(
                ui,
                RED,
                &format!(
                    "{}: {e}",
                    tr("No pude leer las reliquias", "Couldn't read the relics")
                ),
            );
        }
        // Resultado de la última forja: el de una forja hecha se va a los 10 s; cualquiera se
        // cierra con "OK".
        let expired = matches!(last, Some(Ok(_)))
            && self
                .shared()
                .last_at
                .is_some_and(|t| t.elapsed() > std::time::Duration::from_secs(10));
        // Lo que muestra cada panel, para el cursor de teclado y mando. El "OK" del mensaje cuenta
        // como parte del panel izquierdo.
        let left_scope = if self.show_filters { "filtro" } else { "seleccion" };
        let right_scope = match (self.show_filters, self.picking) {
            (true, Some(k)) => format!(
                "efectos{k}:{:?}:{}",
                self.entered,
                self.effect_search.trim().is_empty()
            ),
            _ if self.target.is_none() => "receptoras".into(),
            _ if self.donor.is_none() => "donantes".into(),
            _ => "sacrificios".into(),
        };
        self.nav_panel(0, left_scope);
        if let Some(result) = last.as_ref().filter(|_| !expired) {
            match result {
                Ok(done) => self.draw_done(ui, done, left_w, right_x),
                Err(e) => colored_wrapped(ui, RED, e),
            }
            if self.text_button(ui, "cerrar_mensaje", "OK", false) {
                self.shared().last = None;
            }
        } else if expired {
            self.shared().last = None;
        }
        if forging {
            ui.text_colored(GOLD, tr("Forjando...", "Forging..."));
        }
        ui.dummy([0.0, px(6.0)]);

        // Paneles: el marco se dibuja atrás y el contenido va en ventanas hijas transparentes,
        // con margen para que los títulos no queden pegados al borde.
        let [fx, fy] = ui.cursor_screen_pos();
        let panel_h = ui.content_region_avail()[1];
        self.panel_frame(ui, [fx, fy], [fx + left_w, fy + panel_h]);
        self.panel_frame(ui, [right_x, fy], [right_x + right_w, fy + panel_h]);
        let _bg = ui.push_style_color(imgui::StyleColor::ChildBg, [0.0, 0.0, 0.0, 0.0]);
        let _pad = ui.push_style_var(imgui::StyleVar::WindowPadding([px(20.0), px(16.0)]));
        ui.child_window("izquierda")
            .size([left_w, panel_h])
            .always_use_window_padding(true)
            .build(|| {
                if self.show_filters {
                    self.draw_filters(ui);
                } else {
                    self.draw_left(ui, &by_handle, preview.as_ref(), preview_busy, forging);
                }
            });
        ui.same_line_with_spacing(0.0, gap);
        self.nav_panel(1, &right_scope);
        ui.child_window("derecha")
            .size([right_w, panel_h])
            .always_use_window_padding(true)
            .build(|| match (self.show_filters, self.picking) {
                // Como en el juego: la lista de efectos aparece al lado del filtro.
                (true, Some(k)) => self.draw_effect_picker(ui, k),
                _ => self.draw_right(ui, &relics),
            });
    }

    fn draw_left(
        &mut self,
        ui: &Ui,
        by_handle: &HashMap<u32, &RelicView>,
        preview: Option<&(SelectionKey, Result<forge::Done, String>)>,
        preview_busy: bool,
        forging: bool,
    ) {
        // Receptora.
        self.section(ui, tr("Receptora", "Target"));
        match self.target.and_then(|h| by_handle.get(&h).copied()) {
            None => hint(
                ui,
                tr(
                    "Elígela en la lista de la derecha.",
                    "Choose it from the list on the right.",
                ),
            ),
            Some(t) => {
                let y = relic_title(ui, self.icons.as_ref(), t);
                same_line_at(ui, px(14.0), y - px(2.0));
                if self.text_button(ui, "receptora", tr("Cambiar", "Change"), false) {
                    self.reset_selection();
                    return;
                }
                hint(ui, tr("Efecto que se reemplaza:", "Effect to replace:"));
                self.slot_picker(ui, "r", t, true, None);
            }
        }
        ui.spacing();

        // Donante.
        self.section(ui, tr("Donante", "Donor"));
        match (
            self.target,
            self.donor.and_then(|h| by_handle.get(&h).copied()),
        ) {
            (None, _) => hint(
                ui,
                tr("Primero elige la receptora.", "Choose the target first."),
            ),
            (Some(_), None) => hint(
                ui,
                tr(
                    "Elígela en la lista de la derecha. Se destruye.",
                    "Choose it from the list on the right. It is destroyed.",
                ),
            ),
            (Some(t), Some(d)) => {
                let target_item = by_handle.get(&t).map(|t| t.item_id);
                let y = relic_title(ui, self.icons.as_ref(), d);
                same_line_at(ui, px(14.0), y - px(2.0));
                if self.text_button(ui, "donante", tr("Cambiar", "Change"), false) {
                    self.donor = None;
                    self.sacrifices.clear();
                    self.confirm = false;
                    return;
                }
                let notice = match (d.favorite, &d.in_use) {
                    (true, Some(why)) => Some(trf(
                        "Favorita. En uso: {why}. Si forjas, se destruye y se saca de ahí.",
                        "Favorite. In use: {why}. Forging destroys it and removes it from there.",
                        &[("why", why)],
                    )),
                    (false, Some(why)) => Some(trf(
                        "En uso: {why}. Si forjas, se destruye y se saca de ahí.",
                        "In use: {why}. Forging destroys it and removes it from there.",
                        &[("why", why)],
                    )),
                    (true, None) => Some(
                        tr(
                            "Favorita. Si forjas, se destruye.",
                            "Favorite. Forging destroys it.",
                        )
                        .to_string(),
                    ),
                    (false, None) => None,
                };
                if let Some(notice) = notice {
                    colored_wrapped(ui, GOLD, &notice);
                }
                hint(
                    ui,
                    tr(
                        "Efecto que se transfiere (con su maldición):",
                        "Effect to transfer (with its curse):",
                    ),
                );
                self.slot_picker(ui, "d", d, false, target_item);
            }
        }
        ui.spacing();

        // Sacrificios.
        let points: u32 = self
            .sacrifices
            .iter()
            .filter_map(|h| by_handle.get(h))
            .map(|r| r.size.unwrap_or(0) as u32)
            .sum();
        // Puntos que pide la receptora (según su tamaño).
        let needed = self
            .target
            .and_then(|h| by_handle.get(&h))
            .and_then(|t| t.size)
            .map(|n| crate::config::get().rules.min_points_for(n));
        let count = sacrifice_count();
        self.section(
            ui,
            &match needed {
                Some(needed) => format!(
                    "{} ({}/{count}, {points}/{needed} {})",
                    tr("Sacrificios", "Sacrifices"),
                    self.sacrifices.len(),
                    tr("puntos", "points")
                ),
                None => format!(
                    "{} ({}/{count}, {points} {})",
                    tr("Sacrificios", "Sacrifices"),
                    self.sacrifices.len(),
                    tr("puntos", "points")
                ),
            },
        );
        if count == 0 {
            hint(ui, tr("No hacen falta.", "None needed."));
        } else if self.donor.is_none() {
            hint(ui, tr("Después de la donante.", "After the donor."));
        } else if self.sacrifices.is_empty() {
            let needed = needed.unwrap_or(0);
            hint(
                ui,
                &trf(
                    "Elige {count} en la lista de la derecha que sumen al menos {needed} puntos \
                     (delicada 1, bruñida 2, grandiosa 3).",
                    "Choose {count} from the list on the right adding up to at least {needed} \
                     points (delicate 1, polished 2, grand 3).",
                    &[("count", &count), ("needed", &needed)],
                ),
            );
        }
        let mut remove = None;
        for &h in &self.sacrifices {
            if let Some(r) = by_handle.get(&h) {
                let y = relic_title(ui, self.icons.as_ref(), r);
                same_line_at(ui, px(14.0), y);
                ui.text_colored(POINTS, points_text(r));
                same_line_at(ui, px(14.0), y - px(2.0));
                if self.text_button(
                    ui,
                    &format!("sacrificio{h:X}"),
                    tr("Quitar", "Remove"),
                    false,
                ) {
                    remove = Some(h);
                }
            }
        }
        if let Some(h) = remove {
            self.sacrifices.retain(|&x| x != h);
            self.confirm = false;
        }
        ui.spacing();

        // Resultado y forja.
        self.section(ui, tr("Resultado", "Result"));
        self.update_preview();
        let Some(key) = self.selection_key() else {
            self.scrolled_for.clear();
            hint(
                ui,
                tr(
                    "Completa la selección para ver el resultado.",
                    "Complete the selection to see the result.",
                ),
            );
            return;
        };
        match preview.filter(|(k, _)| *k == key) {
            None => {
                if preview_busy {
                    hint(ui, tr("Calculando...", "Calculating..."));
                }
            }
            Some((_, Err(e))) => colored_wrapped(ui, RED, e),
            Some((_, Ok(result))) => {
                let icons = self.icons.as_ref();
                relic_heading(ui, icons, result.icon, result.color, &result.name);
                title_forges(ui, icons, &result.forges, ui.item_rect_min()[1]);
                // El efecto transferido, en dorado.
                for e in &result.effects {
                    let color = if e.moved { GOLD } else { EFFECT };
                    self.effect_line(ui, Some(e.icon), color, &e.text);
                }
                for note in &result.notes {
                    hint(ui, note);
                }
                if forging {
                    return;
                }
                ui.spacing();
                // El costo va en el mismo botón; cuánto murk hay está arriba.
                let cost = (result.cost > 0).then(|| {
                    trf(
                        "{cost} de murk",
                        "{cost} murk",
                        &[("cost", &relic_rules::lang::number(result.cost))],
                    )
                });
                let cost = cost.as_deref();
                let width = ui.content_region_avail()[0];
                if !self.confirm {
                    if self.wide_button(ui, "forjar", tr("Forjar", "Forge"), cost, width) {
                        self.confirm = true;
                        self.confirm_at = Some(std::time::Instant::now());
                        // Con teclado o mando, el cursor pasa a "Cancelar": apretar dos veces
                        // seguidas no forja.
                        self.request_focus("btn_cancelar");
                    }
                    // Al completar la selección, el resultado y el botón se traen a la vista. Al
                    // cambiar solo un efecto, no: el recuadro clickeado se iría de lugar.
                    let mut relics = vec![key.0, key.2];
                    relics.extend(&key.4);
                    if self.scrolled_for != relics {
                        self.scrolled_for = relics;
                        ui.set_scroll_here_y_with_ratio(1.0);
                    }
                } else {
                    // Donante favorita o en uso: se avisa dónde está, antes de lo demás.
                    if let Some(d) = self.donor.and_then(|h| by_handle.get(&h)) {
                        let warning = match (d.favorite, &d.in_use) {
                            (true, Some(why)) => Some(trf(
                                "¿Seguro que quieres donarla? La donante es favorita y está en uso ({why}): se destruye igual y esos lugares quedan vacíos.",
                                "Are you sure you want to donate it? The donor is a favorite and is in use ({why}): it is destroyed anyway and those places are left empty.",
                                &[("why", why)],
                            )),
                            (false, Some(why)) => Some(trf(
                                "¿Seguro que quieres donarla? La donante está en uso ({why}): se destruye igual y esos lugares quedan vacíos.",
                                "Are you sure you want to donate it? The donor is in use ({why}): it is destroyed anyway and those places are left empty.",
                                &[("why", why)],
                            )),
                            (true, None) => Some(
                                tr(
                                    "¿Seguro que quieres donarla? La donante es favorita: se destruye igual.",
                                    "Are you sure you want to donate it? The donor is a favorite: it is destroyed anyway.",
                                )
                                .to_string(),
                            ),
                            (false, None) => None,
                        };
                        if let Some(warning) = warning {
                            colored_wrapped(ui, RED, &warning);
                        }
                    }
                    colored_wrapped(
                        ui,
                        RED,
                        &match sacrifice_count() {
                            0 => tr(
                                "La donante se destruye. No se puede deshacer.",
                                "The donor is destroyed. This can't be undone.",
                            )
                            .to_string(),
                            1 => tr(
                                "La donante y el sacrificio se destruyen. No se puede deshacer.",
                                "The donor and the sacrifice are destroyed. This can't be undone.",
                            )
                            .to_string(),
                            n => trf(
                                "La donante y los {n} sacrificios se destruyen. No se puede deshacer.",
                                "The donor and the {n} sacrifices are destroyed. This can't be undone.",
                                &[("n", &n)],
                            ),
                        },
                    );
                    ui.spacing();
                    let gap = px(10.0);
                    let confirm_w = ((width - gap) * 0.66).round();
                    let label = tr("Confirmar forja", "Confirm forge");
                    let confirmed = self.wide_button(ui, "confirmar", label, cost, confirm_w);
                    ui.same_line_with_spacing(0.0, gap);
                    let label = tr("Cancelar", "Cancel");
                    let cancel_w = width - gap - confirm_w;
                    let cancelled = self.wide_button(ui, "cancelar", label, None, cancel_w);
                    let since = self.confirm_at.map(|t| t.elapsed().as_millis());
                    // El aviso y los botones pueden quedar debajo del borde del panel.
                    if since.is_some_and(|ms| ms < 200) {
                        ui.set_scroll_here_y_with_ratio(1.0);
                    }
                    // Los botones son grandes y "Confirmar" cae cerca de "Forjar": un doble clic
                    // no tiene que forjar.
                    if confirmed && since.is_none_or(|ms| ms >= 500) {
                        self.start_forge(key);
                    }
                    if cancelled {
                        self.confirm = false;
                    }
                }
            }
        }
    }

    /// La lista del paso actual: receptoras, donantes o sacrificios.
    fn draw_right(&mut self, ui: &Ui, relics: &[RelicView]) {
        let target = self
            .target
            .and_then(|h| relics.iter().find(|r| r.handle == h));
        let chosen: HashSet<u32> = self.sacrifices.iter().copied().collect();
        if target.is_none() {
            self.section(
                ui,
                tr(
                    "Elige la reliquia que quieres mejorar",
                    "Choose the relic you want to improve",
                ),
            );
            let list: Vec<&RelicView> = relics
                .iter()
                .filter(|r| r.size.is_some() && self.matches_filter(r))
                .collect();
            let mut list = list;
            self.sort.sort(&mut list);
            if let Some(h) =
                self.relic_list(ui, "receptoras", &list, &HashSet::new(), ListKind::Targets)
            {
                // Una reliquia que ya llegó al límite de forjas no puede ser receptora.
                if relics
                    .iter()
                    .any(|r| r.handle == h && r.at_forge_limit())
                {
                    crate::sound::error();
                } else {
                    self.target = Some(h);
                    self.target_slot = 0;
                }
            }
            return;
        }
        let t = target.expect("receptora elegida");
        if self.donor.is_none() {
            self.section(
                ui,
                tr(
                    "Elige la donante (se destruye)",
                    "Choose the donor (it is destroyed)",
                ),
            );
            let list: Vec<&RelicView> = relics
                .iter()
                .filter(|r| {
                    r.size.is_some()
                        && r.deep == t.deep
                        && r.handle != t.handle
                        && !r.unverified
                        && self.matches_filter(r)
                })
                .collect();
            let mut list = list;
            self.sort.sort(&mut list);
            if let Some(h) =
                self.relic_list(ui, "donantes", &list, &HashSet::new(), ListKind::Donors)
            {
                self.donor = Some(h);
                self.donor_slot = 0;
            }
            return;
        }
        let donor = self.donor.expect("donante elegida");
        let count = sacrifice_count();
        if count == 0 {
            self.section(ui, tr("Sin sacrificios", "No sacrifices"));
            hint(
                ui,
                tr(
                    "Esta forja no pide sacrificios: revisa el resultado a la izquierda.",
                    "This forge needs no sacrifices: check the result on the left.",
                ),
            );
            return;
        }
        self.section(
            ui,
            &trf(
                "Elige {count} sacrificio(s) (se destruyen)",
                "Choose {count} sacrifice(s) (they are destroyed)",
                &[("count", &count)],
            ),
        );
        let list: Vec<&RelicView> = relics
            .iter()
            .filter(|r| {
                r.size.is_some()
                    && r.deep == t.deep
                    && r.handle != t.handle
                    && r.handle != donor
                    && !r.locked()
                    && (chosen.contains(&r.handle) || self.matches_filter(r))
            })
            .collect();
        let mut list = list;
        self.sort.sort(&mut list);
        if let Some(h) = self.relic_list(ui, "sacrificios", &list, &chosen, ListKind::Sacrifices) {
            if let Some(pos) = self.sacrifices.iter().position(|&x| x == h) {
                self.sacrifices.remove(pos);
            } else if self.sacrifices.len() < count {
                self.sacrifices.push(h);
            }
            self.confirm = false;
        }
    }

    fn matches_filter(&self, r: &RelicView) -> bool {
        let f = self.filter.trim().to_lowercase();
        self.filters.accepts(r, &self.group_of)
            && (f.is_empty() || r.label().to_lowercase().contains(&f))
    }

    /// Q dentro del filtro: del selector de efectos vuelve al filtro, y del filtro a la forja.
    /// `false` si no había filtro abierto.
    fn filter_back(&mut self) -> bool {
        let handled = self.entered.take().is_some()
            || self.picking.take().is_some()
            || std::mem::take(&mut self.show_filters);
        if handled {
            crate::sound::cancel();
        }
        handled
    }

    /// 1 dentro del filtro: en el selector limpia esa condición; si no, todo el filtro.
    fn filter_reset(&mut self) {
        match self.picking {
            Some(k) => self.filters.effects[k].clear(),
            None => self.filters = Filters::default(),
        }
    }

    /// Texto de una condición de efecto (lo elegido, separado por comas).
    fn cond_label(&self, cond: &[EffectCond]) -> String {
        let f = &self.data.effect_filters;
        cond.iter()
            .map(|c| match c {
                EffectCond::Group(id) => f
                    .groups
                    .iter()
                    .find(|g| g.id == *id)
                    .map(|g| g.name.as_str()),
                EffectCond::Family(id) => f
                    .families
                    .iter()
                    .find(|x| x.id == *id)
                    .map(|x| x.name.as_str()),
            })
            .map(|n| n.filter(|n| !n.is_empty()).unwrap_or("?"))
            .collect::<Vec<_>>()
            .join(", ")
    }

    /// Botón al estilo de los controles del juego ("Change", "Remove", "Forge"): recuadro fino,
    /// texto apagado con halo y dorado al pasar el mouse. Con `inline`, en la misma línea que lo
    /// anterior.
    fn text_button(&self, ui: &Ui, id: &str, label: &str, inline: bool) -> bool {
        if inline {
            ui.same_line_with_spacing(0.0, px(12.0));
        }
        let size = ui.calc_text_size(label);
        let pad = [px(10.0), px(2.0)];
        let [x, y] = ui.cursor_screen_pos();
        let (w, h) = (size[0] + pad[0] * 2.0, size[1] + pad[1] * 2.0);
        let clicked = ui.invisible_button(format!("##btn_{id}"), [w, h]);
        let (hovered, clicked) = self.interact(ui, &format!("btn_{id}"), clicked);
        if hovered {
            self.hover(&format!("btn_{id}"));
        }
        if clicked {
            if id == "cancelar" {
                crate::sound::cancel();
            } else {
                crate::sound::decide();
            }
        }
        let dl = ui.get_window_draw_list();
        dl.add_rect([x, y], [x + w, y + h], [0.08, 0.10, 0.16, 0.75])
            .filled(true)
            .rounding(3.0)
            .build();
        let border = if hovered {
            [0.86, 0.91, 1.0, 0.95]
        } else {
            [0.55, 0.60, 0.74, 0.75]
        };
        dl.add_rect([x, y], [x + w, y + h], border)
            .rounding(3.0)
            .thickness(1.2)
            .build();
        let at = [x + pad[0], y + pad[1]];
        for (dx, dy) in [(1.0, 0.0), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0)] {
            dl.add_text([at[0] + dx, at[1] + dy], [0.0, 0.0, 0.0, 0.25], label);
        }
        dl.add_text(at, if hovered { GOLD } else { PROMPT_TEXT }, label);
        clicked
    }

    /// Botón grande, de ancho `w`: el texto y, si hay, un detalle al lado (el costo), centrados.
    fn wide_button(&self, ui: &Ui, id: &str, label: &str, detail: Option<&str>, w: f32) -> bool {
        let line = ui.text_line_height();
        let h = line + px(24.0);
        let [x, y] = ui.cursor_screen_pos();
        let clicked = ui.invisible_button(format!("##btn_{id}"), [w, h]);
        let (hovered, clicked) = self.interact(ui, &format!("btn_{id}"), clicked);
        if hovered {
            self.hover(&format!("btn_{id}"));
        }
        if clicked {
            if id == "cancelar" {
                crate::sound::cancel();
            } else {
                crate::sound::decide();
            }
        }
        effect_box(ui, [x, y], [x + w, y + h], detail.is_some(), hovered);
        let gap = px(18.0);
        let label = fit_text(ui, label, w - px(16.0));
        let label_w = ui.calc_text_size(&label)[0];
        let room = w - px(16.0) - label_w - gap;
        let detail = detail.filter(|d| ui.calc_text_size(d)[0] <= room);
        let detail_w = detail.map_or(0.0, |d| gap + ui.calc_text_size(d)[0]);
        let at = [x + (w - label_w - detail_w) * 0.5, y + (h - line) * 0.5];
        let dl = ui.get_window_draw_list();
        dl.add_text(at, if hovered { GOLD } else { SELECTED_TEXT }, &label);
        if let Some(detail) = detail {
            dl.add_text([at[0] + label_w + gap, at[1]], GOLD, detail);
        }
        clicked
    }

    /// Fila al estilo de los menús del juego: casillero, ícono opcional y texto, con la fila
    /// entera clickeable. Con `arrow` (grupos del selector de efectos), muestra "»" a la derecha:
    /// el casillero marca y el resto de la fila devuelve [`RowClick::Arrow`] (abrir el grupo).
    fn check_row(
        &self,
        ui: &Ui,
        id: &str,
        on: bool,
        icon: Option<RowIcon>,
        text: &str,
        arrow: bool,
    ) -> RowClick {
        let w = ui.content_region_avail()[0];
        self.check_cell(ui, id, on, icon, text, arrow, w)
    }

    /// Casillas en columnas. Devuelve cuál se clickeó.
    fn check_grid(
        &self,
        ui: &Ui,
        id: &str,
        cols: usize,
        on: &[bool],
        items: Vec<(&str, RowIcon)>,
    ) -> Option<usize> {
        let gap = px(8.0);
        let w = (ui.content_region_avail()[0] - gap * (cols - 1) as f32) / cols as f32;
        let mut clicked = None;
        for (i, (text, icon)) in items.into_iter().enumerate() {
            if i % cols != 0 {
                ui.same_line_with_spacing(0.0, gap);
            }
            let id = format!("{id}{i}");
            if self.check_cell(ui, &id, on[i], Some(icon), text, false, w) == RowClick::Toggle {
                clicked = Some(i);
            }
        }
        clicked
    }

    /// [`check_row`](Self::check_row) de ancho `w`.
    #[allow(clippy::too_many_arguments)]
    fn check_cell(
        &self,
        ui: &Ui,
        id: &str,
        on: bool,
        icon: Option<RowIcon>,
        text: &str,
        arrow: bool,
        w: f32,
    ) -> RowClick {
        let line = ui.text_line_height();
        let h = line + px(16.0);
        let [x, y] = ui.cursor_screen_pos();
        let clicked = ui.invisible_button(format!("##{id}"), [w, h]);
        let (focused, activated) = self.nav_item(ui, &format!("row_{id}"));
        let hovered = if self.nav().active {
            focused
        } else {
            ui.is_item_hovered()
        };
        // Con teclado o mando: en un grupo con "»", activar o ir a la derecha lo abre (el
        // grupo entero se marca adentro, con "Todas las opciones"); en el resto, activar marca.
        let open = arrow && focused && (activated || self.take_push_right());
        let clicked = clicked || activated;
        if hovered {
            self.hover(&format!("row_{id}"));
        }
        if clicked || open {
            crate::sound::decide();
        }
        let b = (line * 1.05).round();
        let (bx, by) = (x + 6.0, y + ((h - b) * 0.5).round());
        {
            let dl = ui.get_window_draw_list();
            if hovered {
                dl.add_rect([x, y], [x + w, y + h], [0.30, 0.36, 0.52, 0.28])
                    .filled(true)
                    .build();
            }
            // Casillero como el del juego: fondo azul oscuro, borde claro y tilde blanco azulado
            // con un brillo alrededor.
            dl.add_rect([bx, by], [bx + b, by + b], [0.08, 0.10, 0.16, 0.92])
                .filled(true)
                .rounding(2.0)
                .build();
            dl.add_rect([bx, by], [bx + b, by + b], [0.55, 0.60, 0.74, 0.80])
                .rounding(2.0)
                .thickness(1.5)
                .build();
            if on {
                let p = |fx: f32, fy: f32| [bx + b * fx, by + b * fy];
                for (color, width) in [
                    ([0.50, 0.66, 1.00, 0.22], 6.0),
                    ([0.88, 0.93, 1.00, 1.00], 2.2),
                ] {
                    dl.add_line(p(0.20, 0.52), p(0.42, 0.74), color)
                        .thickness(width)
                        .build();
                    dl.add_line(p(0.42, 0.74), p(0.82, 0.24), color)
                        .thickness(width)
                        .build();
                }
            }
        }
        let mut tx = bx + b + px(12.0);
        if let (Some(icons), Some(icon)) = (self.icons.as_ref(), icon) {
            let (size, slot) = ((line * icon.draw).round(), (line * icon.slot).round());
            let at = [tx + (slot - size) * 0.5, y + (h - size) * 0.5];
            if icons.draw_fit(ui, &icon.name, at, [size, size]) {
                if icon.struck {
                    let (a, b) = (size * 0.12, size * 0.88);
                    ui.get_window_draw_list()
                        .add_line([at[0] + a, at[1] + b], [at[0] + b, at[1] + a], RED)
                        .thickness(px(2.0))
                        .build();
                }
                tx += slot + px(10.0);
            }
        }
        let text = fit_text(ui, text, x + w - tx);
        let dl = ui.get_window_draw_list();
        dl.add_text([tx, y + (h - line) * 0.5], [0.86, 0.86, 0.84, 1.0], &text);
        if arrow {
            dl.add_text(
                [x + w - 30.0, y + (h - line) * 0.5],
                [0.78, 0.80, 0.88, 1.0],
                "»",
            );
        }
        match clicked {
            _ if open => RowClick::Arrow,
            false => RowClick::None,
            true if arrow && ui.io().mouse_pos[0] > bx + b + px(6.0) => RowClick::Arrow,
            true => RowClick::Toggle,
        }
    }

    /// Encabezado de grupo en franja, como "Characteristics" en el filtro del juego.
    fn band_header(&self, ui: &Ui, title: &str) {
        let line = ui.text_line_height();
        let h = line + px(12.0);
        let [x, y] = ui.cursor_screen_pos();
        let w = ui.content_region_avail()[0];
        ui.dummy([w, h]);
        let dl = ui.get_window_draw_list();
        dl.add_rect_filled_multicolor(
            [x, y],
            [x + w, y + h],
            [0.12, 0.15, 0.24, 0.55],
            [0.12, 0.15, 0.24, 0.0],
            [0.12, 0.15, 0.24, 0.0],
            [0.12, 0.15, 0.24, 0.55],
        );
        dl.add_text([x + 6.0, y + 6.0], [0.78, 0.80, 0.88, 1.0], title);
        drop(dl);
        if let Some(i) = self.icons.as_ref() {
            i.draw(ui, SEP_LINE, [x, y + h - px(2.0)], [w, px(2.0)]);
        }
    }

    /// Una condición de efecto en franja ("Condition 1 | Vigor" o "No Conditions"), como en el
    /// filtro del juego. `true` si se hizo clic.
    fn cond_row(&self, ui: &Ui, k: usize) -> bool {
        let line = ui.text_line_height();
        let h = line + px(20.0);
        let [x, y] = ui.cursor_screen_pos();
        let w = ui.content_region_avail()[0];
        let clicked = ui.invisible_button(format!("##cond{k}"), [w, h]);
        let (hovered, clicked) = self.interact(ui, &format!("cond{k}"), clicked);
        if hovered {
            self.hover(&format!("cond{k}"));
        }
        if clicked {
            crate::sound::decide();
        }
        let selected = self.picking == Some(k);
        let band = if selected {
            [0.22, 0.28, 0.44, 0.60]
        } else if hovered {
            [0.17, 0.21, 0.32, 0.50]
        } else {
            [0.09, 0.11, 0.17, 0.50]
        };
        let dl = ui.get_window_draw_list();
        dl.add_rect([x, y + px(2.0)], [x + w, y + h - px(2.0)], band)
            .filled(true)
            .build();
        let ty = y + (h - line) * 0.5;
        let cond = &self.filters.effects[k];
        if cond.is_empty() {
            let text = tr("Sin condiciones", "No Conditions");
            let tw = ui.calc_text_size(text)[0];
            dl.add_text(
                [x + (w - tw) * 0.5, ty],
                ui.style_color(imgui::StyleColor::TextDisabled),
                text,
            );
        } else {
            let head = format!("{} {}", tr("Condición", "Condition"), k + 1);
            dl.add_text([x + 10.0, ty], [0.86, 0.86, 0.84, 1.0], &head);
            let label = self.cond_label(cond);
            let lx = x + 10.0 + ui.calc_text_size(&head)[0] + 30.0;
            let room = (x + w - 10.0 - lx).max(40.0);
            let shown = fit_text(ui, &label, room);
            dl.add_text([lx, ty], [0.92, 0.92, 0.90, 1.0], &shown);
        }
        clicked
    }

    /// Selector de una condición de efecto, en el panel derecho (como "Select Effect" en Relic
    /// Rites): primero los grupos por categoría (el casillero marca el grupo entero y » lo abre),
    /// y adentro de un grupo, sus efectos con ícono.
    fn draw_effect_picker(&mut self, ui: &Ui, k: usize) {
        let data = self.data.clone();
        let f = &data.effect_filters;
        let search = self.effect_search.trim().to_lowercase();
        let entered = self
            .entered
            .and_then(|id| f.groups.iter().find(|g| g.id == id));
        // Encabezado: título y cantidad marcada, como "Selected 1 / 17".
        let (title, count) = match entered {
            Some(g) => {
                let total = f.families.iter().filter(|x| x.group == g.id).count();
                let on = self.filters.effects[k]
                    .iter()
                    .filter(|c| match c {
                        EffectCond::Family(id) => self.group_of.get(id) == Some(&g.id),
                        EffectCond::Group(id) => *id == g.id,
                    })
                    .count();
                (g.name.clone(), format!("{on} / {total}"))
            }
            None => (
                format!("{} {}", tr("Condición", "Condition"), k + 1),
                self.filters.effects[k].len().to_string(),
            ),
        };
        let [x, y] = ui.cursor_screen_pos();
        let w = ui.content_region_avail()[0];
        self.section(ui, &title);
        let label = format!("{}  {count}", tr("Marcados", "Selected"));
        let lw = ui.calc_text_size(&label)[0];
        ui.get_window_draw_list()
            .add_text([x + w - lw, y + 2.0], [0.78, 0.80, 0.88, 1.0], &label);
        if entered.is_none() {
            ui.set_next_item_width(-1.0);
            ui.input_text("##buscar_efecto", &mut self.effect_search)
                .hint(tr("Buscar efecto", "Search effect"))
                .build();
        }
        ui.child_window("efectos").size([0.0, 0.0]).build(|| {
            let toggle = |cond: &mut Vec<EffectCond>, c: EffectCond| {
                if let Some(pos) = cond.iter().position(|x| *x == c) {
                    cond.remove(pos);
                } else {
                    cond.push(c);
                }
            };
            let family_row = |this: &mut Menu, fam: &relic_rules::FilterFamily| {
                let on = this.filters.effects[k].contains(&EffectCond::Family(fam.id));
                let icon = this
                    .family_icon
                    .get(&fam.id)
                    .map(|&i| RowIcon::new(status_icon(i), 1.25, 1.25));
                let id = format!("f{}", fam.id);
                if this.check_row(ui, &id, on, icon, &fam.name, false) == RowClick::Toggle {
                    toggle(&mut this.filters.effects[k], EffectCond::Family(fam.id));
                }
            };
            if let Some(g) = entered {
                // Adentro de un grupo: "Todas" marca el grupo entero.
                let on = self.filters.effects[k].contains(&EffectCond::Group(g.id));
                let all = tr("Todas las opciones", "All Options");
                if self.check_row(ui, &format!("all{}", g.id), on, None, all, false)
                    == RowClick::Toggle
                {
                    toggle(&mut self.filters.effects[k], EffectCond::Group(g.id));
                }
                for fam in f
                    .families
                    .iter()
                    .filter(|x| x.group == g.id && !x.name.is_empty())
                {
                    family_row(self, fam);
                }
                return;
            }
            if !search.is_empty() {
                // Con búsqueda: los efectos que coinciden, de todos los grupos.
                for fam in f
                    .families
                    .iter()
                    .filter(|x| !x.name.is_empty() && x.name.to_lowercase().contains(&search))
                {
                    family_row(self, fam);
                }
                return;
            }
            for cat in f.categories.iter().filter(|c| !c.name.is_empty()) {
                self.band_header(ui, &cat.name);
                for g in f
                    .groups
                    .iter()
                    .filter(|g| g.category == cat.id && !g.name.is_empty())
                {
                    let on = self.filters.effects[k].contains(&EffectCond::Group(g.id));
                    match self.check_row(ui, &format!("g{}", g.id), on, None, &g.name, true) {
                        RowClick::Toggle => {
                            toggle(&mut self.filters.effects[k], EffectCond::Group(g.id))
                        }
                        RowClick::Arrow => self.entered = Some(g.id),
                        RowClick::None => {}
                    }
                }
            }
        });
    }

    /// El filtro ocupa el panel izquierdo (tecla 4), como en Relic Rites: las 3 condiciones de
    /// efecto arriba y después favoritas, color, tamaño y tipo.
    fn draw_filters(&mut self, ui: &Ui) {
        self.section(ui, tr("Filtro", "Filter"));
        for k in 0..3 {
            if self.cond_row(ui, k) {
                self.picking = if self.picking == Some(k) {
                    None
                } else {
                    Some(k)
                };
                self.entered = None;
                // Como en el juego: al abrir la lista de efectos, el cursor pasa a ella.
                if self.picking.is_some() {
                    let mut n = self.nav();
                    n.panel = 1;
                    n.moved = true;
                }
            }
        }
        ui.dummy([0.0, px(6.0)]);
        let f = self.filters.clone();
        let icon = || RowIcon::new(ICON_FAVORITE, 1.3, 1.3);
        let items = vec![
            (tr("Favoritas", "Favorites"), icon()),
            (tr("No favoritas", "Non-favorites"), icon().struck()),
        ];
        if let Some(i) = self.check_grid(ui, "fav", 2, &f.favorites, items) {
            self.filters.favorites[i] = !self.filters.favorites[i];
        }
        self.band_header(ui, tr("Características", "Characteristics"));
        let colors = [
            tr("Roja", "Red"),
            tr("Azul", "Blue"),
            tr("Amarilla", "Yellow"),
            tr("Verde", "Green"),
        ];
        let items = colors
            .into_iter()
            .zip(ICON_COLORS)
            .map(|(name, icon)| (name, RowIcon::new(icon, 2.2, 0.8)))
            .collect();
        if let Some(i) = self.check_grid(ui, "c", 4, &f.colors, items) {
            self.filters.colors[i] = !self.filters.colors[i];
        }
        self.band_header(ui, tr("Tamaño", "Size"));
        let sizes = [
            tr("Chica", "Small"),
            tr("Mediana", "Medium"),
            tr("Grande", "Large"),
        ];
        // El juego no tiene un ícono de tamaño: una reliquia de cada uno.
        let items = sizes
            .into_iter()
            .enumerate()
            .map(|(i, name)| (name, self.sample_icon(false, i + 1)))
            .collect();
        if let Some(i) = self.check_grid(ui, "s", 3, &f.sizes, items) {
            self.filters.sizes[i] = !self.filters.sizes[i];
        }
        self.band_header(ui, tr("Tipo", "Type"));
        let kinds = [
            tr("Reliquia", "Relic"),
            tr("Reliquia de las profundidades", "Depths Relic"),
        ];
        let items = kinds
            .into_iter()
            .zip([false, true])
            .map(|(name, deep)| (name, self.sample_icon(deep, 3)))
            .collect();
        if let Some(i) = self.check_grid(ui, "t", 2, &f.kinds, items) {
            self.filters.kinds[i] = !self.filters.kinds[i];
        }
    }

    /// La imagen de una reliquia de ese tipo y tamaño (azul), para el filtro.
    fn sample_icon(&self, deep: bool, size: usize) -> RowIcon {
        let icon = self
            .data
            .relic_types
            .iter()
            .filter(|(_, t)| t.color == 1 && t.icon_id >= 0)
            .filter(|(&id, _)| relic_kind(&self.data, id) == RelicKind::Random { deep, size })
            .min_by_key(|(&id, _)| id)
            .map_or(-1, |(_, t)| t.icon_id);
        RowIcon::new(item_icon(icon), 1.7, 1.35)
    }

    /// Panel al estilo de Relic Rites: fondo oscuro difuminado y la línea blanca con brillo
    /// arriba (sprites del juego; si no están, un fondo y una línea simples).
    fn panel_frame(&self, ui: &Ui, min: [f32; 2], max: [f32; 2]) {
        let (w, h) = (max[0] - min[0], max[1] - min[1]);
        let icons = self.icons.as_ref();
        // El fondo tiene los bordes difuminados: se agranda para que la parte pareja cubra
        // el panel.
        let (ex, ey) = (w * 0.06, h * 0.06);
        // Base pareja: tapa Relic Rites, que sigue dibujándose detrás.
        ui.get_window_draw_list()
            .add_rect(min, max, [0.02, 0.03, 0.05, 0.62])
            .filled(true)
            .build();
        if !icons.is_some_and(|i| {
            i.draw(
                ui,
                PANEL_BG,
                [min[0] - ex, min[1] - ey],
                [w + ex * 2.0, h + ey * 2.0],
            )
        }) {
            ui.get_window_draw_list()
                .add_rect(min, max, [0.03, 0.04, 0.07, 0.55])
                .filled(true)
                .build();
        }
        let line_h = (w / icons.map_or(1.0, |i| i.aspect(PANEL_LINE))).min(px(56.0));
        if !icons.is_some_and(|i| i.draw(ui, PANEL_LINE, [min[0], min[1] - px(2.0)], [w, line_h])) {
            ui.get_window_draw_list()
                .add_line(min, [max[0], min[1]], [0.80, 0.82, 0.90, 0.35])
                .build();
        }
    }

    /// Mensaje de una forja hecha, en las dos columnas de la pantalla: a la izquierda la reliquia
    /// con sus efectos (el transferido, en dorado); a la derecha el costo, las forjas y los avisos.
    fn draw_done(&self, ui: &Ui, done: &forge::Done, left_w: f32, right_x: f32) {
        self.section(ui, tr("Reliquia forjada", "Relic forged"));
        let [x, y] = ui.cursor_screen_pos();
        let text = ui.style_color(imgui::StyleColor::Text);
        ui.group(|| {
            // El ancho de línea se pide en coordenadas de la ventana.
            let _w = ui.push_text_wrap_pos_with_pos(x + left_w - ui.window_pos()[0]);
            relic_heading(ui, self.icons.as_ref(), done.icon, done.color, &done.name);
            for e in &done.effects {
                let color = if e.moved { GOLD } else { text };
                self.effect_line(ui, Some(e.icon), color, &e.text);
            }
        });
        let left_bottom = ui.item_rect_max()[1];
        ui.set_cursor_screen_pos([right_x, y]);
        ui.group(|| {
            let number = relic_rules::lang::number;
            ui.text(format!(
                "{}: {} -> {}",
                tr("Murk", "Murk"),
                number(done.murk),
                number(done.new_murk)
            ));
            ui.same_line_with_spacing(0.0, px(10.0));
            ui.text_disabled(format!("(-{})", number(done.cost)));
            ui.text(format!("{}: {}", tr("Forjas", "Forges"), done.forges));
            for note in &done.notes {
                hint(ui, note);
            }
            for warning in &done.warnings {
                colored_wrapped(ui, RED, warning);
            }
        });
        let bottom = left_bottom.max(ui.item_rect_max()[1]);
        ui.set_cursor_screen_pos([x, bottom + px(8.0)]);
    }

    /// Un efecto de la vista previa: su ícono (si hay) y el texto, que baja de línea si no entra.
    fn effect_line(&self, ui: &Ui, icon: Option<i32>, color: [f32; 4], text: &str) {
        let p = ui.cursor_screen_pos();
        let h = ui.text_line_height();
        let drawn = self.icons.as_ref().is_some_and(|icons| {
            icon.is_some_and(|id| icons.draw(ui, &status_icon(id), [p[0] + px(8.0), p[1]], [h, h]))
        });
        ui.dummy([if drawn { h + px(8.0) } else { px(14.0) }, h]);
        ui.same_line();
        colored_wrapped(ui, color, text);
    }

    /// Lista seleccionable de reliquias, con el ícono de cada una. Devuelve el handle
    /// clickeado.
    fn relic_list(
        &self,
        ui: &Ui,
        id: &str,
        list: &[&RelicView],
        selected: &HashSet<u32>,
        kind: ListKind,
    ) -> Option<u32> {
        let mut clicked = None;
        ui.child_window(id).size([0.0, 0.0]).build(|| {
            if list.is_empty() {
                hint(
                    ui,
                    tr("No hay reliquias que sirvan aquí.", "No usable relics here."),
                );
            }
            let line = ui.text_line_height();
            let text = ui.style_color(imgui::StyleColor::Text);
            for r in list {
                // Una fila por reliquia: el nombre arriba y cada efecto debajo (los largos bajan
                // de línea), como el detalle de Relic Rites. El texto se dibuja encima de un
                // selectable vacío del alto de la fila.
                let [x, y] = ui.cursor_screen_pos();
                let width = ui.content_region_avail()[0];
                // Con íconos: la imagen de la reliquia a la izquierda (muestra color, tamaño y
                // si es Deep, como en el juego) y el ícono de cada efecto antes del texto.
                let icons = self.icons.as_ref();
                let relic_icon = icons.filter(|i| i.has(&item_icon(r.icon)));
                // Con las marcas del juego sobre la imagen no hacen falta las etiquetas.
                let marked = relic_icon.is_some_and(|i| i.has(ICON_FAVORITE) && i.has(ICON_FORGE));
                let pic = if relic_icon.is_some() { px(84.0) } else { 0.0 };
                let bullet = (line * 1.1).round();
                let (name_x, effect_x) = if relic_icon.is_some() {
                    let name_x = x + px(6.0) + pic + px(14.0);
                    (name_x, name_x + bullet + px(9.0))
                } else {
                    (x + px(20.0), x + px(32.0))
                };
                let wrap_w = (x + width - effect_x - px(10.0)).max(px(80.0));
                // Ya no se puede elegir como receptora: se ve apagada.
                let limit = kind == ListKind::Targets && r.at_forge_limit();
                let mut effect_lines: Vec<EffectLine> = Vec::new();
                let mut dy = px(6.0) + line + px(8.0);
                for (i, e) in r.effects.iter().enumerate() {
                    let color = match r.forged.get(i) == Some(&true) {
                        true if limit => GOLD_DIM,
                        true => GOLD,
                        false if limit => EFFECT_DIM,
                        false => EFFECT,
                    };
                    for (j, l) in wrap_text(ui, e, wrap_w).into_iter().enumerate() {
                        // Las continuaciones van un poco más adentro y pegadas a su efecto.
                        if j > 0 {
                            dy -= px(5.0);
                        }
                        let indent = if j == 0 { 0.0 } else { px(14.0) };
                        let icon = r.effect_icons.get(i).copied().filter(|_| j == 0);
                        effect_lines.push((indent, dy, color, l, icon));
                        dy += line + px(6.0);
                    }
                }
                let row_h = (dy + px(2.0)).max(pic + px(12.0));
                // Sin el relleno azul de ImGui: elegida = borde claro con brillo, como el cursor
                // de Relic Rites; al pasar el mouse, un relleno tenue.
                let is_selected = selected.contains(&r.handle);
                let row_hovered;
                {
                    let clear = [0.0, 0.0, 0.0, 0.0];
                    let _h = ui.push_style_color(imgui::StyleColor::Header, clear);
                    let _hh = ui.push_style_color(
                        imgui::StyleColor::HeaderHovered,
                        [0.30, 0.36, 0.52, 0.20],
                    );
                    let _ha = ui.push_style_color(
                        imgui::StyleColor::HeaderActive,
                        [0.30, 0.36, 0.52, 0.30],
                    );
                    let pressed = ui
                        .selectable_config(format!("##{id}{:X}", r.handle))
                        .selected(is_selected)
                        .size([0.0, row_h])
                        .build();
                    let (hovered, pressed) =
                        self.interact(ui, &format!("{id}{:X}", r.handle), pressed);
                    row_hovered = hovered;
                    if pressed {
                        clicked = Some(r.handle);
                        crate::sound::decide();
                    }
                }
                // El borde brillante marca las elegidas y, como el cursor del juego, la fila bajo
                // el mouse o el cursor (en las tres listas).
                if row_hovered {
                    self.hover(&format!("{id}{:X}", r.handle));
                }
                if is_selected || row_hovered {
                    glow_frame(ui, [x, y], [x + width, y + row_h]);
                }
                if let Some(i) = relic_icon {
                    let min = [x + px(6.0), y + (row_h - pic) * 0.5];
                    let max = [min[0] + pic, min[1] + pic];
                    {
                        // El casillero de la grilla de Relic Rites.
                        let dl = ui.get_window_draw_list();
                        dl.add_rect(min, max, [0.04, 0.06, 0.13, 0.80])
                            .filled(true)
                            .build();
                        dl.add_rect(min, max, [0.40, 0.46, 0.64, 0.35]).build();
                    }
                    let inset = px(5.0);
                    i.draw(
                        ui,
                        &item_icon(r.icon),
                        [min[0] + inset, min[1] + inset],
                        [pic - inset * 2.0, pic - inset * 2.0],
                    );
                    let mark = px(25.0);
                    if let Some(name) = r.use_icon {
                        i.draw_fit(ui, name, min, [mark, mark]);
                    }
                    if r.favorite {
                        i.draw_fit(ui, ICON_FAVORITE, [max[0] - mark, min[1]], [mark, mark]);
                    }
                } else {
                    color_mark(ui, [x + 4.0, y + px(6.0) + line * 0.5], r.color);
                }
                // Derecha: puntos como sacrificio y forjas hechas.
                let title_y = y + px(6.0);
                let mut right = x + width - px(10.0);
                if kind == ListKind::Sacrifices {
                    let points = points_text(r);
                    right -= ui.calc_text_size(&points)[0];
                    ui.get_window_draw_list()
                        .add_text([right, title_y], POINTS, &points);
                    right -= px(18.0);
                }
                if r.forged_count() > 0 {
                    let forges = r.forges_text();
                    right -= forge_badge_width(ui, icons, &forges);
                    let color = if limit { GOLD_DIM } else { GOLD };
                    forge_badge(ui, icons, &forges, [right, title_y], color);
                    right -= px(18.0);
                }
                for (_, dy, _, _, icon) in &effect_lines {
                    if let (Some(icons), Some(id)) = (icons, icon) {
                        let at = [name_x, y + dy + (line - bullet) * 0.5];
                        icons.draw(ui, &status_icon(*id), at, [bullet, bullet]);
                    }
                }
                let name = fit_text(ui, &r.name, right - name_x);
                let mut tag_x = name_x + ui.calc_text_size(&name)[0] + px(16.0);
                let highlighted = row_hovered || is_selected;
                let mut tags: Vec<([f32; 4], String)> = Vec::new();
                if limit && (highlighted || !marked) {
                    let text = tr("límite de forjas", "forge limit reached");
                    tags.push((RED, text.to_string()));
                }
                // Dónde está en uso: en las donantes es un aviso (forjar la saca de ahí).
                if kind != ListKind::Sacrifices {
                    if let Some(tag) = r.lock_tag(marked, highlighted) {
                        let warn = kind == ListKind::Donors && r.in_use.is_some();
                        tags.push((if warn { RED } else { PROMPT_TEXT }, tag));
                    }
                }
                let draw = ui.get_window_draw_list();
                let name_color = if limit { EFFECT_DIM } else { text };
                draw.add_text([name_x, title_y], name_color, &name);
                for (color, tag) in tags {
                    let tag = fit_text(ui, &tag, right - tag_x);
                    draw.add_text([tag_x, title_y], color, &tag);
                    tag_x += ui.calc_text_size(&tag)[0] + px(14.0);
                }
                for (indent, dy, color, l, _) in &effect_lines {
                    draw.add_text([effect_x + indent, y + dy], *color, l);
                }
                // Separación entre reliquias.
                let line_y = y + row_h + px(3.0);
                draw.add_line(
                    [name_x, line_y],
                    [x + width, line_y],
                    [0.55, 0.62, 0.85, 0.12],
                )
                .build();
            }
        });
        clicked
    }

    /// Los efectos de una reliquia (y su maldición, si tiene), cada uno en un recuadro que se
    /// elige como las reliquias de la lista. `pool`: tipo de la receptora, para avisar qué efectos
    /// de la donante no pueden salir en ella (no están en ninguna de sus tablas).
    fn slot_picker(&mut self, ui: &Ui, id: &str, r: &RelicView, target: bool, pool: Option<u32>) {
        let line = ui.text_line_height();
        // Con la versión nueva del tipo de la receptora también vale (se convierte al forjar).
        let pool = pool.map(|p| relic_rules::newer_twin(&self.data, p).unwrap_or(p));
        for i in 0..r.size.unwrap_or(0) {
            let icons = self.icons.as_ref();
            let anvil = icons.is_some_and(|i| i.has(ICON_FORGE));
            let forged = r.forged.get(i) == Some(&true);
            let mut text = r
                .effects
                .get(i)
                .cloned()
                .unwrap_or_else(|| tr("(vacío)", "(empty)").into());
            if forged && !anvil {
                text.push_str(tr("  [forjado]", "  [forged]"));
            }
            let fits = match (
                pool.and_then(|p| self.data.relic_types.get(&p)),
                r.effect_ids.get(i),
            ) {
                (Some(rt), Some(&e)) => rt
                    .slot_tables
                    .iter()
                    .any(|&t| self.data.table_contains(t, e)),
                _ => true,
            };
            let [x, y] = ui.cursor_screen_pos();
            let w = ui.content_region_avail()[0];
            let pad = [px(10.0), px(6.0)];
            let bullet = (line * 1.1).round();
            let icon = r.effect_icons.get(i).map(|&e| status_icon(e));
            let icon = icon.filter(|n| icons.is_some_and(|i| i.has(n)));
            let text_x = x + pad[0] + icon.as_ref().map_or(0.0, |_| bullet + px(9.0));
            // A la derecha, el yunque de los efectos forjados.
            let mark = (line * 1.35).round();
            let mark_w = if forged && anvil { mark + px(8.0) } else { 0.0 };
            let room = x + w - pad[0] - mark_w - text_x;
            let mut lines: Vec<(bool, String)> = wrap_text(ui, &text, room)
                .into_iter()
                .map(|l| (false, l))
                .collect();
            if !fits {
                let warning = tr(
                    "No puede salir en la receptora: sus tablas no incluyen este efecto.",
                    "Can't roll on the target: its tables don't include this effect.",
                );
                lines.extend(wrap_text(ui, warning, room).into_iter().map(|l| (true, l)));
            }
            let step = line + px(2.0);
            let h = pad[1] * 2.0 + line + step * lines.len().saturating_sub(1) as f32;
            let clicked = ui.invisible_button(format!("##{id}{i}"), [w, h]);
            let (hovered, clicked) = self.interact(ui, &format!("effect_{id}{i}"), clicked);
            if hovered {
                self.hover(&format!("effect_{id}{i}"));
            }
            let value = if target {
                &mut self.target_slot
            } else {
                &mut self.donor_slot
            };
            if clicked && *value != i {
                *value = i;
                self.confirm = false;
                crate::sound::decide();
            }
            let on = i == if target { self.target_slot } else { self.donor_slot };
            effect_box(ui, [x, y], [x + w, y + h], on, hovered);
            if let Some(icons) = self.icons.as_ref() {
                if let Some(name) = icon {
                    let at = [x + pad[0], y + pad[1] + (line - bullet) * 0.5];
                    icons.draw(ui, &name, at, [bullet, bullet]);
                }
                if mark_w > 0.0 {
                    let at = [x + w - pad[0] - mark, y + pad[1] + (line - mark) * 0.5];
                    icons.draw_fit(ui, ICON_FORGE, at, [mark, mark]);
                }
            }
            let color = match (forged, on) {
                (true, _) => GOLD,
                (false, true) => SELECTED_TEXT,
                (false, false) => EFFECT,
            };
            let dl = ui.get_window_draw_list();
            for (n, (warning, l)) in lines.iter().enumerate() {
                let at = [text_x, y + pad[1] + step * n as f32];
                dl.add_text(at, if *warning { RED } else { color }, l);
            }
        }
    }
}

/// Color de la escena de la reliquia (`relicColor`): 0 Burning, 1 Drizzly, 2 Luminous, 3 Tranquil.
fn relic_color(color: u8) -> [f32; 4] {
    match color {
        0 => [0.86, 0.27, 0.22, 1.0],
        1 => [0.30, 0.52, 0.92, 1.0],
        2 => [0.93, 0.78, 0.30, 1.0],
        3 => [0.36, 0.76, 0.48, 1.0],
        _ => [0.6, 0.6, 0.6, 1.0],
    }
}

/// Rombo de color centrado verticalmente en `at` (borde izquierdo).
fn color_mark(ui: &Ui, at: [f32; 2], color: u8) {
    let c = relic_color(color);
    let (x, y, r) = (at[0] + px(5.0), at[1], px(5.0));
    let draw = ui.get_window_draw_list();
    draw.add_triangle([x - r, y], [x, y - r], [x + r, y], c)
        .filled(true)
        .build();
    draw.add_triangle([x - r, y], [x, y + r], [x + r, y], c)
        .filled(true)
        .build();
}

/// Puntos que da una reliquia como sacrificio (su cantidad de efectos): "2 points".
fn points_text(r: &RelicView) -> String {
    match r.size.unwrap_or(0) {
        1 => tr("1 punto", "1 point").to_string(),
        n => format!("{n} {}", tr("puntos", "points")),
    }
}

/// Las forjas de una reliquia: el yunque y "1/2" (o "forjada 1/2", sin íconos).
fn forge_badge(ui: &Ui, icons: Option<&Icons>, forges: &str, at: [f32; 2], color: [f32; 4]) {
    let h = ui.text_line_height();
    let (icon, w) = forge_badge_icon(ui, icons);
    if let (Some(icons), true) = (icons, icon.is_none()) {
        let s = (h * 1.35).round();
        icons.draw_fit(ui, ICON_FORGE, [at[0], at[1] + (h - s) * 0.5], [s, s]);
    }
    let draw = ui.get_window_draw_list();
    if let Some(word) = icon {
        draw.add_text(at, color, word);
    }
    draw.add_text([at[0] + w, at[1]], color, forges);
}

/// La palabra que reemplaza al yunque si no hay íconos, y cuánto ocupa lo que va antes del número.
fn forge_badge_icon(ui: &Ui, icons: Option<&Icons>) -> (Option<&'static str>, f32) {
    if icons.is_some_and(|i| i.has(ICON_FORGE)) {
        return (None, (ui.text_line_height() * 1.35).round() + px(6.0));
    }
    let word = tr("forjada", "forged");
    (Some(word), ui.calc_text_size(word)[0] + px(6.0))
}

fn forge_badge_width(ui: &Ui, icons: Option<&Icons>, forges: &str) -> f32 {
    forge_badge_icon(ui, icons).1 + ui.calc_text_size(forges)[0]
}

/// Recuadro de un efecto o de un botón grande. `on`: elegido (relleno azul y borde claro);
/// `cursor`: el mouse o el cursor de teclado y mando está encima (con brillo alrededor).
fn effect_box(ui: &Ui, min: [f32; 2], max: [f32; 2], on: bool, cursor: bool) {
    let (fill, border) = if on {
        ([0.20, 0.28, 0.52, 0.55], [0.72, 0.80, 1.0, 0.90])
    } else {
        ([0.08, 0.10, 0.16, 0.60], [0.40, 0.46, 0.64, 0.40])
    };
    {
        let dl = ui.get_window_draw_list();
        dl.add_rect(min, max, fill).filled(true).rounding(2.0).build();
        dl.add_rect(min, max, border)
            .rounding(2.0)
            .thickness(1.2)
            .build();
    }
    if cursor {
        glow_frame(ui, min, max);
    }
}

/// Borde claro con brillo alrededor de un rectángulo, como el cursor de los menús del juego.
fn glow_frame(ui: &Ui, min: [f32; 2], max: [f32; 2]) {
    let dl = ui.get_window_draw_list();
    dl.add_rect(min, max, [0.40, 0.55, 0.95, 0.10])
        .filled(true)
        .build();
    for (grow, alpha) in [(5.0, 0.06), (3.5, 0.10), (2.0, 0.18)] {
        dl.add_rect(
            [min[0] - grow, min[1] - grow],
            [max[0] + grow, max[1] + grow],
            [0.55, 0.70, 1.0, alpha],
        )
        .rounding(3.0)
        .thickness(2.0)
        .build();
    }
    dl.add_rect(min, max, [0.86, 0.91, 1.0, 0.95])
        .rounding(2.0)
        .thickness(1.5)
        .build();
}

/// Ícono (o marca de color, si no hay íconos) y nombre de una reliquia, con sus forjas si tiene.
/// Devuelve la altura del nombre, para alinear lo que va al lado ([`same_line_at`]).
fn relic_title(ui: &Ui, icons: Option<&Icons>, r: &RelicView) -> f32 {
    relic_heading(ui, icons, r.icon, r.color, &r.name);
    let name_y = ui.item_rect_min()[1];
    if r.forged_count() > 0 {
        title_forges(ui, icons, &r.forges_text(), name_y);
    }
    name_y
}

/// Las forjas al lado del nombre de una reliquia, que está a la altura `y`.
fn title_forges(ui: &Ui, icons: Option<&Icons>, forges: &str, y: f32) {
    ui.same_line_with_spacing(0.0, px(14.0));
    let at = [ui.cursor_screen_pos()[0], y];
    forge_badge(ui, icons, forges, at, GOLD);
    ui.set_cursor_screen_pos(at);
    ui.dummy([forge_badge_width(ui, icons, forges), ui.text_line_height()]);
}

/// Sigue en la misma línea, a la altura `y`.
fn same_line_at(ui: &Ui, spacing: f32, y: f32) {
    ui.same_line_with_spacing(0.0, spacing);
    ui.set_cursor_screen_pos([ui.cursor_screen_pos()[0], y]);
}

/// Ícono (o marca de color, si no hay) y nombre de una reliquia.
fn relic_heading(ui: &Ui, icons: Option<&Icons>, icon: i32, color: u8, name: &str) {
    let p = ui.cursor_screen_pos();
    let h = ui.text_line_height();
    let s = (h * 1.6).round();
    if icons.is_some_and(|i| i.draw(ui, &item_icon(icon), [p[0] - px(4.0), p[1]], [s, s])) {
        ui.dummy([s - px(4.0), s]);
        ui.same_line();
        ui.set_cursor_screen_pos([p[0] + s + px(2.0), p[1] + (s - h) * 0.5]);
    } else {
        color_mark(ui, [p[0], p[1] + h * 0.5], color);
        ui.dummy([px(14.0), h]);
        ui.same_line();
    }
    ui.text(name);
}

impl ImguiRenderLoop for Menu {
    fn initialize<'a>(
        &'a mut self,
        ctx: &mut imgui::Context,
        _render_context: &'a mut dyn hudhook::RenderContext,
    ) {
        apply_theme(ctx.style_mut());
        self.base_style = Some(*ctx.style());
        self.fonts = Fonts::load(&crate::fonts::menu_chars(&self.data));
        // hudhook sube el atlas después de `initialize`; los cambios de resolución, en
        // `before_render`.
        let scale = ui_scale(ctx.io().display_size);
        self.build_fonts(ctx, scale);
    }

    fn render(&mut self, ui: &mut Ui) {
        // La forja vive dentro de Relic Rites: fuera de ese menú no se muestra nada.
        if !self.game.relic_rites_open() {
            if let Some(c) = self.closing_rites.take() {
                crate::log_event(&format!(
                    "Relic Rites cerrado después de forjar, para que rehaga su lista ({} Q)",
                    c.presses
                ));
            }
            if self.visible.swap(false, Ordering::Relaxed) {
                self.reset_selection();
            }
            crate::input_block::set_menu_open(false);
            crate::cursor::hide_windows_cursor(false);
            return;
        }
        self.close_rites_step();
        self.read_input(ui);
        // La forja solo se ofrece en la pantalla principal de Relic Rites (cursor en los slots):
        // no mientras se elige o se mira una reliquia en la grilla.
        let visible = self.visible.load(Ordering::Relaxed);
        let panel = crate::relic_menu::panel();
        let offered = !visible && panel == Some(crate::relic_menu::Panel::Slots);
        let hint_clicked = offered
            && draw_hint(
                ui,
                self.prompt_font.or(self.title_font),
                self.icons.as_ref(),
                panel,
                self.pad_mode,
            );
        let by_pad = self.pad_pressed(ctrl_toggle().pad);
        let toggle = ui.is_key_pressed(ctrl_toggle().key) || by_pad;
        if (toggle && (visible || offered)) || hint_clicked {
            let now = !self.visible.load(Ordering::Relaxed);
            self.visible.store(now, Ordering::Relaxed);
            if now {
                self.refresh();
                // El cursor arranca en la lista de la derecha; se ve de entrada si se abrió con
                // el mando.
                *self.nav() = Nav {
                    active: by_pad,
                    panel: 1,
                    ..Nav::default()
                };
            }
        }
        if self.visible.load(Ordering::Relaxed) {
            self.draw(ui);
            self.draw_cursor(ui);
        } else {
            self.windows_cursor = None;
        }
        // Con la forja abierta, el juego no recibe teclado ni mouse (ver `input_block`).
        let open = self.visible.load(Ordering::Relaxed);
        crate::input_block::set_menu_open(open);
        crate::cursor::hide_windows_cursor(open);
        match (self.was_visible.swap(open, Ordering::Relaxed), open) {
            (false, true) => {
                crate::sound::open();
                self.closing_rites = None;
            }
            (true, false) => {
                crate::sound::close();
                if std::mem::take(&mut self.shared().inventory_changed) {
                    let now = std::time::Instant::now();
                    self.closing_rites = Some(CloseRites {
                        presses: 0,
                        next_at: now,
                        started: now,
                    });
                }
            }
            _ => {}
        }
    }

    fn before_render<'a>(
        &'a mut self,
        ctx: &mut imgui::Context,
        render_context: &'a mut dyn hudhook::RenderContext,
    ) {
        // Con el menú abierto se dibuja el cursor del juego (ver `draw_cursor`): el juego suele
        // esconder el de Windows. Si no se pudo leer, ImGui dibuja el suyo.
        if !self.cursor_tried {
            self.cursor_tried = true;
            let loaded = crate::cursor::game_cursor().and_then(|c| {
                render_context
                    .load_texture(&c.rgba, c.width, c.height)
                    .map(|texture| GameCursor {
                        texture,
                        size: [c.width as f32, c.height as f32],
                        hotspot: [c.hotspot[0] as f32, c.hotspot[1] as f32],
                    })
                    .map_err(|e| format!("no pude subir la textura: {e:?}"))
            });
            match loaded {
                Ok(c) => {
                    crate::log_event(&format!(
                        "Cursor del juego leído ({:.0}x{:.0}; Windows usa {:.0} px)",
                        c.size[0],
                        c.size[1],
                        crate::cursor::system_size()
                    ));
                    self.cursor = Some(c);
                }
                Err(e) => crate::log_event(&format!(
                    "Cursor del juego: {e}; la forja usa el de ImGui"
                )),
            }
        }
        ctx.io_mut().mouse_draw_cursor =
            self.visible.load(Ordering::Relaxed) && self.cursor.is_none();
        // Cambió la resolución: fuentes y estilo se regeneran a la nueva escala, así el texto se
        // ve nítido y del mismo tamaño relativo que la interfaz del juego. La textura anterior
        // queda en la GPU (hudhook no las libera); solo pasa al cambiar la resolución.
        let scale = ui_scale(ctx.io().display_size);
        if (scale - self.font_scale).abs() > 0.01 {
            self.build_fonts(ctx, scale);
            let uploaded = {
                let tex = ctx.fonts().build_rgba32_texture();
                render_context.load_texture(tex.data, tex.width, tex.height)
            };
            match uploaded {
                Ok(id) => ctx.fonts().tex_id = id,
                Err(e) => crate::log_event(&format!("Menú: no pude subir las fuentes: {e:?}")),
            }
        }
        // El atlas de íconos llega de otro hilo; se sube a la GPU una sola vez.
        if self.icons.is_none() {
            let atlas = self
                .pending_icons
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .take();
            if let Some(atlas) = atlas {
                match render_context.load_texture(&atlas.rgba, atlas.width, atlas.height) {
                    Ok(texture) => {
                        self.icons = Some(Icons {
                            texture,
                            size: [atlas.width as f32, atlas.height as f32],
                            rects: atlas.rects,
                        })
                    }
                    Err(e) => crate::log_event(&format!("Íconos: no pude subir la textura: {e:?}")),
                }
            }
        }
    }

    fn message_filter(&self, _io: &imgui::Io) -> MessageFilter {
        if self.visible.load(Ordering::Relaxed) {
            MessageFilter::InputAll
        } else {
            MessageFilter::empty()
        }
    }
}

/// Lee reliquias, bloqueos y murk.
fn load(
    game: &Game,
    data: &GameData,
    dir: &std::path::Path,
) -> Result<(Vec<RelicView>, u32), String> {
    let murk = game
        .murk()
        .ok_or(tr("la partida no está cargada", "the game is not loaded"))?;
    let live = game.relics();
    if live.is_empty() {
        return Err(tr(
            "no encuentro reliquias (¿la partida está cargada?)",
            "no relics found (is the game loaded?)",
        )
        .into());
    }
    let mut locks: HashMap<u32, Vec<String>> = HashMap::new();
    let mut marks: HashMap<u32, &'static str> = HashMap::new();
    let unverified = match game.relic_reference_list() {
        Ok(refs) => {
            for r in refs {
                // Sin el ID interno: "vessel", no "vessel 0xBB9".
                let place = r.place.label();
                match r.place {
                    RefPlace::Equipped(_) => {
                        marks.insert(r.handle, ICON_EQUIPPED);
                    }
                    RefPlace::Vessel(_) => {
                        marks.entry(r.handle).or_insert(ICON_VESSEL);
                    }
                    RefPlace::Preset(..) => {}
                }
                let places = locks.entry(r.handle).or_default();
                if !places.contains(&place) {
                    places.push(place);
                }
            }
            false
        }
        // Si no se puede verificar, todas cuentan como en uso.
        Err(e) => {
            for r in &live {
                locks.entry(r.handle).or_default().push(e.clone());
            }
            true
        }
    };
    let registry = forge::ForgedRegistry::load(dir);
    let mut order: HashMap<u32, u32> = HashMap::new();
    let mut favorites = HashSet::new();
    for (_, entry) in game.inventory_entries() {
        order.insert(entry[0], entry[3]);
        if is_favorite(&entry) {
            favorites.insert(entry[0]);
        }
    }

    let mut views: Vec<RelicView> = live
        .into_iter()
        .map(|r| {
            let relic = Relic::from_raw(r.item_id, r.effects, r.curses);
            let (size, deep) = match relic_kind(data, r.item_id) {
                RelicKind::Random { deep, size } => (Some(size), deep),
                _ => (None, false),
            };
            let effects = relic
                .slots
                .iter()
                .filter_map(|s| Some(effect_text(data, s.effect?, s.curse)))
                .collect();
            // Las marcas de forja valen solo si la reliquia sigue como quedó (ver `forge`).
            let sig = forge::signature(r.item_id, &r.effects, &r.curses);
            let forged_ids = order
                .get(&r.handle)
                .map_or(&[][..], |o| registry.get(*o, sig, &r.effects));
            let forge_count = order
                .get(&r.handle)
                .map_or(0, |o| registry.count(*o, sig, &r.effects));
            let forged = relic
                .slots
                .iter()
                .filter_map(|s| s.effect)
                .map(|e| forged_ids.contains(&e))
                .collect();
            let effect_icons = relic
                .slots
                .iter()
                .filter_map(|s| s.effect)
                .map(|e| data.effects.get(&e).map_or(-1, |i| i.icon_id))
                .collect();
            let families = relic
                .slots
                .iter()
                .filter_map(|s| s.effect)
                .filter_map(|e| data.effects.get(&e).map(|i| i.filter_id))
                .filter(|&f| f >= 0)
                .collect();
            let kind = data.relic_types.get(&r.item_id);
            RelicView {
                handle: r.handle,
                item_id: r.item_id,
                effect_ids: relic.slots.iter().filter_map(|s| s.effect).collect(),
                forged,
                forge_count,
                name: kind.map_or("?".into(), |t| t.name.clone()),
                color: kind.map_or(u8::MAX, |t| t.color),
                icon: kind.map_or(-1, |t| t.icon_id),
                size,
                deep,
                effects,
                effect_icons,
                families,
                in_use: locks.get(&r.handle).map(|p| p.join(", ")),
                use_icon: marks.get(&r.handle).copied(),
                unverified,
                order: order.get(&r.handle).copied().unwrap_or(u32::MAX),
                favorite: favorites.contains(&r.handle),
            }
        })
        .collect();
    views.sort_by(|a, b| a.name.cmp(&b.name).then(a.handle.cmp(&b.handle)));
    Ok((views, murk))
}

/// Nombre de un efecto con su maldición, si tiene: "Fire Attack Power Up +3 (curse: ...)".
pub(crate) fn effect_text(data: &GameData, effect: EffectId, curse: Option<EffectId>) -> String {
    let name = |e: EffectId| {
        data.effects
            .get(&e)
            .map_or(e.to_string(), |i| clean_name(&i.name))
    };
    match curse {
        Some(c) => format!(
            "{} ({}: {})",
            name(effect),
            tr("maldición", "curse"),
            name(c)
        ),
        None => name(effect),
    }
}

/// "[Relic] Strength +3" -> "Strength +3"; "[Relic - Wylder] X" -> "(Wylder) X".
pub(crate) fn clean_name(raw: &str) -> String {
    if let Some(rest) = raw.strip_prefix("[Relic] ") {
        return rest.to_string();
    }
    if let Some(rest) = raw.strip_prefix("[Relic - ") {
        if let Some((who, text)) = rest.split_once("] ") {
            return format!("({who}) {text}");
        }
    }
    raw.to_string()
}

/// Colores oscuros con bordes dorados, parecidos a los menús del juego.
fn apply_theme(style: &mut imgui::Style) {
    use imgui::StyleColor as C;
    // Líneas blancas apagadas, como los bordes de los menús del juego (antes, doradas).
    let gold_line = [0.80, 0.82, 0.90, 0.22];
    for (c, v) in [
        (C::WindowBg, [0.06, 0.07, 0.10, 0.94]),
        (C::ChildBg, [0.0, 0.0, 0.0, 0.0]),
        (C::PopupBg, [0.07, 0.08, 0.11, 0.96]),
        (C::Border, gold_line),
        (C::Separator, gold_line),
        (C::TitleBg, [0.07, 0.08, 0.12, 1.0]),
        (C::TitleBgActive, [0.12, 0.13, 0.20, 1.0]),
        (C::TitleBgCollapsed, [0.07, 0.08, 0.12, 1.0]),
        (C::Text, [0.86, 0.85, 0.80, 1.0]),
        (C::TextDisabled, [0.55, 0.54, 0.50, 1.0]),
        (C::Header, [0.20, 0.28, 0.45, 0.75]),
        (C::HeaderHovered, [0.28, 0.36, 0.56, 0.80]),
        (C::HeaderActive, [0.32, 0.42, 0.65, 0.90]),
        (C::Button, [0.16, 0.18, 0.26, 1.0]),
        (C::ButtonHovered, [0.26, 0.30, 0.42, 1.0]),
        (C::ButtonActive, [0.34, 0.38, 0.52, 1.0]),
        (C::FrameBg, [0.10, 0.11, 0.16, 1.0]),
        (C::FrameBgHovered, [0.16, 0.18, 0.26, 1.0]),
        (C::FrameBgActive, [0.20, 0.23, 0.32, 1.0]),
        (C::CheckMark, [0.82, 0.88, 1.0, 1.0]),
        (C::ScrollbarBg, [0.05, 0.06, 0.08, 0.6]),
        (C::ScrollbarGrab, [0.30, 0.28, 0.22, 0.8]),
        (C::ScrollbarGrabHovered, [0.42, 0.38, 0.28, 0.9]),
        (C::ScrollbarGrabActive, [0.55, 0.48, 0.32, 1.0]),
    ] {
        style[c] = v;
    }
    style.window_rounding = 0.0;
    style.child_rounding = 0.0;
    style.frame_rounding = 2.0;
    style.window_padding = [14.0, 12.0];
    style.item_spacing = [8.0, 6.0];
    style.window_title_align = [0.5, 0.5];
}

#[cfg(test)]
#[path = "ui_render_test.rs"]
mod render_test;
