import { memo, useCallback, useEffect, useMemo, useRef, useState } from "react";
import { AccessibilityInfo, AppState, DeviceEventEmitter, FlatList, Keyboard, LayoutAnimation, Platform, Pressable, StyleSheet, Text, TextInput, View, useWindowDimensions, type KeyboardEvent, type ListRenderItemInfo } from "react-native";
import { router } from "expo-router";
import { useSafeAreaInsets } from "react-native-safe-area-context";
import { BOARD_EVENT, BOARD_TYPES } from "./crowd";
import { send } from "./api";
import { useAuth } from "./auth";
import { factionColor } from "./brand";
import { CREATOR_TIERS, PLATFORM_NAMES, SUPPORTER_TIERS, mentions, merge, newStream, outsideRole, retryDelay, subBadge } from "./chat-rules";
import { cookieHeader } from "./cookies";
import { canDelete, chatRules, lostRole, modRole, type ChatRules, type ModRole } from "./mod-rules";
import { ChatModes, MessageActions } from "./mod-tools";
import { SendIcon } from "./icons";
import { SafetySheet, type SafetyTarget } from "./safety";
import { loadJar, newId } from "./session";
import { SkillsSheet } from "./skills";
import { Attempt, parseTribute } from "./spend";
import { fill, font, hexAlpha, ink, inkDim, inkMuted, line, onAccent, space } from "./theme";
import { isChatMessage, type ChatMessage } from "./types";
import { Button, Notice, Panel, Skeleton, type } from "./ui";
import { appOrigin, chatSocketUrl } from "./urls";
import { GetValorSheet } from "./valor";

/** What a chat read and the socket snapshot carry besides the messages (chat.rs `read`). */
type Room = { starts_after?: unknown; messages?: unknown; pinned?: unknown; followers_only_until?: unknown; subs_only?: unknown };

const LOADING = ["40%", "75%", "55%", "90%", "65%", "80%"] as const;

const time = (iso: string) => new Date(iso).toLocaleTimeString("en-US", { hour: "numeric", minute: "2-digit" });

function openSocket(url: string, headers: Record<string, string>): WebSocket {
  const Socket = WebSocket as unknown as new (url: string, protocols?: string[], options?: { headers?: Record<string, string> }) => WebSocket;
  return new Socket(url, undefined, { headers });
}

/**
 * A channel's chat, or a merged co-stream's shared chat when `squad` (and its `host`) is set: dense rows,
 * newest at the bottom, and the composer. It owns its keyboard avoidance, so the player and streamer bar
 * above it never move. Its bottom edge is the window's bottom (Watch's pane and side panel), so the lift is
 * the keyboard's height less the home inset. `onUnread` fires when messages arrive while `active` is false.
 * Live over the socket, which reconnects with backoff; polls only while it's down and the app is in front.
 * `onRoomGone` runs on a 409 or a `room` frame (the channel merged into a co-stream or left one), so the
 * watch screen can re-check the co-stream and switch rooms. The socket also carries CrowdSync events
 * (BOARD_EVENT), so keep this mounted while the stream's Play panels are.
 */
