"use client";
import Link from "next/link";
import { useCallback, useEffect, useState, type FormEvent } from "react";
import { Section, Status, type SaveState } from "../../../components/Form";
import { putFile, send, useLoad, type Result } from "../../../lib/client-api";
import { COMPATIBILITY, LICENSES, LISTING_STATUS, SCAN_STATUS, boothPath, cents, fileSize, itemPath, liveFile, price, type Compatibility, type License, type ListingStatus, type StudioProduct, type StudioView } from "../../../lib/store";
import "../../../styles/store.css";

type Fields = { title: string; description: string; price_cents: number; pwyw: boolean; license: License; compatibility: Compatibility[]; download_limit: number | null };

/** Reads a listing form. The price is typed in dollars; an empty download limit means unlimited. */
function readFields(form: HTMLFormElement): { fields: Fields } | { error: SaveState } {
  const f = new FormData(form);
  const amount = cents(String(f.get("price_cents") ?? ""));
  if (amount === null) return { error: { error: "Enter a price in dollars, like 5 or 4.99.", field: "price_cents" } };
  const limit = String(f.get("download_limit") ?? "").trim();
  if (limit && !/^\d{1,3}$/.test(limit)) return { error: { error: "Allow from 1 to 100 downloads, or leave it unlimited.", field: "download_limit" } };
  return { fields: {
    title: String(f.get("title") ?? ""),
    description: String(f.get("description") ?? ""),
    price_cents: amount,
    pwyw: f.get("pwyw") === "on",
    license: String(f.get("license")) as License,
    compatibility: f.getAll("compatibility").map(String) as Compatibility[],
    download_limit: limit ? Number(limit) : null,
  } };
}

/** The fields a listing shares between "New listing" and its editor. */
function ListingFields({ product, state, disabled }: { product?: StudioProduct; state: SaveState; disabled?: boolean }) {
  const err = (field: string) => state.field === field;
  const id = product?.id ?? "new";
  return <fieldset className="store-fields" disabled={disabled}>
    <label className="field"><span>Title</span><input name="title" defaultValue={product?.title} required minLength={3} maxLength={80} aria-invalid={err("title")} /></label>
    <div className="store-price-row">
      <label className="field"><span>Price in US dollars</span><input name="price_cents" inputMode="decimal" defaultValue={product ? (product.price_cents / 100).toFixed(2) : ""} placeholder="5.00" required aria-invalid={err("price_cents")} aria-describedby={`${id}-price-help`} /><small id={`${id}-price-help`}>From $3 to $1,000.</small></label>
      <label className="checkbox"><input type="checkbox" name="pwyw" defaultChecked={product?.pwyw} />Pay what you want, with this as the minimum</label>
    </div>
    <label className="field"><span>License</span><select name="license" defaultValue={product?.license ?? "PERSONAL"} aria-invalid={err("license")}>
      {(Object.keys(LICENSES) as License[]).map(l => <option key={l} value={l}>{LICENSES[l]}</option>)}
    </select></label>
    <fieldset className="store-compat" aria-invalid={err("compatibility")}><legend>Works with</legend>
      {(Object.keys(COMPATIBILITY) as Compatibility[]).map(c => <label key={c} className="checkbox"><input type="checkbox" name="compatibility" value={c} defaultChecked={product?.compatibility.includes(c)} />{COMPATIBILITY[c]}</label>)}
    </fieldset>
    <label className="field"><span>Description</span><textarea name="description" rows={5} maxLength={4000} defaultValue={product?.description} aria-invalid={err("description")} /></label>
    <label className="field"><span>Download limit</span><input name="download_limit" type="number" min={1} max={100} step={1} defaultValue={product?.download_limit ?? ""} placeholder="Unlimited" aria-invalid={err("download_limit")} aria-describedby={`${id}-limit-help`} /><small id={`${id}-limit-help`}>How many times each buyer can download it. Leave empty for unlimited.</small></label>
  </fieldset>;
}

