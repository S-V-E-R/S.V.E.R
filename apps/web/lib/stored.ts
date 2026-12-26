"use client";
import { useSyncExternalStore } from "react";

// What this page set, so a choice holds even where the browser blocks storage.
const memory = new Map<string, string>();
const listeners = new Set<() => void>();
function subscribe(listener: () => void) { listeners.add(listener); return () => { listeners.delete(listener); }; }

/** A viewer's choice remembered in this browser, or `fallback`. `server`: what the page's first draw gets, before the choice can be read. */
export function useStored(key: string, fallback: string, server = fallback) {
  const value = useSyncExternalStore(subscribe, () => {
    const set = memory.get(key);
    if (set !== undefined) return set;
    try { return localStorage.getItem(key) ?? fallback; } catch { return fallback; }
  }, () => server);
  return [value, (next: string) => {
    memory.set(key, next);
    try { localStorage.setItem(key, next); } catch { /* storage blocked: this page only */ }
    listeners.forEach(listener => listener());
  }] as const;
}
