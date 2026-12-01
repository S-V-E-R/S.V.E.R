"use client";
import "./globals.css";
import "../styles/site-pages.css";

// The root layout itself failed (it reads the session and the API), so this replaces it: its own <html>, no shell.
// next/font's variables are set in that layout. Plain fallbacks here keep the font tokens in globals.css valid.
const fonts = { "--font-cinzel": "Georgia", "--font-barlow": "system-ui", "--font-barlow-condensed": "system-ui" } as React.CSSProperties;

export default function GlobalError({ retry }: { error: Error & { digest?: string }; retry: () => void }) {
  return <html lang="en" data-theme="neutral" style={fonts}>
    <body>
      <title>Something went wrong | S.V.E.R</title>
      <main id="main" className="site-page"><section className="panel">
        <span className="eyebrow">S.V.E.R</span>
        <h1>Something went wrong.</h1>
        <p className="intro">{"This page didn't load. Try again, or go home."}</p>
        <p><button type="button" className="button" onClick={() => retry()}>Try again</button> <button type="button" className="quiet" onClick={() => window.location.assign("/")}>Go home</button></p>
      </section></main>
    </body>
  </html>;
}
