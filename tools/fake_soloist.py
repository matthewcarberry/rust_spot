#!/usr/bin/env python3
"""Fake Soloist for local testing: speaks the documented WebSocket protocol."""
import asyncio, json, sys, os, time, argparse
import websockets

ap = argparse.ArgumentParser()  # mirrors the real soloist flags we use
ap.add_argument("--device-name"); ap.add_argument("--api-key"); ap.add_argument("--data-dir")
ap.add_argument("--ws"); ap.add_argument("--initial-volume", type=int, default=60)
a = ap.parse_args()
os.makedirs(a.data_dir, exist_ok=True)
LOG = open(os.path.join(a.data_dir or ".", "commands.log"), "a")

def ent(uri, typ, name, dur=None, creators=(), parent=None, cover=None):
    d = {"identity": {"name": name}}
    if dur: d["playback"] = {"duration_ms": dur}
    if creators: d["creators"] = [{"entity": ent(f"spotify:artist:{i}", "artist", c)} for i, c in enumerate(creators)]
    if parent: d["parent"] = {"entity": parent}
    if cover: d["visual_identity"] = {"cover": [{"url": cover, "size": "default"}]}
    return {"uri": uri, "entity_type": typ, "decorations": d}

album = ent("spotify:album:alb1", "album", "Northern Lights")
S = {"status": "playing", "pos": 83000, "ts": time.time()*1000, "vol": a.initial_volume, "shuffle": False, "repeat": "context"}
def state():
    return {"type": "playback_state", "status": S["status"],
            "item": ent("spotify:track:t1", "track", "Midnight Drive", 214000, ["The Example Band", "Guest Singer"], album),
            "context": ent("spotify:playlist:p1", "playlist", "Evening Mix"),
            "position": {"position_ms": S["pos"], "timestamp_ms": S["ts"], "speed": 1.0 if S["status"]=="playing" else 0.0},
            "volume": S["vol"], "is_active": True,
            "options": {"shuffle": S["shuffle"], "repeat": S["repeat"], "playback_speed": 1.0, "modes": {}},
            "available_actions": {}}

async def handler(ws):
    await ws.send(json.dumps({"type": "auth_state", "logged_in": True, "is_active": True, "device_name": a.device_name}))
    await ws.send(json.dumps(state()))
    async for m in ws:
        LOG.write(m + "\n"); LOG.flush()
        c = json.loads(m)
        cmd = c.get("command")
        if cmd == "get_queue":
            q = [{"uid": f"u{i}", "source": "context", "item": ent(f"spotify:track:q{i}", "track", f"Upcoming Song {i}", 180000, ["Some Artist"])} for i in range(1, 8)]
            await ws.send(json.dumps({"type": "queue_changed", "previous": [], "upcoming": q}))
            continue
        await ws.send(json.dumps({"type": "command_result", "command": cmd}))
        if cmd in ("pause", "play"):
            now = time.time()*1000
            if S["status"] == "playing": S["pos"] += now - S["ts"]
            S["ts"] = now; S["status"] = "paused" if cmd == "pause" else "playing"
            await ws.send(json.dumps({"type": "playback_changed", "status": S["status"]}))
        elif cmd == "set_volume":
            S["vol"] = c["volume"]; await ws.send(json.dumps({"type": "volume_changed", "volume": S["vol"]}))
        elif cmd == "set_shuffle":
            S["shuffle"] = c["enabled"]; await ws.send(json.dumps({"type": "options_changed", "options": {"shuffle": S["shuffle"], "repeat": S["repeat"]}}))
        elif cmd == "seek":
            S["pos"] = c["position_ms"]; S["ts"] = time.time()*1000
            await ws.send(json.dumps({"type": "position_sync", "position": {"position_ms": S["pos"], "timestamp_ms": S["ts"], "speed": 1.0}}))

async def main():
    host, port = a.ws.rsplit(":", 1)
    async with websockets.serve(handler, host, int(port)) as srv:
        real = srv.sockets[0].getsockname()[1]
        os.makedirs(a.data_dir, exist_ok=True)
        open(os.path.join(a.data_dir, "ws.addr"), "w").write(host)
        open(os.path.join(a.data_dir, "ws.port"), "w").write(str(real))
        await asyncio.Future()
asyncio.run(main())
