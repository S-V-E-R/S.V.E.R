"use client";
import { type RefObject, useEffect, useRef } from "react";

/**
 * Keyboard focus for a pop-up panel (role="dialog", tabIndex -1): opening it moves focus onto the
 * panel, so a screen reader names it and Tab goes through its contents; Escape closes it; closing
 * it puts focus back on whatever opened it, instead of the top of the page. A new value of `open`
 * (one panel swapped for another) moves focus to the new panel. The panels aren't modal, so Tab
 * can still leave them.
 */
export function useDialogFocus(panel: RefObject<HTMLElement | null>, open: unknown, close: () => void) {
  const opener = useRef<HTMLElement | null>(null);
  const onClose = useRef(close);
  useEffect(() => { onClose.current = close; });
  useEffect(() => {
    const element = panel.current;
    if (!open || !element) {
      const back = opener.current;
      opener.current = null;
      // Only when focus was lost with the panel: a click elsewhere keeps the focus it gave.
      const lost = !document.activeElement || document.activeElement === document.body;
      if (back?.isConnected && lost) back.focus({ preventScroll: true });
      return;
    }
    const active = document.activeElement;
    if (!opener.current && active instanceof HTMLElement && !element.contains(active)) opener.current = active;
    element.focus({ preventScroll: true });
    const key = (event: KeyboardEvent) => { if (event.key === "Escape") { event.stopPropagation(); onClose.current(); } };
    element.addEventListener("keydown", key);
    return () => element.removeEventListener("keydown", key);
  }, [panel, open]);
}
