import { useState, type ReactNode } from "react";
import { Alert, Modal, Pressable, ScrollView, StyleSheet, Text, View } from "react-native";
import { send } from "./api";
import { useAuth } from "./auth";
import { SHIELD_MINUTES, SLOW_SECONDS, TIMEOUTS, canDelete, canSanction, canVip, chatRules, restriction, slowLabel, slowModeBody, type ChatRules, type ModRole } from "./mod-rules";
import type { ChatMessage } from "./types";
import { Button, Frame, Notice, bg, ink, inkMuted } from "./ui";

/** A bottom sheet in the same frame as the report sheet (src/safety.tsx). */
function Sheet({ visible, title, onClose, children }: { visible: boolean; title: string; onClose: () => void; children: ReactNode }) {
  const { colors } = useAuth();
  return (
    <Modal visible={visible} transparent animationType="slide" onRequestClose={onClose}>
      <View style={styles.backdrop}>
        <View style={styles.sheet}>
          <Frame>
            <ScrollView contentContainerStyle={{ gap: 12 }}>
              <Text style={[styles.title, { color: colors.accentLight }]}>{title}</Text>
              {children}
            </ScrollView>
          </Frame>
        </View>
      </View>
    </Modal>
  );
}

function Choice({ label, onPress, disabled, selected }: { label: string; onPress: () => void; disabled?: boolean; selected?: boolean }) {
  const { colors } = useAuth();
  return (
    <Pressable accessibilityRole="button" accessibilityState={{ disabled: !!disabled, selected: !!selected }} disabled={disabled} onPress={onPress}
      style={({ pressed }) => [styles.choice, { borderColor: selected ? colors.accent : `${colors.accent}52` }, pressed && { opacity: 0.8 }, disabled && { opacity: 0.5 }]}>
      <Text style={styles.choiceText}>{label}{selected ? " (on)" : ""}</Text>
    </Pressable>
  );
}

/**
 * Moderating one chat line: delete, time out, ban and VIP, with the same endpoints and rules as the
 * website's chat (apps/web/components/Chat.tsx). Timeouts and bans go in without a reason, as there:
 * they take effect now and wait for a reason in Studio → Chat on the website.
 */
export function MessageActions({ message, role, channel, path, onClose, onDeleted, onReport }: {
  message: ChatMessage | null; role: ModRole | null; channel: string; path: string;
  onClose: () => void; onDeleted: (id: string) => void; onReport?: () => void;
}) {
  const { account } = useAuth();
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [done, setDone] = useState("");
  const [timing, setTiming] = useState(false);
  const close = () => { setError(""); setDone(""); setTiming(false); onClose(); };
  const me = account?.username;
  const who = message?.author.username ?? "";
  const name = message?.author.display_name ?? who;

  async function run(action: () => Promise<{ ok: boolean; error?: string }>, success: string) {
    setBusy(true);
    setError("");
    const result = await action();
    setBusy(false);
    if (result.ok) { setDone(success); setTiming(false); } else setError(result.error ?? "The request could not be completed.");
  }

  const remove = () => message && run(async () => {
    const result = await send("DELETE", `${path}/messages/${encodeURIComponent(message.id)}`, {});
    if (result.ok) onDeleted(message.id);
    return result;
  }, "Message deleted.");
  const timeout = (minutes: number, label: string) => run(() => send("POST", `${path}/restrictions`, restriction("timeout", who, minutes)), `${name} is timed out for ${label}. Add a reason in Studio → Chat on the website.`);
  const ban = () => Alert.alert(`Ban @${who}?`, "They can't chat here, and can't watch here while signed in.", [
    { text: "Cancel", style: "cancel" },
    { text: "Ban", style: "destructive", onPress: () => { void run(() => send("POST", `${path}/restrictions`, restriction("ban", who)), `${name} is banned from this chat. Add a reason in Studio → Chat on the website.`); } },
  ]);
  const vipBase = `/api/channels/${encodeURIComponent(channel)}/vips`;
  const vip = (on: boolean) => run(() => on ? send("POST", vipBase, { username: who }) : send("DELETE", `${vipBase}/${encodeURIComponent(who)}`), on ? `${name} is now a VIP.` : `${name} is no longer a VIP.`);

  const sanction = !!message && canSanction(role, me, message);
  return (
    <Sheet visible={!!message} title={`Message from ${name}`} onClose={close}>
      {message?.body ? <Text style={styles.body} numberOfLines={3}>{message.body}</Text> : null}
      {error ? <Notice>{error}</Notice> : null}
      {done ? <Text style={styles.body} accessibilityRole="alert">{done}</Text> : message ? (
        timing ? (
          <>
            <Text style={styles.body}>Time out @{who} for how long?</Text>
            {TIMEOUTS.map(([minutes, label]) => <Choice key={minutes} label={label} disabled={busy} onPress={() => { void timeout(minutes, label); }} />)}
            <Button label="Back" kind="quiet" onPress={() => setTiming(false)} disabled={busy} />
          </>
        ) : (
          <>
            {canDelete(role, me, message) ? <Choice label="Delete message" disabled={busy} onPress={() => { void remove(); }} /> : null}
            {sanction ? <Choice label="Time out" disabled={busy} onPress={() => setTiming(true)} /> : null}
            {sanction ? <Choice label="Ban" disabled={busy} onPress={ban} /> : null}
            {canVip(role, me, message) ? <Choice label={message.vip ? "Remove VIP" : "Make VIP"} disabled={busy} onPress={() => { void vip(!message.vip); }} /> : null}
            {onReport ? <Choice label="Report or block" disabled={busy} onPress={() => { close(); setTimeout(onReport, 400); }} /> : null}
          </>
        )
      ) : null}
      <Button label={done ? "Done" : "Cancel"} kind="quiet" onPress={close} />
    </Sheet>
  );
}

