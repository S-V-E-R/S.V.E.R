import nextVitals from "eslint-config-next/core-web-vitals";
import nextTs from "eslint-config-next/typescript";

const config = [
  ...nextVitals,
  ...nextTs,
  {
    ignores: [".next/**", "node_modules/**", "next-env.d.ts"],
  },
  // Accessibility checks from eslint-plugin-jsx-a11y, which eslint-config-next already loads but
  // mostly leaves off: its recommended set, as errors, so CI stops markup that keyboard or screen
  // reader users can't use. media-has-caption only warns: Beacons, ads and clips have no caption
  // files to attach yet (see docs/COMMUNITY.md for live captions).
  {
    rules: Object.fromEntries([
      "alt-text", "anchor-has-content", "anchor-is-valid", "aria-activedescendant-has-tabindex", "aria-props",
      "aria-proptypes", "aria-role", "aria-unsupported-elements", "autocomplete-valid", "click-events-have-key-events",
      "heading-has-content", "html-has-lang", "iframe-has-title", "img-redundant-alt", "interactive-supports-focus",
      "label-has-associated-control", "mouse-events-have-key-events", "no-access-key", "no-autofocus",
      "no-distracting-elements", "no-interactive-element-to-noninteractive-role", "no-noninteractive-element-interactions",
      "no-noninteractive-element-to-interactive-role", "no-noninteractive-tabindex", "no-redundant-roles",
      "no-static-element-interactions", "role-has-required-aria-props", "role-supports-aria-props", "scope",
      "tabindex-no-positive",
    ].map(rule => [`jsx-a11y/${rule}`, "error"]).concat([["jsx-a11y/media-has-caption", "warn"]])),
  },
];

export default config;
