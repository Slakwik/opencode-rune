#!/usr/bin/env node
// vcode-feed.mjs — the update feed of a vcode release in the format the app's updater reads
// ("Anomaly Release protocol v1", `features/updater/src/protocol.rs`): one `<channel>.json` per
// channel at `{VCODE_UPDATE_SERVICE_URL}/{app}/{artifact}/<channel>.json`, naming every packaged
// target with its size and SHA-256. A build with `VCODE_UPDATE_SERVICE_URL` unset never checks
// for updates, so nothing is published until the feed is served from that URL.
//
//   node scripts/release/vcode-feed.mjs --service https://velis.itbg.ru/release --channel dev \
//        --version 0.1.0 --sequence 1 --dir dist/ --out dist/dev.json [--notes notes.md]
//
// Files are matched by name: `vcode-<version>-<os>-<arch>-<format>.<ext>` → target
// `<os>-<arch>-<format>` (`linux-x64-appimage`, `linux-x64-deb`, `linux-x64-rpm`,
// `windows-x64-setup.exe`, `macos-arm64-dmg`, …), as `package-linux.sh` and the release
// workflows name them.

import { createHash } from "node:crypto";
import { readFileSync, readdirSync, statSync, writeFileSync } from "node:fs";
import { join, resolve } from "node:path";

const args = Object.fromEntries(
  process.argv.slice(2).map((a, i, all) => (a.startsWith("--") ? [a.slice(2), all[i + 1]] : null)).filter(Boolean),
);
const need = (k) => {
  if (!args[k]) { console.error(`vcode-feed: --${k} is required`); process.exit(2); }
  return args[k];
};
const service = need("service").replace(/\/+$/, "");
const channel = need("channel");
const version = need("version");
const sequence = Number(need("sequence"));
const dir = resolve(need("dir"));
const out = resolve(need("out"));
const app = args.app || "vcode";
const artifact = args.artifact || "vcode";
const base = `${service}/${app}/${artifact}/${channel}`;
const notes = args.notes ? `${base}/${args.notes}` : undefined;

const sha256 = (file) => createHash("sha256").update(readFileSync(file)).digest("hex");
let names;
try {
  names = readdirSync(dir);
} catch (e) {
  console.error(`vcode-feed: cannot read ${dir}: ${e.message}`);
  process.exit(1);
}
const targets = {};
for (const name of names.sort()) {
  const file = join(dir, name);
  if (!statSync(file).isFile()) continue;
  const m = name.match(new RegExp(`^${app}-${version.replace(/[.*+?^${}()|[\]\\]/g, "\\$&")}-(\\w+)-(\\w+)-(\\w+)(?:-zst)?\\.(\\w+(?:\\.\\w+)?)$`));
  if (!m) continue;
  const [, os, arch, format, ext] = m;
  // The release notes and the feed itself live beside the packages; neither is a target.
  if (name.endsWith(".json") || name.endsWith(".md")) continue;
  const target = `${os}-${arch}-${format}`;
  if (targets[target]) continue;
  const archive = format === "zst" || name.endsWith(".tar.zst") ? "tar.zst" : ext === "zip" ? "zip" : undefined;
  targets[target] = { url: `${base}/${name}`, size: statSync(file).size, sha256: sha256(file), ...(archive ? { format: archive } : {}), patches: [] };
}
if (Object.keys(targets).length === 0) {
  console.error(`vcode-feed: no ${app}-${version}-<os>-<arch>-<format> packages in ${dir}`);
  process.exit(1);
}
const manifest = {
  schema: 1,
  app,
  artifact,
  channel,
  sequence,
  release: { version, rollout_percent: 100, required: false, ...(notes ? { notes_url: notes } : {}), targets },
};
writeFileSync(out, JSON.stringify(manifest, null, 2) + "\n");
console.log(`wrote ${out}: ${Object.keys(targets).join(", ")}`);