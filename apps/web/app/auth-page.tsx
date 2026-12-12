import { redirect } from "next/navigation";
import { currentAccount, loginPath } from "./session";
import AuthScreen from "./screens";
import { apiGet } from "../lib/server-api";

export type AuthScreenName = "login" | "signup" | "oauth-signup" | "forgot" | "reset" | "verify" | "mfa" | "account";
export type AuthSearchParams = Promise<{ error?: string | string[]; faction?: string }>;

// Shared by the explicit auth routes; behavior matches the former web/app/[screen] catch-all.
export async function authPage(screen: AuthScreenName, searchParams: AuthSearchParams) {
  if (["account", "login", "signup", "oauth-signup"].includes(screen)) {
    const account = await currentAccount();
    if (screen === "account" && !account) redirect(await loginPath());
    // A new account that reloads /signup (the check-your-email step is page state) still gets onboarding, not Home.
    if ((screen === "account" || screen === "signup") && account && !account.faction && !account.deletion_due) {
      // Ineligible accounts cannot enlist; they must retain access to recovery and security.
      const { status } = await apiGet(`/api/channels/${encodeURIComponent(account.username)}/resolve`);
      if (status === 200) redirect("/welcome");
    }
    if (screen !== "account" && account) {
      const error = (await searchParams).error;
      // During the grace period the deletion email's /login link lands on "Keep my account".
      redirect(typeof error === "string" ? `/account?${new URLSearchParams({ error })}` : account.deletion_due ? "/account" : "/");
    }
  }
  return <AuthScreen screen={screen} />;
}
