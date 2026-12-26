"use client";
import Link from "next/link";
import { usePathname } from "next/navigation";
import { useEffect, useState } from "react";

export type MenuGroup = [string | null, [string, string][]];

/** The menu link for this page, or for the section it sits in (/studio/analytics/content marks Analytics). */
function hereIn(links: [string, string][], pathname: string) {
  return links.filter(([href]) => pathname === href || pathname.startsWith(`${href}/`)).sort((a, b) => b[0].length - a[0].length)[0];
}

/**
 * Names each page in the tab title from its menu link ("Chat · Creator Studio | S.V.E.R"), so
 * screen reader users and anyone with many tabs can tell the pages apart (WCAG 2.4.2). Most of
 * these pages are client components and can't export their own metadata. A page the menu doesn't
 * list keeps the section's own title.
 */
export function SectionTitle({ section, links }: { section: string; links: [string, string][] }) {
  const pathname = usePathname() ?? "";
  const page = hereIn(links, pathname)?.[1];
  useEffect(() => {
    const title = page ? `${page} · ${section} | S.V.E.R` : `${section} | S.V.E.R`;
    document.title = title;
    // Next writes the layout's title into <head> as it streams; put the page's name back after it.
    const observer = new MutationObserver(() => { if (document.title !== title) document.title = title; });
    observer.observe(document.head, { childList: true, subtree: true, characterData: true });
    return () => observer.disconnect();
  }, [page, section]);
  return null;
}

/**
 * The left-hand menu for Creator Studio and Settings (docs/DESIGN.md "Side menus"). The current page is
 * marked; on phones the list folds behind one button that names the current page, instead of a wall of links.
 */
export function SideMenu({ label, groups, footer }: { label: string; groups: MenuGroup[]; footer?: React.ReactNode }) {
  const pathname = usePathname() ?? "";
  // Remembers which page the menu was opened on, so moving to another page closes it.
  const [openOn, setOpenOn] = useState<string | null>(null);
  const open = openOn === pathname;
  const all = groups.flatMap(([, links]) => links);
  const [here, current] = hereIn(all, pathname) ?? [];
  return <><SectionTitle section={label} links={all} /><nav className={groups.some(([g]) => g) ? "settings-nav studio-nav" : "settings-nav"} aria-label={label}>
    <span className="eyebrow">{label}</span>
    <button type="button" className="side-menu-toggle quiet" aria-expanded={open} aria-controls="side-menu-links" onClick={() => setOpenOn(open ? null : pathname)}>
      <span>{current ?? "Menu"}</span><svg aria-hidden="true" width="14" height="14" viewBox="0 0 14 14"><path d={open ? "M3 9l4-4 4 4" : "M3 5l4 4 4-4"} fill="none" stroke="currentColor" strokeWidth="1.6" /></svg>
    </button>
    <div id="side-menu-links" className={open ? "side-menu-links open" : "side-menu-links"}>
      {groups.map(([group, links]) => {
        const items = links.map(([href, text]) => <Link key={href} href={href} aria-current={here === href ? "page" : undefined}>{text}</Link>);
        // Labelled groups fold; the one holding the current page starts open, so the menu reads as a few headings.
        return group
          ? <details key={group} className="studio-nav-group" open={links.some(([href]) => href === here)}><summary className="studio-nav-label">{group}</summary>{items}</details>
          : <div key="links" className="side-menu-group">{items}</div>;
      })}
      {footer}
    </div>
  </nav></>;
}
