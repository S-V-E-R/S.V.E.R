import { readFile } from "node:fs/promises";
import { join } from "node:path";
import { ImageResponse } from "next/og";
import { factionInfo } from "../../../../lib/factions";
import { duration, isYear, lasted, periodName, type Recap } from "../../../../lib/recaps";
import { apiGet } from "../../../../lib/server-api";
import { cardFonts, clip, corners, pngUrl, THEMES } from "../../../../lib/share-card";
import { currentAccount } from "../../../session";

/** The recap as a picture to save or share. Drawn for the signed-in person only, and never cached. */
export async function GET(_request: Request, { params }: { params: Promise<{ period: string }> }) {
  const { period } = await params;
  const [account, { data }] = await Promise.all([currentAccount(), apiGet<Recap>(`/api/me/recaps/${encodeURIComponent(period)}`)]);
  if (!account || !data) return new Response(null, { status: 404, headers: { "Cache-Control": "no-store" } });
  const t = THEMES[account.faction ?? "neutral"];
  const [fonts, crest] = await Promise.all([cardFonts(), account.faction ? readFile(join(process.cwd(), "public/factions", `${account.faction}.webp`)).then(pngUrl).catch(() => null) : null]);
  const { viewer: v, creator: c } = data;
  const n = (value: number) => value.toLocaleString("en-US");
  const time = (hours: number, what: string) => { const [value, unit] = hours > 0 ? lasted(hours) : [0, "hour"]; return [value, `${unit === "hour" ? "Hours" : "Minutes"} ${what}`] as const; };
  const watched = ([time(v.hours, "watched"), [v.streams, "Streams watched"], [v.channels, "Channels watched"]] as const).filter(([value]) => value > 0);
  const channel = c ? ([time(c.live_hours, "live"), time(c.watch_hours, "viewed"), [c.gained, "New followers"]] as const).filter(([value]) => value > 0) : [];
  const row = (figures: readonly (readonly [number, string])[]) => <div style={{ display: "flex", gap: 24, marginTop: 24 }}>{figures.map(([value, label]) =>
    <div key={label} style={{ display: "flex", flexDirection: "column", flex: 1, padding: "20px 24px", border: `1px solid ${t.accent}`, background: "#07080B" }}>
      <span style={{ fontFamily: "Cinzel", fontSize: 60, color: t.light }}>{n(value)}</span><span style={{ fontSize: 26, color: "#A3A6AE" }}>{label}</span>
    </div>)}</div>;
  const heading = (text: string) => <div style={{ display: "flex", marginTop: 48, fontWeight: 600, fontSize: 28, letterSpacing: 4, textTransform: "uppercase", color: t.accent }}>{text}</div>;
  // The channels share the card with a streamer's own figures, so there's room for fewer.
  const top = v.top.slice(0, c ? 3 : 5);
  return new ImageResponse(
    <div style={{ display: "flex", flexDirection: "column", width: "100%", height: "100%", position: "relative", padding: "88px 88px", background: "#07080B", color: "#F2F0EA", fontFamily: "Barlow" }}>
      {corners(t.accent)}
      <div style={{ display: "flex", alignItems: "center", justifyContent: "space-between" }}>
        <div style={{ display: "flex", flexDirection: "column" }}>
          <span style={{ fontWeight: 600, fontSize: 32, color: t.accent }}>@{account.username}{account.faction ? ` · ${factionInfo(account.faction).name}` : ""}</span>
          <span style={{ fontFamily: "Cinzel", fontSize: isYear(period) ? 120 : 76, lineHeight: 1.15, color: t.light }}>{periodName(period)}</span>
        </div>
        {/* eslint-disable-next-line @next/next/no-img-element -- drawn into a picture, not a page */}
        {crest && <img src={crest} width={150} height={150} alt="" />}
      </div>
      {watched.length > 0 && heading("What I watched")}{watched.length > 0 && row(watched)}
      {channel.length > 0 && heading("My channel")}{channel.length > 0 && row(channel)}
      {top.length > 0 && heading("Most watched")}
      {top.map((x, i) => <div key={i} style={{ display: "flex", alignItems: "center", gap: 24, marginTop: 20, fontSize: 36 }}>
        <span style={{ fontFamily: "Cinzel", width: 48, color: t.accent }}>{i + 1}</span><span style={{ flex: 1, fontWeight: 600 }}>{clip(x.channel.display_name, 26)}</span><span style={{ color: "#A3A6AE" }}>{duration(x.hours)}</span>
      </div>)}
      <div style={{ position: "absolute", bottom: 72, left: 88, right: 88, display: "flex", justifyContent: "space-between", alignItems: "center" }}>
        <span style={{ fontFamily: "Cinzel", fontSize: 40, letterSpacing: 4, color: t.light }}>S.V.E.R</span>
        <span style={{ display: "flex", fontWeight: 600, fontSize: 28, color: "#0A0A0C", background: t.accent, padding: "6px 16px" }}>{c ? `sver.tv/${account.username}` : "sver.tv"}</span>
      </div>
    </div>,
    { width: 1080, height: 1350, fonts, headers: { "Cache-Control": "private, no-store" } },
  );
}
