import { useState } from "react";
import { Alert, Image, Linking, Platform, Pressable, StyleSheet, Text, View } from "react-native";
import { router } from "expo-router";
import { factionInfo, isFaction } from "../../web/lib/factions";
import { send } from "../src/api";
import { useAuth } from "../src/auth";
import { DeleteAccount } from "../src/delete-account";
import { erasureNote } from "../src/deletion";
import { ArrowIcon, CloseIcon } from "../src/icons";
import { codeField } from "../src/mfa-code";
import { line, space } from "../src/theme";
import { Button, Field, Frame, HeaderBar, IconButton, Notice, Page, TextLink, inkMuted, type } from "../src/ui";
import { crestUrl, takeItDownUrl, webOrigin } from "../src/urls";

// Signup (Turnstile), password recovery and settings stay on the website (docs/MOBILE.md). Account deletion is src/delete-account.tsx.
const openSite = (path: string) => { void Linking.openURL(`${webOrigin}${path}`); };
// Android only: on iOS, Apple requires Sign in with Apple beside them, which S.V.E.R doesn't offer yet (docs/MOBILE.md).
const providers = Platform.OS === "android" ? [["google", "Google"], ["twitch", "Twitch"], ["discord", "Discord"], ["kick", "Kick"]] : [];

export default function SignInScreen() {
  return <Account />;
}

/** Log in, or the signed-in account. As a modal it closes on success; as the Account tab it stays put. */
export function Account({ tab = false }: { tab?: boolean }) {
  const { account, colors, refresh, signIn, confirmMfa, providerSignIn, signOut } = useAuth();
  const [identifier, setIdentifier] = useState("");
  const [password, setPassword] = useState("");
  const [code, setCode] = useState("");
  const [needsCode, setNeedsCode] = useState(false);
  const [useRecovery, setUseRecovery] = useState(false);
  // The erasure date after deletion is scheduled. Kept here because the signed-in branch unmounts on sign-out.
  const [note, setNote] = useState("");
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);

  async function submit(provider?: string) {
    setBusy(true);
    setError("");
    const result = provider ? await providerSignIn(provider) : needsCode ? await confirmMfa(code.trim()) : await signIn(identifier.trim(), password);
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

  function logOut() {
    Alert.alert("Log out?", "You can log back in any time.", [
      { text: "Cancel", style: "cancel" },
      {
        text: "Log out", style: "destructive", onPress: () => {
          setBusy(true);
          setError("");
          void signOut().finally(() => setBusy(false));
        },
      },
    ]);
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

  const header = tab ? undefined : <HeaderBar title={account ? "Account" : "Log in"} right={<IconButton icon={c => <CloseIcon color={c} />} label="Close" onPress={() => router.back()} />} />;

  if (account) {
    const faction = isFaction(account.faction) ? factionInfo(account.faction) : null;
    return (
      <Page tabbed={tab} header={header} head={{ eyebrow: "Account", title: account.username }}>
        <Frame style={styles.stack}>
          <View style={styles.faction}>
            {faction ? <Image source={{ uri: crestUrl(faction.slug) }} style={styles.crest} accessibilityIgnoresInvertColors /> : null}
            <Text style={[type.strong, styles.grow]}>{faction ? `${faction.name} · ${faction.title}` : "No faction yet"}</Text>
          </View>
          {account.deletion_due ? <>
            <Notice>This account is pending deletion.</Notice>
            {error ? <Notice>{error}</Notice> : null}
            <Button label={busy ? "Please wait…" : "Keep my account"} tone="quiet" onPress={() => { void keep(); }} disabled={busy} />
          </> : null}
          {!account.email_verified ? <Text style={[type.body, styles.muted]}>Confirm your email to chat and go live. You can browse and watch now.</Text> : null}
        </Frame>
        <View>
          <Row label="Valor and subscriptions" onPress={() => router.push("/wallet")} />
          <Row label="Alerts" onPress={() => router.push("/alerts")} />
          <Row label="Settings on sver.tv" link onPress={() => openSite("/settings")} />
        </View>
        <Button label={busy ? "Please wait…" : "Log out"} tone="quiet" onPress={logOut} disabled={busy} />
        {account.deletion_due ? null : <Frame><DeleteAccount mfa={account.mfa_enabled} onScheduled={due => setNote(erasureNote(due))} /></Frame>}
        <TextLink label="Take It Down requests" url={takeItDownUrl()} />
      </Page>
    );
  }

  return (
    <Page tabbed={tab} header={header}>
      <Frame style={styles.stack}>
        {note ? <Notice>{note}</Notice> : null}
        <Text style={[type.logo, { color: colors.accentLight }]} accessibilityRole="header">{needsCode ? "Authenticator" : "Log in"}</Text>
        <Text style={[type.body, styles.muted]}>{needsCode ? "Enter the code from your authenticator, or a recovery code." : "Welcome back."}</Text>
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
        {needsCode ? <Button label={useRecovery ? "Use an authenticator code" : "Use a recovery code"} tone="quiet" onPress={() => { setUseRecovery(!useRecovery); setCode(""); setError(""); }} disabled={busy} /> : <>
          {providers.map(([id, name]) => <Button key={id} label={`Log in with ${name}`} tone="quiet" onPress={() => { void submit(id); }} disabled={busy} />)}
          <Button label="Create account" tone="quiet" onPress={() => openSite("/signup")} />
          <Button label="Forgot password" tone="quiet" onPress={() => openSite("/forgot")} />
          {providers.length ? null : <Text style={type.small}>Signed up with Google, Twitch, Discord or Kick? Use Forgot password on the website to add a password, then log in here.</Text>}
        </>}
      </Frame>
      <TextLink label="Take It Down requests" url={takeItDownUrl()} />
    </Page>
  );
}

/** A 56dp list row that opens another screen, or the website when `link`. */
function Row({ label, link, onPress }: { label: string; link?: boolean; onPress: () => void }) {
  const { colors } = useAuth();
  return (
    <Pressable accessibilityRole={link ? "link" : "button"} accessibilityLabel={label} onPress={onPress} style={({ pressed }) => [styles.row, { borderColor: line(colors.accent) }, pressed && styles.pressed]}>
      <Text style={[type.strong, styles.grow]}>{label}</Text>
      <ArrowIcon color={inkMuted} />
    </Pressable>
  );
}

const styles = StyleSheet.create({
  stack: { gap: space.l },
  faction: { flexDirection: "row", alignItems: "center", gap: space.m },
  crest: { width: 56, height: 56 },
  grow: { flex: 1 },
  muted: { color: inkMuted },
  row: { minHeight: 56, flexDirection: "row", alignItems: "center", gap: space.m, borderBottomWidth: 1 },
  pressed: { opacity: 0.85 },
});
