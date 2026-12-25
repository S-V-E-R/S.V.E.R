import { useState } from "react";
import { Linking, Modal, Platform, ScrollView, Share, StyleSheet, Text, View } from "react-native";
import { useSafeAreaInsets } from "react-native-safe-area-context";
import { shareQuery, shareUrl, xIntent } from "../../web/lib/share";
import { useAuth } from "./auth";
import { scrim, space } from "./theme";
import { Button, Notice, Panel, bg, type } from "./ui";
import { smsUrl, webOrigin } from "./urls";

/**
 * Share a channel to Messages, X or the phone's own share sheet, with the website's links
 * (docs/PROFILES.md P1): the plain channel address, plus ?ref= on X when the sharer is signed in.
 */
export function ShareSheet({ visible, channel, onClose }: { visible: boolean; channel: { username: string; display_name: string }; onClose: () => void }) {
  const { account, colors } = useAuth();
  const insets = useSafeAreaInsets();
  const [error, setError] = useState("");
  const close = () => { setError(""); onClose(); };
  const title = `${channel.display_name} (@${channel.username}) on S.V.E.R`;
  const link = (primary: boolean) => shareUrl(webOrigin, `/${channel.username}`, shareQuery(account?.username, {}), primary, true);
  const text = `${title} ${link(true)}`;

  // The sheet stays up until the other app has opened: on iOS the phone's share sheet stacks over it.
  async function open(action: () => Promise<unknown>) {
    try { await action(); close(); } catch { setError("That didn't open on this phone. Try another option."); }
  }

  return (
    <Modal visible={visible} transparent animationType="slide" onRequestClose={close} supportedOrientations={["portrait", "landscape"]}>
      <View style={styles.backdrop}>
        <Panel style={{ ...styles.sheet, paddingBottom: insets.bottom + space.m }}>
          <ScrollView contentContainerStyle={{ gap: space.m }}>
            <Text style={[type.display, { color: colors.accentLight }]} accessibilityRole="header">Share {channel.display_name}</Text>
            {error ? <Notice>{error}</Notice> : null}
            <Button label="Messages" tone="quiet" onPress={() => { void open(() => Linking.openURL(smsUrl(text, Platform.OS === "ios"))); }} />
            <Button label="X" accessibilityLabel="Post on X" tone="quiet" onPress={() => { void open(() => Linking.openURL(xIntent(link(false), title))); }} />
            {/* Android ignores `url`, so there the link goes in the message. */}
            <Button label="More apps" tone="quiet" onPress={() => { void open(() => Share.share(Platform.OS === "ios" ? { message: title, url: link(true) } : { message: text })); }} />
            <Button label="Cancel" tone="quiet" onPress={close} />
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
