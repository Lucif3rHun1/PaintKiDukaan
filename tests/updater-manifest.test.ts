import { spawnSync } from "node:child_process";
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { afterEach, beforeEach, expect, it } from "vitest";
import { version } from "../package.json";

const script = resolve("scripts/write-updater-manifest.cjs");
const repository = "owner/shop";
const tag = `v${version}`;
const targets = [
  ["windows-x86_64", "windows-x86_64", `PaintKiDukaan_${version}_x64-setup.exe`],
  ["windows-aarch64", "windows-aarch64", `PaintKiDukaan_${version}_arm64-setup.exe`],
  ["macos-aarch64", "darwin-aarch64", "PaintKiDukaan_aarch64-apple-darwin.app.tar.gz"],
  ["macos-x86_64", "darwin-x86_64", "PaintKiDukaan_x86_64-apple-darwin.app.tar.gz"],
] as const;

function tauriSignature(name: string) {
  const data = Buffer.alloc(74);
  data.write("ED");
  data.write(name, 10);
  const signedName = name.endsWith(".app.tar.gz") ? "PaintKiDukaan.app.tar.gz" : name;
  const minisignBox = [
    "untrusted comment: signature from tauri secret key",
    data.toString("base64"),
    `trusted comment: timestamp:1700000000\tfile:${signedName}`,
    Buffer.alloc(64).toString("base64"),
    "",
  ].join("\n");
  // Format from Tauri CLI 2.11.2 sign_file; fake signature bytes, no key needed.
  return Buffer.from(minisignBox).toString("base64");
}

let workdir: string;
const artifact = (target: string, filename = "") => join(workdir, "release-artifacts", target, filename);

function writePair(target: string, filename: string) {
  mkdirSync(artifact(target), { recursive: true });
  writeFileSync(artifact(target, filename), "fixture");
  writeFileSync(artifact(target, `${filename}.sig`), ` \r\n${tauriSignature(filename)}\r\n\t`);
}

function generate(ref = tag, githubOutput?: string) {
  return spawnSync(process.execPath, [script], {
    cwd: workdir,
    env: { GITHUB_REF_NAME: ref, GITHUB_REPOSITORY: repository, GITHUB_OUTPUT: githubOutput },
    encoding: "utf8",
  });
}

function expectRejection(message: string, ref = tag) {
  const result = generate(ref);
  expect(result.status, result.stderr).toBe(1);
  expect(result.stderr).toContain(message);
  expect(existsSync(join(workdir, "latest.json"))).toBe(false);
}

beforeEach(() => {
  workdir = mkdtempSync(join(tmpdir(), "pkb-updater-manifest-"));
  for (const [target, , filename] of targets) writePair(target, filename);
});

afterEach(() => rmSync(workdir, { recursive: true, force: true }));

it("publishes all four platforms with the exact once-encoded signatures and tag URLs", () => {
  const result = generate();
  expect(result.status, result.stderr).toBe(0);
  const manifest = JSON.parse(readFileSync(join(workdir, "latest.json"), "utf8"));
  expect(manifest.version).toBe(version);
  expect(manifest.notes).toBe(`Release ${version}`);
  expect(Number.isNaN(Date.parse(manifest.pub_date))).toBe(false);
  expect(manifest.platforms).toEqual(Object.fromEntries(targets.map(([, platform, filename]) => [
    platform,
    {
      signature: tauriSignature(filename),
      sha256: "f16d05ec6b29248d2c61adb1e9263f78e4f7bace1b955014a2d17872cfe4064d",
      url: `https://github.com/${repository}/releases/download/${tag}/${filename}`,
      size: 7,
    },
  ])));
});

it.each(["matching", "stale only", "missing"])("selects release notes by exact version (%s)", (fixture) => {
  const notesFile = `docs/RELEASE_${version}.md`;
  const notes = `## Upgrade to ${version}\n\n- Verify your backup before upgrading.\n- Print labels in ₹.`;
  if (fixture !== "missing") {
    mkdirSync(join(workdir, "docs"));
    writeFileSync(join(workdir, "docs/RELEASE_0.0.1.md"), "Old instructions");
  }
  if (fixture === "matching") writeFileSync(join(workdir, notesFile), `${notes}\n`);

  const output = join(workdir, "github-output");
  writeFileSync(output, "previous=value\n");
  const result = generate(tag, output);
  expect(result.status, result.stderr).toBe(0);
  const manifest = JSON.parse(readFileSync(join(workdir, "latest.json"), "utf8"));
  expect(manifest.notes).toBe(fixture === "matching" ? notes : `Release ${version}`);
  expect(readFileSync(output, "utf8").trim().split(/\r?\n/)).toEqual(
    fixture === "matching" ? ["previous=value", `notes_file=${notesFile}`] : ["previous=value"],
  );
});

const [target, , filename] = targets[0];

it.each([
  ["double-encoded", Buffer.from(tauriSignature(filename)).toString("base64")],
  ["invalid Base64", "not a signature!"],
  ["truncated Minisign box", Buffer.from("untrusted comment: signature from tauri secret key\n").toString("base64")],
])("rejects a %s signature", (_, signature) => {
  writeFileSync(artifact(target, `${filename}.sig`), signature);
  expectRejection("Malformed Tauri signature");
});

it("rejects a missing platform", () => {
  rmSync(artifact(target), { recursive: true });
  expectRejection(`Missing updater platform: ${target}`);
});

it("rejects a bundle without its signature", () => {
  rmSync(artifact(target, `${filename}.sig`));
  expectRejection(`Expected one .exe bundle and its .sig for ${target}`);
});

it("rejects two signed bundles for one platform", () => {
  writePair(target, "second.exe");
  expectRejection(`Expected one .exe bundle and its .sig for ${target}`);
});

it("rejects an unexpected platform", () => {
  mkdirSync(artifact("unknown-target"));
  expectRejection("Unexpected release artifact: unknown-target");
});

it("rejects a shared asset name across platform directories", () => {
  const [secondTarget] = targets[1];
  rmSync(artifact(secondTarget), { recursive: true });
  writePair(secondTarget, filename);
  expectRejection(`Duplicate release asset: ${filename}`);
});

it("rejects a tag that does not match the checked-out version", () => {
  expectRejection(`Expected release tag ${tag}`, "v-invalid");
});
