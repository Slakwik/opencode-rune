#!/usr/bin/env node
// vcode-rename.mjs — codemod: OpenCode (Rune) → vcode.
//
// Applies the fork's identity mapping to every tracked text file and renames the paths that
// carry the old name. Run it again after every merge from upstream (see `opencode-rune-sync`):
//
//   node scripts/rename/vcode-rename.mjs             apply (paths + contents)
//   node scripts/rename/vcode-rename.mjs --dry-run   count matches per rule, write nothing
//   node scripts/rename/vcode-rename.mjs --report    list what still says "opencode" (review list)
//
// What it deliberately leaves alone (see PROTECTED): the OpenCode server and CLI (`opencode serve`,
// `opencode-cli`, `opencode.exe`, `opencode.json`, `OPENCODE_CONFIG_DIR`…), the official desktop
// app (`ai.opencode.desktop*`, `opencode://`, "OpenCode Desktop", `opencode.ai`), upstream URLs
// (`anomalyco/opencode-rune`, the anoma.ly engine feeds), the official locale catalogs, and the
// sidecar engines (`apps/browser-engine`, `apps/office-engine`, `crates/office-protocol`): they are
// consumed from the anoma.ly feed under upstream's names and revision hash, so they keep them.

import { execFileSync } from "node:child_process";
import { readFileSync, writeFileSync } from "node:fs";

const args = new Set(process.argv.slice(2));
const DRY = args.has("--dry-run");
const REPORT = args.has("--report");

const git = (...a) => execFileSync("git", a, { encoding: "utf8", maxBuffer: 1 << 28 });

// ── Paths ───────────────────────────────────────────────────────────────────
// Directory and file renames, applied with `git mv` before the content pass.
const MOVES = [
  ["crates/opencode-code-view", "crates/vcode-code-view"],
  ["crates/opencode-i18n", "crates/vcode-i18n"],
  ["crates/opencode-kernel", "crates/vcode-kernel"],
  ["crates/opencode-kit", "crates/vcode-kit"],
  ["crates/opencode-platform", "crates/vcode-platform"],
  ["crates/opencode-plugin-runtime", "crates/vcode-plugin-runtime"],
  ["crates/opencode-plugin-spec", "crates/vcode-plugin-spec"],
  ["crates/opencode-runtime", "crates/vcode-runtime"],
  ["crates/opencode-search", "crates/vcode-search"],
  ["crates/opencode-servers", "crates/vcode-servers"],
  ["crates/opencode-storage", "crates/vcode-storage"],
  ["crates/opencode-ui", "crates/vcode-ui"],
  ["plugins/opencode.d.luau", "plugins/vcode.d.luau"],
  ["plugins/opencode-selene.yml", "plugins/vcode-selene.yml"],
  ["docs/trying-opencode-rune.md", "docs/trying-vcode.md"],
];
const MOVES_GLOB = [
  // release scripts, entitlements and workflows named after the old product
  [/^\.github\/release\/opencode-rune-(.+)$/, ".github/release/vcode-$1"],
  [/^\.github\/workflows\/opencode-rune-(.+)\.yml$/, ".github/workflows/vcode-$1.yml"],
];

// ── Content rules (applied in order) ────────────────────────────────────────
// Substrings protected from every rule: swapped for a sentinel, restored at the end.
const PROTECTED = [
  "anomalyco/opencode-rune",
  "anoma.ly/release/opencode-rune/browser-engine",
  "anoma.ly/release/opencode-rune/office-engine",
  "ai.opencode.desktop",
  "rune-theme-opencode",
  "rune_theme_opencode",
  "@opencode/cli-",
  "OPENCODE_CONFIG_DIR",
  "OPENCODE_SERVER_PASSWORD",
  "OPENCODE_SERVER_URL",
  "OPENCODE_CLIENT",
  "OPENCODE_WORKTREE_",
  "OPENCODE_VERSION",
  "OPENCODE_EXPERIMENTAL_",
  "OPENCODE_PROJECT_IDS",
  "OPENCODE_DRIVE",
  // sidecar engine names and env: consumed from the anoma.ly feed under upstream's names
  "opencode-browser-engine",
  "opencode-office-engine",
  "opencode_browser_engine",
  "OPENCODE_BROWSER_",
  "OPENCODE_OFFICE_",
];

