#!/usr/bin/env python3
"""Plays watchdog (docs/PLAYS.md, reliability): run once a minute by sver-plays-watchdog.timer.

The picture is moving when the Plays stream's HLS media sequence advances at the origin. Two
checks in a row without movement restart the game service (at most once every five minutes).
The verdict goes to health.json, which the bridge forwards to Core; Core emails staff admins when
a problem lasts more than two minutes. A restart that fixed the picture is only logged, with its
reason; staff hear when it didn't, or when restarts keep repeating (once a day while they do).
"""
import json
import os
import re
import subprocess
import time
import urllib.request
from pathlib import Path

# Core's own listener on this host; the public site sits behind Cloudflare's bot checks.
SITE = os.environ.get("PLAYS_SITE", "http://127.0.0.1:18080")
CHANNEL = os.environ.get("PLAYS_CHANNEL", "")
ORIGIN_HLS = os.environ.get("PLAYS_ORIGIN_HLS", "http://127.0.0.1:8090/rebuild")
SERVICE = os.environ.get("PLAYS_SERVICE", "sver-plays")
RUN_DIR = Path(os.environ.get("PLAYS_RUN_DIR", "/var/run/sver-plays"))
RESTART_GAP = 300
# Core emails at most once an hour, after two minutes of a problem: an hour and a minute gets a report
# past an earlier alert without a second email.
REPORT_FOR = 3660
REPEATS = 3  # This many restarts within a day is a problem of its own.
DAY = 86400
UNKNOWN = "unknown"  # Core couldn't be asked; restarting the game wouldn't help.


def fetch(url):
    with urllib.request.urlopen(url, timeout=10) as response:
        return response.read(65536).decode()


def media_sequence():
    """The origin playlist's media sequence; None when the stream is gone; UNKNOWN when Core or
    the origin can't be asked (a fetch timing out or a playlist mid-rotation isn't a stopped game)."""
    try:
        live = json.loads(fetch(f"{SITE}/api/channels/{CHANNEL}/live"))
    except (OSError, ValueError):
        return UNKNOWN
    found = re.search(r"/([0-9a-f]{32})\.m3u8", ((live.get("playback") or {}).get("hls")) or "")
    if not found:
        return None
    try:
        playlist = fetch(f"{ORIGIN_HLS}/{found.group(1)}.m3u8")
    except (OSError, ValueError):
        return UNKNOWN
    sequence = re.search(r"#EXT-X-MEDIA-SEQUENCE:(\d+)", playlist)
    return int(sequence.group(1)) if sequence else None


def runner_report():
    """The runner's own heartbeat (plays-runner.py writes runner.json each second): its main loop
    ticks, the mode and a hash of the last picture. None when this runner doesn't write one."""
    try:
        return json.loads((RUN_DIR / "runner.json").read_text())
    except (OSError, ValueError):
        return None


# The game's own audio keeps the stream's segments coming even when its main loop hangs, so the
# runner's heartbeat must be fresh too. In AI mode the picture must change within three minutes
# (the AI presses A after 20 seconds without one); in chat mode a still screen is people deciding.
# The runner looks every second and says when it last changed (`changed`). Comparing one picture a
# minute here mistook an AI walking in circles for a frozen game (178 restarts in December 2026).
RUNNER_STALE = 90
PICTURE_STILL = 180
# The picture can keep changing while the AI gets nowhere (it paced two tiles for 12 days in
# November 2026). The runner's heartbeat carries the adapter's story marker, the story objective
# first; AI-mode time without a new furthest objective is counted, and past STALL staff hear once,
# then once a day. Level-ups don't count: random battles kept raising levels for an hour while the
# AI walked in circles (December 29, 2026). The longest objective seen to finish by itself took 2.1
# hours, of level training.
# No restart: the same save would walk into the same spot.
STALL = int(os.environ.get("PLAYS_STALL_SECONDS", "14400"))
STALL_AGAIN = DAY


