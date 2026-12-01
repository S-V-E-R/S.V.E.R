"use client";

// Any page that failed to render (the API was slow or down, or a bug). The error's own message is never shown: it isn't written for visitors.
// "Go home" is a full load: a client link to the page that failed (Home itself) would keep this boundary up.
export default function SiteError({ retry }: { error: Error & { digest?: string }; retry: () => void }) {
  return <div className="site-page"><section className="panel">
    <span className="eyebrow">S.V.E.R</span>
    <h1>Something went wrong.</h1>
    <p className="intro">{"This page didn't load. Try again, or go home."}</p>
    <p><button type="button" className="button" onClick={() => retry()}>Try again</button> <button type="button" className="quiet" onClick={() => window.location.assign("/")}>Go home</button></p>
  </section></div>;
}
