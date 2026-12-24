"use client";
import Link from "next/link";
import { useCallback, useRef, useState } from "react";
import { send, useLoad } from "../lib/client-api";
import { Section, Status, type SaveState } from "./Form";

type Sub = { username: string; display_name: string; tier: number; months: number; paid_through: string; card: boolean; auto_renew: boolean; lapsed: boolean; available: boolean };

/** /wallet: every subscription that is running or can still be charged, whatever state its channel is
 *  in. Card ones cancel here; gifted or Valor months link to "Keep your subscription". */
export function MySubscriptions() {
  const [subs, setSubs] = useState<Sub[] | null>(null);
  const [state, setState] = useState<SaveState>({});
  const [failed, setFailed] = useState("");
  const [busy, setBusy] = useState(false);
  const [blocked, setBlocked] = useState(false);
  const note = useRef<HTMLDivElement>(null);
  const load = useCallback(async () => {
    const r = await send<{ subscriptions: Sub[]; renewal_blocked: boolean }>("GET", "/api/me/subscriptions");
    setFailed(r.ok ? "" : r.error);
    if (r.ok) { setSubs(r.data.subscriptions); setBlocked(r.data.renewal_blocked); }
  }, []);
  useLoad(load);
  async function cancel(s: Sub) {
    if (!window.confirm(s.lapsed ? `End your subscription to ${s.display_name}? Your card won't be tried again.` : `Stop renewing your subscription to ${s.display_name}? Your benefits run to the end of the paid month.`)) return;
    setBusy(true); setState({});
    const r = await send("POST", `/api/channels/${encodeURIComponent(s.username)}/subscription/cancel`);
    setBusy(false);
    setState(r.ok ? { saved: `Your subscription to ${s.display_name} won't renew. You won't be charged again.` } : r);
    // The row must not go on saying "renews" if the reload below fails.
    if (r.ok) setSubs(list => list && list.filter(x => x !== s || !s.lapsed).map(x => x === s ? { ...s, auto_renew: false } : x));
    note.current?.focus(); // the button that had focus is gone
    await load();
  }
  // Someone looking for a charge to stop must not take a failed load for an empty list.
  if (failed && !subs) return <Section title="Your subscriptions"><Status state={{ error: failed }} /><button type="button" className="small quiet" onClick={() => void load()}>Try again</button></Section>;
  if (!subs?.length && !state.saved && !state.error) return null;
  const date = (iso: string) => new Date(iso).toLocaleDateString(undefined, { month: "long", day: "numeric" });
  return <Section title="Your subscriptions" intro={blocked && !subs?.some(s => s.auto_renew) ? "Nothing here renews while your account is restricted. You keep each month already paid for." : "Card subscriptions renew every month until you cancel. Gifted and Valor months don't renew: keep one by card from the channel, and nothing is charged until it ends."}>
    <ul className="list">{subs?.map(s => <li key={s.username} className="row between wrap">
      <span>{s.available ? <Link href={`/${s.username}`}><strong>{s.display_name}</strong></Link> : <strong>{s.display_name}</strong>} · Tier {s.tier} · {s.months} {s.months === 1 ? "month" : "months"} · {s.lapsed ? `ended ${date(s.paid_through)}. The renewal payment hasn't gone through yet, and your card may be tried again.` : s.auto_renew ? `renews ${date(s.paid_through)}` : `ends ${date(s.paid_through)}`}</span>
      {s.auto_renew && <button type="button" className="small quiet" disabled={busy} aria-label={`Cancel renewal: ${s.display_name}`} onClick={() => void cancel(s)}>Cancel renewal</button>}
      {!s.card && s.available && !blocked && <Link href={`/${s.username}`} className="button small">Keep your subscription</Link>}
    </li>)}</ul>
    <div ref={note} tabIndex={-1}><Status state={state} /></div>
  </Section>;
}