export function Chat({ username, squad, host, onRoomGone, active, onUnread, readOnly }: { username: string; squad?: string | null; host?: string | null; onRoomGone?: () => unknown; active: boolean; onUnread: () => void; readOnly?: boolean }) {
  const insets = useSafeAreaInsets();
  const { account, colors } = useAuth();
  const room = squad && host ? host : username;
  const path = squad ? `/api/squads/${encodeURIComponent(squad)}/chat` : `/api/channels/${encodeURIComponent(username)}/chat`;
  const [messages, setMessages] = useState<ChatMessage[]>([]);
  const [loaded, setLoaded] = useState(false);
  const [pinned, setPinned] = useState<ChatMessage | null>(null);
  const [followersOnly, setFollowersOnly] = useState<string | null>(null);
  const [subsOnly, setSubsOnly] = useState(false);
  const [error, setError] = useState("");
  const [reporting, setReporting] = useState<SafetyTarget | null>(null);
  // Hidden at once after a block; the server leaves them out of history and the socket from then on.
  const [blocked, setBlocked] = useState<Set<string>>(new Set());
  // Owner, moderator or staff of this channel (the moderation view answers 403 to anyone else). Not in a
  // co-stream's shared chat, whose restrictions stay on the website.
  const [role, setRole] = useState<ModRole | null>(null);
  const [rules, setRules] = useState<ChatRules | null>(null);
  const [moderating, setModerating] = useState<ChatMessage | null>(null);
  const [modes, setModes] = useState(false);
  const [unseen, setUnseen] = useState(0);
  const list = useRef<FlatList<ChatMessage>>(null);
  const away = useRef(false);
  const start = useRef<number | null>(null);
  const buffer = useRef<ChatMessage[]>([]);
  const unread = useRef({ active, onUnread });
  useEffect(() => { unread.current = { active, onUnread }; });
  const { height } = useWindowDimensions();
  const [keyTop, setKeyTop] = useState(0);
  useEffect(() => {
    const move = (e: KeyboardEvent | null) => {
      if (e?.duration) LayoutAnimation.configureNext({ duration: e.duration, update: { duration: e.duration, type: LayoutAnimation.Types.keyboard } });
      setKeyTop(e?.endCoordinates.screenY ?? 0);
    };
    const ios = Platform.OS === "ios";
    const subs = [Keyboard.addListener(ios ? "keyboardWillChangeFrame" : "keyboardDidShow", move), Keyboard.addListener(ios ? "keyboardWillHide" : "keyboardDidHide", () => move(null))];
    return () => subs.forEach(sub => sub.remove());
  }, []);
  // A window the system already shrank for the keyboard (Android resize) needs no lift.
  const lift = keyTop > 0 ? Math.max(0, height - keyTop - insets.bottom) : 0;

  const apply = useCallback((data: Room) => {
    buffer.current = [];
    const at = typeof data.starts_after === "number" ? data.starts_after : 0;
    if (newStream(start.current, at)) { away.current = false; setUnseen(0); }
    start.current = at;
    setMessages(Array.isArray(data.messages) ? data.messages.filter(isChatMessage).slice(-100) : []);
    setPinned(isChatMessage(data.pinned) ? data.pinned : null);
    setFollowersOnly(typeof data.followers_only_until === "string" ? data.followers_only_until : null);
    setSubsOnly(data.subs_only === true);
    setLoaded(true);
  }, []);

  const pull = useCallback(async () => {
    const result = await send<Room>("GET", path);
    if (!result.ok) {
      setError(result.error);
      if (result.status === 409) onRoomGone?.();
      return;
    }
    // Replace, not merge: lines deleted or moderated since the last read disappear.
    apply(result.data);
    setError("");
  }, [path, apply, onRoomGone]);

  // Socket messages land in a buffer drawn every 150 ms, so a busy chat renders a few times a second, not per message.
  useEffect(() => {
    const timer = setInterval(() => {
      const batch = buffer.current;
      if (!batch.length) return;
      buffer.current = [];
      setMessages(current => merge(current, batch));
      if (!unread.current.active) unread.current.onUnread();
      if (away.current) setUnseen(n => n + batch.length);
    }, 150);
    return () => clearInterval(timer);
  }, []);

  useEffect(() => {
    let closed = false;
    // Close code 4003: the chat is now mature-gated for this account, or the shared chat ended or barred
    // them. Final, no reconnect (chat.rs); one read shows why (an ended one answers 409).
    let final = false;
    let connecting = false;
    let socket: WebSocket | null = null;
    let poll: ReturnType<typeof setInterval> | null = null;
    let retry: ReturnType<typeof setTimeout> | null = null;
    let attempt = 0;
    const active = () => AppState.currentState === "active";
    const stopPoll = () => {
      if (poll) clearInterval(poll);
      poll = null;
    };
    const startPoll = () => {
      if (poll || closed) return;
      poll = setInterval(() => { if (active()) void pull(); }, 5000);
    };
    const schedule = (soon: boolean) => {
      if (closed || final || retry || !active()) return;
      retry = setTimeout(() => { retry = null; void open(); }, soon ? 1000 * Math.random() : retryDelay(attempt++));
    };
    const open = async () => {
      if (closed || final || socket || connecting || !active()) return;
      connecting = true;
      const jar = await loadJar();
      connecting = false;
      if (closed || socket) return;
      const headers: Record<string, string> = { Origin: appOrigin };
      const cookie = cookieHeader(jar);
      if (cookie) headers.Cookie = cookie;
      let ws: WebSocket;
      try {
        ws = openSocket(chatSocketUrl(username, squad), headers);
      } catch {
        schedule(false);
        return;
      }
      socket = ws;
      ws.onopen = () => stopPoll();
      ws.onclose = event => {
        if (socket === ws) socket = null;
        if (closed) return;
        if (event.code === 4003) {
          final = true;
          stopPoll();
          void pull();
          return;
        }
        if (!active()) return;
        startPoll();
        // 4000 is the server asking for a resync: come back at once, with jitter only.
        schedule(event.code === 4000);
      };
      ws.onerror = () => ws.close();
      ws.onmessage = event => {
        if (typeof event.data !== "string") return;
        let payload: unknown;
        try { payload = JSON.parse(event.data); } catch { return; }
        if (!payload || typeof payload !== "object") return;
        const record = payload as Room & { type?: string; message?: unknown; id?: unknown; until?: unknown; on?: unknown; source?: unknown };
        if (record.type === "snapshot") {
          attempt = 0;
          apply(record);
        } else if (record.type === "message" && isChatMessage(record.message)) {
          buffer.current.push(record.message);
        } else if (record.type === "delete" && typeof record.id === "string") {
          const id = record.id;
          const drop = (lines: ChatMessage[]) => lines.filter(message => message.id !== id).map(message => message.reply?.id === id ? { ...message, reply: { id, username: null, body: null } } : message);
          buffer.current = drop(buffer.current);
          setMessages(drop);
        } else if (record.type === "pin") {
          setPinned(isChatMessage(record.pinned) ? record.pinned : null);
        } else if (record.type === "protect") {
          setFollowersOnly(typeof record.until === "string" ? record.until : null);
        } else if (record.type === "subs_only") {
          setSubsOnly(record.on === true);
        } else if (record.type === "room") {
          onRoomGone?.();
        } else if (record.type && BOARD_TYPES.has(record.type)) {
          // Board presses, polls, counters, rally and Surge go to the CrowdSync panels and player effects (src/crowd.tsx).
          // A shared chat forwards each member's events with `source`, so each stays with its own channel.
          const channel = typeof record.source === "string" ? record.source : room;
          DeviceEventEmitter.emit(BOARD_EVENT, { channel: channel.toLowerCase(), event: payload });
        }
      };
    };
    const state = AppState.addEventListener("change", next => {
      if (next === "active") {
        attempt = 0;
        void pull();
        void open();
      } else if (next === "background") {
        if (retry) clearTimeout(retry);
        retry = null;
        stopPoll();
        socket?.close();
      }
    });
    // History arrives after the request. The rule treats the call itself as a render update.
    // eslint-disable-next-line react-hooks/set-state-in-effect
    void pull();
    startPoll();
    void open();
    return () => {
      closed = true;
      stopPoll();
      if (retry) clearTimeout(retry);
      state.remove();
      socket?.close();
    };
  }, [pull, apply, username, squad, room, account?.id, onRoomGone]);

  // Each lookup bumps this, so an answer for an earlier account, channel or squad is dropped.
  const roleLookup = useRef(0);
  const loadRole = useCallback(async () => {
    const lookup = ++roleLookup.current;
    if (!account || squad) {
      setRole(null);
      return;
    }
    const result = await send<{ role?: unknown; settings?: unknown; followers_only_until?: unknown }>("GET", `${path}/moderation`);
    if (lookup !== roleLookup.current) return;
    if (!result.ok) {
      // A timeout or server error keeps the tools; only a refusal takes them away.
      if (lostRole(result.status)) setRole(null);
      return;
    }
    setRole(modRole(result.data.role));
    setRules(chatRules(result.data.settings));
    setFollowersOnly(typeof result.data.followers_only_until === "string" ? result.data.followers_only_until : null);
  }, [account, squad, path]);

  useEffect(() => {
    // The role arrives after the request, as the history does.
    // eslint-disable-next-line react-hooks/set-state-in-effect
    void loadRole();
  }, [loadRole]);

  // Newest first for the inverted list.
  const shown = useMemo(() => messages.filter(message => !message.author.username || !blocked.has(message.author.username)).reverse(), [messages, blocked]);
  const report = useCallback((target: SafetyTarget) => setReporting(target), []);
  const me = account?.username;
  const coHost = squad ? host ?? null : null;
  const renderItem = useCallback(({ item }: ListRenderItemInfo<ChatMessage>) => <Row message={item} host={coHost} me={me} role={role} onReport={report} onModerate={setModerating} />, [coHost, me, role, report]);
  // From the moderation sheet, someone else's line can still be reported (or its author blocked).
  const moderatingTarget = moderating && moderating.author.username !== me ? reportTarget(moderating) : null;
  const border = line(colors.accent);

  return (
    <View style={[styles.fill, { paddingBottom: lift }]}>
      {pinned ? (
        <Panel style={styles.pinned}>
          <Text style={type.label}>Pinned</Text>
          <Text style={styles.text} numberOfLines={2}><Name message={pinned} />{pinned.body ? `: ${pinned.body}` : ""}</Text>
        </Panel>
      ) : null}
      {error ? <Notice onRetry={() => { void pull(); }}>{error}</Notice> : null}
      <View style={styles.fill}>
        {!loaded ? (
          error ? null : <View style={styles.loading} accessible accessibilityLabel="Loading">{LOADING.map(w => <Skeleton key={w} w={w} h={14} />)}</View>
        ) : shown.length === 0 ? (
          <Text style={[type.small, styles.empty]}>No messages yet. Say hello.</Text>
        ) : (
          <FlatList
            ref={list}
            inverted
            data={shown}
            keyExtractor={message => message.id}
            renderItem={renderItem}
            maintainVisibleContentPosition={{ minIndexForVisible: 0, autoscrollToTopThreshold: 48 }}
            keyboardDismissMode="on-drag"
            keyboardShouldPersistTaps="handled"
            scrollEventThrottle={100}
            onScroll={event => {
              const far = event.nativeEvent.contentOffset.y > 48;
              if (far === away.current) return;
              away.current = far;
              if (!far) setUnseen(0);
            }}
          />
        )}
        {unseen > 0 ? (
          <View pointerEvents="box-none" style={styles.pillSpot}>
            <Pressable accessibilityRole="button" hitSlop={6} onPress={() => { list.current?.scrollToOffset({ offset: 0, animated: true }); setUnseen(0); }}
              style={({ pressed }) => [styles.pill, { backgroundColor: colors.accent }, pressed && styles.pressed]}>
              <Text style={styles.pillText}>{unseen === 1 ? "1 new message" : `${unseen} new messages`}</Text>
            </Pressable>
          </View>
        ) : null}
      </View>
      <MessageActions message={moderating} role={role} channel={username} path={path} onClose={() => setModerating(null)}
        onDeleted={id => setMessages(current => current.filter(message => message.id !== id))}
        onReport={moderatingTarget ? () => setReporting(moderatingTarget) : undefined} />
      <ChatModes visible={modes} path={path} followersOnly={followersOnly} subsOnly={subsOnly} rules={rules} onClose={() => setModes(false)}
        onChanged={change => {
          if (change.followersOnly !== undefined) setFollowersOnly(change.followersOnly);
          if (change.subsOnly !== undefined) setSubsOnly(change.subsOnly);
          if (change.rules) setRules(change.rules);
        }} />
      <SafetySheet target={reporting} onClose={() => setReporting(null)} onBlocked={name => setBlocked(current => new Set(current).add(name))} />
      {readOnly ? null : (
        <View style={[styles.composer, { borderTopColor: border, paddingBottom: insets.bottom + space.s }]}>
          {followersOnly ? <Text style={type.small}>Shield mode until {time(followersOnly)}: only followers of at least 10 minutes with accounts 7+ days old can chat, links are off and slow mode is on.</Text> : null}
          {subsOnly ? <Text style={type.small}>Subscriber-only chat</Text> : null}
          {role ? <View style={styles.tools}><Button compact tone="quiet" label="Chat modes" onPress={() => { void loadRole(); setModes(true); }} /></View> : null}
          {account ? (
            <Composer username={username} path={path} border={border} onRoomGone={onRoomGone} onSent={(failure, sent) => {
              setError(failure);
              if (failure) return;
              if (sent) setMessages(current => merge(current, [sent]));
              else void pull();
            }} />
          ) : (
            <Button tone="quiet" label="Log in to chat" onPress={() => router.push("/sign-in")} />
          )}
        </View>
      )}
    </View>
  );
}

