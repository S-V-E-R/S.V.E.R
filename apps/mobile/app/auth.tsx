import { useEffect } from "react";
import { router } from "expo-router";
import { Screen } from "../src/ui";

// sver://auth ends a provider sign-in. On Android the link also reaches the router; the sign-in
// (src/auth.tsx) already has the code, so this only steps back to the screen that started it.
export default function AuthReturn() {
  useEffect(() => {
    if (router.canGoBack()) router.back();
    else router.replace("/");
  }, []);
  return <Screen>{null}</Screen>;
}
