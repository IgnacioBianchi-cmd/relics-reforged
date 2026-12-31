"""Informe de los crashes de Nightreign: qué módulo falló, la pila de llamadas y si aparece el mod.

    python tools/crashes.py              los crashes de los últimos 30 días y sus volcados
    python tools/crashes.py --dias 90
    python tools/crashes.py archivo.dmp  un volcado en particular

Cruza el visor de eventos de Windows (Application Error), los logs de me3 (qué perfil se jugaba) y
los volcados de %LOCALAPPDATA%\\CrashDumps, que copia a data/crashes (Windows guarda pocos y los de
otros programas desplazan a los del juego). La pila sale de las tablas de desenrollado
(.pdata) de cada módulo, leídas del archivo en disco si es el mismo que estaba cargado.
"""
import argparse
import bisect
import json
import os
import shutil
import struct
import subprocess
import sys
from datetime import datetime, timedelta
from pathlib import Path

LOCAL = Path(os.environ["LOCALAPPDATA"])
DUMPS = [LOCAL / "CrashDumps", LOCAL / "CrashDumps" / "nightreign"]
SAVED = Path(__file__).resolve().parent.parent / "data" / "crashes"
ME3_LOGS = LOCAL / "garyttierney/me3/data/logs"
OURS = "relicsreforged.dll", "relics_reforged.dll"
KNOWN = {
    ("nightreign.exe", 0x214E298): "DL_PANIC: el juego se cierra a propósito; el motivo está en la pila",
    ("nightreign.exe", 0x2209B7F): "puntero roto en un árbol del juego",
    ("nightreign.exe", 0x1949A2F): "escritura en un buffer inválido",
}
# Direcciones de retorno que explican la pila (nightreign.exe 1.3.3).
FRAMES = {
    0x221932B: "aviso final 'DCManager is not finalized': consecuencia del exit(), no la causa",
    0x26C1ACF: "exit()",
    0x22C015D: "Lua corta el juego: error sin nadie que lo capture",
    0x22D087A: "CAUSA: Lua se quedó sin memoria",
    0x3284D8: "crea el script de IA de un enemigo",
    0x32FB1E: "carga la IA del mundo",
    0x62DA99: "carga la zona",
    0xC315DF: "bucle de la partida",
}
REGS = "rax rcx rdx rbx rsp rbp rsi rdi r8 r9 r10 r11 r12 r13 r14 r15 rip".split()


