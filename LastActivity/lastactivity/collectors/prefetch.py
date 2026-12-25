"""Prefetch：Windows 为加速启动而留存的“程序执行”证据（需管理员权限）。"""
from __future__ import annotations

import glob
import os
import struct

from ..model import GROUP_SYSTEM, Event
from ..util import filetime_to_dt, is_admin, plausibility
from .context import Context

NAME = "Prefetch"
GROUP = GROUP_SYSTEM
PREFETCH_DIR = r"C:\Windows\Prefetch"


# ---------------------------------------------------------------- XPRESS Huffman
class _BitReader:
    """XPRESS Huffman 用 16 位小端字、字内高位在前的读法。"""

    def __init__(self, data: bytes):
        self.data = data
        self.pos = 0
        self.buf = 0
        self.count = 0

    def _fill(self) -> bool:
        if self.pos + 2 > len(self.data):
            return False
        self.buf |= struct.unpack_from("<H", self.data, self.pos)[0] << self.count
        self.pos += 2
        self.count += 16
        return True

    def read(self, nbits: int) -> int:
        while self.count < nbits:
            if not self._fill():
                return -1
        value = self.buf & ((1 << nbits) - 1)
        self.buf >>= nbits
        self.count -= nbits
        return value


def _build_table(lengths: list[int]) -> dict[tuple[int, int], int]:
    table: dict[tuple[int, int], int] = {}
    code = 0
    for size in range(1, 16):
        for sym, ln in enumerate(lengths):
            if ln == size:
                table[(size, code)] = sym
                code += 1
        code <<= 1
    return table


def _xpress_huffman(src: bytes, out_size: int) -> bytes:
    if len(src) < 256:
        raise ValueError("压缩数据过短")
    lengths = []
    for i in range(256):
        lengths.append((src[i // 2] >> 4) if i % 2 == 0 else (src[i // 2] & 0x0F))
    table = _build_table(lengths)
    out = bytearray()
    br = _BitReader(src[256:])

    def symbol() -> int:
        code = 0
        for size in range(1, 16):
            bit = br.read(1)
            if bit < 0:
                return -1
            code = (code << 1) | bit
            sym = table.get((size, code))
            if sym is not None:
                return sym
        return -1

    while len(out) < out_size:
        sym = symbol()
        if sym < 0:
            break
        if sym < 256:
            out.append(sym)
            continue
        length = sym & 0x0F
        offset_bits = (sym >> 4) & 0x0F
        if length == 15:
            extra = br.read(8)
            if extra < 0:
                break
            length += extra
            if length == 270:
                v = br.read(16)
                if v < 0:
                    break
                length = v
                if length == 0:
                    break
        if offset_bits == 15:
            extra = br.read(8)
            if extra < 0:
                break
            offset_bits += extra
            if offset_bits == 270:
                v = br.read(16)
                if v < 0:
                    break
                offset_bits = v
                if offset_bits == 0:
                    break
        offset = (1 << offset_bits) + br.read(offset_bits)
        if offset <= 0:
            break
        start = len(out) - offset
        if start < 0:
            break
        for k in range(length + 3):
            out.append(out[start + k])
    return bytes(out)


def _decompress(blob: bytes) -> bytes | None:
    if blob[:3] != b"MAM":
        return blob  # 未压缩的旧版 Prefetch
    algo = blob[3]
    size = struct.unpack_from("<I", blob, 4)[0]
    body = blob[8:]
    if algo in (4, 5):
        try:
            return _xpress_huffman(body, size)
        except (ValueError, IndexError):
            return None
    try:
        import zlib
        return zlib.decompress(body, -15)
    except Exception:
        return None


def _run_times(data: bytes) -> list:
    """在头部扫描连续的有效 FILETIME，作为最近运行时间。"""
    times = []
    for off in range(0, min(len(data), 0x200)):
        dt = filetime_to_dt(struct.unpack_from("<Q", data, off)[0]) if off + 8 <= len(data) else None
        if plausibility(dt) and (not times or dt > times[-1] or len(times) < 8):
            if dt.year >= 2000:
                times.append(dt)
    # 取头部第一个“连续块”里的时间，按时间倒序
    times = sorted(set(times), reverse=True)[:8]
    return times


def collect(ctx: Context) -> list[Event]:
    events: list[Event] = []
    if not os.path.isdir(PREFETCH_DIR):
        return events
    try:
        names = os.listdir(PREFETCH_DIR)
    except PermissionError:
        return events
    for name in names:
        if not name.lower().endswith(".pf"):
            continue
        path = os.path.join(PREFETCH_DIR, name)
        try:
            with open(path, "rb") as fh:
                blob = fh.read()
        except OSError:
            continue
        data = _decompress(blob) or b""
        exe = ""
        if len(data) > 0x10 + 60:
            exe = data[0x10:0x10 + 60].decode("utf-16-le", "replace").split("\x00")[0]
        if not exe:
            exe = name.split("-")[0]
        times = _run_times(data) if data else []
        try:
            mtime = filetime_to_dt(int(os.path.getmtime(path) * 10_000_000 + 116444736000000000))
        except OSError:
            mtime = None
        picked = times or ([mtime] if mtime else [])
        for dt in picked:
            if not ctx.keep(dt):
                continue
            events.append(Event(dt, NAME, "程序执行",
                                exe, os.path.join(PREFETCH_DIR, name),
                                f"Prefetch 记录 · 共 {len(times) or 1} 个运行时间点",
                                fields={"可执行文件": exe, "Prefetch 文件": name,
                                        "运行时间点数": str(len(times) or 1)}))
    if not events and not is_admin():
        return events
    return events[: ctx.max_items]
