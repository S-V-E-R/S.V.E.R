import { createContext, useCallback, useContext, useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import * as Crypto from "expo-crypto";
import * as WebBrowser from "expo-web-browser";
import { send, type Result } from "./api";
import { APP_RETURN, base64Url, readAppReturn } from "./app-return";
import { forgetDevice, registerDevice } from "./register-push";
import { clearJar } from "./session";
import { palette, themeFor, type Colors, type ThemeName } from "./theme";
import type { Account, LoginBody } from "./types";

type AuthValue = {
  ready: boolean;
  account: Account | null;
  theme: ThemeName;
  colors: Colors;
  refresh: () => Promise<void>;
  signIn: (identifier: string, password: string) => Promise<Result<LoginBody>>;
  confirmMfa: (code: string) => Promise<Result<LoginBody>>;
  /** Google, Twitch, Discord or Kick in the phone's browser. A cancel comes back as an error with no text. */
  providerSignIn: (provider: string) => Promise<Result<LoginBody>>;
  signOut: () => Promise<void>;
};

const AuthContext = createContext<AuthValue | null>(null);

function accountFrom(data: {
  id?: unknown;
  username?: unknown;
  faction?: unknown;
  email_verified?: unknown;
  mfa_enabled?: unknown;
  deletion_due?: unknown;
}): Account | null {
  if (typeof data.id !== "string" || typeof data.username !== "string") return null;
  return {
    id: data.id,
    username: data.username,
    faction: typeof data.faction === "string" ? data.faction : null,
    email_verified: data.email_verified === true,
    mfa_enabled: data.mfa_enabled === true,
    deletion_due: typeof data.deletion_due === "string" ? data.deletion_due : null,
  };
}

export function AuthProvider({ children }: { children: ReactNode }) {
  const [ready, setReady] = useState(false);
  const [account, setAccount] = useState<Account | null>(null);

  // Counts logins and logouts. A check sent before the latest one is about the old session, so its late
  // answer must not end the new session or bring the old account back.
  const changes = useRef(0);

  const refresh = useCallback(async () => {
    const sent = changes.current;
    const result = await send<Parameters<typeof accountFrom>[0]>("GET", "/api/auth/me");
    if (sent !== changes.current) return;
    if (result.ok) setAccount(accountFrom(result.data));
    else {
      setAccount(null);
      if (result.status === 401) await clearJar();
    }
  }, []);

  useEffect(() => {
    // The account arrives after the request. The rule treats the call itself as a render update.
    // eslint-disable-next-line react-hooks/set-state-in-effect
    void refresh().finally(() => setReady(true));
  }, [refresh]);

  // The API refuses push for an account pending deletion, so registering waits until Keep my account clears it.
  const pushId = account && !account.deletion_due ? account.id : undefined;
  useEffect(() => {
    if (!pushId) return;
    void registerDevice();
  }, [pushId]);

  const finish = useCallback(async (result: Result<LoginBody>) => {
    // Also when a two-factor code is still to come: a late refusal would clear the cookie the code needs.
    if (result.ok) changes.current += 1;
    if (result.ok && result.data.signed_in) await refresh();
    return result;
  }, [refresh]);

  const signIn = useCallback(async (identifier: string, password: string) => {
    const result = await send<LoginBody>("POST", "/api/auth/login", { identifier, password });
    return finish(result);
  }, [finish]);

  const confirmMfa = useCallback(async (code: string) => {
    const result = await send<LoginBody>("POST", "/api/auth/mfa/login", { code });
    return finish(result);
  }, [finish]);

  // The browser finishes at sver://auth with a one-time code; only this app knows the verifier the code is bound to.
  const providerSignIn = useCallback(async (provider: string): Promise<Result<LoginBody>> => {
    const verifier = Array.from(Crypto.getRandomBytes(32), b => b.toString(16).padStart(2, "0")).join("");
    const challenge = base64Url(await Crypto.digestStringAsync(Crypto.CryptoDigestAlgorithm.SHA256, verifier, { encoding: Crypto.CryptoEncoding.BASE64 }));
    const start = await send<{ url: string }>("POST", `/api/auth/oauth/${provider}/start`, { intent: "app", challenge });
    if (!start.ok) return start;
    const session = await WebBrowser.openAuthSessionAsync(start.data.url, APP_RETURN);
    if (session.type !== "success") return { ok: false, status: 0, error: "" };
    const back = readAppReturn(session.url);
    if (!back.code) return { ok: false, status: 400, error: back.error || "That sign-in didn't finish. Try again." };
    return finish(await send<LoginBody>("POST", "/api/auth/app-exchange", { code: back.code, verifier }));
  }, [finish]);

  const signOut = useCallback(async () => {
    await forgetDevice();
    await send("POST", "/api/auth/logout");
    changes.current += 1;
    await clearJar();
    setAccount(null);
  }, []);

  const theme = themeFor(account);
  const value = useMemo<AuthValue>(() => ({
    ready, account, theme, colors: palette[theme], refresh, signIn, confirmMfa, providerSignIn, signOut,
  }), [ready, account, theme, refresh, signIn, confirmMfa, providerSignIn, signOut]);

  return <AuthContext.Provider value={value}>{children}</AuthContext.Provider>;
}

export function useAuth(): AuthValue {
  const value = useContext(AuthContext);
  if (!value) throw new Error("useAuth must be used inside AuthProvider");
  return value;
}
