/**
 * Where an incoming link opens (app/+native-intent.tsx). Android opens only `https://sver.tv/beacons…`
 * and `https://sver.tv/{name}/live` here (app.config.ts intentFilters); every other sver.tv page stays
 * in the browser. Other links, such as `sver://`, pass through unchanged. One Beacon's link carries its
 * id to the Beacons tab, which plays it first.
 */
export function appLinkPath(url: string): string {
  const match = /^https:\/\/sver\.tv(?::443)?(\/[^?#]*)?(?:[?#].*)?$/i.exec(url);
  if (!match) return url;
  const parts = (match[1] ?? "").split("/").filter(Boolean);
  const [name, rest] = parts;
  if (name === "beacons") return rest && parts.length === 2 ? `/beacons?id=${encodeURIComponent(rest)}` : "/beacons";
  // Same username shape as notificationTarget (src/push.ts).
  if (name && /^[A-Za-z0-9_]{2,32}$/.test(name) && parts.length <= 2 && (rest === undefined || rest === "live")) {
    return `/watch/${name}`;
  }
  // The app has no screen for this page: Home rather than an unmatched-route screen.
  return "/";
}
