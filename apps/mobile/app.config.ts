import { AndroidConfig, withAndroidManifest } from "expo/config-plugins";
import type { ExpoConfig } from "expo/config";

const api = process.env.EXPO_PUBLIC_API_URL ?? "https://sver.tv";
const cleartext = api.startsWith("http://");
// CI sets the run number so each test APK installs over the last one. Store builds ignore it: eas.json
// keeps their build numbers on EAS ("appVersionSource": "remote") and raises them on every build.
const build = Number(process.env.SVER_BUILD_NUMBER) || 1;

const config: ExpoConfig = {
  name: "S.V.E.R",
  slug: "sver",
  scheme: "sver",
  version: "0.1.0",
  // The root layout locks portrait; Watch unlocks it for landscape (expo-screen-orientation).
  orientation: "default",
  userInterfaceStyle: "dark",
  icon: "./assets/icon.png",
  backgroundColor: "#07080B",
  ios: {
    supportsTablet: true,
    // iPad ignores orientation locks unless the app runs full screen.
    requireFullScreen: true,
    bundleIdentifier: "tv.sver.app",
    buildNumber: String(build),
    // Only HTTPS through the system's own libraries, which is exempt from export reporting; this
    // answers App Store Connect's encryption question for every build.
    config: { usesNonExemptEncryption: false },
    infoPlist: cleartext
      ? { NSAppTransportSecurity: { NSAllowsArbitraryLoads: true } }
      : { NSAppTransportSecurity: { NSAllowsArbitraryLoads: false } },
  },
  android: {
    package: "tv.sver.mobile",
    versionCode: build,
    adaptiveIcon: { backgroundColor: "#07080B", foregroundImage: "./assets/adaptive-icon.png" },
    // App Links (README "App Links"): only Beacons and live channel links open the app. A wider
    // pattern would also catch sign-up, password reset, Take It Down and the other pages the app
    // sends people to on the website. Not www: it redirects, which fails Android's verification.
    intentFilters: [
      {
        action: "VIEW",
        autoVerify: true,
        category: ["BROWSABLE", "DEFAULT"],
        data: [
          { scheme: "https", host: "sver.tv", path: "/beacons" },
          { scheme: "https", host: "sver.tv", pathPrefix: "/beacons/" },
          { scheme: "https", host: "sver.tv", pathPattern: "/.*/live" },
        ],
      },
    ],
  },
  plugins: [
    "expo-router",
    ["expo-video", { supportsBackgroundPlayback: true, supportsPictureInPicture: true }],
    "expo-secure-store",
    "expo-font",
    // Valor packs through StoreKit 2 and Play Billing (src/valor.tsx). Not in Expo Go.
    "expo-iap",
    ["expo-screen-orientation", { initialOrientation: "PORTRAIT_UP" }],
    [
      "expo-notifications",
      { color: "#F2F0EA", defaultChannel: "live" },
    ],
    [
      "expo-splash-screen",
      { backgroundColor: "#07080B", image: "./assets/splash.png", imageWidth: 200 },
    ],
  ],
  experiments: { typedRoutes: false },
  extra: {
    // The EAS project @joethechode/sver (public; push tokens and builds need it).
    eas: { projectId: process.env.EXPO_PUBLIC_EAS_PROJECT_ID || "8f6a04a2-dabd-47a9-982c-4b168dcf8628" },
  },
};

export default cleartext
  ? withAndroidManifest(config, mod => {
      const app = AndroidConfig.Manifest.getMainApplicationOrThrow(mod.modResults);
      app.$["android:usesCleartextTraffic"] = "true";
      return mod;
    })
  : config;
