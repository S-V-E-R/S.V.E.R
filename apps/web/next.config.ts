import type { NextConfig } from "next";
const config: NextConfig = {
  poweredByHeader: false,
  // The root AGENTS.md is the one instruction file and points at Next's bundled docs.
  agentRules: false,
  // Also turns off Next's upgrade and security advisory reminders; Dependabot's weekly bumps bring upgrades.
  experimental: { agentUpgrade: false },
  async redirects() { return [{ source: "/dev", destination: "/developers", permanent: true }]; },
  async rewrites() { return [{ source: "/api/:path*", destination: `${process.env.API_INTERNAL_ORIGIN || "http://127.0.0.1:8080"}/api/:path*` }]; },
  async headers() { return [{ source: "/:path*", headers: [
    { key: "Referrer-Policy", value: "no-referrer" },
    { key: "X-Content-Type-Options", value: "nosniff" },
    { key: "Permissions-Policy", value: "camera=(), microphone=(), geolocation=()" }
  ] }, { source: "/((?!embed/|overlay/).*)", headers: [{ key: "X-Frame-Options", value: "DENY" }, { key: "Content-Security-Policy", value: "object-src 'none'; base-uri 'self'; frame-ancestors 'none'" }] }, { source: "/overlay/:path*", headers: [{ key: "Content-Security-Policy", value: "frame-ancestors *" }] }, { source: "/embed/:id", headers: [{ key: "Cache-Control", value: "no-store" }, { key: "Content-Security-Policy", value: "frame-ancestors *" }] }]; }
};
export default config;