function ProductEditor({ product, view, username, onView, onDeleted }: { product: StudioProduct; view: StudioView; username: string; onView: (view: StudioView) => void; onDeleted: () => void }) {
  const [state, setState] = useState<SaveState>({});
  const [mediaState, setMediaState] = useState<SaveState>({});
  const [progress, setProgress] = useState<number | null>(null);
  const [busy, setBusy] = useState(false);
  const [deleting, setDeleting] = useState(false);
  const base = `/api/me/store/products/${encodeURIComponent(product.id)}`;
  const editable = !product.removed;
  const canSell = view.can_sell && view.booth?.status === "OPEN";

  function apply(result: Result<StudioView>, set: (s: SaveState) => void, saved: string) {
    if (result.ok) onView(result.data);
    set(result.ok ? { saved } : result);
    return result.ok;
  }
  async function save(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    // Read before the fields are disabled: disabled fields drop out of FormData.
    const read = readFields(event.currentTarget);
    if ("error" in read) { setState(read.error); return; }
    const status = String(new FormData(event.currentTarget).get("status")) as ListingStatus;
    setBusy(true);
    apply(await send<StudioView>("PATCH", base, { ...read.fields, status }), setState, "Listing saved.");
    setBusy(false);
  }
  async function addImage(file: File | undefined, input: HTMLInputElement) {
    if (!file) return;
    const form = new FormData();
    form.append("file", file);
    setMediaState({ saved: "Uploading image…" });
    apply(await send<StudioView>("POST", `${base}/images`, form), setMediaState, "Image added.");
    input.value = "";
  }
  async function removeImage(key: string) {
    // The key is `setup/{hash}`; the route takes the rest of the path.
    apply(await send<StudioView>("DELETE", `${base}/images/${key}`), setMediaState, "Image removed.");
  }
  async function addFile(file: File | undefined, input: HTMLInputElement) {
    input.value = "";
    if (!file || busy) return;
    if (file.size > view.max_file_bytes) { setMediaState({ error: `Files can be up to ${fileSize(view.max_file_bytes)}.` }); return; }
    setBusy(true);
    setMediaState({});
    const started = await send<{ id: string; upload: { url: string } }>("POST", `${base}/files`, { filename: file.name });
    if (!started.ok) { setMediaState(started); setBusy(false); return; }
    setProgress(0);
    const sent = await putFile(started.data.upload.url, file, setProgress);
    setProgress(null);
    if (!sent) setMediaState({ error: "The upload was interrupted. Try again." });
    else apply(await send<StudioView>("POST", `/api/me/store/files/${encodeURIComponent(started.data.id)}/complete`), setMediaState, "Uploaded. We're checking the file now.");
    setBusy(false);
  }
  async function remove() {
    setBusy(true);
    const result = await send<StudioView>("DELETE", base);
    setBusy(false);
    if (result.ok) { onView(result.data); onDeleted(); } else { setState(result); setDeleting(false); }
  }

  const ready = liveFile(product.files);
  return <div className="store-editor">
    {product.removed && <p className="notice">Staff removed this listing, so it can&apos;t be changed or listed again. <Link href="/settings/standing">See your standing</Link></p>}
    <form onSubmit={save}>
      <ListingFields product={product} state={state} disabled={!editable || busy} />
      <label className="field"><span>Status</span><select name="status" defaultValue={product.status} disabled={!editable || busy} aria-invalid={state.field === "status"} aria-describedby={`${product.id}-status-help`}>
        {(Object.keys(LISTING_STATUS) as ListingStatus[]).map(s => <option key={s} value={s}>{LISTING_STATUS[s]}</option>)}
      </select><small id={`${product.id}-status-help`}>Listed items show in your booth and open from their link. Unlisted hides a listing without deleting it. A listing can go live once a file has passed its checks.</small></label>
      <Status state={state} />
      <button disabled={!editable || busy}>Save listing</button>
    </form>

    <h3>Preview images</h3>
    <p className="muted">Up to 6 JPEG, PNG or WebP images. The first one is the cover.</p>
    {product.images.length > 0 && <ul className="store-thumbs">{product.images.map((image, i) => <li key={image.key}>
      {/* eslint-disable-next-line @next/next/no-img-element -- media CDN image */}
      <img src={image.small} alt={i === 0 ? "Cover image" : `Preview image ${i + 1}`} width={120} height={120} />
      {editable && <button type="button" className="small quiet danger-text" onClick={() => void removeImage(image.key)}>Remove<span className="sr-only"> image {i + 1}</span></button>}
    </li>)}</ul>}
    {editable && canSell && product.images.length < 6 && <label className="button small quiet">Add image<input className="sr-only" type="file" accept="image/jpeg,image/png,image/webp" onChange={e => void addImage(e.target.files?.[0], e.target)} /></label>}

    <h3>File</h3>
    <p className="muted">What buyers download, up to {fileSize(view.max_file_bytes)}: a ZIP pack, or one image, video, audio, PDF or font file. Each file is checked and virus-scanned first; programs and scripts aren&apos;t allowed, even inside a ZIP. Uploading again adds a new version.</p>
    {product.files.length > 0 && <ul className="list store-files">{product.files.map(f => <li key={f.id}>
      <span><strong>Version {f.version}</strong> · {f.filename}{f.bytes ? ` · ${fileSize(f.bytes)}` : ""}</span>
      <span className={`tag store-scan-${f.status.toLowerCase()}`}>{f === ready ? "Buyers get this one" : SCAN_STATUS[f.status]}</span>
      {f.note && <span className="muted">{f.note}</span>}
    </li>)}</ul>}
    {progress !== null && <progress value={progress} max={1} aria-label="Upload progress" />}
    {editable && canSell && view.uploads && <label className="button small quiet">{busy ? "Uploading…" : product.files.length ? "Upload a new version" : "Upload file"}<input className="sr-only" type="file" disabled={busy} onChange={e => void addFile(e.target.files?.[0], e.target)} /></label>}
    <Status state={mediaState} />

    <div className="store-editor-foot">
      {product.status === "LISTED" && ready && view.booth?.status === "OPEN" && !product.removed && <Link href={itemPath(username, product.slug)}>View listing</Link>}
      {!product.removed && (deleting
        // eslint-disable-next-line jsx-a11y/no-autofocus -- focus moves into the confirmation the owner just opened, onto the safe choice
        ? <div className="panel store-confirm" role="group" aria-labelledby={`${product.id}-delete-q`}><p id={`${product.id}-delete-q`}>Delete &ldquo;{product.title}&rdquo; and all its files? This can&apos;t be undone.</p><button className="danger" disabled={busy} onClick={() => void remove()}>Delete listing</button> <button className="quiet" autoFocus onClick={() => setDeleting(false)}>Cancel</button></div>
        : <button type="button" className="small quiet danger-text" onClick={() => setDeleting(true)}>Delete listing</button>)}
    </div>
  </div>;
}

