"""采集上下文：全局时间窗口等参数。"""
from __future__ import annotations

import datetime as _dt
from dataclasses import dataclass


@dataclass(slots=True)
class Context:
    days: int = 0            # 0 = 不限，仅按数据源自身容量
    max_items: int = 4000    # 单数据源上限，防止界面被淹没

    @property
    def since(self) -> _dt.datetime | None:
        return _dt.datetime.now() - _dt.timedelta(days=self.days) if self.days else None

    def keep(self, dt: _dt.datetime | None) -> bool:
        if dt is None:
            return True
        since = self.since
        return True if since is None else dt >= since
