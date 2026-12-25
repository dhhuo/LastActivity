"""ShellBags：资源管理器“打开过哪些文件夹”的痕迹。

数据在 BagMRU 键下按层级递归：一个节点的值名 0/1/2… 是该文件夹里的条目序号，
值体是 Shell 条目（ITEMID）二进制，里面带文件夹名（卷条目只有盘符）；
同名子键继续记录更下一层。键的最后写入时间就是该文件夹最后一次被浏览的时间，因此时间标为近似。

BagMRU 在 UsrClass.dat（HKCU\\Software\\Classes\\Local Settings\\...）与 NTUSER.DAT
（HKCU\\Software\\Microsoft\\Windows\\Shell\\...）两处，注册表 API 直接可读，不必解析 hive 文件。
"""
from __future__ import annotations

import re
import struct
import winreg

from ..constants import resolve_known_folder, shell_name
from ..model import GROUP_USER, Event
from ..util import key_last_write
from .context import Context

NAME = "文件夹痕迹"
GROUP = GROUP_USER

ROOTS = [
    (r"Software\Classes\Local Settings\Software\Microsoft\Windows\Shell\BagMRU", "UsrClass"),
    (r"Software\Microsoft\Windows\Shell\BagMRU", "NTUSER"),
]

TYPE_NAMES = {
    0x1F: "根/已知文件夹", 0x2F: "卷（盘符）", 0x30: "文件或目录", 0x31: "目录",
    0x32: "文件", 0x35: "目录（含视图）", 0x41: "网络位置", 0x42: "网络共享",
    0x61: "URI", 0x71: "控制面板项", 0x74: "用户属性",
}

_BAD = re.compile(r"[\x00-\x1f\x7f\ue000-\uf8ff\ud800-\udfff]")
_ALLOWED = re.compile(r"[\w\u4e00-\u9fff\u3000-\u303f\-. ()（）\[\]{}·、,&#@!+$%~^=]")


def _ok_char(ch: str) -> bool:
    code = ord(ch)
    if 0x20 <= code <= 0x7E:
        return True
    if 0x4E00 <= code <= 0x9FFF:          # 常用汉字
        return True
    if 0x3000 <= code <= 0x303F:          # 中文标点
        return True
    if 0xFF01 <= code <= 0xFF65:          # 全角字符
        return True
    if 0x3040 <= code <= 0x30FF:          # 日文假名
        return True
    return False


def _printable(text: str) -> bool:
    return all(_ok_char(ch) for ch in text)


def _counted_utf16(blob: bytes) -> str:
    """Shell 条目里的长名是「2 字节字符数 + UTF-16 字符串（含结尾 \\0）」。

    只在“计数正好等于实际长度、且以 \\0 收尾、字符都在常见字面范围”时才采纳，
    否则宁可退回类型占位，也不把错位解出来的乱码当成文件夹名。
    """
    best = ""
    for offset in range(12, max(13, len(blob) - 4)):
        count = struct.unpack_from("<H", blob, offset)[0]
        if not 2 <= count <= 260:
            continue
        end = offset + 2 + count * 2
        if end > len(blob):
            continue
        try:
            text = blob[offset + 2:end].decode("utf-16-le")
        except UnicodeDecodeError:
            continue
        if not text.endswith("\x00") or "\x00" in text[:-1]:
            continue
        name = text[:-1]
        if 2 <= len(name) <= 120 and _printable(name) and len(name) > len(best):
            best = name.strip(" .")
    return best


def _short_name(blob: bytes) -> str:
    """文件条目的短名：两种存法都要试——纯 ASCII 时是 ANSI，含中文时直接是 UTF-16。"""
    ascii_buf = blob[14:26]
    raw = ascii_buf.split(b"\x00")[0]
    ascii_name = ""
    if raw and all(32 <= b < 127 for b in raw):
        ascii_name = raw.decode("ascii").strip()

    utf16_name = ""
    chars: list[str] = []
    for offset in range(14, min(len(blob) - 1, 14 + 80), 2):
        code = struct.unpack_from("<H", blob, offset)[0]
        if code == 0:
            break
        ch = chr(code)
        if not _ok_char(ch):
            chars = []
            break
        chars.append(ch)
    if len(chars) >= 2:
        utf16_name = "".join(chars).strip()

    return utf16_name if len(utf16_name) > len(ascii_name) else ascii_name