export default function StoreStudio({ username }: { username: string }) {
  const [data, setData] = useState<StudioView | null>(null);
  const [state, setState] = useState<SaveState>({});
  const [loadError, setLoadError] = useState<SaveState>({});
  const [newState, setNewState] = useState<SaveState>({});
  const [busy, setBusy] = useState(false);
  const [editing, setEditing] = useState<string | null>(null);
  const load = useCallback(async () => {
    const result = await send<StudioView>("GET", "/api/me/booth");
    // A failed refresh keeps the last view; its error shows only before anything has loaded.
    if (result.ok) { setData(result.data); setLoadError({}); } else setLoadError(result);
  }, []);
  useLoad(load);
  // Scans run in the background; refresh until every file has a verdict.
  const checking = data?.products.some(p => p.files.some(f => f.status === "SCANNING")) ?? false;
  useEffect(() => { if (!checking) return; const timer = setInterval(() => void load(), 4000); return () => clearInterval(timer); }, [checking, load]);

  async function setOpen(open: boolean) {
    setBusy(true);
    const result = await send<StudioView>("PUT", "/api/me/booth", { open });
    setBusy(false);
    if (result.ok) setData(result.data);
    setState(result.ok ? { saved: open ? "Your booth is open." : "Your booth is closed." } : result);
  }
  async function create(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const form = event.currentTarget;
    const read = readFields(form);
    if ("error" in read) { setNewState(read.error); return; }
    setBusy(true);
    const result = await send<StudioView>("POST", "/api/me/store/products", read.fields);
    setBusy(false);
    setNewState(result.ok ? { saved: "Listing created as a draft. Add images and a file, then list it." } : result);
    if (result.ok) { setData(result.data); setEditing(result.data.products[0]?.id ?? null); form.reset(); }
  }

  if (!data) return loadError.error
    ? <><h1>Store</h1><Status state={loadError} /><button type="button" className="small quiet" onClick={() => { setLoadError({}); void load(); }}>Try again</button></>
    : <p className="loading" role="status">Loading your store…</p>;
  const open = data.booth?.status === "OPEN";
  return <>
    <h1>Store</h1>
    <p className="intro">Sell digital goods, such as overlays, alerts and sound packs, from your booth at sver.tv{boothPath(username)}. Every file is checked and virus-scanned before anyone can buy it.</p>
    {!data.can_sell && <p className="notice">To sell, verify your email, turn on an authenticator in <Link href="/account">Account security</Link> and finish <Link href="/studio/payouts">payout setup</Link>.</p>}
    {!data.sales_open && <p className="notice">Checkout isn&apos;t open yet. People can see your booth and listings, but they can&apos;t buy until it opens.</p>}
    {!data.uploads && <p className="notice">File uploads aren&apos;t available yet.</p>}

    <Section title="Your booth" intro={open ? "Your booth is open. Listed items show there; closing it hides the booth and every listing." : `Open your booth to start adding listings. Once it's open, anyone can visit sver.tv${boothPath(username)}, even before you list anything.`}>
      <div className="row wrap">
        {open ? <><Link className="button small quiet" href={boothPath(username)}>View your booth</Link><button className="small quiet" disabled={busy} onClick={() => void setOpen(false)}>Close booth</button></>
          : <button className="small" disabled={busy || !data.can_sell} onClick={() => void setOpen(true)}>Open booth</button>}
      </div>
      <Status state={state} />
    </Section>

    {open && data.can_sell && <Section title="New listing" intro="It starts as a draft. Add images and a file, then list it.">
      <form onSubmit={create}>
        <ListingFields state={newState} disabled={busy} />
        <Status state={newState} />
        <button disabled={busy}>Create listing</button>
      </form>
    </Section>}

    {(data.products.length > 0 || open) && <Section title="Listings" intro={`${data.products.length} of 200 listings.`}>
      {!data.products.length ? <p className="muted">No listings yet.</p> : <ul className="store-studio-list">{data.products.map(p => {
        const ready = liveFile(p.files);
        const scanning = p.files.some(f => f.status === "SCANNING");
        return <li key={p.id} className="panel">
          <div className="store-studio-row">
            {/* eslint-disable-next-line @next/next/no-img-element -- media CDN image */}
            {p.images[0] ? <img src={p.images[0].small} alt="" width={64} height={64} /> : <span className="store-thumb-blank" aria-hidden="true" />}
            <div className="grow">
              <strong>{p.title}</strong>
              <span className="muted">{price(p.price_cents, p.pwyw)} · {LICENSES[p.license]} · {ready ? `File ready (version ${ready.version})` : scanning ? "Checking file" : "No file yet"}</span>
            </div>
            <span className="tag">{p.removed ? "Removed by staff" : LISTING_STATUS[p.status]}</span>
            <button type="button" className="small quiet" aria-expanded={editing === p.id} onClick={() => setEditing(editing === p.id ? null : p.id)}>{editing === p.id ? "Close" : "Edit"}<span className="sr-only"> {p.title}</span></button>
          </div>
          {editing === p.id && <ProductEditor key={p.id} product={p} view={data} username={username} onView={setData} onDeleted={() => setEditing(null)} />}
        </li>;
      })}</ul>}
    </Section>}
  </>;
}