export const RULES = [
  // identity compounds first (they contain the shorter names)
  ["family id", /anomaly\.opencode-rune\b/g, "ru.itbg.velis.vcode"],
  ["data dir id", /\brune-opencode\b/g, "vcode"],
  ["engine sibling id", /\bco\.anomaly\.opencode\b/g, "ru.itbg.velis.vcode"],
  ["product name", /OpenCode \(Rune\)/g, "vcode"],
  ["artifact name", /OpenCode-Rune/g, "vcode"],
  ["product name, bare", /OpenCode Rune\b/g, "vcode"],
  // packages with two-word names before the one-word prefix
  ["pkg desktop-thin", /\bopencode-desktop-thin\b/g, "vcode-desktop-thin"],
  ["pkg desktop-library", /\bopencode-desktop-library\b/g, "vcode-desktop-library"],
  ["pkg setup", /\bopencode-rune-setup\b/g, "vcode-setup"],
  ["pkg plugin-runtime", /\bopencode-plugin-runtime\b/g, "vcode-plugin-runtime"],
  ["pkg plugin-spec", /\bopencode-plugin-spec\b/g, "vcode-plugin-spec"],
  ["pkg code-view", /\bopencode-code-view\b/g, "vcode-code-view"],
  ["pkg feature-*", /\bopencode-feature-/g, "vcode-feature-"],
  ["pkg one-word", /\bopencode-(desktop|web|kernel|ui|runtime|platform|storage|search|i18n|kit|servers)\b/g, "vcode-$1"],
  ["pkg selene", /\bopencode-selene\b/g, "vcode-selene"],
  // what is left of the old name: schemes, file names, images, telemetry service
  ["old name, rest", /\bopencode-rune\b/g, "vcode"],
  // Rust identifiers: crates' lib names and every internal snake_case name
  ["rust ident", /\bopencode_([a-z0-9_]+)\b/g, "vcode_$1"],
  // build and runtime environment
  ["env RUNE_*", /\bOPENCODE_RUNE_/g, "VCODE_"],
  ["env misc", /\bOPENCODE_(DEV_OFFICE|GUARDRAILS_NO_CARGO|UNINSTALL_SELF|UNINSTALL_LIBRARY|CLI_VERSION|BETA_NOTES|LOGO|FAVICON|PTY_HANDOFF|PLUGIN_REDRAW|MOTION_LOG|DESKTOP_MEMORY_LOG|DESKTOP_SERVER_CHANNEL|DESKTOP_CLI_DEV|DESKTOP_REUSE_SERVICE_FILE|DESKTOP_REUSE_SERVER|DESKTOP_ISOLATED_SERVER)\b/g, "VCODE_$1"],
  ["env families", /\bOPENCODE_(LAUNCH|BENCH|SSH|TTS)_/g, "VCODE_$1_"],
  // Luau: host modules, type definition, registry and store keys, database file
  ["luau modules", /@opencode\//g, "@vcode/"],
  ["luau-lsp alias", /@opencode=/g, "@vcode="],
  ["luau types", /\bopencode\.d\.luau\b/g, "vcode.d.luau"],
  ["store keys", /\bopencode\.(global\.dat|window\.|settings\b|tool\.|services\b|hot\b|browser\.tab|sqlite\b)/g, "vcode.$1"],
];

// ── Files the content pass skips ────────────────────────────────────────────
const SKIP = [
  /^Cargo\.lock$/,
  /^LICENSE$/,
  /^THIRD_PARTY_NOTICES\.md$/,
  /^vendor\//,
  /^apps\/browser-engine\//,
  /^apps\/office-engine\//,
  /^crates\/office-protocol\//,
  /^crates\/office-preview\//,
  /^crates\/browser-policy\//,
  /^scripts\/guardrails\/(engine|office-engine)-inputs\.txt$/,
  /^docs\/assets\//,
  /^docs\/upstream-sync\//,
  /^crates\/opencode-i18n\/locales\/official\//,
  /^crates\/vcode-i18n\/locales\/official\//,
  /^scripts\/rename\//,
  /\.(png|icns|ico|jpg|jpeg|gif|webp|woff2?|ttf|otf|zst|zip|gz|pdf|dmg|exe|dll|so|dylib|a|bin|lock)$/i,
];

const TEXT = /\.(rs|toml|md|luau|lua|json|yml|yaml|sh|ps1|mjs|ts|js|txt|py|html|css|svg|plist|manifest|entitlements|gitignore|gitattributes)$/i;

// ── Main ────────────────────────────────────────────────────────────────────
function move() {
  const files = git("ls-files", "-z").split("\0").filter(Boolean);
  const planned = [];
  for (const [from, to] of MOVES) if (files.some((f) => f === from || f.startsWith(from + "/"))) planned.push([from, to]);
  for (const f of files) for (const [re, to] of MOVES_GLOB) if (re.test(f)) planned.push([f, f.replace(re, to)]);
  for (const [from, to] of planned) {
    if (DRY) { console.log(`mv  ${from} → ${to}`); continue; }
    git("mv", from, to);
  }
  return planned.length;
}

function contents() {
  const files = git("ls-files", "-z").split("\0").filter(Boolean);
  const counts = new Map(RULES.map((r) => [r[0], 0]));
  let changed = 0;
  const leftovers = [];
  for (const file of files) {
    if (SKIP.some((re) => re.test(file)) || !TEXT.test(file)) continue;
    let text;
    try { text = readFileSync(file, "utf8"); } catch { continue; }
    if (!/opencode/i.test(text)) continue;
    const sentinels = [];
    const stash = (m) => { sentinels.push(m); return `\u0000${sentinels.length - 1}\u0000`; };
    let out = text;
    for (const p of PROTECTED) out = out.split(p).join(stash(p));
    for (const [name, re, to] of RULES) {
      out = out.replace(re, (...m) => { counts.set(name, counts.get(name) + 1); return to.replace(/\$(\d)/g, (_, d) => m[d] ?? ""); });
    }
    out = out.replace(/\u0000(\d+)\u0000/g, (_, i) => sentinels[i]);
    if (out !== text) {
      changed++;
      if (!DRY) writeFileSync(file, out);
    }
    if (REPORT) {
      const hits = out.match(/.*opencode.*/gi);
      if (hits) leftovers.push([file, hits.length]);
    }
  }
  return { counts, changed, leftovers };
}

const moved = move();
const { counts, changed, leftovers } = contents();
console.log(`${DRY ? "dry-run:" : "applied:"} ${moved} path rename(s), ${changed} file(s) changed`);
for (const [name, n] of counts) if (n) console.log(`  ${String(n).padStart(6)}  ${name}`);
if (REPORT) {
  console.log("\nstill mentions opencode (review):");
  for (const [f, n] of leftovers.sort((a, b) => b[1] - a[1])) console.log(`  ${String(n).padStart(5)}  ${f}`);
}