import { useState } from "react";
import { StyleSheet, Switch, Text, View } from "react-native";
import { send } from "./api";
import { useAuth } from "./auth";
import { deletionWarnings, loadAffected, scheduleDeletion, type Affected } from "./deletion";
import { codeField } from "./mfa-code";
import { Button, Field, Notice, ink, inkMuted } from "./ui";

const CONFIRM = "I understand and want to schedule deletion.";

/** Schedules account deletion from the Account screen: what it affects, then the password and (with two-factor on) a code. The same steps as the website's account page. */
export function DeleteAccount({ mfa, onScheduled }: { mfa: boolean; onScheduled: (due: string) => void }) {
  const { colors, signOut } = useAuth();
  const [confirmed, setConfirmed] = useState(false);
  const [asked, setAsked] = useState(false);
  const [affected, setAffected] = useState<Affected | null>(null);
  const [password, setPassword] = useState("");
  const [code, setCode] = useState("");
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);

  // Asked once, the first time the switch is turned on: the wallet check can reach Stripe, so it stays out of opening the screen.
  function toggle(value: boolean) {
    setConfirmed(value);
    if (!value || asked) return;
    setAsked(true);
    void loadAffected(send).then(setAffected);
  }

  async function schedule() {
    setBusy(true);
    setError("");
    const result = await scheduleDeletion(send, password, mfa ? code : "");
    if (!result.ok) {
      // Still signed in. Signing out here would drop this phone's push registration for nothing.
      setError(result.error);
      setBusy(false);
      return;
    }
    // The parent holds the erasure date, because signing out unmounts this component.
    onScheduled(result.data.deletion_due);
    await signOut();
  }

  const ready = confirmed && affected !== null && password !== "" && (!mfa || code.trim() !== "");

  return (
    <View style={styles.stack}>
      <Text style={styles.section}>Delete your account</Text>
      <Text style={styles.body}>Start a 14-day grace period. You can sign in and cancel during that time. Afterward, your account is erased.</Text>
      <View style={styles.row}>
        <Text style={styles.rowLabel}>{CONFIRM}</Text>
        <Switch
          accessibilityLabel={CONFIRM}
          value={confirmed}
          disabled={busy}
          onValueChange={toggle}
          trackColor={{ false: "#3A3D44", true: colors.accent }}
          thumbColor={ink}
        />
      </View>
      {!confirmed ? null : affected ? (
        <>
          <Text style={styles.section}>Before you go</Text>
          {deletionWarnings(affected).map((line, index) => <Text key={index} style={styles.body}>{line}</Text>)}
        </>
      ) : (
        <Text style={styles.body} accessibilityLiveRegion="polite">Checking what this affects…</Text>
      )}
      <Field label="Current password" value={password} onChangeText={setPassword} secureTextEntry autoCapitalize="none" autoComplete="current-password" />
      {mfa ? <Field {...codeField(true)} label="Authenticator or recovery code" value={code} onChangeText={setCode} /> : null}
      {error ? <Notice>{error}</Notice> : null}
      <Button label={busy ? "Please wait…" : "Schedule deletion"} onPress={() => { void schedule(); }} disabled={busy || !ready} />
    </View>
  );
}

const styles = StyleSheet.create({
  stack: { gap: 16 },
  section: { fontFamily: "Cinzel_700Bold", color: ink, fontSize: 18 },
  body: { color: inkMuted, fontFamily: "Barlow_400Regular", fontSize: 15, lineHeight: 22 },
  row: { minHeight: 44, flexDirection: "row", alignItems: "center", gap: 12 },
  rowLabel: { flex: 1, color: ink, fontFamily: "Barlow_400Regular", fontSize: 15, lineHeight: 20 },
});
