"use client";
import { useState } from "react";

/** Copies a short value (a sponsor discount code) to the clipboard. */
export function CopyButton({ value, label }: { value: string; label: string }) {
  const [copied, setCopied] = useState(false);
  async function copy() {
    try { await navigator.clipboard.writeText(value); setCopied(true); setTimeout(() => setCopied(false), 2000); } catch { setCopied(false); }
  }
  return <><button type="button" className="link-button" onClick={copy}>{copied ? "Copied" : "Copy"}<span className="sr-only"> {label}</span></button><span className="sr-only" role="status">{copied ? `${label} copied` : ""}</span></>;
}
