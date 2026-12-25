"""常量与名称映射：UserAssist 分组、Shell 命名空间、时间线活动类型。"""
from __future__ import annotations

import ctypes
import ctypes.wintypes as wt
import uuid

# UserAssist 容器 GUID -> (行为类型, 说明)
USERASSIST_GROUPS = {
    "CEBFF5CD-ACE2-4F4F-9178-9926F41749EA": ("程序执行", "从资源管理器启动的程序"),
    "F4E57C4B-2036-45F0-A9AB-443BCFE33D9F": ("快捷方式打开", "从资源管理器打开的快捷方式"),
    "A3D53349-6E61-4557-8FC7-0028EDCEEBF6": ("Shell 对象", "Shell 命名空间对象"),
    "9E04CAB2-CC14-11DF-BB8C-A2F1DED72085": ("系统会话", "会话控制记录"),
    "B267E3AD-A825-4A09-82B9-EEC22AA3B847": ("系统会话", "会话控制记录"),
    "BCB48336-4DDD-48FF-BB0B-D3190DACB3E2": ("系统会话", "会话控制记录"),
    "CAA59E3C-4792-41A5-9909-6A6A8D32490E": ("系统会话", "会话控制记录"),
    "F2A1CB5A-E3CC-4A2E-AF9D-505A7009D442": ("系统会话", "会话控制记录"),
    "FA99DFC7-6AC2-453A-A5E2-5E2AFF4507BD": ("系统会话", "会话控制记录"),
}

# 常见 Shell 命名空间 GUID
SHELL_NAMESPACES = {
    "20D04FE0-3AEA-1069-A2D8-08002B30309D": "此电脑",
    "645FF040-5081-101B-9F08-00AA002F954E": "回收站",
    "F02C1A0D-BE21-4350-88B0-7367FC96EF3C": "网络",
    "031E4825-7B94-4DC3-B131-E946B44C8DD5": "库",
    "59031A47-3F72-44A7-89C5-5595FE6B30EE": "用户文件夹",
    "21EC2020-3AEA-1069-A2DD-08002B30309D": "控制面板",
    "871C5380-42A0-1069-A2EA-08002B30309D": "Internet Explorer",
    "1AC14E77-02E7-4E5D-B744-2EB1AE5198B7": "系统目录",
    "6D809377-6AF0-444B-8957-A3773F02200E": "Program Files",
    "7C5A40EF-A0FB-4BFC-874A-C0F2E0B9FA8E": "Program Files (x86)",
    "905E63B6-C1BF-494E-B29C-65B732D3D21A": "Program Files",
    "DE974D24-D9C6-4D3E-BF91-F4455120B917": "Program Files (x86)",
}

ACTIVITY_TYPES = {
    1: "卡片已固定", 2: "打开", 3: "关闭", 4: "后台激活",
    5: "前台使用", 6: "后台运行", 10: "未知", 11: "活动记录",
    16: "剪贴板", 17: "应用通知", 18: "?", 19: "?",
}

_ole32 = ctypes.windll.ole32
_shell32 = ctypes.windll.shell32


class GUID(ctypes.Structure):
    _fields_ = [("Data1", ctypes.c_uint32), ("Data2", ctypes.c_uint16),
                ("Data3", ctypes.c_uint16), ("Data4", ctypes.c_ubyte * 8)]


def resolve_known_folder(guid_text: str) -> str | None:
    """用 SHGetKnownFolderPath 把 knownfolder GUID 解析成真实路径。"""
    try:
        u = uuid.UUID(guid_text.strip("{}"))
    except ValueError:
        return None
    raw = u.bytes_le
    g = GUID()
    ctypes.memmove(ctypes.byref(g), raw, len(raw))
    out = ctypes.c_wchar_p()
    rc = _shell32.SHGetKnownFolderPath(ctypes.byref(g), 0, None, ctypes.byref(out))
    if rc != 0:
        return None
    try:
        return out.value
    finally:
        _ole32.CoTaskMemFree(out)


def shell_name(guid_text: str) -> str | None:
    return SHELL_NAMESPACES.get(guid_text.strip("{}").upper())
