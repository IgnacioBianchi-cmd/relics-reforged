//! El cursor del mouse del juego, para dibujarlo en la forja.
//!
//! Con la forja abierta, el juego ve el mouse quieto (ver [`input_block`](crate::input_block)) y
//! al rato esconde el cursor de Windows; el de la forja lo dibuja la DLL. Es la flecha que trae
//! `nightreign.exe` como recurso (grupo de cursores 101: 32x32, 32 bits con alfa, punta en 0,0):
//! se lee del ejecutable ya cargado, así que el mod no reparte imágenes del juego.

use std::ffi::c_void;

/// Imagen RGBA del cursor y su punto activo (la punta), en píxeles.
pub struct CursorImage {
    pub width: u32,
    pub height: u32,
    pub hotspot: [u32; 2],
    pub rgba: Vec<u8>,
}

#[link(name = "kernel32")]
extern "system" {
    fn FindResourceW(module: *mut c_void, name: *const u16, kind: *const u16) -> *mut c_void;
    fn LoadResource(module: *mut c_void, res: *mut c_void) -> *mut c_void;
    fn LockResource(data: *mut c_void) -> *const u8;
    fn SizeofResource(module: *mut c_void, res: *mut c_void) -> u32;
}

#[link(name = "user32")]
extern "system" {
    fn GetCursorInfo(info: *mut CursorInfo) -> i32;
    fn GetSystemMetrics(index: i32) -> i32;
}

#[repr(C)]
struct CursorInfo {
    size: u32,
    flags: u32,
    cursor: *mut c_void,
    pos: [i32; 2],
}

const RT_CURSOR: u16 = 1;
const RT_GROUP_CURSOR: u16 = 12;
/// Grupo de cursores del juego (`LoadCursorW(exe, 101)`).
const GAME_CURSOR_GROUP: u16 = 101;

/// Un recurso del ejecutable del juego, por tipo e ID numéricos.
fn resource(kind: u16, id: u16) -> Option<&'static [u8]> {
    let module = crate::win::main_module_base() as *mut c_void;
    // SAFETY: MAKEINTRESOURCE (IDs numéricos como punteros); los recursos de un módulo cargado
    // quedan en memoria mientras el módulo exista, y el ejecutable no se descarga.
    unsafe {
        let res = FindResourceW(
            module,
            id as usize as *const u16,
            kind as usize as *const u16,
        );
        if res.is_null() {
            return None;
        }
        let size = SizeofResource(module, res) as usize;
        let data = LockResource(LoadResource(module, res));
        (!data.is_null() && size > 0).then(|| std::slice::from_raw_parts(data, size))
    }
}

/// La flecha del juego, leída del ejecutable.
pub fn game_cursor() -> Result<CursorImage, String> {
    // El grupo dice qué imágenes hay (ancho, alto, bits e ID); se toma la de 32 bits más grande.
    let group = resource(RT_GROUP_CURSOR, GAME_CURSOR_GROUP)
        .ok_or("el juego no tiene el grupo de cursores 101")?;
    let u16_at = |b: &[u8], o: usize| b.get(o..o + 2).map(|s| u16::from_le_bytes([s[0], s[1]]));
    let count = u16_at(group, 4).unwrap_or(0) as usize;
    let id = (0..count)
        .filter_map(|i| {
            let e = 6 + i * 14;
            Some((
                u16_at(group, e)?,
                u16_at(group, e + 6)?,
                u16_at(group, e + 12)?,
            ))
        })
        .filter(|&(_, bits, _)| bits == 32)
        .max_by_key(|&(w, _, _)| w)
        .map(|(_, _, id)| id)
        .ok_or("el grupo de cursores no tiene imágenes de 32 bits")?;
    let data = resource(RT_CURSOR, id).ok_or(format!("falta el cursor {id}"))?;
    parse_cursor(data)
}

