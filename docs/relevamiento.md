# Relics Reforged — Relevamiento (fase 0)

Fecha: 2026-11-03 · Juego: `nightreign.exe` del 2026-07-02 · regulation.bin del 2026-03-31

## Entorno

| Cosa | Estado |
|---|---|
| Juego | `B:\SteamLibrary\steamapps\common\ELDEN RING NIGHTREIGN\Game` |
| Save | `%APPDATA%\Nightreign\<steamid>\NR0000.sl2` (19,5 MB, 14 entradas BND4) |
| Seamless Co-op | No está instalado en la carpeta del juego |
| Cheat Engine | Instalado |
| Smithbox 2.2.6 | `herramientas\Smithbox-2.2.6` (hash verificado). Proyecto en `smithbox-project` |
| Python 3.13, git, Node, .NET, Java | Instalados |
| Rust 1.99.1 (MSVC) + Build Tools 2022, me3 v0.13.0 | Instalados (2026-11-03) |
| Ghidra, x64dbg, ReClass.NET | **No instalados** |

## Estructura de la carpeta

| Ruta | Contenido |
|---|---|
| `docs/` | Este documento |
| `tools/` | Scripts del relevamiento (ver abajo) |
| `data/export/` | CSV exportados de Smithbox: `AttachEffectParam`, `AttachEffectTableParam`, `EquipParamAntique` |
| `data/save/relics.json` | Las reliquias de tu save, decodificadas |
| `herramientas/`, `smithbox-project/` | Smithbox y su proyecto (no van a git) |

| Script | Para qué |
|---|---|
| `tools/decrypt_sl2.ps1` | Desencripta un `.sl2` usando solo .NET |
| `tools/relic_survey.py` | Extrae las reliquias de `USERDATA_00` → `relics.json` |
| `tools/validate_relics.py` | Valida reliquias contra las tablas de los params |
| `tools/find_sort_key.py` | Encontró la regla de orden de los efectos |
| `tools/pool_analysis.py` | Clasifica reliquias aleatorias y fijas y compara pools |
| `tools/order_check.py` | Análisis inicial del orden (superado por `find_sort_key.py`) |

## Formato del save (verificado)

- `.sl2` = contenedor BND4; cada entrada va cifrada con AES-128-CBC (IV = primeros 16 bytes).
- Las reliquias viven en `USERDATA_00`, en registros de 80 bytes intercalados con registros chicos de otros ítems.

| Offset | Tipo | Contenido |
|---|---|---|
| +0 | u32 | ID único de la reliquia (byte alto 0xC0) |
| +4, +8 | u32 | item_id \| 0x80000000 (= fila de `EquipParamAntique`; repetido, siempre igual) |
| +12 | u32 | 0xFFFFFFFF |
| +16 | 4 × u32 | **Efectos** (0xFFFFFFFF = vacío). El 4º nunca se usa |
| +32 | 24 bytes | Casi constante; en +36 hay un valor distinto en 2 reliquias (significado desconocido) |
| +56 | 4 × u32 | **Maldiciones, emparejadas por índice con su efecto** |
| +72 | 8 bytes | Siempre cero |

### Identidad de una reliquia entre sesiones

- **El ID `0xC08000NN` NO es estable**: al reescribirse el save, las 144 reliquias que quedaron cambiaron de ID (parece un índice de slot, no un identificador permanente).
- **El `sort_key` (u16 en el índice de orden, ver `relic_survey.py`) SÍ es estable**: se conservó en las 144.
  → La marca de "forjada" se indexa por `sort_key` (verificando también item y efectos).

### Murk en el save

- Es un u32 en `USERDATA_00`, rodeado por bytes fijos:
  `00 00 05 00 00 00 00 02 3D 01 00 00 00 00 00 00 [MURK u32] 00 00 00 00 00 00 00 00 FF FF 00 00`
- Su offset cambia (0x11998 → 0x10E18) porque el inventario de reliquias, que va antes, se compacta al vender.

### Sesión de Cheat Engine 1 (2026-11-03)

- Juego 1.3.3.0 lanzado con me3 (`nightreign-default`); me3 fuerza `Menu.IsEnableOnlineMode=false`.
- Murk 10140 → 10840 → 11190: 5 direcciones. Cuatro son copias que la UI reescribe seguido:
  - `mov [rdi+13D8],eax` (8142 escrituras)
  - `mov [rbx+2FC],edi` (6501)
  - `mov [rbx+2F8],eax` (44)
  - `mov [rcx],rax` (44, en la misma estructura que las dos anteriores, a +0x174)
- La 5ª estaba en otra zona de memoria (candidata a ser la real). **Poner un breakpoint de escritura ahí hizo crashear el juego**: `0xC0000005` en un módulo desconocido, consistente con el anti-debug del juego contra el VEH de Cheat Engine.
  → Seguir **sin debugger**: búsqueda por patrones de bytes y pointer scan.

### Sesión de Cheat Engine 2 (2026-11-03): datos vivos y punteros

- Después de cargar la partida, en memoria hay **3 copias** del murk y de cada reliquia:
  - **A = dato vivo.** El murk y las reliquias están en estructuras separadas y la reliquia siguiente no es contigua.
  - **B y C = buffers del save.** Mismo formato que el archivo (reliquias contiguas, distancia reliquia→murk ≈ la del archivo). Se liberan o reutilizan en algún momento.
- **El registro de la reliquia en A tiene el mismo layout que en el save**: efectos en +0x10, maldiciones en +0x38.
- Vender una reliquia cambia el murk A en el momento.
- Pointer scan con 2 sesiones comparadas (offset máx. 8192, nivel 5): **227 caminos**. Los más cortos:

| Camino al murk (u32) | Nota |
|---|---|
| `[nightreign.exe+3C078D0] + 0x530` | 1 nivel |
| `[[nightreign.exe+3C078D0] + 0x8] + 0xD0` | **Candidato principal** (¿GameDataMan → PlayerGameData?) |
| `[[nightreign.exe+3C24238] + 0x148] + 0xD0` | |
| `[[[nightreign.exe+3C2A768] + 0xAF0] + 0xA8] + 0xD0` | |

#### Tabla de ítems (equivalente al `CSGaItem` de Elden Ring), verificada

Pointer scan de la reliquia (2 sesiones, offset máx. 65536, nivel 4): 323 caminos. La mayoría sale de `nightreign.exe+3C131C8` y todos se reducen a:

```
objeto(h)   = [ [nightreign.exe+3C131C8] + 0x8 + (h & 0xFFFF) * 8 ]
registro(h) = objeto(h) + 0x8        ← mismo layout de 80 bytes que en el save
```

- `h` = ID de la reliquia (`0xC08000C8` → índice 0xC8).
- Verificado en vivo: índice 0xC8 → `0xC08000C8` e índice 0xC9 → `0xC08000C9`.
- `objeto + 0x0` = vtable dentro de `nightreign.exe` (`7FF61B0A21D0` en la sesión 2).
- Los objetos están contiguos, cada uno ocupa **0x100 bytes**.

#### Sesión 3: verificación tras reiniciar ✔

- Los 3 caminos del murk resuelven a la dirección nueva (`7FF49A03BF30`) con el valor correcto (11190).
- `[[nightreign.exe+3C131C8]+648]+8` → `0xC08000C8` y `+650` → `0xC08000C9`, en direcciones nuevas (`7FF4988C8208`, `…8308`).
- **Los IDs `0xC08000NN` se mantienen dentro de una sesión y al recargar el mismo save.** Cambian cuando el juego reescribe el save (compactación tras vender). La marca de "forjada" sigue yendo por `sort_key`.
- La vtable de los objetos de ítem no cambió entre sesiones (`7FF61B0A21D0`). Igual la DLL tiene que trabajar siempre relativa a la base del módulo.
- **Conclusión:** la DLL puede leer el murk y recorrer el inventario de reliquias con dos punteros estáticos. Fin de la ingeniería inversa necesaria para *leer*.

#### DLL v0 en el juego (2026-11-04) ✔

Primera prueba de `relics_reforged.dll` cargada con `me3/relics-reforged-dev.me3` (save aparte `NR_RelicsReforged.sl2`):

- Detecta 1.3.3.0 por `TimeDateStamp`, carga los params de `data/export` (2079 efectos, 1397 tipos, 1079 tablas) y espera unos 35 s a que la partida esté estable.
- Lee **murk 11190** y **147 reliquias**. Las 147 coinciden **por contenido** (item, efectos y maldiciones en orden) con el save: el `NR_RelicsReforged.sl2` desencriptado tiene exactamente 147 registros.
- Resumen del motor de reglas sobre los datos vivos: **58 aleatorias legales (51 normales + 7 Deep), 0 ilegales, 89 fijas, 0 de tipo desconocido**.
- Las reliquias ocupan los índices **84 a 230 de la tabla de ítems, contiguos**. Los índices 0–83 son otros ítems (no pasan el filtro de forma).

