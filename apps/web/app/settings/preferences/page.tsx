"use client";
import { useCallback, useState } from "react";
import { send, useLoad } from "../../../lib/client-api";
import { LANGUAGES, fromBrowser } from "../../../lib/languages";
import { ADS_OFF_WARNING, adsOffHere, adsOnHere } from "../../../components/Ads";

type Preferences = { skip_mature_warning: boolean; adult: boolean; languages: string[]; only_my_languages: boolean; ads_off: boolean; date_of_birth_on_file: boolean };

/** Settings -> Preferences (docs/CHANNEL_ADDITIONS.md "Mature label"). */
export default function PreferencesPage() {
  const [prefs, setPrefs] = useState<Preferences | null>(null);
  const [message, setMessage] = useState("");
  const [enlisted, setEnlisted] = useState<number | null>(null);
  const load = useCallback(async () => {
    const [result, referrals] = await Promise.all([send<Preferences>("GET", "/api/me/preferences"), send<{ enlisted: number }>("GET", "/api/auth/referrals")]);
    if (result.ok) setPrefs(result.data); else setMessage(result.error);
    if (referrals.ok) setEnlisted(referrals.data.enlisted);
  }, []);
  useLoad(load);
  async function save(change: Partial<Preferences> | { date_of_birth: string }) {
    const result = await send<Preferences>("PUT", "/api/me/preferences", change);
    if (result.ok) { setPrefs(result.data); setMessage("Saved."); } else setMessage(result.error);
  }
  // Turned off as a guest in this browser counts too, or the box would say on while no ad shows.
  const adsOff = !!prefs && (prefs.ads_off || adsOffHere());
  return <><h1>Preferences</h1>
    {!prefs ? <p className="loading">{message || "Loading…"}</p> : <section className="panel">
      <label className="checkbox"><input type="checkbox" checked={prefs.skip_mature_warning} disabled={!prefs.adult} onChange={event => void save({ skip_mature_warning: event.target.checked })} /> Don&apos;t warn me about mature streams</label>
      <p className="muted small">{prefs.adult ? "Streams labeled mature play without the warning screen first." : prefs.date_of_birth_on_file ? "Streams labeled mature aren't available on accounts under 18." : "Your account has no date of birth on file, so it's treated as under 18. Add it below."}</p>
      {!prefs.date_of_birth_on_file && <form onSubmit={event => { event.preventDefault(); const dob = new FormData(event.currentTarget).get("date_of_birth"); if (dob && window.confirm("You can't change your date of birth after saving it. Save it?")) void save({ date_of_birth: String(dob) }); }}>
        <label className="field"><span>Date of birth</span><input name="date_of_birth" type="date" autoComplete="bday" required /><small>You set this once. Never shown on your profile.</small></label>
        <button type="submit" className="small">Save date of birth</button>
      </form>}
    </section>}
    {prefs && <LanguagePrefs prefs={prefs} save={save} />}
    {prefs && <section className="panel">
      <h2>Ads</h2>
      <p className="muted small">Ads on S.V.E.R never come before a stream and never cover it: during a break the stream keeps playing beside the ad, muted with captions on. While they&apos;re on, you earn Ad Valor, a share of every ad you watch.</p>
      <label className="checkbox"><input type="checkbox" checked={!adsOff} onChange={event => { if (event.target.checked) adsOnHere(); if (event.target.checked || window.confirm(ADS_OFF_WARNING)) void save({ ads_off: !event.target.checked }); }} /> Show me ads</label>
      {adsOff && <p className="muted small">Ads are off. You don&apos;t see any and don&apos;t earn Ad Valor.</p>}
    </section>}
    {enlisted !== null && <section className="panel"><h2>Links you shared</h2><p>{enlisted === 1 ? "1 person enlisted from a link with your username." : `${enlisted.toLocaleString()} people enlisted from a link with your username.`}</p><p className="muted small">That number is only for you. It does not change who gets seen.</p></section>}
    {message && <p role="status" className="form-message">{message}</p>}
  </>;
}

const NAMES = new Map(LANGUAGES);

/** Languages I watch in (defaults to the browser's) and the home filter. */
function LanguagePrefs({ prefs, save }: { prefs: Preferences; save: (change: Partial<Preferences>) => Promise<void> }) {
  const chosen = prefs.languages.length ? prefs.languages : fromBrowser(navigator.languages);
  const toggle = (code: string, on: boolean) => void save({ languages: on ? [...chosen, code].slice(0, 10) : chosen.filter(c => c !== code) });
  return <section className="panel">
    <h2>Languages I watch in</h2>
    <p className="muted small">Streams in other languages show their language on the card. {prefs.languages.length ? "" : "Until you choose, your browser's languages are used."}</p>
    <div className="row wrap">
      {/* The last one stays: with none saved the browser's languages come back, so removing it would do nothing. */}
      {chosen.map(code => chosen.length === 1 ? <span key={code} className="chip">{NAMES.get(code) ?? code}</span> : <button key={code} type="button" className="small quiet" aria-label={`Remove ${NAMES.get(code) ?? code}`} onClick={() => toggle(code, false)}>{NAMES.get(code) ?? code} <span aria-hidden="true">×</span></button>)}
      {chosen.length < 10 && <select aria-label="Add a language" value="" onChange={event => { if (event.target.value) toggle(event.target.value, true); }}>
        <option value="">Add a language…</option>
        {LANGUAGES.filter(([code]) => code !== "other" && !chosen.includes(code)).map(([code, name]) => <option key={code} value={code}>{name}</option>)}
      </select>}
    </div>
    <label className="checkbox"><input type="checkbox" checked={prefs.only_my_languages} onChange={event => void save({ only_my_languages: event.target.checked, languages: chosen })} /> Only show streams in my languages on the homepage</label>
  </section>;
}
