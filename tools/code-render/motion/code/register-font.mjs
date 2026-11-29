import { editorialFonts } from "../editorial.mjs";
import mono from "./editorial-font.mjs";

export const fontFamily = editorialFonts.mono.split(",")[0];
let registered = false;

export function registerFont() {
  if (registered) return;
  // A binary FontFace loads synchronously, even on the first rendered frame.
  const bytes = Uint8Array.from(atob(mono.slice("data:font/woff2;base64,".length)), c => c.charCodeAt(0));
  const font = new FontFace(fontFamily, bytes);
  if (font.status !== "loaded") throw new Error("could not load bundled editorial code font");
  document.fonts.add(font);
  registered = true;
}