## Escritura (2026-11-04, todo probado en el juego con el save aparte)

Herramientas: los comandos de desarrollo de la DLL (`relics_reforged_cmd.txt`, ver `crates/relics-reforged/src/commands.rs`), el rastreador de escrituras (`tracer.rs`: `PAGE_GUARD` + manejador vectorizado, sin debugger; aguantó una hora con 2 M de lecturas sin problemas) y el desensamblador del volcado (`crates/re-tools`, binario `disasm`).

### Objeto de ítem de una reliquia (0x100 bytes)

| Offset | Contenido |
|---|---|
| +0x00 | vtable (`nr+2C321D0`) |
| +0x08 | registro de 80 bytes, igual al del save |
| +0x5C | lista de hasta 18 **SpEffects** (`passiveSpEffectId_1..3` de cada efecto en orden de slot, después los de cada maldición, sin quitar repetidos) |
| +0xA4 | cantidad de SpEffects de la lista |

- La lista de SpEffects **no está en el save**: el juego la arma al cargar. Es lo que se aplica en la expedición; la interfaz muestra los efectos del registro.
- Regla verificada contra 9 objetos (test `lista_de_sp_effects_coincide_con_el_juego`).

### Murk y efectos: escritura directa ✔

- Escribir el murk en `PlayerGameData + 0xD0` y los efectos/maldiciones/SpEffects en el objeto funciona: la interfaz lo muestra y **el save lo guarda** en el próximo guardado.
- Al recargar, el juego recalcula la lista de SpEffects desde el registro (verificado).

### Borrar una reliquia: `RemoveItem` del juego ✔

Rastreo de una venta: lo único que se escribe en el objeto es su destrucción (los ítems tienen **conteo de referencias**; el objeto se libera al soltar la última). La cadena que lo suelta es la del inventario:

| Función | Qué hace |
|---|---|
| `nr+7E91A0` | vender desde el menú (llama a la siguiente y después suma el murk) |
| `nr+7EAB30` | quitar N de la selección del menú (`[+0x50]` índice, `[+0x54]` handle) |
| **`nr+1F06B0`** | **`RemoveItem(EquipGameData*, índice, delta, flag)`**: la que usa el mod, con delta -1 y flag 0 |
| `nr+1F3E90` | resta la cantidad (`nr+1F4FF0`); si llega a 0 desequipa (`nr+1F1540`) y borra la entrada (`nr+1F6410`) |
| `nr+754050` → `nr+6C1E60` → `nr+69FAF0` | suelta la referencia del handle; en 0 destruye y libera el objeto |
| `nr+7EA470` | quitar N por **ID de ítem** (borra la primera entrada de ese tipo: **no sirve** para reliquias) |
| `nr+7EABC0` | devuelve EquipGameData = `[[nr+3C078D0]+8] + 0x1D8` |

Inventario = EquipGameData + 0x1C8 (= PlayerGameData + 0x3A0):

| Campo | Contenido |
|---|---|
| `[+0x1C]` | cantidad de índices que van al array de `[+0x40]`; el resto va al de `[+0x30]` (índice − `[+0x1C]`) |
| `[+0x70]` | último índice válido |
| entrada (20 bytes) | +0 handle (0 = vacía), +4 item\|0x80000000, +8 cantidad, +0xC número de orden, +0x10 flag |

Resultado: la reliquia desaparece de la tabla de ítems y del inventario, el menú muestra el contador correcto y, **después de un guardado real** (volver al título), el save tampoco la tiene. Un guardado que el juego hizo poco después del borrado todavía la tenía: el juego guarda una foto armada antes. Como la forja cambia todo en un mismo frame, cualquier guardado posterior la toma entera o no la toma: **no hace falta pedir un guardado**.

### Hilo principal ✔

Perfilador por muestreo (`profiler.rs`, comando `profile`): el hilo que arranca en el punto de entrada (`nr+26916BC`) es el principal, y es el que lee el inventario en cada frame.

| Dirección | Qué es |
|---|---|
| `nr+DCB340` | ciclo principal (WinMain) |
| `nr+DCB37F` | `call nr+F2F640`, una vez por frame: **acá va el gancho** |
| `nr+F2F640` | un frame entero (sin argumentos; incrementa el contador `nr+3C2C24C`) |

`mainthread.rs` cambia los 4 bytes del desplazamiento de esa llamada por un código propio, reservado a menos de 2 GB, que guarda rcx/rdx/r8/r9/xmm0-3, corre la cola de trabajos del mod y salta a `nr+F2F640`. Probado: 60 frames por segundo, estable.

### Guardado: lo que NO hay que llamar ⚠

Rastreo de lecturas (`watchr`) al volver al título: el save se arma en `nr+69F560` (un ítem: handle, ID y 0x48 bytes del registro) ← `nr+20D210` ← `nr+2014A0` (datos de partida desde PlayerGameData) ← `nr+6B97D0` (serializar en un buffer; GameMan = `[nr+3C13258]`).

**`nr+6AF930` NO es "guardar ya".** Es "foto en memoria / restaurar foto": si `GameMan+0xDA8` está vacío, serializa la partida ahí; si ya hay una foto, **la carga** (`nr+6B24A0` lee desde el buffer). La llamamos el 2026-11-04 y cargó un personaje por defecto (Wylder, tutoriales, cinemática del DLC, 9.999.999 de runas) encima del save de prueba, y el guardado siguiente dejó el resumen del perfil (USERDATA_10) en blanco. Se recuperó con un respaldo. No usar.

### Forja completa ✔ (2026-11-04)

`forge C08000B9 3 C08000C9 3 C08000E0 C08000AA C0800054`: la Grand Burning Scene pasó de Giants' Flame · Fire Attack +1 · Frost Resistance a Giants' Flame · **Cooldown Reduction +3** · Fire Attack +1 (el juego reordena solo); 145 → 141 reliquias; murk 11.840 → 1.840. Después de volver al título, el save tiene exactamente eso en la sección principal y el perfil intacto. El save conserva además una copia vieja del bloque de reliquias en otra zona de USERDATA_00, que el juego ignora al cargar.

### Reliquias bloqueadas (favoritas, equipadas, presets, recipientes) ✔

Encontrado con `snap` (diferencias de memoria antes y después de cada acción en el menú), `find` y `ptrs`.

| Qué | Dónde |
|---|---|
| Favorita | byte bajo de `+0x10` de la entrada de inventario (los bytes altos cambian entre sesiones: no usarlos) |
| Equipada ahora | `pgd+0x2F4`: 6 handles del recipiente equipado (`+0x374`: sus tipos de reliquia) |
| Contenedor de recipientes y presets | `[pgd+0x6F8]` → `+0x00` asignador (`nr+39B8008`), `+0x08` cabeza de un `std::map`, `+0x10` cantidad de recipientes; `+0x18` asignador, `+0x28` cantidad de presets, `+0x30…` presets de 0x50 bytes |
| Nodo del `std::map` (0x40) | izquierda, padre, derecha, color, esNulo (`+0x19`), ID del recipiente (`+0x1C`), 6 handles desde `+0x24` |
| Preset (0x50) | `+0x00` marcas, `+0x04` nombre en UTF-16 (hasta 20 caracteres), `+0x2C` recipiente (-1 = preset vacío), `+0x30` 6 handles, `+0x48` FILETIME (relevado el 2026-11-14 leyendo la memoria: presets "Evergaol", "Default" y "Meta") |
| Slot vacío | handle `0` en los equipados, los recipientes y los presets; en los equipados, además, el tipo de `+0x374` en `FFFFFFFF` |

- **Trampa:** en dos sesiones el contenedor quedó en memoria justo después de PlayerGameData (`pgd+0x168E0`) y parecía parte de él. No lo es: siempre se llega por `[pgd+0x6F8]`.
- **Trampa:** desde `pgd+0x8FC` hay una lista con **todas** las reliquias (registros de 20 bytes; ¿orden de adquisición o "nueva"?). No indica uso: no se mira.
- **ASLR:** la base de `nightreign.exe` cambió por primera vez (de `0x7FF618470000` a `0x7FF6E63A0000`). Todo se calcula relativo a la base, así que no afecta, pero las búsquedas manuales tienen que usar la base del log.
- Regla de `forge`: los sacrificios no pueden ser favoritos ni aparecer en esos lugares; la receptora sí. Si el contenedor no tiene la forma esperada o el árbol no tiene la cantidad de nodos que dice, la reliquia se da por bloqueada.
- **Donante favorita o en uso** (2026-11-14): se permite, con aviso en el menú. Después de `RemoveItem` (que desequipa), `Game::clear_references` deja vacíos los slots equipados, presets y recipientes que todavía tengan su handle: si no, apuntarían a un handle que el juego puede darle a otra reliquia. Si no se puede leer dónde está en uso, la donante tampoco se puede usar.
  - Probado el 2026-11-16 con una donante guardada en un recipiente (`C0800098`, slot 3 del recipiente `0x1F41`): forja hecha ("The donor was removed from: vessel"). En el save que el juego escribió 16 s después (184 reliquias, 4 menos), el registro del recipiente quedó `1F41 C08000BC C08000A5 00000000 0 0 C08000C2`. La copia vieja del bloque (desplazada `+0xB7060`, que el juego ignora) conserva el handle, igual que con los sacrificios, que no estaban en uso.
  - Falta: una donante equipada y en un preset, y recargar la partida.
