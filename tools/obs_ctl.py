#!/usr/bin/env python3
"""obs-websocket 的最小客户端：起录 / 停录 / 找刚录好的文件。

用法（uv 会自动装 websockets）：
    uv run --with websockets tools/obs_ctl.py start
    uv run --with websockets tools/obs_ctl.py stop [目录]
"""
from __future__ import annotations

import asyncio
import glob
import json
import os
import pathlib
import sys
import time
import urllib.request

URL = "ws://127.0.0.1:4455"


async def rpc(requests):
    import websockets

    async with websockets.connect(URL, max_size=None) as ws:
        # 先握手：收 Hello(0) → 发 Identify(1)。即使没开鉴权也必须 Identify，
        # 否则 OBS 直接 4007 断线（第一次就踩了）
        hello = json.loads(await ws.recv())
        assert hello.get("op") == 0, f"奇怪的握手包：{hello}"
        await ws.send(json.dumps({"op": 1, "d": {"rpcVersion": 1, "eventSubscriptions": 0}}))
        while True:
            msg = json.loads(await ws.recv())
            if msg.get("op") == 2:  # Identified
                break
        out = []
        for i, (op, fields) in enumerate(requests):
            ident = f"r{i}"
            await ws.send(json.dumps({"op": op, "d": {"requestType": fields[0], "requestId": ident, "requestData": fields[1] if len(fields) > 1 else {}}}))
            while True:
                msg = json.loads(await ws.recv())
                if msg.get("op") != 7:
                    continue
                if msg["d"].get("requestId") == ident:
                    out.append(msg["d"])
                    break
        return out


def profile_value(category: str, key: str) -> str | None:
    """从 OBS 的 basic.ini 读一个值（比 websocket 的 profile 接口省事）。"""
    # OBS 的配置目录：优先看 `OBS_CONFIG`，否则按平台默认位置拼
    # （2026-11-28 仓库公开；原来这里写死了一个人的家目录，别人跑不了）
    path = os.environ.get("OBS_CONFIG") or str(
        pathlib.Path(
            os.environ.get("XDG_CONFIG_HOME")
            or (pathlib.Path.home() / ".config")
        )
        / "obs-studio/basic/profiles/Untitled/basic.ini"
    )
    section = None
    for line in open(path, encoding="utf-8", errors="ignore"):
        line = line.strip()
        if line.startswith("[") and line.endswith("]"):
            section = line[1:-1]
        elif "=" in line and section == category:
            k, v = line.split("=", 1)
            if k == key:
                return v
    return None


def main() -> None:
    cmd = sys.argv[1] if len(sys.argv) > 1 else "status"
    if cmd == "start":
        res = asyncio.run(rpc([(6, ("StartRecord",))]))[0]
        print("start:", res.get("requestStatus", {}).get("result"))
    elif cmd == "stop":
        res = asyncio.run(rpc([(6, ("StopRecord",))]))[0]
        path = res.get("responseData", {}).get("outputPath")
        print("stop:", res.get("requestStatus", {}).get("result"), path or "")
        if path:
            print("FILE=" + path)
    elif cmd == "status":
        res = asyncio.run(rpc([(6, ("GetRecordStatus",))]))[0]
        print(json.dumps(res.get("responseData", {}), ensure_ascii=False))
    else:
        print("用法：start | stop | status", file=sys.stderr)
        sys.exit(1)


if __name__ == "__main__":
    main()
