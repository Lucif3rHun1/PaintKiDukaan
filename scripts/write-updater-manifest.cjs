const fs = require("node:fs");
const path = require("node:path");
const { createHash } = require("node:crypto");
const { version } = require("../package.json");

const targets = {
  "windows-x86_64": ["windows-x86_64", ".exe"],
  "windows-aarch64": ["windows-aarch64", ".exe"],
  "macos-aarch64": ["darwin-aarch64", ".app.tar.gz"],
  "macos-x86_64": ["darwin-x86_64", ".app.tar.gz"],
};

function decodeBase64(value) {
  const bytes = Buffer.from(value, "base64");
  if (bytes.toString("base64") !== value) throw new Error("invalid base64");
  return bytes;
}

function readSignature(file) {
  const signature = fs.readFileSync(file, "utf8").trim();
  try {
    const decoder = new TextDecoder("utf-8", { fatal: true, ignoreBOM: true });
    const lines = decoder.decode(decodeBase64(signature)).replace(/\r?\n$/, "").split(/\r?\n/);
    if (lines.length !== 4 || !lines[0].startsWith("untrusted comment: ") ||
        !lines[2].startsWith("trusted comment: ")) {
      throw new Error("invalid Minisign box");
    }
    const data = decodeBase64(lines[1]);
    const algorithm = data.toString("latin1", 0, 2);
    if (data.length !== 74 || !["Ed", "ED"].includes(algorithm) ||
        decodeBase64(lines[3]).length !== 64) {
      throw new Error("invalid Minisign signature bytes");
    }
  } catch (error) {
    throw new Error(`Malformed Tauri signature ${file}: ${error.message}`);
  }
  // Tauri CLI already Base64-encodes the box. Preserve the signature as written.
  return signature;
}

async function main() {
  const { GITHUB_REF_NAME: tag, GITHUB_REPOSITORY: repository } = process.env;
  if (tag !== `v${version}`) throw new Error(`Expected release tag v${version}, got ${tag}`);
  if (!repository || !/^[\w.-]+\/[\w.-]+$/.test(repository)) {
    throw new Error("Invalid GITHUB_REPOSITORY");
  }

  const artifactRoot = "release-artifacts";
  const directories = fs.readdirSync(artifactRoot, { withFileTypes: true });
  for (const entry of directories) {
    if (!Object.hasOwn(targets, entry.name) || !entry.isDirectory()) {
      throw new Error(`Unexpected release artifact: ${entry.name}`);
    }
  }

  const platforms = {};
  const assetNames = new Set();
  for (const [target, [platform, suffix]] of Object.entries(targets)) {
    if (!directories.some((entry) => entry.name === target)) {
      throw new Error(`Missing updater platform: ${target}`);
    }
    const dir = path.join(artifactRoot, target);
    const entries = fs.readdirSync(dir, { withFileTypes: true });
    const bundle = entries.find((entry) => entry.name.endsWith(suffix));
    const sig = entries.find((entry) => entry.name === `${bundle?.name}.sig`);
    if (entries.length !== 2 || !bundle?.isFile() || !sig?.isFile()) {
      throw new Error(`Expected one ${suffix} bundle and its .sig for ${target}`);
    }
    if (assetNames.has(bundle.name)) throw new Error(`Duplicate release asset: ${bundle.name}`);
    assetNames.add(bundle.name);

    const signature = readSignature(path.join(dir, sig.name));
    const file = path.join(dir, bundle.name);
    const { size } = fs.statSync(file);
    if (size === 0) throw new Error(`Empty updater bundle: ${file}`);
    const hash = createHash("sha256");
    for await (const chunk of fs.createReadStream(file)) hash.update(chunk);
    const url = `https://github.com/${repository}/releases/download/${encodeURIComponent(tag)}/${encodeURIComponent(bundle.name)}`;
    platforms[platform] = { signature, sha256: hash.digest("hex"), url, size };
  }

  const notesFile = `docs/RELEASE_${version}.md`;
  let notes = `Release ${version}`;
  if (fs.existsSync(notesFile)) {
    notes = fs.readFileSync(notesFile, "utf8").trim();
    if (!notes) throw new Error(`Empty release notes: ${notesFile}`);
    if (process.env.GITHUB_OUTPUT) {
      fs.appendFileSync(process.env.GITHUB_OUTPUT, `notes_file=${notesFile}\n`);
    }
  }
  const manifest = { version, notes, pub_date: new Date().toISOString(), platforms };
  fs.writeFileSync("latest.json", `${JSON.stringify(manifest, null, 2)}\n`);
}

main().catch((error) => {
  console.error(error.message);
  process.exitCode = 1;
});
