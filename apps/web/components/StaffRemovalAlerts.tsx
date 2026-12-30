"use client";
import { useCallback, useEffect, useState } from "react";
import { send, useLoad } from "../lib/client-api";
import Link from "next/link";

export function StaffRemovalAlerts() {
  const [count,setCount]=useState(0);
  const load=useCallback(async () => { const result=await send<{ urgent_take_down?:number }>("GET","/api/me/alerts"); if(result.ok) setCount(result.data.urgent_take_down || 0); },[]);
  useLoad(load);
  useEffect(() => { const timer=setInterval(() => { if(!document.hidden) void load(); },30000); return () => clearInterval(timer); },[load]);
  // The status wraps the link so the link keeps its own role.
  return count>0 ? <span role="status"><Link className="button small" href="/admin/take-it-down">{count} urgent removal request{count===1 ? "" : "s"}</Link></span> : null;
}

export function EnableStaffPush() {
  const [message,setMessage]=useState("");
  const [busy,setBusy]=useState(false);
  const [devices,setDevices]=useState<number | null>(null);
  const load=useCallback(async () => {
    const config=await send<{ public_key:string; push_devices:number }>("GET","/api/admin/push");
    if(config.ok) setDevices(config.data.push_devices); else setMessage(config.error);
    return config;
  },[]);
  useLoad(load);
  async function enable() {
    setBusy(true);
    try {
      if (!("serviceWorker" in navigator) || !("PushManager" in window)) throw new Error("This browser does not support push. On iPhone or iPad, install S.V.E.R on your home screen first.");
      const config=await load();
      if(!config.ok) throw new Error(config.error);
      if(!config.data.public_key) throw new Error("Staff push has not been configured.");
      if(await Notification.requestPermission()!=="granted") throw new Error("Allow notifications in your browser settings to receive staff alerts.");
      const registration=await navigator.serviceWorker.register("/staff-push.js",{scope:"/"});
      await navigator.serviceWorker.ready;
      const encoded=config.data.public_key.replaceAll("-","+").replaceAll("_","/");
      const publicKey=Uint8Array.from(atob(encoded),char=>char.charCodeAt(0));
      const subscription=await registration.pushManager.getSubscription() || await registration.pushManager.subscribe({userVisibleOnly:true,applicationServerKey:publicKey});
      const saved=await send("POST","/api/admin/push",subscription.toJSON());
      if(!saved.ok) throw new Error(saved.error);
      setMessage("Staff push alerts are enabled on this browser.");
      await load();
    } catch(error) { setMessage(error instanceof Error ? error.message : "Push could not be enabled."); }
    setBusy(false);
  }
  return <div><div className="row">
    <button type="button" className="small quiet" disabled={busy} onClick={enable}>Enable staff push alerts</button>
    {devices===0 && <strong role="alert">Staff push is off. No browser on your account gets staff alerts.</strong>}
    {devices!==null && devices>0 && <span>Staff push is on for {devices} browser{devices===1 ? "" : "s"} on your account.</span>}
  </div>{message && <p role="status">{message}</p>}</div>;
}

/** Sign-up alerts for the signed-in admin only (docs/NOTIFICATIONS.md, "Staff alerts"). */
export function SignupAlerts() {
  const [on,setOn]=useState<boolean | null>(null);
  const [error,setError]=useState("");
  const [busy,setBusy]=useState(false);
  const load=useCallback(async () => { const result=await send<{ signup_alerts:boolean }>("GET","/api/admin/push"); if(result.ok) setOn(result.data.signup_alerts); else setError(result.error); },[]);
  useLoad(load);
  async function save(next:boolean) {
    setBusy(true); setError("");
    const result=await send("POST","/api/admin/push/signups",{on:next});
    if(result.ok) setOn(next); else setError(result.error);
    setBusy(false);
  }
  return <section><h2>Sign-up alerts</h2>
    <label className="checkbox"><input type="checkbox" disabled={busy || on===null} checked={on ?? false} onChange={e => save(e.target.checked)} /> Send me a push when someone makes an account</label>
    <p className="muted small">This is for your account only. New accounts are grouped into one alert at most every 15 minutes, sent to browsers with staff push on.</p>
    {error && <p role="alert" className="error">{error}</p>}
    <EnableStaffPush />
  </section>;
}
