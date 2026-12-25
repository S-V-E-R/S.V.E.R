import { useEffect, useMemo, useRef, useState } from "react";
import { AccessibilityInfo, ActivityIndicator, Animated, AppState, Pressable, StyleSheet, Text, View } from "react-native";
import { useEvent, useEventListener } from "expo";
import { useVideoPlayer, VideoView } from "expo-video";
import { useSafeAreaInsets } from "react-native-safe-area-context";
import { send } from "./api";
import { PlayerEffects, setPlayerDelay } from "./crowd";
import { ChatIcon, ContractIcon, ExpandIcon, MutedIcon, VolumeIcon } from "./icons";
import { dropSince } from "./reconnect";
import { browserId } from "./session";
import { ink, scrim, space } from "./theme";
import { Button, IconButton, Tag, type } from "./ui";
import { playbackKey } from "./urls";

/** The stage chrome: Live/Reconnecting, mute, rotate, and (sideways) the chat panel toggle. */
type Chrome = { reconnecting: boolean; landscape: boolean; onRotate: () => void; chat?: { open: boolean; toggle: () => void }; quality?: { low: boolean; toggle: () => void } };

// Mute outlives the player: a quality switch, a retry or a new broadcast remounts it.
let mutedChoice = false;
type Props = { url: string; username: string; broadcastId: string; isOwner: boolean; /** Reads the stream's state again. */ onRefresh: () => Promise<unknown> } & Chrome;

/**
 * Plays the HLS address from GET /api/channels/{username}/live, filling its parent (the Watch stage).
 * WebRTC (WHEP) is what small streams prefer on the web; this build does not open it.
 * Heartbeats match the website: every 10 seconds, only while media time is advancing.
 * After a drop it comes back by itself (docs/LIVE_STREAMS.md, "When the streamer drops").
 */
export function HlsPlayer(props: Props) {
  const [attempt, setAttempt] = useState(0);
  const [phase, setPhase] = useState<"on" | "waiting" | "failed">("on");
  const [needsCheck, setNeedsCheck] = useState(false);
  const down = useRef<number | null>(null);
  const { reconnecting, onRefresh } = props;
  const fail = (dropped: boolean) => {
    const first = dropped || down.current === null;
    down.current = dropSince(down.current, dropped || reconnecting, Date.now());
    // Said once per drop: this view comes and goes with every try.
    if (first && down.current !== null) AccessibilityInfo.announceForAccessibility("Reconnecting…");
    setPhase(down.current === null ? "failed" : "waiting");
    void onRefresh();
  };
  // An error screen gives way once the server says the streamer dropped.
  if (phase === "failed" && reconnecting) setPhase("waiting");
  // Every few seconds, a slightly different time on each phone so they don't all ask at once: while
  // the streamer is away ask the server, since the address would only play the last few seconds
  // again; otherwise try the picture.
  useEffect(() => {
    if (phase !== "waiting") return;
    const timer = setInterval(() => {
      if (reconnecting) {
        down.current = Date.now();
        void onRefresh();
      } else {
        setAttempt(n => n + 1);
        setPhase("on");
      }
    }, 2000 + Math.random() * 2000);
    return () => clearInterval(timer);
  }, [phase, reconnecting, onRefresh]);
  // Sideways, the way out of full screen lives in the player chrome these views replace.
  const exit = props.landscape ? <Button label="Exit full screen" tone="quiet" onPress={props.onRotate} /> : null;
  if (phase === "waiting") {
    return (
      <View style={styles.center}>
        <ActivityIndicator color={ink} />
        <Text style={[type.body, styles.centerText]}>Reconnecting…</Text>
        {exit}
      </View>
    );
  }
  if (phase === "failed") {
    return (
      <View style={styles.center}>
        <Text style={[type.body, styles.centerText]}>The stream couldn’t be played.</Text>
        <View style={styles.row}>
          <Button label="Retry" onPress={() => { setPhase("on"); setAttempt(n => n + 1); }} />
          {/* Sideways, the 480p control lives in the player chrome this view replaces, so offer the way back here. */}
          {props.quality?.low ? <Button label="Source quality" tone="quiet" onPress={props.quality.toggle} /> : null}
          {exit}
        </View>
      </View>
    );
  }
  return <Player {...props} generation={attempt} needsCheck={needsCheck} onFail={fail} onTurnstile={() => setNeedsCheck(true)} />;
}

