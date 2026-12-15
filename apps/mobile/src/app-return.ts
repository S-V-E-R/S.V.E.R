/** Where the API sends a provider sign-in back to the app (apps/api oauth.rs APP_RETURN). */
export const APP_RETURN = "sver://auth";

/** The one-time code, or the reason it failed, from `sver://auth?…`. The API form-encodes the query (spaces as "+"). */
export function readAppReturn(url: string): { code?: string; error?: string } {
  const query = url.startsWith(APP_RETURN) ? url.slice(APP_RETURN.length).replace(/^\/?\?/, "") : "";
  const found: { code?: string; error?: string } = {};
  for (const pair of query.split("&")) {
    const [key, value = ""] = pair.split("=");
    const text = decodeURIComponent(value.replace(/\+/g, " "));
    if (key === "code" || key === "error") found[key] = text;
  }
  return found;
}

/** Standard base64 (expo-crypto's digest) to the unpadded base64url the API compares. */
export const base64Url = (base64: string) => base64.replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/, "");
