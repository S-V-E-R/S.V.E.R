import { useCallback, useState } from "react";
import { Alert, StyleSheet, Text, View } from "react-native";
import { send } from "./api";
import { useAuth } from "./auth";
import { useLoad } from "./load";
import { space } from "./theme";
import { Button, Notice, SectionHead, Skeleton, type } from "./ui";

type Sub = { username: string; display_name: string; tier: number; months: number; paid_through: string; auto_renew: boolean; lapsed: boolean };
type Mine = { plan: { tier: string; paid_through: string; auto_renew: boolean } | null; lapsed: { tier: string; paid_through: string } | null };
/** One row: a channel subscription or the S.V.E.R membership. */
type Item = { key: string; name: string; detail: string; paidThrough: string; renews: boolean; lapsed: boolean; path: string };
const date = (iso: string) => new Date(iso).toLocaleDateString(undefined, { month: "long", day: "numeric" });
const tierNames: Record<string, string | undefined> = { wolfsworn: "Wolfsworn", greycloak: "Greycloak" };

/**
 * Every subscription that is running or can still be charged, whatever state its channel is in, as
 * the website's wallet lists them (docs/SUPPORT.md "Subscriptions"). Only cancelling is offered here:
 * paying by card stays on the website.
 */
export function MySubscriptions() {
  const { account } = useAuth();
  const [items, setItems] = useState<Item[] | null>(null);
  const [error, setError] = useState("");
  const [message, setMessage] = useState("");
  const [busy, setBusy] = useState(false);

  const load = useCallback(async () => {
    if (!account?.id) return;
    const [subs, supporters] = await Promise.all([
      send<{ subscriptions: Sub[] }>("GET", "/api/me/subscriptions"),
      send<{ mine: Mine | null }>("GET", "/api/supporters"),
    ]);
    if (!subs.ok) { setError(subs.error); return; }
    // A membership that didn't load must not hide the channel subscriptions, which can be charged too.
    setError(supporters.ok ? "" : supporters.error);
    const mine = supporters.ok ? supporters.data.mine : null;
    const membership = mine?.lapsed ?? mine?.plan;
    setItems([
      ...subs.data.subscriptions.map(s => ({
        key: s.username, name: s.display_name, detail: `Tier ${s.tier} · ${s.months} ${s.months === 1 ? "month" : "months"}`,
        paidThrough: s.paid_through, renews: s.auto_renew, lapsed: s.lapsed, path: `/api/channels/${encodeURIComponent(s.username)}/subscription/cancel`,
      })),
      ...(membership ? [{
        key: "/membership", name: "S.V.E.R", detail: `${tierNames[membership.tier] ?? membership.tier} membership`,
        paidThrough: membership.paid_through, renews: !!mine?.lapsed || !!mine?.plan?.auto_renew, lapsed: !!mine?.lapsed, path: "/api/supporters/cancel",
      }] : []),
    ]);
  }, [account?.id]);
  useLoad(load);

  async function cancel(item: Item) {
    setBusy(true); setMessage("");
    const result = await send("POST", item.path);
    setBusy(false);
    setMessage(result.ok ? `${item.name}: this won't renew. You won't be charged again.` : result.error);
    // The row must not go on saying "renews" if the reload below fails.
    if (result.ok) setItems(list => list && list.filter(x => x !== item || !item.lapsed).map(x => x === item ? { ...item, renews: false } : x));
    await load();
  }
  const ask = (item: Item) => Alert.alert(
    item.lapsed ? `End your ${item.name} subscription?` : `Stop renewing ${item.name}?`,
    item.lapsed ? "Your card won't be tried again." : "Your benefits run to the end of the paid month.",
    [{ text: "Keep it", style: "cancel" }, { text: "Cancel renewal", onPress: () => { void cancel(item); } }],
  );

  if (!account) return null;
  // Someone looking for a charge to stop must not take a failed load for an empty list.
  if (!items) return error ? <Notice onRetry={() => { void load(); }}>{error}</Notice> : <Skeleton w="100%" h={56} />;
  if (!items.length && !message && !error) return null;
  return (
    <View style={styles.stack}>
      <SectionHead title="Your subscriptions" />
      {items.map(item => (
        <View key={item.key} style={styles.item}>
          <Text style={type.strong}>{item.name}</Text>
          <Text style={type.small}>{item.detail} · {item.lapsed ? `ended ${date(item.paidThrough)}. The renewal payment hasn't gone through yet, and your card may be tried again.` : `${item.renews ? "renews" : "ends"} ${date(item.paidThrough)}`}</Text>
          {item.renews ? <Button label="Cancel renewal" accessibilityLabel={`Cancel renewal: ${item.name}`} tone="quiet" compact disabled={busy} onPress={() => ask(item)} /> : null}
        </View>
      ))}
      {error ? <Notice onRetry={() => { void load(); }}>{error}</Notice> : null}
      {message ? <Notice>{message}</Notice> : null}
    </View>
  );
}

const styles = StyleSheet.create({
  stack: { gap: space.m },
  item: { gap: space.s },
});