function Player({ url, generation, username, broadcastId, isOwner, needsCheck, onFail, onTurnstile, reconnecting, landscape, onRotate, chat, quality }: Props & { generation: number; needsCheck: boolean; onFail: (dropped: boolean) => void; onTurnstile: () => void }) {
  // A new Bunny token is not a new stream. Retry (generation) and a new broadcast both take the latest URL.
  const identity = playbackKey(url);
  // `url` stays out of the dependency list so a token refresh does not reload the player.
  // eslint-disable-next-line react-hooks/exhaustive-deps
  const stableUrl = useMemo(() => url, [identity, generation]);
  const source = useMemo(() => ({ uri: stableUrl, contentType: "hls" as const }), [stableUrl]);
  // Keeps playing with the app closed or in picture-in-picture.
  const player = useVideoPlayer(source, instance => {
    instance.muted = mutedChoice;
    instance.staysActiveInBackground = true;
    instance.showNowPlayingNotification = !mutedChoice;
    instance.play();
  });
  const { status } = useEvent(player, "statusChange", { status: player.status });
  const { muted } = useEvent(player, "mutedChange", { muted: player.muted });
  useEffect(() => { mutedChoice = muted; }, [muted]);
  // Lock-screen controls only while sound is on: on iOS the notification stops other apps' audio even when muted.
  // The player is a native object; `showNowPlayingNotification` is its setter (expo-video).
  // eslint-disable-next-line react-hooks/immutability
  useEventListener(player, "mutedChange", event => { player.showNowPlayingNotification = !event.muted; });
  // "loading" before the first frame is the stage's spinner moment; after it, it's buffering.
  const [started, setStarted] = useState(false);
  if (status === "readyToPlay" && !started) setStarted(true);
  const base = useRef<number | null>(null);
  const last = useRef(-1);
  const onFailRef = useRef(onFail);
  const onTurnstileRef = useRef(onTurnstile);
  useEffect(() => {
    onFailRef.current = onFail;
    onTurnstileRef.current = onTurnstile;
  });

  useEffect(() => {
    if (status === "error") onFailRef.current(started);
  }, [status, started]);
  // Back from a drop, a player that never got an error can stay stuck on its last frame.
  const wasAway = useRef(false);
  useEffect(() => {
    if (reconnecting) wasAway.current = true;
    if (reconnecting || !wasAway.current) return;
    wasAway.current = false;
    const timer = setTimeout(() => { if (player.status === "loading") onFailRef.current(true); }, 5000);
    return () => clearTimeout(timer);
  }, [reconnecting, player]);

  // Effects and poll windows follow this phone's picture: its distance from live, from the HLS
  // program date (EXT-X-PROGRAM-DATE-TIME). Without that tag, keep the 4 s default.
  useEffect(() => {
    const timer = setInterval(() => {
      const offset = player.currentOffsetFromLive;
      if (offset != null && Number.isFinite(offset) && offset >= 0) setPlayerDelay(Math.round(offset * 1000));
    }, 2000);
    return () => clearInterval(timer);
  }, [player]);

  useEffect(() => {
    if (isOwner) return;
    let id = "";
    void browserId().then(value => { id = value; });
    const timer = setInterval(() => {
      // Background and picture-in-picture still count on iOS, reported as not visible (a hidden browser
      // tab). Android pauses JS timers with the activity, so there the view stops counting meanwhile.
      if (!id || !player.playing) return;
      if (player.currentTime <= last.current) return;
      if (base.current === null) base.current = player.currentTime;
      last.current = player.currentTime;
      void send<{ recorded: boolean; needs_turnstile?: boolean }>("POST", `/api/channels/${encodeURIComponent(username)}/live/beat`, {
        broadcast_id: broadcastId,
        browser_id: id,
        visible: AppState.currentState === "active",
        media_time: Math.max(0, player.currentTime - base.current),
      }).then(result => {
        if (result.ok && result.data.needs_turnstile) onTurnstileRef.current();
      });
    }, 10000);
    return () => clearInterval(timer);
  }, [broadcastId, isOwner, player, username]);

  // Tap the stage to show or hide the chrome; it hides 3.5 s after the last touch, and stays while a screen reader is on.
  const [shown, setShown] = useState(true);
  const [touches, setTouches] = useState(0);
  const [reader, setReader] = useState(false);
  const [calm, setCalm] = useState(false);
  const [fade] = useState(() => new Animated.Value(1));
  // Sideways, the bar sits above the home indicator so its first touch reaches the buttons.
  const insets = useSafeAreaInsets();
  const bottom = landscape ? insets.bottom : 0;
  const visible = shown || reader;
  const touch = () => { setShown(true); setTouches(n => n + 1); };
  useEffect(() => {
    void AccessibilityInfo.isScreenReaderEnabled().then(setReader);
    void AccessibilityInfo.isReduceMotionEnabled().then(setCalm);
    const a = AccessibilityInfo.addEventListener("screenReaderChanged", setReader);
    const b = AccessibilityInfo.addEventListener("reduceMotionChanged", setCalm);
    return () => { a.remove(); b.remove(); };
  }, []);
  useEffect(() => {
    Animated.timing(fade, { toValue: visible ? 1 : 0, duration: calm ? 0 : 150, useNativeDriver: true }).start();
    if (!visible) return;
    const timer = setTimeout(() => setShown(false), 3500);
    return () => clearTimeout(timer);
  }, [visible, calm, fade, touches]);

  return (
    <View style={styles.fill}>
      <VideoView player={player} style={StyleSheet.absoluteFill} nativeControls={false} contentFit="contain" allowsPictureInPicture startsPictureInPictureAutomatically />
      <PlayerEffects username={username} />
      <Pressable style={StyleSheet.absoluteFill} onPress={() => (shown ? setShown(false) : touch())} accessibilityRole="button" accessibilityLabel={visible ? "Hide player controls" : "Show player controls"} />
      <View pointerEvents="box-none" style={[StyleSheet.absoluteFill, styles.chrome]}>
        {/* Always shown, above the fading bar. */}
        {needsCheck ? <Text style={[type.small, styles.check]}>This device still needs the security check, so this view may not be counted. The website can finish that check.</Text> : null}
        <Animated.View pointerEvents={visible ? "box-none" : "none"} style={[styles.bar, { opacity: fade, paddingBottom: bottom, minHeight: 44 + bottom }]}>
          <Tag tone="live" label={reconnecting ? "Reconnecting" : "Live"} />
          <View style={styles.fill} />
          {quality ? <Button compact tone="quiet" label={quality.low ? "Source" : "480p"} accessibilityLabel={quality.low ? "Back to source quality" : "Play at 480p (uses less data)"} selected={quality.low} onPress={() => { touch(); quality.toggle(); }} /> : null}
          {chat ? <IconButton icon={c => <ChatIcon color={c} />} label={chat.open ? "Hide chat" : "Show chat"} selected={chat.open} onPress={() => { touch(); chat.toggle(); }} /> : null}
          {/* The player is a native object; `muted` is its setter (expo-video), and mutedChange re-renders. */}
          {/* eslint-disable-next-line react-hooks/immutability */}
          <IconButton icon={c => (muted ? <MutedIcon color={c} /> : <VolumeIcon color={c} />)} label={muted ? "Unmute" : "Mute"} onPress={() => { touch(); player.muted = !muted; }} />
          <IconButton icon={c => (landscape ? <ContractIcon color={c} /> : <ExpandIcon color={c} />)} label={landscape ? "Exit full screen" : "Full screen"} onPress={() => { touch(); onRotate(); }} />
        </Animated.View>
      </View>
      <View pointerEvents="none" style={styles.always}>
        {reconnecting && !visible ? <Tag tone="live" label="Reconnecting" /> : null}
        {started && status === "loading" ? <Tag label="Buffering" /> : null}
      </View>
    </View>
  );
}

const styles = StyleSheet.create({
  fill: { flex: 1 },
  center: { flex: 1, alignItems: "center", justifyContent: "center", gap: space.m, padding: space.l },
  centerText: { textAlign: "center" },
  row: { flexDirection: "row", gap: space.m },
  chrome: { justifyContent: "flex-end" },
  check: { backgroundColor: scrim, paddingHorizontal: space.s, paddingVertical: space.xs },
  bar: { flexDirection: "row", alignItems: "center", minHeight: 44, paddingHorizontal: space.s, backgroundColor: scrim },
  // Left of Watch's Share button.
  always: { position: "absolute", top: space.s, right: 44 + space.s, flexDirection: "row", gap: space.xs },
});