/**
 * The input row, then Tribute and Skills. Typing re-renders only this, not the message list. `onSent`
 * gets "" (and the stored line, when returned) or the error. A tribute is paid with the message over
 * HTTP, so a refusal shows before any Valor moves; "Pay tribute" is the confirmation, as on the website.
 */
function Composer({ username, path, border, onRoomGone, onSent }: { username: string; path: string; border: string; onRoomGone?: () => unknown; onSent: (error: string, sent?: ChatMessage) => void }) {
  const [body, setBody] = useState("");
  const [busy, setBusy] = useState(false);
  // The tribute field's text while Tribute is on; null when off.
  const [tribute, setTribute] = useState<string | null>(null);
  const [skills, setSkills] = useState(false);
  const [getValor, setGetValor] = useState(false);
  const [attempt] = useState(() => new Attempt(newId));
  const [retryAt, setRetryAt] = useState(0);
  const [now, setNow] = useState(0);

  useEffect(() => {
    const left = retryAt - Date.now();
    if (left <= 0) return;
    // Announced once; the visible countdown below ticks without speaking every second.
    AccessibilityInfo.announceForAccessibility(`You can send again in ${Math.ceil(left / 1000)} seconds.`);
    const timer = setInterval(() => {
      const t = Date.now();
      setNow(t);
      if (t >= retryAt) clearInterval(timer);
    }, 1000);
    return () => clearInterval(timer);
  }, [retryAt]);
  const wait = Math.max(0, Math.ceil((retryAt - now) / 1000));
  const ready = body.trim().length > 0 && wait === 0;

  async function submit() {
    const text = body.trim();
    if (!text || busy || wait > 0) return;
    const valor = tribute === null ? null : parseTribute(tribute);
    if (tribute !== null && valor === null) { onSent("A tribute is at least 10 Valor."); return; }
    setBusy(true);
    // A lost answer keeps the id, so trying again can't post or pay twice. Only the amount starts a new tribute.
    const id = attempt.take(valor ? `tribute:${valor}` : `message:${text}`);
    const result = await send<{ message?: unknown }>("POST", path, { id, body: text, ...(valor ? { tribute: valor } : {}) });
    // A retry whose first try went through: the server already has this message, charged once.
    const sent = result.ok || (attempt.reused && result.status === 409);
    attempt.settle(result);
    setBusy(false);
    if (!sent) {
      if (!result.ok && result.retry) {
        const t = Date.now();
        setNow(t);
        setRetryAt(t + result.retry * 1000);
      }
      if (!result.ok && result.status === 409) onRoomGone?.();
      onSent(result.ok ? "" : result.error);
      return;
    }
    setBody("");
    setTribute(null);
    const line = result.ok ? result.data.message : undefined;
    onSent("", isChatMessage(line) ? line : undefined);
  }
  return (
    <View style={styles.gapS}>
      {wait > 0 ? <Text style={type.small}>You can send again in {wait}s.</Text> : null}
      <View style={styles.inputRow}>
        <TextInput
          accessibilityLabel="Message"
          placeholder="Send a message"
          placeholderTextColor={inkDim}
          value={body}
          onChangeText={setBody}
          maxLength={500}
          returnKeyType="send"
          submitBehavior="submit"
          onSubmitEditing={() => { void submit(); }}
          style={[styles.input, { borderColor: border }]}
        />
        <Button compact label={tribute === null ? "Send" : "Pay tribute"} icon={c => <SendIcon color={c} />} tone={ready ? "primary" : "quiet"} disabled={busy || !ready} onPress={() => { void submit(); }} />
      </View>
      {tribute === null ? (
        <View style={styles.tools}>
          <Button compact tone="quiet" label="Tribute" disabled={busy} onPress={() => setTribute("10")} />
          <Button compact tone="quiet" label="Skills" onPress={() => setSkills(true)} />
        </View>
      ) : (
        <View style={styles.tools}>
          <Text style={type.label}>Valor</Text>
          <TextInput accessibilityLabel="Tribute in Valor" value={tribute} onChangeText={t => setTribute(t.replace(/[^0-9]/g, ""))} keyboardType="number-pad" maxLength={7}
            style={[styles.input, styles.amount, { borderColor: border }]} />
          <Button compact tone="quiet" label="No tribute" onPress={() => setTribute(null)} />
          <Button compact tone="quiet" label="Get Valor" onPress={() => setGetValor(true)} />
        </View>
      )}
      <SkillsSheet username={username} visible={skills} onClose={() => setSkills(false)} />
      <GetValorSheet visible={getValor} onClose={() => setGetValor(false)} />
    </View>
  );
}

