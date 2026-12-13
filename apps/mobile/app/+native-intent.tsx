import { appLinkPath } from "../src/app-links";

/** Android App Links for sver.tv (apps/mobile/README.md, "App Links"). */
export function redirectSystemPath({ path }: { path: string; initial: boolean }): string {
  return appLinkPath(path);
}