def stalled(state, now, runner):
    """The story-stall part of the state: the marker, the AI-mode seconds since it changed, when
    this was last checked, and the problem to report (None most of the time)."""
    marker = (runner or {}).get("progress")
    if not isinstance(marker, list) or not marker:
        return {"progress": None, "idle": 0, "checked": now, "stall": None}
    # Progress is the objective passing its best so far. The AI's own rewinds and the walk back
    # after a whiteout replay old ground, and that must not count.
    best = state.get("progress")
    idle = state.get("idle", 0)
    # A new run of the game starts far below the last one's best in every number. A rewind or a
    # whiteout never does: it costs at most a badge, and a whiteout costs no badges or levels.
    if (not isinstance(best, list) or len(best) != len(marker)
            or all(new <= old - 2 for new, old in zip(marker, best))):
        best, idle = marker, 0
    marker = [max(pair) for pair in zip(best, marker)]
    if marker[:1] != best[:1]:
        idle = 0
    elif runner.get("mode") == "rl":
        idle += min(now - state.get("checked", now), 120)  # A watchdog that was off counts once.
    stall = None
    if idle >= STALL and (idle - STALL) % STALL_AGAIN < REPORT_FOR:
        stall = f"Plays autonomous play has made no story progress for {int(idle // 3600)} hours of AI mode (furthest step {marker[0]})."
    return {"progress": marker, "idle": idle, "checked": now, "stall": stall}


def stopped(state, sequence, now, runner):
    """Why the picture counts as stopped, for the log; None while it moves."""
    if sequence is None:
        return "no video at the origin"
    if sequence == state.get("sequence"):
        return "the video stopped advancing"
    if runner is not None:
        silent = now - float(runner.get("at", 0))
        if silent > RUNNER_STALE:
            return f"the game loop has been silent for {int(silent)} seconds"
        still = now - float(runner.get("changed", now))
        if runner.get("mode") == "rl" and still > PICTURE_STILL:
            return f"the picture has not changed for {int(still)} seconds"
    return None


def check(state, sequence, now, restart, runner=None):
    """One pass. Returns the new state; calls restart(state) when the picture has stopped."""
    if sequence == UNKNOWN:
        return state
    reason = stopped(state, sequence, now, runner)
    failures = state.get("failures", 0) + 1 if reason else 0
    broken = state.get("broken", False) and bool(reason)  # A restart didn't help, so far.
    restarts = [at for at in state.get("restarts", []) if now - at < DAY]
    repeats_at = state.get("repeats_at", -DAY)
    restarting = failures >= 2 and now - max(restarts, default=0) >= RESTART_GAP
    if restarting:
        restarts, failures = [*restarts, now], 0
        if len(restarts) >= REPEATS and now - repeats_at >= DAY:
            repeats_at = now
    elif failures >= 2:
        broken = True
    problem = None
    if broken:
        problem = f"The Plays picture is still not advancing after an automatic restart: {reason}."
    elif now - repeats_at < REPORT_FOR:
        problem = f"The Plays game was restarted {len(restarts)} times in 24 hours. Last reason: {reason or state.get('reason')}."
    after = {"sequence": sequence, "failures": failures, "broken": broken, "restarts": restarts,
             "repeats_at": repeats_at, "reason": reason or state.get("reason"), "problem": problem}
    if restarting:
        restart(after)
    return after


def main():
    if not CHANNEL:
        raise SystemExit("PLAYS_CHANNEL is required")
    RUN_DIR.mkdir(parents=True, exist_ok=True)
    path = RUN_DIR / "watchdog.json"
    try:
        state = json.loads(path.read_text())
    except (OSError, ValueError):
        state = {}

    def restart(next_state):
        # Saved first, so a restart that outlasts the timeout can't lose its time and let
        # the next run restart again straight away.
        path.write_text(json.dumps(next_state))
        print(f"plays_watchdog restart service={SERVICE} reason={next_state['reason']}", flush=True)
        try:
            subprocess.run(["systemctl", "restart", SERVICE], check=False, timeout=90)
        except (subprocess.TimeoutExpired, OSError) as error:
            print(f"plays_watchdog restart_slow ({type(error).__name__})", flush=True)

    now, runner = time.time(), runner_report()
    stall = stalled(state, now, runner)
    state = {**stall, **check(state, media_sequence(), now, restart, runner)}
    path.write_text(json.dumps(state))
    problem = state.get("problem") or stall["stall"]
    health = RUN_DIR / "health.json"
    health.write_text(json.dumps({"problem": problem}))
    health.chmod(0o644)
    if problem:
        print(f"plays_watchdog problem={problem}", flush=True)


if __name__ == "__main__":
    main()
