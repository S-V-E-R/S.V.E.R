"""Checks infra/plays/watchdog.py's decision logic: python scripts/check-plays-watchdog.py"""
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent.parent / "infra" / "plays"))
import watchdog  # noqa: E402

restarts = []
s = watchdog.check({}, 100, 1000, restarts.append)
s = watchdog.check(s, 160, 1060, restarts.append)
assert (s["failures"], s["problem"], restarts) == (0, None, []), "a moving picture is healthy"
s = watchdog.check(s, 160, 1120, restarts.append)
assert (s["failures"], restarts) == (1, []), "one still check is not enough"
s = watchdog.check(s, None, 1180, restarts.append)
assert len(restarts) == 1 and s["failures"] == 0, "two restart the game"
assert restarts[0] == s and s["reason"] == "no video at the origin", "saved, with its reason, before restarting"
fixed = watchdog.check(s, 300, 1240, restarts.append)
assert s["problem"] is None and fixed["problem"] is None, "a restart that worked is nobody's problem"
s = watchdog.check(s, None, 1240, restarts.append)
s = watchdog.check(s, None, 1300, restarts.append)
assert len(restarts) == 1 and "still not advancing" in s["problem"], "no restart loop within five minutes"
for at in range(1360, 1540, 60):
    s = watchdog.check(s, None, at, restarts.append)
    assert "still not advancing" in s["problem"], "reported without a gap, through the next restart"
assert len(restarts) == 2, "tried again after five minutes"
before = dict(s)
s = watchdog.check(s, watchdog.UNKNOWN, 1540, restarts.append)
assert s == before and len(restarts) == 2, "an unreachable Core never restarts the game"
s = watchdog.check(s, 360, 1600, restarts.append)
assert s["problem"] is None, "it clears once the picture moves"
# Restarts that work but keep coming: one email's worth from the third in a day, then once a day.
s, restarts, reports = {}, [], []
for at in range(10_000, 10_000 + 2 * 86400, 60):
    s = watchdog.check(s, 5 if at % 7200 < 180 else at, at, restarts.append)
    if s["problem"]:
        assert "times in 24 hours" in s["problem"] and "stopped advancing" in s["problem"]
        reports.append(at)
starts = [at for at in reports if at - 60 not in reports]
assert len(restarts) >= 20 and len(starts) == 2 and starts[1] - starts[0] >= 86400, (len(restarts), starts)
assert len(reports) == 122, "61 minutes each: past an earlier alert's hour, too short for a second email"
# The runner's heartbeat: a hung main loop fails even while audio keeps the playlist moving.
beat = lambda at, mode, changed: {"at": at, "mode": mode, "frame": 7, "changed": changed}  # noqa: E731
restarts = []
s = watchdog.check({}, 1, 5000, restarts.append, beat(5000, "chat", 5000))
s = watchdog.check(s, 2, 5060, restarts.append, beat(4950, "chat", 4950))
assert s["failures"] == 1 and "silent for 110 seconds" in s["reason"], "a heartbeat over 90 seconds old is a stopped game"
s = watchdog.check(s, 3, 5120, restarts.append, beat(5110, "chat", 1000))
assert s["failures"] == 0, "in chat mode a still screen is people deciding"
# December 2026: the AI walked in circles and each check happened to see the same picture.
for n in range(10):
    at = 5180 + 60 * n
    s = watchdog.check(s, 10 + n, at, restarts.append, beat(at, "rl", at - 5))
assert restarts == [] and s["failures"] == 0, "the same picture again is not a still picture"
for n in range(5):
    at = 5780 + 60 * n
    s = watchdog.check(s, 30 + n, at, restarts.append, beat(at, "rl", 5780))
assert restarts == [], "three minutes without a new picture are allowed"
s = watchdog.check(s, 40, 6080, restarts.append, beat(6080, "rl", 5780))
assert len(restarts) == 1 and "not changed for 300 seconds" in s["reason"], "a truly still picture restarts the game"
old = {"at": 7000, "mode": "rl", "frame": 7}
assert watchdog.check({}, 1, 7000, restarts.append, old)["failures"] == 0, "an older runner sends no time"
# The story marker: three hours of AI mode without a new furthest objective is reported once, then once a day.
beat = lambda mode, marker: {"mode": mode, "progress": marker}  # noqa: E731
s, reports = {}, []
for at in range(0, 2 * 86400, 60):
    mode = "chat" if 3600 <= at < 7200 else "rl"  # An hour of viewers doesn't count as AI time.
    s = watchdog.stalled(s, at, beat(mode, [90, 3, 140]))
    if s["stall"] and (not reports or at - reports[-1] > watchdog.REPORT_FOR + 60):
        reports.append(at)
assert reports == [4 * 3600, 4 * 3600 + 86400], f"reported at three AI hours, then daily: {reports}"
assert watchdog.stalled(s, 3 * 86400, beat("rl", [91, 3, 140]))["idle"] == 0, "a new objective is progress"
assert watchdog.stalled(s, 3 * 86400, beat("rl", [90, 3, 141]))["idle"] > 86400, "a level-up is not (Dec 2026)"
assert watchdog.stalled(s, 3 * 86400, {"mode": "rl"})["stall"] is None, "an older runner sends no marker"
# The AI rewinds to a map's entrance and wins the same level again: old ground, not progress.
s = watchdog.stalled({}, 0, beat("rl", [128, 3, 78]))
s = watchdog.stalled(s, 60, beat("rl", [128, 3, 77]))
s = watchdog.stalled(s, 120, beat("rl", [128, 3, 78]))
assert (s["idle"], s["progress"]) == (120, [128, 3, 78]), "a rewind's replay is not progress"
s = watchdog.stalled(s, 180, beat("rl", [90, 3, 79]))
assert (s["idle"], s["progress"]) == (180, [128, 3, 79]), "nor is the walk back after a whiteout"
# A new run starts far below the finished one's best and is counted from its own start.
s = watchdog.stalled({"progress": [303, 8, 400], "idle": 2_900_000, "checked": 0}, 60, beat("rl", [231, 5, 250]))
assert (s["idle"], s["progress"], s["stall"]) == (60, [231, 5, 250], None), "a new run counts afresh"
s = watchdog.stalled({"progress": [100, 3, 80], "idle": 500, "checked": 0}, 60, beat("rl", [60, 2, 77]))
assert (s["idle"], s["progress"]) == (560, [100, 3, 80]), "a rewind that costs a badge is not a new run"
print("plays watchdog checks passed")