- Probado el 2026-11-04: 66 de 141 reliquias bloqueadas; rechazos por favorita, por preset + recipiente y por recipiente solo.
- En el save, recipientes y presets están en USERDATA_00 con otro formato (recipiente: ID + 6 handles, 0x1C bytes; desde ~`0x1c090`).

### Params desde `regulation.bin` ✔ (2026-11-04)

- `regulation.bin` (carpeta `Game`) = AES-256-CBC (IV = primeros 16 bytes) → DCX con **ZSTD** → BND4 → un PARAM por tabla. La clave es la `NR_REGULATION_KEY` de Andre.SoulsFormats (Smithbox), guardada como texto hex en el heap de strings de la DLL.
- PARAM: cantidad de filas en `+0x0A`, índice de filas desde `+0x40` (0x18 c/u: ID, 0, offset de datos u64, offset de nombre u64). Offsets de campos de los paramdefs de Smithbox (`Assets/PARAM/NR/Defs`): ver `crates/relic-rules/src/regulation.rs`.
- Test `regulation_coincide_con_los_csv`: efectos, tipos y tablas idénticos a los CSV exportados.
- En memoria hay dos copias de los params (la regulación descomprimida y otra), sin un puntero estático cómodo: por eso se lee del disco.

### Nombres desde los textos del juego (FMG) ✔ (2026-11-04)

- Los FMG cargados están en un array con firma propia: `[X] = X` (puntero a sí mismo), `[X+8]` = cantidad de categorías (0x206), y desde `X+0x10` un puntero a FMG (o 0) por categoría. El de nombres de efectos está en la categoría 44.
- No hay puntero estático (`nr+3C078F8` pareció serlo en una sesión por la tolerancia de 64 KB de `ptrs`, pero no lo es). El array queda a ~2,5 MB de PlayerGameData: se busca la firma en ±64 MB de PlayerGameData y, si no aparece, en toda la memoria.
- FMG en memoria = archivo versión 2 (`00 00 02 00`, tamaño, `01`, grupos, textos), salvo que `+0x18` (tabla de textos) pasa a ser una dirección; los offsets de cada texto siguen relativos.
- Nombres de efectos por `attachTextId` (`AttachEffectParam+0x1C`), de reliquias por ID de `EquipParamAntique`. Se combinan los FMG que cubren muchos IDs, cuyos textos son mayormente de esos IDs y cortos; los saltos de línea se reemplazan por espacios.
- Resultado: 2066/2079 efectos (4 FMG) y 849/1397 reliquias (2 FMG; las demás son filas sin uso). Salen en el idioma del juego del jugador.

### Detección de Relic Rites ✔ (2026-11-05)

- **Trampa:** las fotos de globales (`dumpdata` + `tools/diff_globals.py`) dieron `nr+46F92F8` = 0x100 "con el menú abierto" en 5 de 5 fotos, pero cambia frame a frame (el aviso parpadeaba). Con varias fotos seguidas y espaciadas por estado no quedó ninguna marca limpia; lo que cambia son buffers con nombres de recursos (`MENU_ItemIcon_…`, `KG_Key_…`, `cs_c6000`). Ver `tools/globals_text.py`.
- El perfilador (`tools/profile_diff.py`) tampoco alcanza: el código del menú ocupa muy poco tiempo.
- **Lo que funcionó:** `watchr` sobre una reliquia con el menú abierto mostró lecturas nuevas desde `nr+920610`, que está en la vtable de **`CS::AntiqueEquipDialog`** (`nr+2C4B078`, 50 métodos; RTTI con `tools/vtable_class.py`). "Antique" = reliquia en el código del juego.
- `relic_menu.rs` reemplaza los 50 punteros de la vtable por un código que suma 1 a un contador y salta al original; Relic Rites está abierto si el contador cambió en los últimos 300 ms. Verifica el COL de RTTI (`nr+3354BB8`) y el método 42 antes de tocar nada.
- Probado: fuera de Relic Rites no aparece nada y F7 no hace nada; dentro aparece "[F7] Forge relics" fijo y F7 abre la forja.

### Menú de forja ✔ (2026-11-05)

- Diseño parecido a Relic Rites: a la izquierda la selección (receptora, donante, sacrificios, resultado) y a la derecha la lista del paso actual. Cada reliquia es una fila con el nombre, sus marcas (`[forged N]` en dorado, `[in use: ...]` en rojo) y un efecto por línea (los largos bajan de línea con `wrap_text`, porque `add_text` de imgui-rs no corta solo); un rombo indica el color de la escena (`relicColor`: 0 Burning rojo, 1 Drizzly azul, 2 Luminous amarillo, 3 Tranquil verde).
- Tema oscuro con bordes dorados (`apply_theme`) y Palatino de Windows (`pala.ttf` / `palab.ttf`, con Georgia de respaldo), cargadas en `ImguiRenderLoop::initialize`: hudhook lo llama antes de armar el atlas de fuentes. `FontId` es un puntero crudo: se envuelve (`TitleFont`) para que `Menu` siga siendo `Send + Sync`.
- La vista previa resalta en dorado el efecto transferido. El texto de `forge?` (comandos) trae un efecto por línea con el prefijo `EFFECT_LINE` (`- `). `effect_text` arma el texto del efecto con su maldición igual en la lista y en la vista previa.
- Los recipientes de los bloqueos se muestran sin su ID interno ("vessel", no "vessel 0xBB9"); el comando `locks` sigue mostrando el ID.
- **Pantalla completa** (2026-11-05): el menú tapa Relic Rites salvo su encabezado (y = 118 a 1080p), con "/ Forge Relics" al lado de "Relic Rites" y su propia barra de controles ("F7:Back", "Esc:Back"; Esc no cierra mientras se escribe en el filtro). Los márgenes copian los paneles del juego; las medidas salen de capturas a 1920x1080 y escalan con el alto.

- **Estilo del juego** (2026-11-05): los paneles usan sprites de Relic Rites (`MENU_In_bg_05` de fondo, `MENU_In_Line_02` arriba, `MENU_In_Line_00` bajo los títulos) en vez de bordes de ImGui, con margen interno de 20x16. El fondo general es 86-90% opaco; los paneles, más (tapan Relic Rites). Barra de abajo: Q (volver a Relic Rites), R (refrescar), C (empezar de nuevo); F7 y Esc también vuelven. Arriba de la lista: búsqueda, 4 (filtro) y 5 (orden: encontrado, nombre, color, tamaño).
- **Filtro** (tecla 4): ocupa el panel izquierdo, como en el juego. Se marca lo que se quiere ver (Favorites; Red/Blue/Yellow/Green; Small/Medium/Large; Relic/Depths Relic); en cada grupo, sin nada marcado pasa todo. Q lo cierra y 1 lo limpia.
- **Filtro por efecto** ✔ (2026-11-05), como "Select Effect" del juego: hasta 3 condiciones; cada una es una lista de grupos o familias de efectos (la reliquia cumple si tiene alguno) y tienen que cumplirse todas las que no están vacías.
  - `AttachEffectFilterCategoryParam` (fila 0x08: texto, orden): 4 categorías (General, Character-specific, Armament-specific y una más).
  - `AttachEffectFilterSubCategoryParam` (fila 0x20: texto, categoría, orden, flag de evento): los grupos (Attributes, Wylder, Dagger...). Algunos tienen flag de evento (DLC); el mod los muestra todos.
  - `AttachEffectFilterParam` (fila 0x14: +4 texto, +8 grupo, +0xC orden, +0x10 flag): 426 familias. Cada efecto apunta a la suya con `AttachEffectParam.attachFilterParamId` (offset 0x38); las variantes +1, +2... comparten familia. El juego tiene una referencia rota (6633200).
  - Textos: las familias usan los nombres de efectos (el mismo FMG); categorías y grupos, los textos de menú (FMG 200, y 504 del DLC). En el array de FMG en memoria, la posición es el ID del FMG.

### Teclado y mouse del juego bloqueados con la forja abierta ✔ (2026-11-05)

