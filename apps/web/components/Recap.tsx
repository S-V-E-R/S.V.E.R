"use client";
import Link from "next/link";
import { useEffect, useRef, useState, type ReactNode } from "react";
import { useRouter } from "next/navigation";
import { send } from "../lib/client-api";
import type { Faction } from "../lib/factions";
import { against, beforeName, count, DAY_PARTS, dayParts, duration, isYear, lasted, monthName, periodName, watchRecorded, type CreatorTotals, type Recap } from "../lib/recaps";
import { useStored } from "../lib/stored";
import { Avatar } from "./Avatar";
import { Bars, ShareBars, percent } from "./Charts";
import { Crest } from "./Crest";
import { LocalTime, useBrowser } from "./Text";

// Monthly and yearly recaps (docs/RECAPS.md): a deck of cards, one figure or list to a card, swiped or stepped through.

// One mark per recap, so opening another doesn't bring back a line already dealt with.
const seenKey = (period: string) => `recap-seen:${period}`;
/** Home's line about a new recap, until it has been opened in this browser. */
export function RecapReady({ period }: { period: string }) {
  const [seen] = useStored(seenKey(period), "", "1");
  if (seen) return null;
  return <p className="notice">Your {periodName(period)} recap is ready. <Link href={`/recap/${period}`}>See your {isYear(period) ? "year" : "month"}</Link></p>;
}

type Slide = { title: string; body: ReactNode };
/** Label and figure pairs; anything that's zero is left out. */
function Figures({ rows }: { rows: [string, number | string | null | undefined][] }) {
  return <dl className="recap-figures">{rows.map(([label, value]) => !!value && <div key={label}><dt>{label}</dt><dd>{value.toLocaleString("en-US")}</dd></div>)}</dl>;
}
/** A length of time as the card's main figure: "55.2" over "hours watched". */
function Big({ hours, what, note }: { hours: number; what: string; note?: string | null }) {
  const [value, unit] = lasted(hours);
  return <p className="recap-big"><strong>{value.toLocaleString("en-US")}</strong><span>{unit}{value === 1 ? "" : "s"} {what}</span>{note && <span className="muted">{note}</span>}</p>;
}
function Categories({ rows, label }: { rows: { name: string; hours: number }[]; label: string }) {
  const most = Math.max(...rows.map(r => r.hours));
  return <ol className="recap-bars" aria-label={label}>{rows.map(r => <li key={r.name}><span>{r.name}</span><span className="muted">{duration(r.hours)}</span><span className="share-track" aria-hidden="true"><span style={{ width: `${r.hours / most * 100}%` }} /></span></li>)}</ol>;
}
/** One figure a month, for a year; null where nothing was recorded. */
function ByMonth({ id, title, unit, months, value }: { id: string; title: string; unit: string; months: Recap["months"]; value: (m: Recap["months"][number]) => number | null }) {
  return <figure><figcaption className="eyebrow">{title}</figcaption><Bars id={id} format={n => (Math.round(n * 10) / 10).toLocaleString("en-US")} bars={months.map(m => {
    const n = value(m);
    return { key: m.month, value: n, tick: monthName(m.month, "short"), title: `${monthName(m.month)}: ${n === null ? "nothing recorded" : unit === "hour" ? duration(n) : count(n, unit)}` };
  })} /></figure>;
}
const COMPARED: [string, keyof CreatorTotals][] = [["Hours live", "live_hours"], ["Watch hours", "watch_hours"], ["Average viewers", "avg_viewers"], ["Peak viewers", "peak"], ["New followers", "gained"]];
function Compared({ now, before, period }: { now: CreatorTotals; before: CreatorTotals; period: string }) {
  return <table className="recap-table"><thead><tr><th scope="col"><span className="sr-only">Figure</span></th><th scope="col">{beforeName(period)}</th><th scope="col">{isYear(period) ? period : monthName(period)}</th></tr></thead>
    <tbody>{COMPARED.filter(([, key]) => key !== "watch_hours" || isYear(period) || period > "2026-11").map(([label, key]) => {
      const [a, b] = [before, now].map(t => Math.round(Number(t[key] ?? 0) * 10) / 10);
      return <tr key={key}><th scope="row">{label}</th><td>{a.toLocaleString("en-US")}</td><td className={b > a ? "growth-up" : undefined}>{b.toLocaleString("en-US")}{b > a && <span className="sr-only"> (up)</span>}</td></tr>;
    })}</tbody></table>;
}
function Rhythm({ recap }: { recap: Recap }) {
  // The reader's time zone is only known in the browser.
  const browser = useBrowser();
  const parts = browser ? dayParts(recap.viewer.rhythm) : null;
  if (!parts) return null;
  const most = parts.indexOf(Math.max(...parts));
  return <><p className="recap-big"><strong className="word">{DAY_PARTS[most][0]}</strong><span>{percent(parts[most])} of your watch time</span></p>
    <ShareBars label="Watch time by time of day" rows={DAY_PARTS.map(([name, hours], i) => ({ key: name, label: name, share: parts[i], title: hours }))} /></>;
}

