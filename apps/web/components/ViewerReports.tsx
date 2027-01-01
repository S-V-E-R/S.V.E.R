"use client";
import { useState } from "react";
import { reportLines, type ViewerReports as Reports } from "../lib/obs";

const HIDDEN = "sver-viewer-reports-hidden";
const hiddenFor = () => { try { return localStorage.getItem(HIDDEN); } catch { return null; } };

/** Playback problems viewers reported in the last 10 minutes, in Creator Studio and the OBS dock. Hiding them lasts for this stream. */
export function ViewerReports({ reports }: { reports?: Reports | null }) {
  const [hidden, setHidden] = useState(hiddenFor);
  const lines = reportLines(reports);
  function hide(id: string) {
    setHidden(id);
    try { localStorage.setItem(HIDDEN, id); } catch { /* hidden until this page closes */ }
  }
  // The live region stays mounted, so the first report is announced.
  return <div role="status">{reports && lines.length > 0 && hidden !== reports.broadcast_id && <div className="notice">
    {lines.map(l => <p key={l.kind}><strong>{l.text}.</strong> {l.check}</p>)}
    <p className="small-text">From the last 10 minutes. One report can be a problem on the viewer&apos;s side.</p>
    <button type="button" className="small quiet" onClick={() => hide(reports.broadcast_id)}>Hide for this stream</button>
  </div>}</div>;
}
