"use client";
import Link from "next/link";
import { useCallback, useState } from "react";
import { send, useLoad } from "../../../lib/client-api";
import { Avatar } from "../../../components/Avatar";
import { MayDefine } from "../../../components/MayDefine";
import type { Sizes } from "../../../lib/types";

type Consent = { app: { name: string; owner: string | null; icon: Sizes }; scopes: { scope: string; text: string }[]; game: boolean };

/** The consent screen for an app asking to use the person's account (docs/DEVELOPER_PLATFORM.md §1). */
export default function Authorize() {
  const [consent, setConsent] = useState<Consent | null>(null);
  const [error, setError] = useState("");
  const [signedOut, setSignedOut] = useState(false);
  const [busy, setBusy] = useState(false);
  const [mayDefine, setMayDefine] = useState(false);
  const load = useCallback(async () => {
    const r = await send<Consent>("GET", `/api/oauth/authorize${window.location.search}`);
    if (r.ok) setConsent(r.data);
    else if (r.status === 401) setSignedOut(true);
    else setError(r.error);
  }, []);
  useLoad(load);
  async function decide(approve: boolean) {
    setBusy(true);
    const params = Object.fromEntries(new URLSearchParams(window.location.search));
    const r = await send<{ redirect: string }>("POST", "/api/oauth/authorize", { ...params, approve, may_define: mayDefine });
    if (r.ok) window.location.assign(r.data.redirect); else { setError(r.error); setBusy(false); }
  }
  // SiteShell's return-to skips /oauth, so the link carries this page and its query (client_id, redirect_uri, state) itself.
  return <div className="auth-page"><section className="panel stack">
    {signedOut ? <><h1>Sign in to continue</h1><p>An app wants to use your S.V.E.R account. Sign in first, then come back to this page.</p><Link className="button" href={`/login?${new URLSearchParams({ next: window.location.pathname + window.location.search })}`}>Log in</Link></>
      : error ? <><h1>This app can&apos;t connect</h1><p role="alert" className="form-message error">{error}</p></>
      : !consent ? <p className="loading">Loading…</p>
      : <>
        <Avatar sizes={consent.app.icon} name={consent.app.name} size={64} />
        <h1>{consent.app.name} wants to use your account</h1>
        <p className="muted">{consent.app.owner ? <>Made by @{consent.app.owner}. It isn&apos;t made by S.V.E.R.</> : "Made by S.V.E.R."}</p>
        <p>It will be able to:</p>
        <ul>{consent.scopes.map(s => <li key={s.scope}>{s.text}</li>)}{consent.scopes.length === 0 && <li>Confirm that you have a S.V.E.R account</li>}</ul>
        <p className="muted small">It can never spend your Valor, see your email or password, or move money. You can remove it any time in Settings → Connected apps.</p>
        {consent.game && <MayDefine checked={mayDefine} onChange={setMayDefine} />}
        <div className="row"><button type="button" disabled={busy} onClick={() => decide(true)}>Allow</button><button type="button" className="quiet" disabled={busy} onClick={() => decide(false)}>Cancel</button></div>
      </>}
  </section></div>;
}