class Image:
    """Un módulo en disco: secciones y tabla de funciones."""

    def __init__(self, path, stamp, size):
        self.data = Path(path).read_bytes()
        d = self.data
        pe = struct.unpack_from("<I", d, 0x3C)[0]
        count, found = struct.unpack_from("<HI", d, pe + 6)
        opt = struct.unpack_from("<H", d, pe + 20)[0]
        if found != stamp or struct.unpack_from("<I", d, pe + 24 + 56)[0] != size:
            raise ValueError("el archivo en disco es otra versión")
        self.sections = []
        for i in range(count):
            vsize, va, rsize, raw = struct.unpack_from("<4I", d, pe + 24 + opt + 40 * i + 8)
            self.sections.append((va, max(vsize, rsize), rsize, raw))
        rva, length = struct.unpack_from("<2I", d, pe + 24 + 112 + 8 * 3)
        table = self.read(rva, length) or b""
        self.funcs = [f for f in struct.iter_unpack("<3I", table[: len(table) // 12 * 12]) if f[0]]
        self.starts = [f[0] for f in self.funcs]

    def read(self, rva, n):
        for va, vsize, rsize, raw in self.sections:
            if va <= rva < va + vsize and rva - va + n <= rsize:
                return self.data[raw + rva - va : raw + rva - va + n]
        return None

    def func(self, rva):
        i = bisect.bisect_right(self.starts, rva) - 1
        return self.funcs[i] if i >= 0 and rva < self.funcs[i][1] else None


class Dump:
    def __init__(self, path):
        self.d = d = Path(path).read_bytes()
        sig, _, count, rva = struct.unpack_from("<4I", d, 0)
        assert sig == 0x504D444D, "no es un minidump"
        self.time = datetime.fromtimestamp(struct.unpack_from("<I", d, 20)[0])
        streams = {}
        for i in range(count):
            kind, size, at = struct.unpack_from("<3I", d, rva + 12 * i)
            streams[kind] = at
        self.modules = []
        at = streams[4]
        for i in range(struct.unpack_from("<I", d, at)[0]):
            base, size, _, stamp, name = struct.unpack_from("<Q4I", d, at + 4 + 108 * i)
            n = struct.unpack_from("<I", d, name)[0]
            self.modules.append((base, size, stamp, d[name + 4 : name + 4 + n].decode("utf-16-le")))
        self.modules.sort()
        self.memory = []
        if 5 in streams:
            at = streams[5]
            for i in range(struct.unpack_from("<I", d, at)[0]):
                start, size, raw = struct.unpack_from("<Q2I", d, at + 4 + 16 * i)
                self.memory.append((start, size, raw))
        if 9 in streams:
            at = streams[9]
            n, raw = struct.unpack_from("<2Q", d, at)
            for i in range(n):
                start, size = struct.unpack_from("<2Q", d, at + 16 + 16 * i)
                self.memory.append((start, size, raw))
                raw += size
        self.memory.sort()
        self.threads = {}
        at = streams[3]
        for i in range(struct.unpack_from("<I", d, at)[0]):
            tid, *_ = struct.unpack_from("<I", d, at + 4 + 48 * i)
            stack, stack_size, stack_raw = struct.unpack_from("<Q2I", d, at + 4 + 48 * i + 24)
            self.memory.append((stack, stack_size, stack_raw))
            self.threads[tid] = struct.unpack_from("<2I", d, at + 4 + 48 * i + 40)[1]
        self.memory.sort()
        self.crash = None
        if 6 in streams:
            at = streams[6]
            tid = struct.unpack_from("<I", d, at)[0]
            code = struct.unpack_from("<I", d, at + 8)[0]
            address = struct.unpack_from("<Q", d, at + 24)[0]
            info = struct.unpack_from("<2Q", d, at + 40)
            ctx = struct.unpack_from("<2I", d, at + 8 + 152)[1]
            self.crash = tid, code, address, info, ctx
        self.images = {}

    def context(self, raw):
        return dict(zip(REGS, struct.unpack_from("<17Q", self.d, raw + 0x78)))

    def read(self, address, n):
        i = bisect.bisect_right(self.memory, (address, 1 << 62, 0)) - 1
        for start, size, raw in reversed(self.memory[max(0, i - 3) : i + 1]):
            if start <= address and address + n <= start + size:
                return self.d[raw + address - start : raw + address - start + n]
        return None

    def u64(self, address):
        b = self.read(address, 8)
        return struct.unpack("<Q", b)[0] if b else None

    def module(self, address):
        for m in self.modules:
            if m[0] <= address < m[0] + m[1]:
                return m
        return None

    def name(self, address):
        m = self.module(address)
        return f"{Path(m[3]).name}+{address - m[0]:X}" if m else f"?{address:X}"

    def image(self, m):
        if m[3] not in self.images:
            try:
                self.images[m[3]] = Image(m[3], m[2], m[1])
            except (OSError, ValueError, struct.error):
                self.images[m[3]] = None
        return self.images[m[3]]

    def step(self, r):
        """Sale de la función actual. `False` si no se puede seguir."""
        m = self.module(r["rip"])
        image = m and self.image(m)
        if not image:
            return False
        rva = r["rip"] - m[0]
        func = image.func(rva)
        machine = False
        while func:
            info = image.read(func[2], 4)
            if not info:
                return False
            flags, prolog, count, frame = info[0] >> 3, info[1], info[2], info[3]
            codes = image.read(func[2] + 4, count * 2 + 16) or b""
            codes = codes.ljust(count * 2 + 16, b"\0")
            offset = rva - func[0]
            if frame & 15 and offset >= prolog:
                r["rsp"] = r[REGS[frame & 15]] - (frame >> 4) * 16
            i = 0
            while i < count:
                at, op = codes[2 * i], codes[2 * i + 1]
                kind, arg = op & 15, op >> 4
                extra = struct.unpack_from("<H", codes, 2 * i + 2)[0]
                extra32 = struct.unpack_from("<I", codes, 2 * i + 2)[0]
                size = {0: 1, 1: 3 if arg else 2, 2: 1, 3: 1, 4: 2, 5: 3, 6: 2, 7: 3, 8: 2, 9: 3, 10: 1}.get(kind)
                if size is None:
                    return False
                if at <= offset:
                    if kind == 0:
                        value = self.u64(r["rsp"])
                        if value is None:
                            return False
                        r[REGS[arg]] = value
                        r["rsp"] += 8
                    elif kind == 1:
                        r["rsp"] += extra32 if arg else extra * 8
                    elif kind == 2:
                        r["rsp"] += arg * 8 + 8
                    elif kind in (4, 5):
                        value = self.u64(r["rsp"] + (extra * 8 if kind == 4 else extra32))
                        if value is not None:
                            r[REGS[arg]] = value
                    elif kind == 10:
                        base = r["rsp"] + (8 if arg else 0)
                        rip, rsp = self.u64(base), self.u64(base + 24)
                        if rip is None or rsp is None:
                            return False
                        r["rip"], r["rsp"], machine = rip, rsp, True
                i += size
            if not flags & 4:
                break
            # Función partida: sigue con los datos de la principal, con el prólogo ya hecho.
            chained = image.read(func[2] + 4 + (count + 1) // 2 * 4, 12)
            if not chained:
                return False
            func = struct.unpack("<3I", chained)
            rva = func[1] - 1
        if not machine:
            back = self.u64(r["rsp"])
            if back is None:
                return False
            r["rip"], r["rsp"] = back, r["rsp"] + 8
        return r["rip"] != 0

    def stack(self, raw, limit=60):
        r, out = self.context(raw), []
        while len(out) < limit:
            out.append(r["rip"])
            before = r["rsp"]
            if not self.step(r) or r["rsp"] <= before:
                break
        return out

    def scan(self, rsp, limit=0x6000):
        """Direcciones de código que quedaron en la pila (incluye restos de llamadas viejas)."""
        out = []
        for at in range(rsp, rsp + limit, 8):
            value = self.u64(at)
            if value is None:
                break
            if self.module(value):
                out.append((at, value))
        return out


def is_ours(name):
    return name.lower().startswith(OURS)


def show_dump(path):
    dump = Dump(path)
    print(f"\n== {path}\n   {dump.time:%Y-%m-%d %H:%M:%S}")
    mods = [m for m in dump.modules if "\\windows\\" not in m[3].lower()]
    print("   Módulos que no son de Windows: " + ", ".join(sorted(Path(m[3]).name for m in mods)))
    ours = [m for m in dump.modules if is_ours(Path(m[3]).name)]
    print(f"   Relics Reforged: {'cargado' if ours else 'NO estaba cargado'}")
    if not dump.crash:
        print("   El volcado no tiene excepción.")
        return
    tid, code, address, info, ctx = dump.crash
    m = dump.module(address)
    known = m and KNOWN.get((Path(m[3]).name.lower(), address - m[0]))
    print(f"   Excepción {code:#010x} en {dump.name(address)}" + (f" ({known})" if known else ""))
    if code == 0xC0000005:
        how = {0: "leer", 1: "escribir", 8: "ejecutar"}.get(info[0], "usar")
        print(f"   Intentó {how} la dirección {info[1]:#x}")
    regs = dump.context(ctx)
    print("   " + " ".join(f"{k}={v:X}" for k, v in regs.items()))
    print(f"   Pila del hilo que falló ({tid}):")
    frames = dump.stack(ctx)
    for f in frames:
        at = dump.module(f)
        note = at and Path(at[3]).name.lower() == "nightreign.exe" and FRAMES.get(f - at[0])
        print(f"      {dump.name(f)}" + ("   <-- MOD" if is_ours(dump.name(f)) else f"   {note}" if note else ""))
    old = [(a, v) for a, v in dump.scan(regs["rsp"]) if is_ours(dump.name(v))]
    if old:
        print("   Restos del mod en esa pila: " + ", ".join(dump.name(v) for _, v in old[:12]))
    with_mod = []
    for t, raw in dump.threads.items():
        names = [dump.name(f) for f in dump.stack(raw)]
        if t != tid and any(map(is_ours, names)):
            with_mod.append((t, names))
    for t, names in with_mod:
        print(f"   Otro hilo dentro del mod ({t}): " + " < ".join(names[:8]))
    verdict = any(is_ours(dump.name(f)) for f in frames)
    print(f"   Mod en la pila del crash: {'SÍ' if verdict else 'no'}")


def events(days):
    script = (
        "[Console]::OutputEncoding=[Text.Encoding]::UTF8;"
        "$e=Get-WinEvent -FilterHashtable @{LogName='Application';ProviderName='Application Error';"
        f"StartTime=(Get-Date).AddDays(-{days})}} -EA SilentlyContinue|"
        "?{$_.Properties[0].Value -eq 'nightreign.exe'}|"
        "%{[pscustomobject]@{t=$_.TimeCreated.ToString('s');m=$_.Properties[3].Value;c=$_.Properties[6].Value;"
        "o=$_.Properties[7].Value;p=[string]$_.Properties[8].Value}};ConvertTo-Json @($e);exit 0"
    )
    out = subprocess.run(["powershell", "-NoProfile", "-Command", script], capture_output=True, check=True)
    return json.loads(out.stdout.decode("utf-8") or "[]") or []


def sessions():
    """(inicio, fin, perfil) de cada partida, por los logs de me3."""
    out = []
    for f in ME3_LOGS.glob("*/*.log"):
        try:
            start = datetime.strptime(f.stem, "%Y-%m-%d_%H-%M-%S")
        except ValueError:
            continue
        out.append((start, datetime.fromtimestamp(f.stat().st_mtime), f.parent.name))
    return sorted(out)


def main():
    sys.stdout.reconfigure(encoding="utf-8")
    p = argparse.ArgumentParser()
    p.add_argument("volcado", nargs="*")
    p.add_argument("--dias", type=int, default=30)
    a = p.parse_args()
    if a.volcado:
        for f in a.volcado:
            show_dump(f)
        return
    since = datetime.now() - timedelta(days=a.dias)
    crashes = [(datetime.fromisoformat(e["t"]), e) for e in events(a.dias)]
    print(f"Partidas desde {since:%Y-%m-%d} (perfil de me3, duración, cómo terminó)")
    seen = set()
    margin = timedelta(seconds=20)
    # De la más nueva a la más vieja: cada crash va a la última partida que empezó antes.
    lines = []
    for start, end, profile in reversed(sessions()):
        if start < since:
            continue
        hits = [(t, e) for t, e in crashes if t not in seen and start <= t and abs(t - end) < 6 * margin]
        ends = []
        for t, e in hits:
            seen.add(t)
            offset = int(e["o"], 16)
            known = KNOWN.get((e["m"].lower(), offset))
            ends.append(f"CRASH {t:%H:%M:%S} {e['m']}+{offset:X}" + (f" ({known})" if known else ""))
        minutes = (end - start).total_seconds() / 60
        lines.append(f"  {start:%m-%d %H:%M}  {minutes:4.0f} min  {profile}: {'; '.join(ends) or 'sin crash'}")
    print("\n".join(reversed(lines)))
    for t, e in crashes:
        if t not in seen:
            print(f"  {t:%m-%d %H:%M}  sin log de me3: CRASH {e['m']}+{int(e['o'], 16):X}")
    SAVED.mkdir(parents=True, exist_ok=True)
    for f in [f for d in DUMPS for f in d.glob("nightreign.exe*.dmp")]:
        # Con la fecha en el nombre: Windows usa el número de proceso, que se puede repetir.
        saved = SAVED / f"{datetime.fromtimestamp(f.stat().st_mtime):%Y-%m-%d_%H-%M-%S}_{f.name}"
        if not saved.exists():
            shutil.copy2(f, saved)
    dumps = list(SAVED.glob("*.dmp"))
    dumps = [f for f in dumps if datetime.fromtimestamp(f.stat().st_mtime) >= since]
    if not dumps:
        print("\nNo hay volcados de Nightreign en ese período.")
    for f in sorted(dumps, key=lambda f: f.stat().st_mtime):
        show_dump(f)


if __name__ == "__main__":
    main()
