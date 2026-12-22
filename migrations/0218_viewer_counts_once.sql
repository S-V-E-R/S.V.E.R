-- integrity_snapshots.counted already includes Trusted sessions (integrity::counts), but analytics
-- added the two together, so every Trusted viewer counted twice. Correct the stored days from the
-- snapshots (kept a year). Only viewer figures change: older chat counts can't be computed again.
WITH m AS (
    SELECT (s.taken_at AT TIME ZONE 'UTC')::date AS day, date_trunc('minute',s.taken_at) AS minute, b.owner_id, sum(s.counted) AS n
    FROM integrity_snapshots s JOIN broadcasts b ON b.id=s.broadcast_id GROUP BY 1,2,3),
p AS (SELECT day,max(n) AS peak FROM (SELECT day,minute,sum(n) AS n FROM m GROUP BY 1,2) x GROUP BY 1),
c AS (
    SELECT m.day,u.username,sum(m.n) AS minutes,row_number() OVER (PARTITION BY m.day ORDER BY sum(m.n) DESC) AS place
    FROM m JOIN users u ON u.id=m.owner_id GROUP BY 1,2),
d AS (
    SELECT day,round(sum(minutes)::numeric/60,1) AS hours,
        jsonb_agg(jsonb_build_object('username',username,'watch_hours',round(minutes::numeric/60,1)) ORDER BY minutes DESC) FILTER (WHERE place<=10) AS channels
    FROM c GROUP BY 1)
UPDATE ravens_eye_days r
SET stats=r.stats||jsonb_build_object('watch_hours',d.hours,'peak_viewers',p.peak,'top_channels',d.channels)
FROM d JOIN p USING(day) WHERE r.day=d.day;

WITH m AS (
    SELECT b.owner_id AS channel_id,date_trunc('minute',s.taken_at) AS minute,max(s.counted) AS n
    FROM integrity_snapshots s JOIN broadcasts b ON b.id=s.broadcast_id GROUP BY 1,2),
p AS (SELECT channel_id,(minute AT TIME ZONE 'UTC')::date AS day,max(n)::int AS peak,avg(n)::float8 AS avg FROM m GROUP BY 1,2)
UPDATE analytics_days a SET peak_viewers=p.peak,avg_viewers=p.avg
FROM p WHERE a.channel_id=p.channel_id AND a.day=p.day;

COMMENT ON COLUMN integrity_snapshots.counted IS 'The public viewer count: Counted and Trusted sessions. Never add trusted to it.';
COMMENT ON COLUMN analytics_days.avg_viewers IS 'Mean of the per-minute public viewer count that day; NULL if not live.';