def _guid_at(blob: bytes, offset: int) -> str | None:
    if len(blob) < offset + 16:
        return None
    try:
        d1, d2, d3 = struct.unpack_from("<IHH", blob, offset)
        rest = blob[offset + 8:offset + 16]
        return (f"{d1:08X}-{d2:04X}-{d3:04X}-{rest[0]:02X}{rest[1]:02X}-"
                + "".join(f"{b:02X}" for b in rest[2:]))
    except struct.error:
        return None


def _item_name(blob: bytes) -> tuple[str, str]:
    """返回 (显示名, 类型说明)。"""
    btype = blob[2] if len(blob) >= 3 else 0
    label = TYPE_NAMES.get(btype, f"条目 0x{btype:02X}")

    if btype == 0x2F:                                    # 卷：盘符以 ASCII 存在条目里
        letters = re.findall(rb"[A-Za-z]:", blob)
        if letters:
            return letters[0].decode("ascii").upper() + "\\", label
    if btype in (0x1F, 0x74):
        guid = _guid_at(blob, 4)
        if guid:
            resolved = shell_name(guid) or resolve_known_folder(guid)
            if resolved:
                return resolved.rstrip("\\") or resolved, label

    name = _counted_utf16(blob)
    if len(name) < 2:
        name = _short_name(blob)
    return (name or label), label


def _open(path: str):
    try:
        return winreg.OpenKey(winreg.HKEY_CURRENT_USER, path)
    except OSError:
        return None


def _node(path: str) -> tuple[dict[str, bytes], list[str]]:
    """读一个 BagMRU 节点：序号→条目数据，以及子键序号列表。"""
    values: dict[str, bytes] = {}
    subs: list[str] = []
    key = _open(path)
    if key is None:
        return values, subs
    try:
        n_sub, n_val, _write = winreg.QueryInfoKey(key)
        for i in range(n_val):
            try:
                name, data, _typ = winreg.EnumValue(key, i)
            except OSError:
                break
            if isinstance(data, bytes) and len(data) >= 6 and name.isdigit():
                values[name] = data
        for i in range(n_sub):
            try:
                subs.append(winreg.EnumKey(key, i))
            except OSError:
                break
    finally:
        key.Close()
    return values, subs


def _join(parts: list[str]) -> str:
    """盘符结尾自带反斜杠，拼路径时不要拼出 D:\\\\ 这种双斜杠。"""
    out = ""
    for part in parts:
        if not out:
            out = part
        elif out.endswith("\\"):
            out += part
        else:
            out += "\\" + part
    return out


def collect(ctx: Context) -> list[Event]:
    events: list[Event] = []
    seen: set[str] = set()
    for root_path, hive in ROOTS:
        if key_last_write(winreg.HKEY_CURRENT_USER, root_path) is None:
            continue
        # 显式栈：每项是（注册表路径, 这一层所属文件夹的名字链, 深度）
        stack: list[tuple[str, list[str], int]] = [(root_path, [], 0)]
        visited = 0
        while stack and len(events) < 400 and visited < 900:
            path, chain, depth = stack.pop()
            visited += 1
            dt = key_last_write(winreg.HKEY_CURRENT_USER, path)
            values, subs = _node(path)
            names: dict[str, str] = {}
            for index, blob in values.items():
                name, label = _item_name(blob)
                names[index] = name
                full = _join(chain + [name])
                mark = full.lower()
                if not name or mark in seen:
                    continue
                seen.add(mark)
                fields = {"层级": str(depth + 1), "条目类型": label, "来源 hive": hive,
                          "注册表位置": path}
                if chain:
                    fields["上级文件夹"] = _join(chain)
                events.append(Event(dt, NAME, "文件夹浏览痕迹", name[:80], full[:260],
                                    f"{label} · 第 {depth + 1} 层"
                                    + ("" if chain else " · 起始位置"),
                                    approx=True, fields=fields))
            if depth >= 10 or len(events) >= 400:
                continue
            for sub in subs:
                if not sub.isdigit():
                    continue
                child = chain + [names.get(sub, f"#{sub}")]
                stack.append((f"{path}\\{sub}", child, depth + 1))
    events.sort(key=lambda e: e.time, reverse=True)
    return events[:400]
