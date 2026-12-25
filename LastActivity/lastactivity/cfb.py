"""极简复合文档（Compound File Binary / OLE2）读取器，用于解析 JumpList。"""
from __future__ import annotations

import struct

MAGIC = b"\xd0\xcf\x11\xe0\xa1\xb1\x1a\xe1"
END_OF_CHAIN = 0xFFFFFFFE
FREE_SECT = 0xFFFFFFFF
MAXREGSECT = 0xFFFFFFFA


class DirEntry:
    __slots__ = ("name", "type", "start", "size", "left", "right", "child")

    def __init__(self, name, typ, start, size, left, right, child):
        self.name = name
        self.type = typ          # 1=storage 2=stream 5=root
        self.start = start
        self.size = size
        self.left = left
        self.right = right
        self.child = child

    def __repr__(self):
        return f"<DirEntry {self.name!r} type={self.type} size={self.size}>"


class CompoundFile:
    def __init__(self, data: bytes):
        if data[:8] != MAGIC:
            raise ValueError("不是复合文档")
        self.data = data
        self.sector_size = 1 << struct.unpack_from("<H", data, 30)[0]
        self.mini_size = 1 << struct.unpack_from("<H", data, 32)[0]
        n_fat = struct.unpack_from("<I", data, 44)[0]
        dir_start = struct.unpack_from("<I", data, 48)[0]
        self.mini_cutoff = struct.unpack_from("<I", data, 56)[0]
        mini_fat_start = struct.unpack_from("<I", data, 60)[0]
        n_mini_fat = struct.unpack_from("<I", data, 64)[0]
        difat_start = struct.unpack_from("<I", data, 68)[0]
        n_difat = struct.unpack_from("<I", data, 72)[0]

        difat = list(struct.unpack_from("<109I", data, 76))
        sect, guard = difat_start, 0
        while sect < MAXREGSECT and guard < n_difat + 8:
            buf = self._sector(sect)
            if not buf:
                break
            vals = struct.unpack_from("<%dI" % (len(buf) // 4), buf, 0)
            difat.extend(vals[:-1])
            sect = vals[-1]
            guard += 1

        fat: list[int] = []
        per = self.sector_size // 4
        for fs in difat:
            if fs >= MAXREGSECT or len(fat) >= n_fat * per:
                continue
            buf = self._sector(fs)
            if buf:
                fat.extend(struct.unpack_from("<%dI" % (len(buf) // 4), buf, 0))
        self.fat = fat

        self.minifat: list[int] = []
        sect = mini_fat_start
        guard = 0
        while sect < MAXREGSECT and guard <= n_mini_fat + 8:
            buf = self._sector(sect)
            if not buf:
                break
            self.minifat.extend(struct.unpack_from("<%dI" % (len(buf) // 4), buf, 0))
            sect = self.fat[sect] if sect < len(self.fat) else END_OF_CHAIN
            guard += 1

        self.entries = self._read_dir(dir_start)
        self.root = self.entries[0] if self.entries else None
        self.mini_stream = self._read_chain(self.root.start, self.root.size) if self.root else b""

    # ------------------------------------------------------------ 底层
    def _sector(self, index: int) -> bytes:
        off = (index + 1) * self.sector_size
        return self.data[off:off + self.sector_size]

    def _read_chain(self, start: int, size: int | None = None, mini: bool = False) -> bytes:
        chunks = []
        fat = self.minifat if mini else self.fat
        unit = self.mini_size if mini else self.sector_size
        sect, guard = start, 0
        while sect < MAXREGSECT and guard < len(fat) + 16:
            if mini:
                off = sect * unit
                chunks.append(self.mini_stream[off:off + unit])
            else:
                chunks.append(self._sector(sect))
            if sect >= len(fat):
                break
            sect = fat[sect]
            guard += 1
        out = b"".join(chunks)
        return out[:size] if size is not None else out

    def _read_dir(self, start: int) -> list[DirEntry]:
        raw = self._read_chain(start)
        entries = []
        for off in range(0, len(raw) - 127, 128):
            name_len = struct.unpack_from("<H", raw, off + 64)[0]
            typ = raw[off + 66]
            if typ not in (1, 2, 5):
                entries.append(DirEntry("", typ, 0, 0, 0, 0, 0))
                continue
            name = raw[off:off + max(0, name_len - 2)].decode("utf-16-le", "replace")
            start_sec = struct.unpack_from("<I", raw, off + 116)[0]
            size = struct.unpack_from("<Q", raw, off + 120)[0]
            left, right, child = struct.unpack_from("<III", raw, off + 68)
            entries.append(DirEntry(name, typ, start_sec, size, left, right, child))
        return entries

    # ------------------------------------------------------------ 对外
    def streams(self) -> dict[str, bytes]:
        """返回全部流：{名称: 数据}，仅根级与一级子存储内的流。"""
        out: dict[str, bytes] = {}
        visited: set[int] = set()

        def walk(idx: int, prefix: str, depth: int):
            if idx <= 0 or idx >= len(self.entries) or idx in visited or depth > 3:
                return
            visited.add(idx)
            e = self.entries[idx]
            if e.type == 2:
                out[prefix + e.name] = self.read_stream(e)
            walk(e.left, prefix, depth + 1)
            walk(e.right, prefix, depth + 1)
            walk(e.child, prefix + (e.name + "/" if e.type == 1 else ""), depth + 1)

        if self.root:
            walk(self.root.child, "", 0)
        return out

    def read_stream(self, e: DirEntry) -> bytes:
        mini = e.size < self.mini_cutoff
        return self._read_chain(e.start, e.size, mini=mini)