/// Un recurso RT_CURSOR: punto activo (2 × u16) y un DIB de 32 bits (BITMAPINFOHEADER, alto
/// doble por la máscara AND, filas de abajo hacia arriba en BGRA).
fn parse_cursor(data: &[u8]) -> Result<CursorImage, String> {
    let u16_at = |o: usize| data.get(o..o + 2).map(|s| u16::from_le_bytes([s[0], s[1]]));
    let i32_at = |o: usize| {
        data.get(o..o + 4)
            .map(|s| i32::from_le_bytes(s.try_into().unwrap()))
    };
    let bad = || "cursor con un formato que no conozco".to_string();
    let (hx, hy) = (u16_at(0).ok_or_else(bad)?, u16_at(2).ok_or_else(bad)?);
    let header = i32_at(4).ok_or_else(bad)? as usize;
    let width = i32_at(8).ok_or_else(bad)?;
    let height = i32_at(12).ok_or_else(bad)? / 2;
    let bits = u16_at(18).ok_or_else(bad)?;
    let compression = i32_at(20).ok_or_else(bad)?;
    if header < 40 || bits != 32 || compression != 0 || !(1..=256).contains(&width) {
        return Err(bad());
    }
    if !(1..=256).contains(&height) {
        return Err(bad());
    }
    let (w, h) = (width as usize, height as usize);
    let pixels = data
        .get(4 + header..4 + header + w * h * 4)
        .ok_or_else(bad)?;
    let mut rgba = Vec::with_capacity(w * h * 4);
    for row in (0..h).rev() {
        for p in pixels[row * w * 4..(row + 1) * w * 4].as_chunks::<4>().0 {
            rgba.extend_from_slice(&[p[2], p[1], p[0], p[3]]);
        }
    }
    if rgba.as_chunks::<4>().0.iter().all(|p| p[3] == 0) {
        return Err("cursor sin canal alfa".into());
    }
    Ok(CursorImage {
        width: w as u32,
        height: h as u32,
        hotspot: [hx as u32, hy as u32],
        rgba,
    })
}

/// Tamaño de los cursores de Windows en píxeles (32 al 100 %; más con escalado o con el tamaño
/// de puntero de accesibilidad). El de la forja se dibuja de ese tamaño, como el del juego.
pub fn system_size() -> f32 {
    const SM_CXCURSOR: i32 = 13;
    // SAFETY: función de user32 sin efectos.
    let n = unsafe { GetSystemMetrics(SM_CXCURSOR) };
    if n > 0 {
        n as f32
    } else {
        32.0
    }
}

/// Si el cursor de Windows se ve (`None` si no se pudo saber).
pub fn windows_cursor_showing() -> Option<bool> {
    let mut info = CursorInfo {
        size: std::mem::size_of::<CursorInfo>() as u32,
        flags: 0,
        cursor: std::ptr::null_mut(),
        pos: [0; 2],
    };
    // SAFETY: estructura nuestra con `size` inicializado.
    (unsafe { GetCursorInfo(&mut info) } != 0).then_some(info.flags & 1 != 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_32_bit_cursor() {
        // 2x2: hotspot (1, 0); fila de abajo primero, en BGRA.
        let mut data = vec![1, 0, 0, 0];
        let mut header = [0u8; 40];
        header[0..4].copy_from_slice(&40i32.to_le_bytes());
        header[4..8].copy_from_slice(&2i32.to_le_bytes());
        header[8..12].copy_from_slice(&4i32.to_le_bytes());
        header[12..14].copy_from_slice(&1u16.to_le_bytes());
        header[14..16].copy_from_slice(&32u16.to_le_bytes());
        data.extend_from_slice(&header);
        // Abajo: azul opaco, transparente. Arriba: rojo opaco, verde a medias.
        data.extend_from_slice(&[255, 0, 0, 255, 0, 0, 0, 0]);
        data.extend_from_slice(&[0, 0, 255, 255, 0, 255, 0, 128]);
        data.extend_from_slice(&[0; 8]); // máscara AND
        let c = parse_cursor(&data).unwrap();
        assert_eq!((c.width, c.height, c.hotspot), (2, 2, [1, 0]));
        assert_eq!(
            c.rgba,
            [255, 0, 0, 255, 0, 255, 0, 128, 0, 0, 255, 255, 0, 0, 0, 0]
        );
    }

    #[test]
    fn rejects_short_data() {
        assert!(parse_cursor(&[0; 10]).is_err());
    }
}