/**
 * The chat's modes for its owner and moderators: shield mode, subscriber-only chat and slow mode,
 * through the same endpoints as the website's chat and Studio → Chat. Shield mode and
 * subscriber-only chat reach every viewer at once over the chat socket.
 */
export function ChatModes({ visible, path, followersOnly, subsOnly, rules, onClose, onChanged }: {
  visible: boolean; path: string; followersOnly: string | null; subsOnly: boolean; rules: ChatRules | null;
  onClose: () => void; onChanged: (change: { followersOnly?: string | null; subsOnly?: boolean; rules?: ChatRules }) => void;
}) {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const close = () => { setError(""); onClose(); };

  async function shield(on: boolean, minutes: number = SHIELD_MINUTES[0]) {
    setBusy(true);
    setError("");
    const result = await send<{ followers_only_until: string | null }>("PUT", `${path}/protect`, { on, minutes });
    setBusy(false);
    if (result.ok) onChanged({ followersOnly: result.data.followers_only_until ?? null }); else setError(result.error);
  }
  async function subs(on: boolean) {
    setBusy(true);
    setError("");
    const result = await send<{ subs_only?: boolean }>("PUT", `${path}/subs-only`, { on });
    setBusy(false);
    if (result.ok) onChanged({ subsOnly: result.data.subs_only ?? on }); else setError(result.error);
  }
  async function slow(seconds: number) {
    setBusy(true);
    setError("");
    // Saving replaces link blocking and banned words too, so read them fresh first: the copy this
    // sheet opened with may be older than a change made since on the website.
    const current = await send<{ settings?: unknown }>("GET", `${path}/moderation`);
    const fresh = current.ok ? chatRules(current.data.settings) : null;
    if (!fresh) {
      setBusy(false);
      setError(current.ok ? "Slow mode couldn't be read. Try again." : current.error);
      return;
    }
    const result = await send("PUT", `${path}/settings`, slowModeBody(fresh, seconds));
    setBusy(false);
    if (result.ok) onChanged({ rules: { ...fresh, slow_mode_seconds: seconds } }); else setError(result.error);
  }

  const until = followersOnly ? new Date(followersOnly).toLocaleTimeString("en-US", { hour: "numeric", minute: "2-digit" }) : null;
  return (
    <Sheet visible={visible} title="Chat modes" onClose={close}>
      {error ? <Notice>{error}</Notice> : null}
      <Text style={styles.heading}>Shield mode</Text>
      <Text style={styles.body}>Only followers of at least 10 minutes with accounts 7+ days old can chat, links are off and slow mode is on.</Text>
      {until ? <Choice label={`End shield mode (on until ${until})`} disabled={busy} onPress={() => { void shield(false); }} />
        : SHIELD_MINUTES.map(minutes => <Choice key={minutes} label={`Turn on for ${minutes} minutes`} disabled={busy} onPress={() => { void shield(true, minutes); }} />)}
      <Text style={styles.heading}>Subscriber-only chat</Text>
      <Choice label={subsOnly ? "Turn off subscriber-only chat" : "Turn on subscriber-only chat"} disabled={busy} onPress={() => { void subs(!subsOnly); }} />
      <Text style={styles.heading}>Slow mode</Text>
      {rules ? SLOW_SECONDS.map(seconds => <Choice key={seconds} label={slowLabel(seconds)} selected={rules.slow_mode_seconds === seconds} disabled={busy || rules.slow_mode_seconds === seconds} onPress={() => { void slow(seconds); }} />)
        : <Text style={styles.body}>Slow mode couldn&apos;t be read. Change it in Studio → Chat on the website.</Text>}
      {rules && !SLOW_SECONDS.some(seconds => seconds === rules.slow_mode_seconds) ? <Text style={styles.body}>Now: {slowLabel(rules.slow_mode_seconds)}.</Text> : null}
      <Button label="Done" kind="quiet" onPress={close} />
    </Sheet>
  );
}

const styles = StyleSheet.create({
  backdrop: { flex: 1, justifyContent: "flex-end", backgroundColor: "rgba(0,0,0,0.6)" },
  sheet: { maxHeight: "85%", backgroundColor: bg, padding: 12 },
  title: { fontFamily: "Cinzel_800ExtraBold", fontSize: 22 },
  heading: { color: ink, fontFamily: "Barlow_600SemiBold", fontSize: 16, marginTop: 4 },
  body: { color: inkMuted, fontFamily: "Barlow_400Regular", fontSize: 15, lineHeight: 22 },
  choice: { minHeight: 44, justifyContent: "center", borderWidth: 1, paddingHorizontal: 12 },
  choiceText: { color: ink, fontFamily: "Barlow_600SemiBold", fontSize: 15 },
});
