const { execFileSync } = require("node:child_process");
const fs = require("node:fs");

// Auto-release gate: tag the exact pushed master commit when, and only when,
// the package version changed across this push (before SHA -> pushed SHA).
// A missing or all-zero before SHA, or an unreadable before version, never
// releases: only a proven version change may publish. Remote-tag absence
// alone is not enough, and an existing tag is never moved. Pure decision
// logic lives in decideAutoTag so it is unit-testable without git.
function decideAutoTag({
  eventName,
  ref,
  versionAfter,
  versionBefore,
  beforeKnown,
  remoteTagExists,
  autoReleaseEnabled,
}) {
  const enabled = autoReleaseEnabled === "1" || autoReleaseEnabled === "true";
  if (!enabled) return { release: false, tag: "", reason: "AUTO_RELEASE_ENABLED is not set" };
  if (eventName !== "push") {
    return { release: false, tag: "", reason: `event ${eventName} never releases` };
  }
  if (ref !== "refs/heads/master") {
    return { release: false, tag: "", reason: `ref ${ref} is not master` };
  }
  if (typeof versionAfter !== "string" || !/^\d+\.\d+\.\d+(?:[-+][0-9A-Za-z.\-]+)?$/.test(versionAfter)) {
    return { release: false, tag: "", reason: `version ${versionAfter} is not releasable` };
  }
  const tag = `v${versionAfter}`;
  if (!beforeKnown || typeof versionBefore !== "string") {
    return { release: false, tag, reason: "before version unknown; cannot prove a version change" };
  }
  if (versionBefore === versionAfter) {
    return { release: false, tag, reason: `version unchanged at ${versionAfter}` };
  }
  if (remoteTagExists) {
    return { release: false, tag, reason: `tag ${tag} already exists` };
  }
  return { release: true, tag, reason: `version changed ${versionBefore} -> ${versionAfter}` };
}

function git(args, options) {
  return execFileSync("git", args, { encoding: "utf8", ...options });
}

function remoteTagExists(tag) {
  const out = git(["ls-remote", "--tags", "origin", `refs/tags/${tag}`]);
  return out.trim().length > 0;
}

function readVersionAt(sha) {
  try {
    return JSON.parse(git(["show", `${sha}:package.json`])).version;
  } catch {
    return null;
  }
}

function emitOutput(name, value) {
  const file = process.env.GITHUB_OUTPUT;
  if (file) fs.appendFileSync(file, `${name}=${value}\n`);
  else console.log(`${name}=${value}`);
}

function main() {
  const { version } = JSON.parse(fs.readFileSync("package.json", "utf8"));
  const before = process.env.BEFORE_SHA || "";
  const shaKnown = before !== "" && !/^0+$/.test(before);
  const decision = decideAutoTag({
    eventName: process.env.GITHUB_EVENT_NAME,
    ref: process.env.GITHUB_REF,
    versionAfter: version,
    versionBefore: shaKnown ? readVersionAt(before) : null,
    beforeKnown: shaKnown,
    remoteTagExists: remoteTagExists(`v${version}`),
    autoReleaseEnabled: process.env.AUTO_RELEASE_ENABLED,
  });
  console.log(`auto-tag: ${decision.reason}`);
  if (!decision.release) {
    emitOutput("released", "false");
    emitOutput("release_tag", "");
    return;
  }
  const sha = process.env.GITHUB_SHA;
  git(["tag", "-a", decision.tag, "-m", `Release ${version}`, sha], { stdio: "inherit" });
  try {
    git(["push", "origin", `refs/tags/${decision.tag}`], { stdio: "inherit" });
  } catch {
    // Lost a race with another run: the tag now exists and is immutable,
    // so this commit must not release again.
    if (remoteTagExists(decision.tag)) {
      console.log(`auto-tag: tag ${decision.tag} appeared during push; skipping release`);
      emitOutput("released", "false");
      emitOutput("release_tag", "");
      return;
    }
    throw new Error(`failed to push tag ${decision.tag}`);
  }
  emitOutput("released", "true");
  emitOutput("release_tag", decision.tag);
}

module.exports = { decideAutoTag };

if (require.main === module) main();
