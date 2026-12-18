// Sign the plugin-library and Warehouse files with the project's minisign key, so the app can refuse any that the
// project did not sign (#816). Run this at site build over the directory served under /plugins and /warehouse: it writes
// a `<file>.minisig` beside every file (skipping the signatures themselves). The key is the app updater's minisign key
// — the public half is compiled into the app (core/src/plugnet.rs: PROJECT_KEY); verification checks the content only,
// so the trusted comment can be anything.
//
// Needs the `minisign` CLI on PATH.
//   node tools/release/sign-downloads.mjs <dir> --key <minisign.key>
// The key may be password-protected: pass the password in MINISIGN_PASSWORD (empty for an unencrypted key). To sign with
// the Tauri updater key, which is stored base64-wrapped (TAURI_SIGNING_PRIVATE_KEY), write it to a file first and point
// --key at that; its format is a minisign secret key.
import { execFileSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";

const argv = process.argv.slice(2);
const dir = argv.find((a) => !a.startsWith("--"));
const ki = argv.indexOf("--key");
const key = ki >= 0 ? argv[ki + 1] : process.env.MINISIGN_SECRET_KEY;
if (!dir || !key) {
  console.error("usage: node tools/release/sign-downloads.mjs <dir> --key <minisign.key>   (MINISIGN_PASSWORD for an encrypted key)");
  process.exit(2);
}
if (!fs.existsSync(dir) || !fs.statSync(dir).isDirectory()) {
  console.error(`not a directory: ${dir}`);
  process.exit(2);
}

const SIG = ".minisig";
function* files(root) {
  for (const e of fs.readdirSync(root, { withFileTypes: true }).sort((a, b) => a.name.localeCompare(b.name))) {
    const p = path.join(root, e.name);
    if (e.isDirectory()) yield* files(p);
    else if (path.extname(e.name) !== SIG) yield p;
  }
}

let signed = 0;
for (const f of files(dir)) {
  // minisign reads the key password from stdin when it isn't a TTY; an unencrypted key ignores it
  execFileSync("minisign", ["-S", "-s", key, "-m", f, "-x", f + SIG], {
    input: `${process.env.MINISIGN_PASSWORD ?? ""}\n`,
    stdio: ["pipe", "ignore", "inherit"],
  });
  signed += 1;
}
console.log(`signed ${signed} file(s) under ${dir}`);
