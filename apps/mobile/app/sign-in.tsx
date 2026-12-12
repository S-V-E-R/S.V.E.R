import { useState } from "react";
import { Linking, Pressable, ScrollView, StyleSheet, Text, View } from "react-native";
import { router } from "expo-router";
import { useSafeAreaInsets } from "react-native-safe-area-context";
import { send } from "../src/api";
import { useAuth } from "../src/auth";
import { factionLabel } from "../src/brand";
import { DeleteAccount } from "../src/delete-account";
import { erasureNote } from "../src/deletion";
import { codeField } from "../src/mfa-code";
import { Button, Field, Frame, Notice, Screen, TextLink, inkMuted } from "../src/ui";
import { takeItDownUrl, webOrigin } from "../src/urls";

// Signup (Turnstile) and password recovery stay on the website (docs/MOBILE.md). Account deletion is src/delete-account.tsx.
const openSite = (path: string) => { void Linking.openURL(`${webOrigin}${path}`); };

export default function SignInScreen() {
  return <Account />;
}

/** Log in, or the signed-in account. Pushed over a screen it returns there; as the Account tab it stays put. */
export function Account({ tab = false }: { tab?: boolean }) {
  const insets = useSafeAreaInsets();
  const { account, colors, refresh, signIn, confirmMfa, signOut } = useAuth();
  const [identifier, setIdentifier] = useState("");
  const [password, setPassword] = useState("");
  const [code, setCode] = useState("");
  const [needsCode, setNeedsCode] = useState(false);
  const [useRecovery, setUseRecovery] = useState(false);
  // The erasure date after deletion is scheduled. Kept here because the signed-in branch unmounts on sign-out.
  const [note, setNote] = useState("");
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);

  async function submit() {
    setBusy(true);
    setError("");
    const result = needsCode ? await confirmMfa(code.trim()) : await signIn(identifier.trim(), password);
    setBusy(false);
    if (!result.ok) {
      setError(result.error);
      return;
    }
    if (result.data.requires_mfa) {
      setNeedsCode(true);
      return;
    }
    if (result.data.signed_in) {
      // The Account tab never unmounts this component, so the form is emptied here and not left for the next sign-out.
      setNeedsCode(false);
      setCode("");
      setPassword("");
      setUseRecovery(false);
      setNote("");
      // A pending account stays here, where Keep my account is.
      if (!tab && !result.data.pending_deletion) router.back();
    }
  }

  async function out() {
    setBusy(true);
    setError("");
    await signOut();
    setBusy(false);
  }

  // The API allows this for five minutes after logging in. Past that it says so, and logging in again is the way back.
  async function keep() {
    setBusy(true);
    setError("");
    const result = await send("POST", "/api/auth/account/restore", {});
    if (result.ok) await refresh();
    else setError(result.error);
    setBusy(false);
  }

  return (
    <Screen>
      <ScrollView contentContainerStyle={{ paddingTop: insets.top + 12, paddingBottom: tab ? 24 : insets.bottom + 24, paddingHorizontal: 16, gap: 16 }}>
        {tab ? null : <Pressable accessibilityRole="button" accessibilityLabel="Back" onPress={() => router.back()} style={styles.back}>
          <Text style={{ color: colors.accentLight, fontFamily: "Cinzel_700Bold" }}>Back</Text>
        </Pressable>}
        <Frame>
          {account ? (
            <View style={styles.stack}>
              <Text style={[styles.title, { color: colors.accentLight }]}>{account.username}</Text>
              <Text style={styles.body}>{factionLabel(account.faction) ?? "No faction yet"}</Text>
              {account.deletion_due ? <>
                <Notice>This account is pending deletion.</Notice>
                {error ? <Notice>{error}</Notice> : null}
                <Button label={busy ? "Please wait…" : "Keep my account"} kind="quiet" onPress={() => { void keep(); }} disabled={busy} />
              </> : null}
              {!account.email_verified ? <Text style={styles.body}>Confirm your email to chat and go live. You can browse and watch now.</Text> : null}
              <Button label="Alerts" kind="quiet" onPress={() => router.push("/alerts")} />
              <Button label={busy ? "Please wait…" : "Log out"} kind="quiet" onPress={() => { void out(); }} disabled={busy} />
              {account.deletion_due ? null : <DeleteAccount mfa={account.mfa_enabled} onScheduled={due => setNote(erasureNote(due))} />}
            </View>
          ) : (
            <View style={styles.stack}>
              {note ? <Notice>{note}</Notice> : null}
              <Text style={[styles.title, { color: colors.accentLight }]}>{needsCode ? "Authenticator" : "Log in"}</Text>
              <Text style={styles.body}>{needsCode ? "Enter the code from your authenticator, or a recovery code." : "Email or username, and your password."}</Text>
              {error ? <Notice>{error}</Notice> : null}
              {needsCode ? (
                <Field {...codeField(useRecovery)} value={code} onChangeText={setCode} />
              ) : (
                <>
                  <Field label="Email or username" value={identifier} onChangeText={setIdentifier} autoCapitalize="none" autoCorrect={false} autoComplete="username" />
                  <Field label="Password" value={password} onChangeText={setPassword} secureTextEntry autoCapitalize="none" autoComplete="current-password" />
                </>
              )}
              <Button label={busy ? "Please wait…" : needsCode ? "Confirm" : "Log in"} onPress={() => { void submit(); }} disabled={busy} />
              {needsCode ? <Button label={useRecovery ? "Use an authenticator code" : "Use a recovery code"} kind="quiet" onPress={() => { setUseRecovery(!useRecovery); setCode(""); setError(""); }} disabled={busy} /> : <>
                <Button label="Create account" kind="quiet" onPress={() => openSite("/signup")} />
                <Button label="Forgot password" kind="quiet" onPress={() => openSite("/forgot")} />
                <Text style={styles.body}>Signed up with Google, Twitch, Discord or Kick? Use Forgot password on the website to add a password, then log in here.</Text>
              </>}
            </View>
          )}
        </Frame>
        <TextLink label="Take It Down requests" url={takeItDownUrl()} />
      </ScrollView>
    </Screen>
  );
}

const styles = StyleSheet.create({
  back: { minHeight: 44, justifyContent: "center", alignSelf: "flex-start" },
  stack: { gap: 16 },
  title: { fontFamily: "Cinzel_800ExtraBold", fontSize: 28 },
  body: { color: inkMuted, fontFamily: "Barlow_400Regular", fontSize: 15, lineHeight: 22 },
});
