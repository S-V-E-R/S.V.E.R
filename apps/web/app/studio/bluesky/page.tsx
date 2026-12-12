"use client";
import { FormEvent, useCallback, useState } from "react";
import { Section } from "../../../components/Form";
import { send, useLoad, type Result } from "../../../lib/client-api";

type Account = { handle: string; post_live: boolean; problem: string | null };
type View = { account: Account | null };

/** Creator Studio → Bluesky (docs/COMMUNITY.md "Bluesky go-live posts"): your own account posts when you go live. */
export default function BlueskyPage() {
  const [view, setView] = useState<View | null>(null);
  const [message, setMessage] = useState("");
  const [field, setField] = useState<string | undefined>();
  const [busy, setBusy] = useState(false);
  const apply = (result: Result<View>, done: string) => {
    if (result.ok) { setView(result.data); setMessage(done); setField(undefined); } else { setMessage(result.error); setField(result.field); }
  };
  const load = useCallback(async () => {
    const result = await send<View>("GET", "/api/me/bluesky");
    if (result.ok) setView(result.data); else setMessage(result.error);
  }, []);
  useLoad(load);
  async function link(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const form = event.currentTarget;
    const data = new FormData(form);
    setBusy(true);
    const result = await send<View>("PUT", "/api/me/bluesky", { handle: data.get("handle"), app_password: data.get("app_password") });
    apply(result, "Linked. Turn on go-live posts below when you're ready.");
    if (result.ok) form.reset();
    setBusy(false);
  }
  async function toggle(on: boolean) {
    apply(await send<View>("PATCH", "/api/me/bluesky", { post_live: on }), on ? "Your Bluesky account will post when you go live." : "Go-live posts are off.");
  }
  async function unlink() {
    if (!window.confirm("Unlink your Bluesky account? S.V.E.R deletes its app password.")) return;
    apply(await send<View>("DELETE", "/api/me/bluesky"), "Unlinked. You can also delete the app password in Bluesky's settings.");
  }
  if (!view) return message ? <p role="alert" className="form-message error">{message}</p> : <p className="loading">Loading…</p>;
  const a = view.account;
  const linkForm = <form onSubmit={link} className="stack">
    <label className="field narrow"><span>Bluesky handle</span>
      <input name="handle" required placeholder="name.bsky.social" autoComplete="off" spellCheck={false} aria-invalid={field === "handle"} defaultValue={a?.handle} /></label>
    <label className="field narrow"><span>App password</span>
      <input name="app_password" type="password" required placeholder="xxxx-xxxx-xxxx-xxxx" autoComplete="off" aria-invalid={field === "app_password"} /></label>
    <p className="muted small">In Bluesky, open Settings → Privacy and security → App passwords and add one named S.V.E.R. Never use your Bluesky account password here. S.V.E.R keeps the app password encrypted and only uses it to post when you go live.</p>
    <div className="row"><button type="submit" className="small" disabled={busy}>{a ? "Link again" : "Link Bluesky"}</button></div>
  </form>;
  return <><h1>Bluesky</h1>
    {message && <p role={field ? "alert" : "status"} className={`form-message${field ? " error" : ""}`}>{message}</p>}
    {!a ? <Section title="Post on Bluesky when you go live" intro="Link your Bluesky account and S.V.E.R can post for you when you go live: your stream title, category and a link to your channel. It's off until you turn it on.">
      {linkForm}
    </Section> : <>
      <Section title={`Linked to @${a.handle}`} intro="Posts follow the same rule as your other go-live alerts: at most one every 6 hours.">
        {a.problem && <p role="alert" className="form-message error">{a.problem}</p>}
        <div className="row wrap">
          <label className="checkbox"><input type="checkbox" checked={a.post_live} disabled={!!a.problem} onChange={e => void toggle(e.target.checked)} /> Post on Bluesky when I go live</label>
          <button type="button" className="small quiet danger-text" onClick={unlink}>Unlink</button>
        </div>
      </Section>
      {a.problem && <Section title="Link again" intro="Make a new app password in Bluesky and paste it here.">{linkForm}</Section>}
    </>}
  </>;
}