function slides(recap: Recap, username: string, faction: Faction | null): Slide[] {
  const { period, viewer: v, creator: c, previous, months } = recap;
  const span = isYear(period) ? "year" : "month";
  const list: (Slide | false | null | undefined)[] = [
    v.hours > 0 && { title: "What you watched", body: <><Big hours={v.hours} what="watched" note={against(v.hours, previous?.viewer.hours, period)} /><Figures rows={[["Streams", v.streams], ["Channels", v.channels], ["Days you watched", v.days], ["Most days in a row", v.longest_run]]} /></> },
    v.top.length > 0 && { title: "Your top channels", body: <ol className="recap-top">{v.top.map((t, i) => <li key={i}><span className="recap-rank">{i + 1}</span><Avatar sizes={t.channel.avatar} name={t.channel.display_name} size={i ? 44 : 72} /><span>
      <strong>{t.channel.linked && t.channel.username ? <Link href={`/${t.channel.username}`}>{t.channel.display_name}</Link> : t.channel.display_name}</strong>
      <span className="muted">{duration(t.hours)} · {count(t.streams, "stream")}</span>
      {i === 0 && t.following_since && <span className="muted">Following since <LocalTime iso={t.following_since} options={{ month: "long", year: "numeric" }} /></span>}
    </span></li>)}</ol> },
    v.categories.length > 0 && { title: "Your top categories", body: <Categories rows={v.categories} label="Hours by category" /> },
    v.hours > 0 && { title: "When you watch", body: <Rhythm recap={recap} /> },
    isYear(period) && months.filter(m => m.viewer.hours > 0).length > 1 && { title: "Your watching by month", body: <ByMonth id="watched" title="Hours watched" unit="hour" months={months} value={m => m.viewer.hours || null} /> },
    v.follows + v.clips + v.chat_days + v.achievements + v.xp + v.influence > 0 && { title: "What you did", body: <Figures rows={[["Channels you followed", v.follows], ["Days you chatted", v.chat_days], ["Clips you made", v.clips], ["Achievements earned", v.achievements], ["XP earned", v.xp], ["Influence earned", v.influence]]} /> },
    c && { title: "Your streams", body: <><Big hours={c.live_hours} what="live" note={against(c.live_hours, previous?.creator?.live_hours, period)} /><Figures rows={[["Streams", c.streams], ["Days you were live", c.days], ["Most days in a row", c.longest_run]]} />{c.categories.length > 0 && <Categories rows={c.categories.slice(0, 3)} label="Hours live by category" />}</> },
    c && c.watch_hours > 0 && { title: "Your viewers", body: <><Big hours={c.watch_hours} what="watched on your channel" /><Figures rows={[["Different viewers", c.viewers], ["Average viewers", c.avg_viewers], ["Most at once", c.peak], ["Chat messages", c.messages], ["New followers", c.gained]]} /></> },
    c?.best && { title: "Your biggest stream", body: <><p className="recap-big"><strong className="word"><LocalTime iso={c.best.started_at} options={{ month: "long", day: "numeric" }} /></strong>{c.best.category && <span>{c.best.category}</span>}</p><Figures rows={[["Time watched", duration(c.best.watch_hours)], ["Viewers", c.best.viewers], ["Most at once", c.best.peak]]} /></> },
    c && (isYear(period)
      ? months.filter(m => m.creator).length > 1 && { title: "Your growth", body: <><ByMonth id="cwatch" title="Hours watched on your channel" unit="hour" months={months} value={m => watchRecorded(m.month) ? m.creator?.watch_hours ?? 0 : null} /><ByMonth id="cfollow" title="New followers" unit="follower" months={months} value={m => m.creator?.gained ?? 0} /></> }
      : previous?.creator && { title: "Your growth", body: <Compared now={c} before={previous.creator} period={period} /> }),
  ];
  return [
    { title: `Your ${span}`, body: <div className="recap-cover"><Crest faction={faction} initial={username.slice(0, 1).toUpperCase()} size={96} /><p className="recap-big"><strong className="word">{isYear(period) ? period : monthName(period)}</strong><span>@{username}</span></p><p className="muted">{v.hours > 0 && c ? "What you watched, and how your channel did." : c ? "How your channel did." : "What you watched and did."}</p></div> },
    ...list.filter((s): s is Slide => !!s),
    { title: "Share it", body: <ShareCard period={period} /> },
  ];
}