function Name({ message }: { message: ChatMessage }) {
  const outside = message.outside;
  return <Text style={[styles.name, { color: outside ? ink : factionColor(message.author.faction) }]}>{outside ? outside.name : message.author.display_name}</Text>;
}

type Badge = { text: string; label?: string };

/** The badges before the name, as on the website: platform or guild, role, tiers, sub and MAGNet. */
function badges(message: ChatMessage, host: string | null): Badge[] {
  const outside = message.outside;
  if (outside) {
    if (outside.platform === "bot") return [{ text: "Bot", label: "This channel's bot" }];
    const platform = PLATFORM_NAMES[outside.platform] ?? outside.platform;
    const role = outsideRole(outside);
    return [
      { text: `${platform}${outside.channel ? ` · @${outside.channel}` : ""}`, label: `From ${platform}${outside.channel ? ` on @${outside.channel}'s stream` : ""}` },
      ...(role ? [{ text: role }] : []),
    ];
  }
  // A co-stream's other members are owners of their own channels: "Co-streamer" in the shared chat, as on the website.
  const role = message.role === "owner" ? (host && message.author.username?.toLowerCase() !== host.toLowerCase() ? "Co-streamer" : "Broadcaster")
    : message.role === "moderator" ? "Moderator" : message.role === "staff" ? "Staff" : null;
  const { supporter, sub } = message;
  const list: (Badge | null)[] = [
    message.author.guild ? { text: `[${message.author.guild.tag}]`, label: `Guild ${message.author.guild.name}` } : null,
    role ? { text: role } : null,
    message.editor ? { text: "Editor" } : null,
    message.vip ? { text: "VIP", label: "VIP of this channel" } : null,
    message.creator_tier && CREATOR_TIERS[message.creator_tier] ? { text: CREATOR_TIERS[message.creator_tier] } : null,
    supporter ? { text: `${SUPPORTER_TIERS[supporter.tier] ?? supporter.tier} supporter` } : null,
    supporter?.founder ? { text: `Founder #${String(supporter.founder).padStart(3, "0")}` } : null,
    sub ? { text: `Sub ${subBadge(sub.months)}`, label: `Tier ${sub.tier} subscriber${sub.channel ? ` to ${sub.channel}` : ""}, ${subBadge(sub.months)}` } : null,
    message.origin ? { text: "MAGNet" } : null,
  ];
  return list.filter((badge): badge is Badge => badge !== null);
}

/** What reporting a line targets; the channel's bot isn't reportable (linked_chat.rs report_target), other platforms' lines are. */
function reportTarget(message: ChatMessage): SafetyTarget | null {
  const outside = message.outside;
  if (outside?.platform === "bot") return null;
  return outside
    ? { type: "outside_message", id: message.id, label: "message", username: null, displayName: outside.name }
    : { type: "chat_message", id: message.id, label: "message", username: message.author.username, displayName: message.author.display_name };
}

/**
 * One dense row: badges, the name in the author's faction color, then the message. Press and hold to report
 * (and block a S.V.E.R account), or, for the channel's owner, moderators and staff, to moderate it.
 */
const Row = memo(function Row({ message, host, me, role, onReport, onModerate }: { message: ChatMessage; host: string | null; me?: string; role: ModRole | null; onReport: (target: SafetyTarget) => void; onModerate: (message: ChatMessage) => void }) {
  const { colors } = useAuth();
  const outside = message.outside;
  const mine = mentions(message, me);
  // The website's chat-tribute and chat-highlight rows, and a line that mentions you.
  const marked = message.tribute ? { borderLeftWidth: 3, borderLeftColor: colors.accent, backgroundColor: hexAlpha(colors.accent, 0.1) }
    : message.highlighted ? { backgroundColor: hexAlpha(colors.accentLight, 0.16) }
    : mine ? { backgroundColor: hexAlpha(colors.accent, 0.14) } : null;
  const style = [styles.row, marked];
  const content = (
    <>
      {message.reply ? (
        <Text style={styles.quote} numberOfLines={2}>{message.reply.body === null ? "Message deleted" : `${message.reply.username ? `@${message.reply.username}: ` : ""}${message.reply.body}`}</Text>
      ) : null}
      <Text style={styles.text}>
        {message.tribute ? <Text style={[styles.role, { color: colors.accentLight }]}>{message.tribute.toLocaleString()} Valor </Text> : null}
        {badges(message, host).map((badge, i) => <Text key={i} style={styles.role} accessibilityLabel={badge.label}>{badge.text} </Text>)}
        <Name message={message} />
        {/* A Skill played from the app or the website. */}
        {message.skill ? <Text style={styles.dim}> played {message.skill}</Text> : null}
        {message.body ? `: ${message.body}` : ""}
      </Text>
    </>
  );
  const label = mine ? "Mentions you" : undefined;
  const target = reportTarget(message);
  const moderate = canDelete(role, me, message);
  if (!moderate && !target) return <View style={style} accessibilityHint={label}>{content}</View>;
  const blockable = !outside && !!message.author.username;
  const action = moderate ? "Moderate" : blockable ? "Report or block" : "Report";
  const press = () => { if (moderate) onModerate(message); else if (target) onReport(target); };
  return (
    <Pressable onLongPress={press} accessibilityHint={[label, `Press and hold to ${action.toLowerCase()}`].filter(Boolean).join(". ")}
      accessibilityActions={[{ name: "longpress", label: action }]} onAccessibilityAction={press} style={style}>
      {content}
    </Pressable>
  );
});

const styles = StyleSheet.create({
  fill: { flex: 1 },
  pinned: { padding: space.m, marginHorizontal: space.m, marginTop: space.s, gap: space.xs },
  loading: { padding: space.m, gap: space.m },
  empty: { textAlign: "center", paddingTop: space.xl },
  row: { paddingVertical: space.xs, paddingHorizontal: space.m, gap: 2 },
  text: { fontFamily: font.body, fontSize: 14, lineHeight: 20, color: ink },
  role: { fontFamily: font.label, fontSize: 11, letterSpacing: 1, textTransform: "uppercase", color: inkDim },
  name: { fontFamily: font.bodySemi },
  dim: { color: inkDim },
  quote: { color: inkMuted, fontFamily: font.body, fontSize: 13, borderLeftWidth: 2, borderLeftColor: inkDim, paddingLeft: space.s },
  pillSpot: { position: "absolute", left: 0, right: 0, bottom: space.s, alignItems: "center" },
  pill: { minHeight: 32, justifyContent: "center", paddingHorizontal: space.m },
  pillText: { fontFamily: font.label, fontSize: 12, letterSpacing: 1.4, textTransform: "uppercase", color: onAccent },
  pressed: { opacity: 0.85 },
  composer: { borderTopWidth: 1, paddingTop: space.s, paddingHorizontal: space.m, gap: space.s },
  inputRow: { flexDirection: "row", gap: space.s },
  gapS: { gap: space.s },
  tools: { flexDirection: "row", flexWrap: "wrap", alignItems: "center", gap: space.s },
  amount: { flex: 0, width: 96 },
  input: { flex: 1, minHeight: 44, borderWidth: 1, color: ink, backgroundColor: fill, paddingHorizontal: space.m, fontFamily: font.body, fontSize: 15 },
});
