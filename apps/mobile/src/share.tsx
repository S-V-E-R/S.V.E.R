import { useEffect, useState } from "react";
import { Linking, Modal, Platform, ScrollView, Share, StyleSheet, Text, View } from "react-native";
import { useIsFocused } from "expo-router";
import { useSafeAreaInsets } from "react-native-safe-area-context";
import { shareQuery, shareUrl, xIntent } from "../../web/lib/share";
import { useAuth } from "./auth";
import { scrim, space } from "./theme";
import { Button, Notice, Panel, bg, type } from "./ui";
import { smsUrl, webOrigin } from "./urls";

/**
 * Share a page of sver.tv to Messages, X or the phone's own share sheet, with the website's links
 * (apps/web/components/ShareButton.tsx): a signed-in sharer's ?ref= on every link, except that a
 * `canonical` page (a channel, docs/PROFILES.md P1) carries it only on X.
 */
export function ShareSheet({ visible, heading, path, title, canonical, onClose }: { visible: boolean; heading: string; path: string; title: string; canonical: boolean; onClose: () => void }) {
  const { account, colors } = useAuth();
  const insets = useSafeAreaInsets();
  const [error, setError] = useState("");
  // An error lasts only until the sheet closes, however it closes.
  useEffect(() => () => setError(""), [visible]);
  // Leaving the screen closes the sheet; Android would bring it back on return.
  const focused = useIsFocused();
  useEffect(() => { if (visible && !focused) onClose(); }, [visible, focused, onClose]);
  const link = (primary: boolean) => shareUrl(webOrigin, path, shareQuery(account?.username, {}), primary, canonical);
  const text = `${title} ${link(true)}`;

  // The sheet stays up until the other app has opened: on iOS the phone's share sheet stacks over it.
  async function open(action: () => Promise<unknown>) {
    try { await action(); onClose(); } catch { setError("That didn't open on this phone. Try another option."); }
  }

  return (
    <Modal visible={visible} transparent animationType="slide" onRequestClose={onClose} supportedOrientations={["portrait", "landscape"]}>
      <View style={styles.backdrop}>
        <Panel style={{ ...styles.sheet, paddingBottom: insets.bottom + space.m }}>
          <ScrollView contentContainerStyle={{ gap: space.m }}>
            <Text style={[type.display, { color: colors.accentLight }]} accessibilityRole="header">{heading}</Text>
            {error ? <Notice>{error}</Notice> : null}
            <Button label="Messages" tone="quiet" onPress={() => { void open(() => Linking.openURL(smsUrl(text, Platform.OS === "ios"))); }} />
            <Button label="X" accessibilityLabel="Post on X" tone="quiet" onPress={() => { void open(() => Linking.openURL(xIntent(link(false), title))); }} />
            {/* Android ignores `url`, so there the link goes in the message. */}
            <Button label="More apps" tone="quiet" onPress={() => { void open(() => Share.share(Platform.OS === "ios" ? { message: title, url: link(true) } : { message: text })); }} />
            <Button label="Cancel" tone="quiet" onPress={onClose} />
          </ScrollView>
        </Panel>
      </View>
    </Modal>
  );
}

const styles = StyleSheet.create({
  backdrop: { flex: 1, justifyContent: "flex-end", backgroundColor: scrim },
  sheet: { maxHeight: "85%", backgroundColor: bg, borderWidth: 0, borderTopWidth: 1, padding: space.m },
});
