"""Windows Shell Link (.lnk) 最小解析器：目标路径、命令行、目标时间戳。

只实现取证最关心的字段：LocalBasePath / 网络路径 / 相对路径 / 描述 / 目标修改时间，
不依赖 pywin32 或 COM。
"""
from __future__ import annotations

import datetime as _dt
import struct

from .util import filetime_to_dt, plausibility, utf16z

LNK_MAGIC = b"\x4c\x00\x00\x00\x01\x14\x02\x00\x00\x00\x00\x00\xc0\x00\x00\x00"


class LnkInfo:
    __slots__ = ("target", "args", "workdir", "description", "target_written", "volume_serial",
                 "relative", "raw_size")

    def __init__(self):
        self.target = ""
        self.args = ""
        self.workdir = ""
        self.description = ""
        self.target_written: _dt.datetime | None = None
        self.volume_serial = ""
        self.relative = ""
        self.raw_size = 0


def _read_cstr(buf: bytes, off: int) -> str:
    if off <= 0 or off >= len(buf):
        return ""
    end = buf.find(b"\x00", off)
    if end < 0:
        return ""
    return buf[off:end].decode("mbcs", "replace")


def parse(data: bytes) -> LnkInfo | None:
    if len(data) < 0x4C or data[:4] != LNK_MAGIC[:4]:
        return None
    info = LnkInfo()
    info.raw_size = len(data)
    try:
        flags = struct.unpack_from("<I", data, 0x14)[0]
        info.target_written = filetime_to_dt(struct.unpack_from("<Q", data, 0x1C)[0])
        pos = 0x4C
        if flags & 0x1:                                   # HasLinkTargetIDList
            idl_size = struct.unpack_from("<H", data, pos)[0]
            pos += 2 + idl_size
        if flags & 0x2 and pos + 0x1C <= len(data):       # HasLinkInfo
            li_size, li_hdr, li_flags = struct.unpack_from("<III", data, pos)
            li = data[pos:pos + li_size]
            hdr = max(li_hdr, 0x1C)
            vol_off, lbp_off, cnrl_off, suffix_off = struct.unpack_from("<IIII", li, 0x0C)
            if li_flags & 0x1:                            # VolumeIDAndLocalBasePath
                base = _read_cstr(li, lbp_off) if lbp_off else ""
                suffix = _read_cstr(li, suffix_off) if suffix_off else ""
                if suffix and not base.endswith(suffix):
                    base = base.rstrip("\\") + "\\" + suffix
                info.target = base
                if vol_off and vol_off + 16 <= len(li):
                    try:
                        info.volume_serial = "%08X" % struct.unpack_from("<I", li, vol_off + 8)[0]
                    except struct.error:
                        pass
            elif li_flags & 0x2 and cnrl_off:             # CommonNetworkRelativeLink
                if cnrl_off + 0x14 <= len(li):
                    net_name_off = struct.unpack_from("<I", li, cnrl_off + 8)[0]
                    share = _read_cstr(li, cnrl_off + net_name_off) if net_name_off else ""
                    suffix = _read_cstr(li, suffix_off) if suffix_off else ""
                    info.target = share + suffix
            pos += li_size
        if pos < len(data):
            pos += 4 if flags & 0x4 else 0                # HasName(unicode)
            if flags & 0x8:                               # HasRelativePath
                try:
                    n = struct.unpack_from("<H", data, pos)[0]
                    info.relative = data[pos + 2:pos + 2 + n * 2].decode("utf-16-le", "replace").strip("\x00")
                    pos += 2 + n * 2
                except struct.error:
                    pass
            if flags & 0x10:                              # HasWorkingDir
                try:
                    n = struct.unpack_from("<H", data, pos)[0]
                    info.workdir = data[pos + 2:pos + 2 + n * 2].decode("utf-16-le", "replace").strip("\x00")
                    pos += 2 + n * 2
                except struct.error:
                    pass
            if flags & 0x20:                              # HasArguments
                try:
                    n = struct.unpack_from("<H", data, pos)[0]
                    info.args = data[pos + 2:pos + 2 + n * 2].decode("utf-16-le", "replace").strip("\x00")
                    pos += 2 + n * 2
                except struct.error:
                    pass
            if flags & 0x40:                              # HasIconLocation
                try:
                    n = struct.unpack_from("<H", data, pos)[0]
                    pos += 2 + n * 2
                except struct.error:
                    pass
        # ExtraData: 提取 EnvironmentVariableDataBlock 与 描述
        if flags & 0x80:
            end = len(data) - 4
            while pos + 8 <= end:
                block_size, sig = struct.unpack_from("<II", data, pos)
                if block_size < 8 or pos + block_size > len(data):
                    break
                if sig == 0xA0000001 and block_size >= 0x314:   # 环境变量块
                    env = data[pos + 8:pos + 0x108].decode("utf-16-le", "replace").split("\x00")[0]
                    if env and not info.target:
                        info.target = env
                elif sig == 0xA0000003:                        # 描述
                    cnt = struct.unpack_from("<H", data, pos + 8)[0]
                    info.description = data[pos + 10:pos + 10 + cnt * 2].decode("utf-16-le", "replace")
                pos += block_size
    except (struct.error, IndexError):
        pass

    if not info.target:
        info.target = info.relative
    if not plausibility(info.target_written):
        info.target_written = None
    return info


def scan_lnks(data: bytes) -> list[bytes]:
    """从 CustomDestinations 这类拼接文件里切出所有 LNK 块。"""
    out, start = [], 0
    magic = LNK_MAGIC[:4]
    while True:
        idx = data.find(magic, start)
        if idx < 0:
            break
        # 用下一个 LNK 魔数或文件末尾界定结束位置
        nxt = data.find(magic, idx + 4)
        end = nxt if nxt > 0 else len(data)
        out.append(data[idx:end])
        start = end
    return out