- El juego lee teclado y mouse con **DirectInput 8** (`DirectInput8Create` en el ejecutable), no con mensajes de ventana: el filtro de mensajes de hudhook no alcanzaba y las teclas de la forja también le llegaban a Relic Rites (el 4 abría su filtro; el 2 y el 3 marcan favoritas y guardan presets).
- Mouse: con la forja abierta, un clic equipaba reliquias en Relic Rites y el clic derecho lo cerraba. El juego lee los botones con el **mouse de DirectInput, que tiene otra vtable** que el teclado: ahora la DLL crea un teclado y un mouse propios y reemplaza las dos (log: "2 vtable(s)"). Probado: con la forja abierta, el juego hizo ~1 lectura de mouse por frame y ningún clic llega a Relic Rites.
- La posición del cursor el juego la lee con `GetCursorPos` (~3 por frame) y el teclado también con `GetKeyboardState` (~2 por frame). La DLL reemplaza esas dos y `GetKeyState` en la tabla de importaciones de `nightreign.exe` (solo afecta al juego; hudhook usa las suyas): con la forja abierta el cursor queda quieto (antes, pasar el mouse por un slot lo seleccionaba) y las teclas sueltas. El juego no saca mensajes con el `PeekMessageW` de su tabla de importaciones (0 en la prueba), y `GetKeyState` no lo consultó para el mouse. Al cerrar la forja, el log dice cuánto se le ocultó de cada cosa.
- `input_block.rs` crea un teclado propio para conseguir la vtable de los dispositivos de `dinput8.dll` (la comparten todos, también los del juego) y reemplaza `GetDeviceState` (9) y `GetDeviceData` (10), en la variante ANSI y la Unicode. Con la forja abierta llaman al original y después devuelven "nada apretado" y "sin eventos". Al cerrar sigue bloqueando hasta que se suelten todas las teclas (o 1,5 s), para que la Q con la que se cierra no le llegue al juego.
- Probado: con la forja abierta Relic Rites no se mueve con ninguna tecla, y Q vuelve a Relic Rites sin cerrarlo.
- Cursor (2026-11-21): con la forja abierta y el mouse "quieto" para el juego, el juego esconde el cursor de Windows a los pocos segundos y no lo vuelve a mostrar hasta salir de Relic Rites. A un jugador tampoco se le veía la flecha de ImGui (`mouse_draw_cursor`), aunque los clics andaban. Ahora la forja dibuja la flecha del juego: `nightreign.exe` la trae como recurso (`RT_GROUP_CURSOR` 101 → `RT_CURSOR` 1: 32x32, 32 bits con alfa, punta en 0,0; importa `LoadCursorW`, `SetCursor`, `ShowCursor`, `ClipCursor` y `SetCursorPos`). Ver `cursor.rs`. El log anota cuándo el cursor de Windows se ve o se esconde con la forja abierta. Los `MENU_*_Cursor_*` del atlas del menú son marcos de selección, no el puntero (`cargo run -p nr-assets --example sprites -- <Game> cursor`).

### Mando (2026-11-06)

