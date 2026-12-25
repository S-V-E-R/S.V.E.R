/** The two-factor code field's two modes, shared by app/sign-in.tsx, src/delete-account.tsx and the test (type-only React Native import). */
import type { TextInputProps } from "react-native";

export function codeField(recovery: boolean): { label: string } & TextInputProps {
  return recovery
    ? { label: "Recovery code", keyboardType: "default", maxLength: 64, autoComplete: "off", autoCapitalize: "none", autoCorrect: false }
    : { label: "Authenticator code", keyboardType: "number-pad", maxLength: 6, autoComplete: "one-time-code", autoCapitalize: "none", autoCorrect: false };
}