/** The recap as a picture. Nothing is public until the person sends it somewhere themselves. */
function ShareCard({ period }: { period: string }) {
  const src = `/recap/${period}/card`, name = `sver-recap-${period}.png`;
  const [error, setError] = useState("");
  const canShare = useBrowser() && typeof navigator.canShare === "function" && navigator.canShare({ files: [new File([], name, { type: "image/png" })] });
  async function share() {
    setError("");
    try {
      const response = await fetch(src);
      if (!response.ok) throw new Error("no card");
      await navigator.share({ files: [new File([await response.blob()], name, { type: "image/png" })] });
    } catch (e) {
      if ((e as Error)?.name !== "AbortError") setError("That didn't work. Download the picture instead.");
    }
  }
  return <div className="recap-share">
    {/* eslint-disable-next-line @next/next/no-img-element -- drawn for this person on request, never optimized or cached */}
    <img src={src} width={216} height={270} loading="lazy" alt={`Your ${periodName(period)} recap, as it will be shared`} />
    <p className="muted small-text">It shows your name, your figures and your top channels.</p>
    <div className="row"><a className={canShare ? "button small quiet" : "button small"} href={src} download={name}>Download</a>{canShare && <button type="button" className="small" onClick={() => void share()}>Share</button>}</div>
    {error && <p role="alert" className="form-message error">{error}</p>}
  </div>;
}

export function RecapDeck({ recap, username, faction }: { recap: Recap; username: string; faction: Faction | null }) {
  const deck = useRef<HTMLOListElement>(null);
  const [at, setAt] = useState(0);
  const [, setSeen] = useStored(seenKey(recap.period), "");
  useEffect(() => { setSeen("1"); }, [recap.period]); // eslint-disable-line react-hooks/exhaustive-deps -- once per recap; the setter is new on every render
  const cards = slides(recap, username, faction);
  const step = (to: number) => {
    const card = deck.current?.children[to] as HTMLElement | undefined;
    if (deck.current && card) deck.current.scrollTo({ left: card.offsetLeft - (deck.current.clientWidth - card.clientWidth) / 2 });
  };
  function scrolled() {
    const el = deck.current;
    if (!el) return;
    const middle = el.scrollLeft + el.clientWidth / 2;
    setAt([...el.children].findIndex(c => (c as HTMLElement).offsetLeft + (c as HTMLElement).clientWidth > middle));
  }
  return <section className="recap" aria-label={`${periodName(recap.period)} recap`}>
    <div className="recap-progress" aria-hidden="true">{cards.map((c, i) => <span key={c.title} data-on={i <= at || undefined} />)}</div>
    {/* eslint-disable-next-line jsx-a11y/no-noninteractive-tabindex -- a scrolling region has to take focus so arrow keys move it */}
    <ol className="recap-deck" ref={deck} onScroll={scrolled} tabIndex={0} aria-label="Recap cards">{cards.map((c, i) => <li key={c.title} className="frame recap-card" data-current={i === at || undefined}><h2>{c.title}</h2>{c.body}</li>)}</ol>
    <div className="recap-controls"><button type="button" className="quiet" disabled={at <= 0} onClick={() => step(at - 1)}>Back</button><span role="status">{at + 1} of {cards.length}</span><button type="button" disabled={at >= cards.length - 1} onClick={() => step(at + 1)}>Next</button></div>
  </section>;
}

/** Off deletes every recap at once, so it asks first. */
export function RecapSetting({ on }: { on: boolean }) {
  const router = useRouter();
  const [asking, setAsking] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  async function save(next: boolean) {
    setBusy(true); setError("");
    const result = await send("PUT", "/api/me/recaps", { on: next });
    setBusy(false); setAsking(false);
    if (result.ok) router.refresh(); else setError(result.error);
  }
  return <section className="panel recap-setting" aria-labelledby="recap-setting"><h2 id="recap-setting">Keep recaps</h2>
    <p>{on ? "S.V.E.R keeps your monthly totals, including how long you watched each channel, so your recaps last. Nobody else sees them." : "Recaps are off. No monthly totals are kept for you."}</p>
    {asking ? <><p role="alert">This deletes all your recaps. Turning them back on can only bring back what recent records still cover.</p><div className="row"><button type="button" className="danger small" disabled={busy} onClick={() => void save(false)}>Delete and turn off</button><button type="button" className="quiet small" onClick={() => setAsking(false)}>Keep them</button></div></>
      : <button type="button" className="quiet small" disabled={busy} onClick={() => on ? setAsking(true) : void save(true)}>{on ? "Turn off recaps" : "Turn on recaps"}</button>}
    {error && <p role="alert" className="form-message error">{error}</p>}
  </section>;
}
