import { readFile } from "node:fs/promises";
import { join } from "node:path";
import sharp from "sharp";

// What the share-card images have in common (the channel card and the recap card): the colors of docs/DESIGN.md's
// table, the fonts, and pictures in a format the card renderer can draw.
export const THEMES = {
  neutral: { accent: "#C9CED6", light: "#ECEEF2", deep: "#12151C" },
  myria: { accent: "#FF9A1F", light: "#FFC56E", deep: "#2A1604" },
  aetheron: { accent: "#A68BFF", light: "#D3C6FF", deep: "#1C1038" },
  glint: { accent: "#E9C35A", light: "#F8E6A8", deep: "#0A1A3C" },
};
const font = (file: string) => readFile(join(process.cwd(), "assets/fonts", file));
export async function cardFonts() {
  const [cinzel, barlow, barlowBold] = await Promise.all([font("Cinzel-Bold.ttf"), font("Barlow-Regular.ttf"), font("Barlow-SemiBold.ttf")]);
  return [
    { name: "Cinzel", data: cinzel, weight: 700 as const },
    { name: "Barlow", data: barlow, weight: 400 as const },
    { name: "Barlow", data: barlowBold, weight: 600 as const },
  ];
}
export const clip = (text: string, max: number) => text.length > max ? `${text.slice(0, max - 1).trimEnd()}…` : text;
/** Media is WebP, which the card renderer can't draw: re-encode it as a PNG data URL. */
export const pngUrl = async (image: Buffer) => `data:image/png;base64,${(await sharp(image).png().toBuffer()).toString("base64")}`;
/** Corner brackets (docs/DESIGN.md "Framed panel"), drawn as two borders on a square. Called, not rendered as a
 *  component: the card renderer lays a component's fragment out as one box. */
export const corners = (color: string) => [[true, true], [true, false], [false, true], [false, false]].map(([top, left]) => <div key={`${top}${left}`} style={{ position: "absolute", [top ? "top" : "bottom"]: 28, [left ? "left" : "right"]: 28, width: 44, height: 44, display: "flex", borderColor: color, borderStyle: "solid", borderWidth: 0, [top ? "borderTopWidth" : "borderBottomWidth"]: 4, [left ? "borderLeftWidth" : "borderRightWidth"]: 4 }} />);