- Importaciones de entrada de `nightreign.exe`: `XINPUT1_4.dll` por ordinal (#2 `XInputGetState`, #3 `XInputSetState`), `DINPUT8.dll` (`DirectInput8Create`) y `SETUPAPI.dll`. No usa Raw Input ni Windows.Gaming.Input. Tiene además las cadenas `libScePad_x64.dll` (`scePadInit`, `scePadReadState`...; la DLL no viene con el juego), `SteamInput006`, y `IG_`, `VID_%4X`, `PID_%4X` con `\\.\root\cimv2`: el chequeo típico (WMI) para no tomar por DirectInput un mando que ya es de XInput.
- **Probado (2026-11-06) con un mando de PlayStation configurado en Steam y el juego lanzado con me3:** el juego muestra los glifos de PlayStation; R3 guarda un preset en Relic Rites; L2, R2 y Share/Create no hacen nada ahí. Con el mando en uso, el log dio **0 lecturas por XInput y 0 de joystick por DirectInput** (y DirectInput siguió con 2 vtables: no se creó un joystick). Tampoco lo abrió como HID con su `CreateFileW` (`hid.rs` engancha `CreateFileW`, `ReadFile`, `GetOverlappedResult` y `CloseHandle` por si algún caso lo usa; no apareció ninguna ruta `\\?\hid`).
- **Lo lee por Steam Input** (confirmado con `input_diag`, contadores en la vtable de `SteamInput006`, 10 s de juego): `RunFrame` (3) 120/s, `GetDigitalActionData` (17) 840/s = 14 acciones por frame, `GetAnalogActionData` (21) 240/s = 4 por frame, `GetDigitalActionOrigins` (18) y `GetAnalogActionOrigins` (22) para los glifos, `TriggerVibration` (30), `GetInputTypeForHandle` (37) y una vez por segundo `GetConnectedControllers` (6) y `GetActiveActionSetLayers` (15). 14 + 4 = los botones y los sticks y gatillos de un mando. En el proceso están `steamclient64.dll`, `gameoverlayrenderer64.dll` y `HID.DLL`; `XInputGetState` de `xinput1_4.dll` no ve ningún mando.
- `steam_input.rs` reemplaza los métodos 17 y 21: guarda cada resultado para la forja y, si hay que bloquear, se lo da suelto al juego. Qué botón es cada acción sale de comparar sus orígenes (`GetDigitalActionOrigins`) con `GetActionOriginFromXboxOrigin` (42) de cada botón de Xbox (`EXboxOrigin`: A 0, B 1, X 2, Y 3, LB 4, RB 5, Menu 6, View 7, gatillos 8-11, stick izquierdo 12-17, derecho 18-23, D-pad 24-27). El tipo de mando, de `GetInputTypeForHandle` (PS4 5, PS3 12, PS5 13). MSVC devuelve las estructuras de un método virtual por puntero oculto (después de `this`): el gancho lo verifica antes de tocar el resultado (log: "resultado por puntero"). El log anota a qué botones quedó cada acción.
- **Probado ✔ (2026-11-06)** con el mando de PlayStation: R2 abre la forja, se navega y se forja con el mando, y el juego no lo ve con la forja abierta. El juego usa un solo set de acciones (`0x1`) con las acciones numeradas en orden: digitales 1-4 D-pad (arriba, abajo, izquierda, derecha), 5 triángulo, 6 cruz, 7 cuadrado, 8 círculo, 9 Options, 10 touchpad/Create (orígenes 74, 67, 60: no corresponde a ningún botón de Xbox), 11 L1, 12 R1, 13 L3, 14 R3; analógicas 1 stick izquierdo, 2 stick derecho, 3 L2, 4 R2.
- XInput (mandos de Xbox o los que Steam Input presente como uno): `pad.rs` reemplaza la entrada #2 de la tabla de importaciones; con la forja abierta (y al cerrarla, hasta que se suelte todo) el juego recibe el mando suelto con el mismo número de paquete. La forja lee con el `XInputGetState` original; un mando desconectado tarda en responder, así que se busca cada 2 s.
- DirectInput: el teclado y el mouse tienen vtables distintas, así que el joystick seguramente también. `input_block` engancha la del primer mando conectado al arrancar y además `IDirectInput8::CreateDevice` (índice 3, en la interfaz ANSI y en la Unicode), para enganchar la vtable de cualquier dispositivo que cree el juego después. Las lecturas de `DIJOYSTATE` (80 bytes) o `DIJOYSTATE2` (272) van a `pad::joystick_read`: guarda una copia para la forja y, con la forja abierta, le devuelve al juego la última lectura sin nada apretado, con los botones en cero y el POV centrado (ponerla toda en cero sería un stick apretado a fondo). El rango de los ejes sale de `GetProperty(DIPROP_RANGE)` (índice 5) del eje X.
- Botones de DualShock 4 / DualSense por DirectInput: 0 cuadrado, 1 cruz, 2 círculo, 3 triángulo, 4 L1, 5 R1, 6 L2, 7 R2, 8 Share/Create, 9 Options, 10 L3, 11 R3, 12 PS, 13 touchpad. Se supone que un joystick de DirectInput es de PlayStation.
- El log dice al cerrar la forja cuántas lecturas de mando hizo el juego por cada camino (XInput, joystick, reportes HID), y anota la primera vez que el juego lee DirectInput de cada forma (función y tamaño).
- Glifos del mando en `SB_KG_0` del atlas del menú: los botones de la derecha son `KG_R_D` (A), `KG_R_R` (B), `KG_R_L` (X), `KG_R_U` (Y); `KG_L_*` el D-pad, `KG_L1/R1` los bumpers, `KG_L2/R2` los gatillos, `KG_L3/R3` los sticks, `KG_Back` (View) y `KG_Start` (Menu). Hay variantes `KG_XboxSeries_*`, `KG_PS4_*` y `KG_PS5_*`.
- La navegación de ImGui no se usa: con paneles y listas que se desplazan dentro de ventanas hijas, `NavFlattened` (beta) no puntúa bien los elementos recortados. El cursor es propio (`Nav` en `ui.rs`).
- Con el mando de PlayStation, la barra de Relic Rites en español (slots) termina igual que con teclado (x ≈ 1310 a 1080p): el botón de la forja va en el mismo lugar.

### Seamless Co-op ✔ (2026-11-05)

- Probado con Seamless Co-op 1.1.3 (`nrsc.dll`) y me3: la forja funciona y persiste.
- Perfil `me3/relics-reforged-seamless.me3`. Seamless necesita **`load_early = true`** en me3; sin eso se cierra con "Method SignIn is not available... make sure seamless co-op is loaded early".
- Para no tocar ningún save real, la prueba usa una copia de Seamless (`herramientas/seamless-test`, fuera de git) con `save_file_extension = rrtest`. Seamless **no usa** el `savefile` de me3: guarda en `NR0000.<extensión>` (acá `NR0000.rrtest`, armado copiando el save de prueba). La copia de la carpeta del juego queda con `co2` para jugar normal con `nrsc_launcher.exe`.
- Registro de forjas con varios saves: `relics_reforged_forjas.txt` está junto a la DLL (uno solo para todos los saves). Cada línea lleva el número de orden de inventario y la **firma** de cómo quedó la reliquia (tipo, efectos y maldiciones; `@hex`): una marca solo vale si la reliquia de ese save coincide, así el save normal y el de Seamless no se mezclan. Las líneas viejas, sin firma, valen solo para la reliquia que todavía tiene todos sus efectos forjados (antes valían para cualquier save, y una reliquia forjada en Seamless aparecía "forjada" en el save normal sin ningún efecto forjado); se reemplazan por una con firma cuando esa reliquia se vuelve a forjar.

### Con More Map Variations ✔ (2026-11-09)

- Probado More Map Variations 2.1.8-hotfix3 (con su `regulation.bin` y `custom_drop_fxrs.dll`, sin su Server Redirector ni conexión) + la DLL en un solo perfil de me3 (`target/mmv-test`, fuera de git), save aparte `NR_RelicsReforged_MMV.sl2`.
- **me3 también redirige las lecturas del mod:** el `std::fs::read` del `regulation.bin` junto a `nightreign.exe` devuelve el del paquete de MMV. Así que `GameData` ya sale de las reglas que cargó el juego (2180 efectos, 1418 tipos de reliquia, 1153 tablas, contra 2079 / 1397 / 1079 del original) sin hacer nada aparte.
- Se probó copiar los PARAM de reliquias de la memoria del juego (buscando el nombre del tipo y la cabecera que apunta a él): dan lo mismo que el archivo, pero recorrer ~9 GB de memoria tardaba ~22 s. Se descartó.
- El paquete probado es "More Map Variations and Weapons Mod Merge" (Nexus 578): MMV unido a MoreWeapons (Nexus 554, armas de SotE y DS3). Agrega 101 efectos (~33 de armas, sin tabla de reliquia; 21 también están en MoreWeapons), 21 tipos de reliquia (136 y 20 Deep fijas, con ~60 efectos propios) y 74 tablas. Tres efectos que el original ya lista con peso 0 en `2000000`/`2100000`/`2200000` sin definirlos (`6035101`, `6610701`, `6610702`) quedan definidos, pero solo los traen reliquias fijas, que no donan. A los pools aleatorios normales (110/210/310) les suma el `7370901` (viene de MoreWeapons) ("Changes compatible armament's incantation to Lightning Stake at start of expedition"). Se forjó ese efecto de una reliquia a otra: la vista previa lo aceptó, el inventario quedó con 0 ilegales.
- Para jugar los dos juntos: agregar la DLL como `[[natives]]` al perfil de MMV (me3 corre un perfil por vez).

### Con Daybreak (ex More Map Variations) 2.1.9-Hotfix1 ✔ (2026-12-21)

- MMV pasó a llamarse **Daybreak** (Nexus 578). Comparado con 2.1.8 (herramienta de comparación hecha para esto, fuera del repo, sobre `GameData`):
- **Su `regulation.bin` viene con Oodle Kraken (`KRAK`), no ZSTD.** `from_regulation` fallaba ("compresión KRAK no soportada") y la DLL se quedaba sin datos. Ahora `read_regulation` (DLL) descifra, y si el DCX es `KRAK` lo descomprime con `nr_assets::decompress_dcx` (la `oo2core_9_win64.dll` del juego, la misma que ya se usaba para los íconos) y llama a `GameData::from_bnd`. El del juego sigue con ZSTD.
- Tamaños de fila de los 6 PARAM que se leen: iguales (0x44, 0x30, 0x0C, 0x08, 0x20, 0x14).
- 2270 efectos (+90, ninguno quitado), 1667 tipos de reliquia (+269, −20), 1196 tablas, filtros 4/35/479 (2.1.8: 4/60/427). Todos los efectos nuevos tienen nombre en `AttachEffectName`.
- **33 efectos nuevos entran en reliquias aleatorias** (donables): armas nuevas (Light Greatswords, Great Katanas, Backhand Blades, Perfume Bottles: descubrir, 3+ equipadas, ataque, HP/FP al pegar), 6 maldiciones Deep nuevas en `3000000` (`6850600`, `6851000`, `6851010`, `6851100`, `6851500`, `6851701`), cambios de hechizo de armamento y algunos de personaje. A 110/210/310 se suman 26.
- 94 efectos existentes cambian de `compatibility_id`: por ejemplo los "Attacks Inflict …" dejan el grupo compartido `401000` y pasan a uno propio cada uno (ahora se pueden combinar). Lo toma solo, porque sale del regulation.
- **240 tipos Deep aleatorios nuevos** (`2004xxx`–`2008xxx`, "Deep Grand … Scene", mismos color, ícono y grupo de orden que los originales) con tablas nuevas que son **copias o subconjuntos** de las originales: `2010000` = `2020000` = `2000000`, `2210000` = `2220000` ⊂ `2200000`, `3100000` = `3000000`, `2008000`/`2009000` ⊂ `2000000`, `2207000`–`2209000` ⊂ `2200000`. `deep_siblings` los junta con los originales (336 tipos con hermanos de los dos lados), pero como sus tablas no suman efectos, un cambio de tipo no hace legal nada que no lo fuera ya; los del mismo bloque de IDs van primero. `newer_twin`: los mismos 36 de siempre.
- Los 20 tipos quitados son reliquias fijas propias de 2.1.8 (`11005`…`19053`), ninguna del juego original.
- Instalación: el perfil `Daybreak Launcher - 2.1.9 Hotfix-1.me3` usa `savefile = "NR0000.db2"`, `start_online = true` y cuatro DLLs (Server Redirector, `custom_drop_fxrs`, `unlock_wwise_states_nr`, `tools/ChanceSetter.dll`). Sus README piden **no** usar ME3 Manager y no dan soporte con Seamless. Para jugar con Relics Reforged: agregar la DLL como `[[natives]]` a ese perfil.
- Probado en el juego con el perfil `target/daybreak-test/daybreak-relics-test.me3` (fuera de git; mod completo, sin Server Redirector ni ChanceSetter; DLL de desarrollo en `target/daybreak-dev`), save aparte `NR_RelicsReforged_Daybreak.sl2`: el log dice "Params cargados … 2270 efectos, 1667 tipos de reliquia, 1196 tablas", inventario con 0 ilegales (también las reliquias Deep nuevas que dio el juego), nombres e íconos bien.
- Forja: con `set` se pusieron efectos nuevos en dos reliquias normales y se forjó `7332500` (Improved Light Greatsword Attack Power) de una a otra: costo y respaldo normales, 0 ilegales después. La vista previa rechazó `6633600` (Discover Perfume Bottles) en una reliquia con `6633300` (Discover Light Greatswords), que comparten `compatibility_id` `6630000`. Sin probar: una forja Deep con las maldiciones nuevas.
- **En línea** (servidor de Daybreak, con un amigo, 2026-12-21 a 23, con el perfil del launcher + la DLL pública): funcionó bien, según el autor.
- **Crash del 2026-12-23, con causa: la IA de los enemigos se quedó sin memoria.** Sale del volcado que dejó Windows (`python tools/crashes.py`): al cargar una zona, el juego crea el script de IA de un enemigo (`nr+3284D8`), Lua pide 40 bytes para una tabla, no los consigue (`nr+22D087A`, código 4 = memoria), nadie captura el error y Lua llama a `exit(1)`. El `DL_PANIC` de `nr+214E298` es solo el aviso que salta al cerrar ("DCManager is not finalized"). El mod no está en esa pila (su único hilo propio estaba durmiendo) y no usa Lua. Falta saber qué llenó esa memoria; lo más probable son los scripts de Daybreak (no confirmado). me3 no agranda las memorias del juego en Nightreign ("skipping unsupported game").
- **`nr+214E298` no identifica una causa:** aparece en cualquier `exit()` a mitad de partida. Los otros casos en esa dirección (2026-12-21 19:52 y noviembre, con MMV) pueden ser lo mismo o no: no quedó volcado.
- **Sin causa:** `nr+1949A2F` (2026-12-21 18:24, escritura en un buffer inválido) y `nr+2209B7F` (2026-12-22, puntero roto en un árbol del juego). Tampoco quedó volcado; el mod estaba cargado.
- **Daybreak sin el mod (2026-12-28 y 30):** 270 y 133 minutos sin crash, pero sin multijugador y sin pasar del día 1, así que no descarta nada.

### Idiomas (2026-12-28)

- Los textos de todos los idiomas están en los `data*.bdt`, en `/msg/<idioma>/menu_dlc01.msgbnd.dcx` e `item_dlc01.msgbnd.dcx` (BND4 con FMG): `engus`, `spaar`, `zhocn`, `jpnjp`, `korkr`, `rusru`, `porbr`, `polpl`... Los `menu` e `item` sin `_dlc01` no existen. Se vuelcan con el ejemplo `textos` de `nr-assets`.
- El idioma del juego sale del nombre del efecto 7000302: "Strength +3", "Fuerza", "力气＋３", "筋力＋３", "근력+3", "Сила +3", "Força +3".
- ImGui solo dibuja las letras de su atlas (por defecto, latín 1): con el juego en chino, japonés, coreano, ruso o polaco, los nombres habrían salido con "?". `fonts.rs` carga las letras que aparecen en los nombres del juego y en los textos del mod, con fuentes de Windows.
- Sin probar en el juego: los idiomas nuevos. La barra "/" del título está calculada, no medida, y el botón "Forjar reliquias" va en la posición de reserva (arriba de la barra, a la derecha).

### Cómo se publican los mods DLL de Nightreign (2026-11-17)

Relevado en Nexus (Seamless Co-op, ME3 Manager, Storm Control, Boss Arena, FPS Unlocker, UnlockTheFps, NightreignGG Connector, Always Perfect Deflect), en la documentación de me3 y en el código de ME3 Manager (`mod_installer.py`):

- **El loader es me3, casi siempre con ME3 Manager** (segundo mod más endorsado de Nightreign). Algunos mods viejos usan Elden Mod Loader (`dinput8.dll` y una carpeta `mods` en la del juego).
- **Un mod DLL se publica como la DLL y una carpeta con su nombre, al mismo nivel** (`StormControl.dll` + `StormControl/config.ini`), en la raíz del zip. Así se descomprime en la carpeta de mods de me3 o de Elden Mod Loader, o se arrastra a ME3 Manager.
- **ME3 Manager:** si el zip trae **cualquier `.me3`**, lo importa como perfil, no como mod DLL. Si no, instala la carpeta raíz del zip en `mods\<nombre>\`, registra como `[[natives]]` todas las DLLs que tenga y, al actualizar, conserva los archivos que no son binarios (`.ini`, etc.).
- **Seamless se queda en `Game\SeamlessCoop`.** ME3 Manager recomienda agregarlo como mod externo con `load_early`. El autor de Seamless pide que no se lo empaquete.
- **Solo traen su propio `.me3` los mods grandes** (Boss Arena, More Map Variations), que cambian assets o regulation y quieren un save aparte.
- Por eso el zip principal es `RelicsReforged.dll` + `RelicsReforged\` (README y licencia; la DLL crea ahí el `.ini` y el log), sin `.me3`, y el perfil sin conexión va en un zip opcional (`tools/package.ps1`).
- **Probado en ME3 Manager 1.5.2** (portable en `herramientas/me3-manager`, perfil aparte `RelicsReforgedTest` en `herramientas/me3-manager-test`, fuera de git): el zip arrastrado quedó en `RelicsReforged-v0.1.0\` (el nombre del zip; bajado de Nexus usa el del mod) con `[[natives]] path = "RelicsReforged-v0.1.0/RelicsReforged.dll"`. Seamless 1.1.3 de prueba (`herramientas/seamless-test`, `.rrtest`) agregado como mod externo con `load_early` (pestaña Advanced; la casilla casi no se ve con el tema oscuro). Forja guardada en `NR0000.rrtest`, respaldo antes de forjar, 0 ilegales; `.co2` y `.sl2` sin cambios. ME3 Manager no toca los perfiles de me3 que ya existen: agrega `manager_settings.json` y `profiles/.me3_manager`.
- **Standalone probado:** doble clic en `RelicsReforged.me3` del zip opcional; la DLL crea `RelicsReforged\` junto a ella y la forja va a `NR0000_RelicsReforged.sl2` (con respaldo).
- **`nightreign-default.me3` probado** (acceso directo "NIGHTREIGN (me3)" del menú Inicio, que crea el instalador de me3): el zip descomprimido en `nightreign-mods`, que el mismo perfil también usa como paquete de assets (la DLL y su carpeta ahí no molestan). El perfil que crea me3 trae `natives = []` en la raíz: agregarle un `[[natives]]` sin borrar esa línea es TOML inválido y me3 lo rechaza (`me3 profile show nightreign-default` → "duplicate key"). Hay que reemplazar `natives = []` por `savefile = ...` + el bloque `[[natives]]`; `savefile` tiene que ir antes del primer encabezado `[...]`.

### Sonidos de menú del juego ✔ (2026-11-05)

- Audio con **Wwise** (clases `MoWwiseManImp`, `CSSoundImp`, `CSFD4SystemSoundIns`; vtable de esta última en `nr+2CB61E8`, constructor `nr+EE7A90`).
- Los menús piden sus sonidos con **`nr+870290`** (292 llamadas en el código de menús): recibe una estructura de 24 bytes `{i32 id, i32 prioridad, i32 canal, pad, puntero a etiqueta UTF-16}`. Canal 1 = cola de un sonido por frame en `nr+39AA560` (gana la prioridad más alta); la procesa `nr+8701D0`, que llama a `nr+870840(canal, id)`.
- IDs y prioridades vistos en Relic Rites (con su etiqueta japonesa): 0 cursor (カーソル移動, 0), 100 confirmar (決定, 2), 200 cancelar (キャンセル, 2), 500 cambiar de pestaña (タブ移動, 1), 600 error (エラー, 2), 1000 abrir menú (メニューオープン, 10), 1020 cerrar menú (メニュークローズ, 0).
- Cómo se encontró: `watchx` (vigilar la ejecución de una función con `PAGE_GUARD`, agrupando por pila y guardando 32 bytes de `[rcx]`) sobre el constructor y después sobre `nr+870290`; el comando `se <id>` los reproduce para probarlos. La parte de arriba del camino está ofuscada (protección del juego); leerla estática no sirvió.
- `sound.rs` verifica el prólogo de `nr+870290` antes de usarla y la llama desde el hilo de render (solo escribe la cola).

### Íconos del juego ✔ (2026-11-05)

- Cada efecto tiene su ícono en `AttachEffectParam.statusIconId` (offset 0x28; 65 distintos): `MENU_StatusIcon_<id>`, 80x80. Cada reliquia, en `EquipParamAntique.iconId` (offset 0x1C): `MENU_ItemIcon_<id>`, 160x160. La imagen de la reliquia ya muestra el color, el tamaño (cristal o nido chico, mediano o grande) y si es Deep (espinas azules), así que no hacen falta marcas propias.
- Se leen del juego instalado, sin repartir imágenes (`crates/nr-assets`, probado con `tools/nr_archive.py` y `tools/extract_icons.py`):
  - `dataN.bhd`: RSA con clave pública (bloques de 256 → 255 bytes) → `BHD5`. Las 5 claves están en `Andre.Formats.dll` de Smithbox (cadenas UTF-16, algunas en offset impar); `tools/bhd_keys.py` encuentra cuál abre cada `.bhd`.
  - Índice: hash de la ruta de 64 bits (`h = h * 0x85 + c`, minúsculas, `/` inicial) → tamaño, offset en `dataN.bdt` y rangos con AES-128-ECB.
  - `.dcx` del menú: Oodle Kraken (`DCP KRAK`), con la `oo2core_9_win64.dll` del juego. `OodleLZ_Decompress` lleva 14 argumentos (con 13 el proceso se cae).
  - `/menu/01_common_h.tpf.dcx` (~70 MB, 224 MB descomprimido): TPF con los atlas en DDS BC7 (DXGI 98). `/menu/01_common_h.sblytbnd.dcx`: BND4 con XML (`<SubTexture name x y width height>`) que ubican cada ícono. Los íconos de efectos están en `SB_StatusIcon_0`, los de reliquias en `SB_ItemIcon_0..2` y las teclas en `SB_KeyTop_0` (`KG_Key_F7`, `KG_Key_Esc`).
- La DLL arma un atlas propio de 2048 de ancho con los íconos que usa (unos 180, ~2,5 s en un hilo aparte al arrancar) y lo sube a la GPU con `RenderContext::load_texture` en `before_render`. Si falla, el menú sigue sin íconos.

#### Marcas e íconos de la lista y el filtro (2026-12-31)

- Las marcas entre corchetes de la lista pasan a ser las del juego, sobre la imagen de la reliquia (todas en `01_common_h`): favorita `MENU_MenuIcon_40037`, equipada `40112`, en un recipiente `40394` (si está equipada, gana esa). Un preset no tiene marca en el juego: va escrito. El detalle ("in use: ...") aparece en la fila resaltada; en las donantes, en rojo.
- Forjas: yunque `40913` y "hechas/máximo". Al llegar al límite, la reliquia se ve apagada en la lista de receptoras.
- Encabezado: `40402` (filtro) y `40404` (orden). Filtro: rombos `40480` rojo, `40481` azul, `40482` verde, `40483` amarillo (con mucho margen transparente). Tamaño y tipo no tienen ícono: se usa la imagen de una reliquia azul de cada uno.
- "Favorites" y "Non-favorites" son dos casillas de un mismo grupo: la segunda sirve para ocultar las favoritas (el juego solo tiene la primera).
- El filtro va en columnas, y el cursor de teclado y mando se mueve por filas (`nav_step`, según la posición de cada elemento en el cuadro anterior).
- Efectos de la receptora y la donante: cada uno en un recuadro (`slot_picker`), elegido con relleno azul como las reliquias; los forjados, en dorado y con el yunque. La vista previa usa los mismos datos que el mensaje final (`forge::Done`): reliquia con sus forjas, efectos y avisos; el costo va en el botón de forjar. "Confirmar" ignora los clics del primer medio segundo (un doble clic en "Forjar" no forja), y el panel baja solo hasta el botón al completar la selección.
- Sin íconos (si falla la carga) vuelven las marcas escritas.
- `ui_render_test.rs` dibuja el menú real en `target/ui/*.ppm` sin abrir el juego: `cargo test --release -p relics-reforged pantallas -- --ignored`. No reproduce el fondo del juego ni el mando.

### Dónde está el cursor de Relic Rites ✔ (2026-11-05)

- La barra de controles de abajo cambia según el cursor; el botón "F7 :Forge relics" va justo después de "M:All Presets":
  - Slots de arriba: "F:OK Q:Close 2:Remove 1:Swap screen ↓:Change vessels 3:Save as Preset M:All Presets" (termina en x ≈ 1000 a 1080p).
  - Grilla, recorriéndola (D): "1:Swap screen 3:Save as Preset M:All Presets" (termina en x ≈ 517) y a la derecha "Q:Back 2:Add/remove favorites".
  - Grilla, eligiendo la reliquia para un slot (F en el slot): solo "1:Swap screen" y a la derecha "F:OK Q:Back 2:Add/remove favorites".
- **Lo que funcionó:** contar las llamadas a cada método de `AntiqueEquipDialog`. Los métodos 38 a 41 se llaman una vez por frame con el cursor en los slots y dos con el cursor en la grilla (59 contra 119 por segundo; el 42 siempre 59). `relic_menu::panel` compara cada 200 ms. No distingue recorrer la grilla de elegir para un slot: en los dos casos el botón va en x ≈ 527 (eligiendo queda con un hueco, sin tapar nada). En español (capturas del 2026-11-05) la barra de los slots termina en x ≈ 1310 ("M:Todos los preajustes") y la de la grilla en x ≈ 250 ("1:Cambiar pantalla"); el título "Ritos de reliquias" termina en x ≈ 338 (contra 263 de "Relic Rites"), así que "/ Forja de reliquias" va más a la derecha. En otros idiomas el botón va arriba del grupo de la derecha.
- **Trampas:**
  - La tecla 1 ("Swap screen") no pasa el cursor a la grilla: solo cambia la vista de los slots.
  - Fotos de memoria de la ventana y de los objetos a los que apunta (9 mediciones de 1 s, `tools/f8_states.py`): un valor pareció servir (`[ventana+0xC00]+0x2EC` = 2 en slots y 1 eligiendo, en 4 fotos), pero en otras sesiones ese puntero era 0. No quedó ningún valor estable.
  - No todos los métodos de la vtable reciben la ventana en `rcx`: para quedarse con la ventana hay que verificar el objeto (por ejemplo, que su vtable lleve a los ganchos).

### Lista de Relic Rites después de forjar ✔ (2026-11-06)

- **Problema:** Relic Rites arma su lista de reliquias al abrirse y no la rehace sola. Después de forjar con el menú abierto, las 4 reliquias que se borraron siguen en la grilla como reliquias vacías (efectos "-") y el contador no baja; al reabrirlo desaparecen. El inventario y el save están bien (el log del mod da 220 → 216 → 212). Elegir una de esas apunta a una reliquia que ya no existe.
- La lista la arma la interfaz en Flash (Scaleform): al ordenar o filtrar le vuelve a pedir al juego cada reliquia (`nr+9C5320`, que llena los campos de un elemento, llamada desde `nr+123F880`, código de llamadas desde el script). Encontrado con `watchx` sobre una **entrada del inventario** (no sobre la reliquia: al ordenar, el juego no lee los objetos de ítem). Truco: `watchx` acepta una RVA "negativa" (dirección − base en complemento a 2) para vigilar memoria del heap.
- Ordenar o activar y desactivar un filtro rehacen la lista (sin actualizar el contador total), pero dependen del estado del filtro del juego (pestaña de filtro u orden, posición del cursor), que el mod no puede leer. Abrir el filtro con 4 y cerrarlo con Q no alcanza.
- **Solución:** al salir de la forja después de una forja, el mod cierra Relic Rites apretándole Q al juego (`input_block::press_key`, 120 ms en las lecturas de `GetDeviceState` del teclado; el juego no lee el teclado de otra forma). Espera a que se suelten las teclas, prueba hasta 3 veces cada 700 ms y para cuando `relic_menu` lo da por cerrado. Probado: 1 Q, lista y contador correctos al reabrir.

### Saves de prueba

- Respaldos en `data/save/backups/` (no van a git). Para restaurar: con el juego cerrado, copiar sobre `NR_RelicsReforged.sl2` y `.bak`, y **ponerles la fecha actual** (la carpeta tiene `steam_autocloud.vdf`).
- Un save puede tener las reliquias bien y el perfil roto: verificar las 14 secciones, no solo USERDATA_00.

Direcciones de referencia: sesión 1, murk A `7FF3B2F3BF30` y reliquia A `7FF3B17C8208`; sesión 2, murk A `7FF43F72F380` y reliquia A `7FF43E948208` (Deep Polished Tranquil Scene).
Archivos: `data/ce/sesion1.scandata`, `data/ce/murk_comparado.PTR`.

## Params (verificados con los CSV exportados)

| Param | Filas | Campos que usa el mod |
|---|---|---|
| `EquipParamAntique` | 1397 | `isDeepRelic`, `isSalable`, `relicColor`, `attachEffectTableId_1..3`, `attachEffectTableId_curse1..3` |
| `AttachEffectTableParam` | 22 088 entradas en 1081 tablas | `ID` (= tabla), `attachEffectId`, `chanceWeight`, `chanceWeight_dlc` |
| `AttachEffectParam` | 2079 | `compatibilityId`, `exclusivityId`, `overrideEffectId`, `allow<Personaje>`, `isDebuff` |

### Hallazgos confirmados

1. **Legalidad:** las 114 reliquias aleatorias de tu save tienen cada efecto en alguna tabla de slot de su tipo (100%).
2. **Orden de los efectos:** el juego tira un efecto por tabla y después los **ordena por (`overrideEffectId` ↑, ID ↑)**. Se cumple en las 153 reliquias con 2+ efectos, sin excepciones. La maldición se mueve con su efecto. Smithbox llama a ese campo "Override SpEffect ID", pero funciona como prioridad de orden (valores 1, 2, 3, 10, 100, 1000).
3. **Normales aleatorias:** los 3 slots tienen **el mismo pool** (290 o 340 efectos según la variante: tablas 300/200/100, 310/210/110, 100x00x). Ninguna normal tiene tablas de maldición.
4. **Fijas:** 49 de las tuyas son `Relic` pero fijas (Bazaar): una sola entrada por tabla y `isSalable = 0`. Además existen unas pocas Deep **vendibles pero fijas** (tablas 6040300, 707043600, etc.).
   → Criterio de elegibilidad: **todas las tablas de slot tienen más de un efecto** (no alcanza con `isSalable`).
5. **Grupo 250 (`100xxxx`) — corregido el 2026-11-11:** las normales aleatorias `100xxxx` tienen `sortGroupId` 250, como las fijas del Bazaar (`2xxxx`); las comunes (IDs chicos) tienen 255. Se las tomó por "únicas del Small Jar Bazaar" porque una Polished Burning Scene `1005011` no se dejó vender (seguramente estaba equipada o era favorita). **Error:** salen de los drops de las expediciones (528 entradas en `ItemLotParam_map` y `_enemy`; ninguna en `ShopLineupParam`), lo que compra el Bazaar son tipos comunes, y el juego las vende (probado por un amigo en Seamless). Con la regla, a un jugador normal le quedaban casi todas sus reliquias fuera de la forja. Ahora no hay ninguna regla de "única": las fijas del Bazaar ya quedan afuera por ser fijas (test `reliquias_del_grupo_250_son_aleatorias`).
   - Antes (2026-11-06) ya se había corregido lo mismo para las Deep: las 216 Deep aleatorias llevan todas `sortGroupId` 251.
5. **Deep, tres pools que no se pisan:**
   - `2000000`: 49 efectos potenciados, **siempre** con una maldición de `3000000` (24 maldiciones, no hay opción "sin maldición").
   - `2200000`: 283 efectos sin maldición.
   - `2100000`: otro pool sin maldición (sin reliquias en tu save; probablemente del DLC).
   - Combinaciones de slots que existen: desde `2000000 ×3` (3 maldiciones posibles) hasta `2200000 ×3` (ninguna), con todas las mezclas intermedias.
   - **Corrección (2026-11-06), contando solo efectos con peso** (`chanceWeight` o `chanceWeight_dlc` > 0): las tres tablas listan los mismos 472 efectos, pero el resto tiene peso 0 y el juego nunca los tira. Con peso: `2000000` = 49 potenciados (ataque +3/+4, neutralizaciones +1/+2, PV/PF/vigor máximos...), ninguno sale en reliquias normales; `2100000` = 277 sin maldición; `2200000` = esos 277 + 6 del DLC. 199 de los sin maldición también salen en las normales. El validador mira la tabla entera (también lo de peso 0), pero no abre ningún agujero: en las normales, lo de peso 0 de 110/210/310 y 5011xxxxx no sale con peso en ninguna otra tabla normal (nadie lo puede donar); en las Deep, la maldición decide el slot.
   - **Tipos hermanos:** para cada color, tamaño e ícono (36 grupos, mismo nombre) hay un tipo por cada mezcla de slots: con 2 efectos, `2001xx1`/`2011xx1` (maldito ×2), `2000xx1` (maldito + `2100000`), `2010xx1` (maldito + `2200000`), `2003xx1` (`2100000` ×2), `2013xx1` (`2200000` ×2). El bloque `200xxxx` usa `2100000`; el `201xxxx`, `2200000`.

### Respuesta a "¿puede terminar con 3 negativos?"

Solo si el **tipo** de reliquia ya trae 3 slots potenciados (`2000000 ×3`), es decir, si el juego también podría haberla generado así. Un efecto potenciado solo entra en un slot `2000000` y siempre trae su maldición. Por eso **la cantidad de maldiciones nunca supera la cantidad de slots potenciados del tipo de reliquia**.

## Reglas de la transferencia (versión actual)

1. **Elegibles:** reliquias aleatorias (todas sus tablas de slot con más de un efecto). Nunca fijas.
2. Normal con normal, Deep con Deep.
3. **El efecto viaja con su maldición** y pisa el efecto y la maldición del slot destino.
4. **Legalidad:** después de la transferencia tiene que existir una asignación 1 a 1 de efectos a las tablas de slot de la receptora, y cada efecto de `2000000` tiene que llevar una maldición de `3000000`. Si con el tipo de la receptora no se puede pero sí con otro que se ve igual, la receptora cambia de tipo (`TypeChange`, se escribe con `write_item_id`):
   - su versión nueva (`newer_twin`, normales viejas → tablas con los personajes del DLC);
   - en una Deep, el tipo hermano con la mezcla de slots con y sin maldición que hace falta (`deep_siblings`: mismo color, tamaño, ícono y grupo; primero el mismo bloque de IDs). Así se puede poner un efecto sin maldición sobre uno maldito o al revés, siempre dando una reliquia que el juego genera. Un efecto potenciado nunca queda sin su maldición.
5. **Exclusividad:** no puede haber dos efectos con el mismo `compatibilityId` (cubre duplicados de nivel, Attack Power, exclusivos de personaje, afinidad y skill).
6. **Orden:** se reescriben los efectos ordenados por (`overrideEffectId`, ID), cada maldición en el índice de su efecto.
7. Límite de slots forjados: 3 efectos → 2 · 2 efectos → 1 · 1 efecto → 1. Reforjar un slot ya forjado está permitido (se paga de nuevo). Como el orden cambia, el mod rastrea los efectos forjados por ID de efecto y no por posición.
8. Una reliquia forjada puede donar.
9. Costo: donante + 3 sacrificios + murk.
   - Puntos por sacrificio: chica 1, mediana 2, grande 3. Mínimo según destino: 1 ef → 3, 2 ef → 5, 3 ef → 7.
   - Si el destino es Deep, los sacrificios son Deep.
   - Murk: 2.000 / 4.000 / 7.000 según el tamaño del destino, ×1,5 si es Deep (3.000 / 6.000 / 10.500). El ×2 de antes se bajó el 2026-11-17: una Deep grande costaba 14.000 y forjar 3 de las que interesan se llevaba ~42.000, y en partidas reales una expedición deja ~2.100 si se llega al jefe final y ~3.000 si se le gana. El multiplicador del `.ini` acepta decimales (se guarda en centésimos). Los costos base se ajustaron el 2026-11-06; antes 2.500 / 5.000 / 10.000, caro para quien no tiene mucho murk juntado). Referencias: vender una reliquia da 150 / 350 / 550 (el doble si es Deep; coincide con lo visto en Cheat Engine: +350 y +700), una Scenic Flatstone del Bazaar (reliquia al azar) cuesta 600 y una expedición deja unos 2.500-3.000 (una sola fuente). Una forja grande cuesta ~2,5 expediciones o ~12 Flatstones, más la donante y los sacrificios (~1.200-1.700 de venta perdida).
10. No se pueden sacrificar favoritas ni reliquias en uso (equipadas, en un preset o en un recipiente). Como donantes sí, con aviso: la forja las saca de esos lugares.
11. Solo en la Roundtable. La marca de "forjada" se guarda en un archivo propio del mod, indexado por el `sort_key` de la reliquia (el ID `0xC08000NN` no sirve porque cambia entre sesiones).

## Pendientes

- [x] Params identificados y exportados.
- [x] Regla de legalidad validada contra el save.
- [x] Regla de orden de los efectos.
- [ ] **Byte +36**: qué significa (¿favorita? ¿nueva?). Se prueba marcando o desmarcando una reliquia y comparando saves.
- [x] **Memoria**: murk y tabla de ítems encontrados con punteros estáticos, verificados en 3 sesiones.
- [x] **Escritura**: murk y efectos por escritura directa; borrado con `RemoveItem` del juego. Probado y guardado en el save.
- [x] **Hilo del juego**: gancho en `nr+DCB37F`; murk, set, remove y forge corren entre frames.
- [x] ~~Pedir un guardado~~: no hace falta (la forja es atómica respecto de los guardados). `nr+6AF930` no sirve: restaura una foto.
- [x] Comando `forge` (y `forge?` en seco) con `plan_transfer`, probado y guardado en el save.
- [x] **Favoritas, equipadas, presets y recipientes**: bloqueadas en `forge` como sacrificios (ver arriba).
- [ ] **Donante en uso**: recipiente ✔ en el save (2026-11-16); faltan equipada y preset, y recargar la partida.
- [x] Interfaz dentro del juego: menú F7 (`ui.rs`, Dear ImGui con hudhook 0.9.3 sobre DirectX 12). La fuente de ImGui cubre Latin-1: nada de "→" ni otros símbolos fuera de ese rango.
- [x] **Solo en la Roundtable** (regla 11): la forja exige Relic Rites abierto.
- [x] **Params y nombres sin CSV** (ver arriba): params desde `regulation.bin`, nombres desde los FMG cargados.
- [x] **Abrir el menú desde Relic Rites**: ver "Detección de Relic Rites" arriba.
- [x] **Estilo visual parecido al del juego** (ver "Menú de forja" arriba).
- [ ] Seamless Co-op: probar que la forja funcione con el mod de co-op cargado.
- [ ] **Cuántas entradas tiene la tabla de ítems** y cómo se ve una entrada vacía. Por ahora la DLL recorre hasta 0x2000 entradas y filtra por la forma del registro; encuentra todas las reliquias, pero el largo real sigue sin confirmar.
- [x] Instalar Rust y me3. Falta Seamless Co-op.
- [x] Motor de reglas: `crates/relic-rules`, testeado contra `relics.json` y los CSV.
- [x] DLL v0 de solo lectura: murk e inventario desde memoria, validados en el juego.
- [x] DLL: armar `GameData` sin depender de los CSV (desde `regulation.bin`, ver arriba).
