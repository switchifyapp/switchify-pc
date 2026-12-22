// Run from the repository root with both app and site dependencies installed.
// Pack the same Lucide artwork the editor uses for tiny-skia, which draws
// native panels without a web view or an SVG decoder.
import { writeFile } from "node:fs/promises";
import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import sharp from "sharp";
import * as icons from "../../src/panels/actionGlyphs.ts";

const size = 32;
const names = Object.keys(icons).sort();
const layers = names.map((name, index) => ({
  input: Buffer.from(renderToStaticMarkup(createElement(icons[name], { size }))),
  left: 0,
  top: index * size,
}));
const directory = new URL("../../src-tauri/src/action_icons/", import.meta.url);
await sharp({ create: { width: size, height: names.length * size, channels: 4, background: "transparent" } })
  .composite(layers).png().toBuffer().then(data => writeFile(new URL("icons.png", directory), data));
await writeFile(new URL("names.txt", directory), names.join("\n") + "\n");
