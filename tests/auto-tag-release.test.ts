import { execFileSync, spawnSync } from "node:child_process";
import { createRequire } from "node:module";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { afterEach, describe, expect, it } from "vitest";

const require = createRequire(import.meta.url);
const { decideAutoTag } = require("../scripts/auto-tag-release.cjs") as {
  decideAutoTag: (input: {
    eventName?: string;
    ref?: string;
    versionAfter?: unknown;
    versionBefore?: unknown;
    beforeKnown?: boolean;
    remoteTagExists?: boolean;
    autoReleaseEnabled?: string;
  }) => { release: boolean; tag: string; reason: string };
};

const script = resolve("scripts/auto-tag-release.cjs");

const base = {
  eventName: "push",
  ref: "refs/heads/master",
  versionAfter: "0.5.4",
  versionBefore: "0.5.3",
  beforeKnown: true,
  remoteTagExists: false,
  autoReleaseEnabled: "1",
};

describe("decideAutoTag", () => {
  it("releases a proven version change on a master push", () => {
    expect(decideAutoTag(base)).toEqual({
      release: true,
      tag: "v0.5.4",
      reason: "version changed 0.5.3 -> 0.5.4",
    });
  });

  it("skips an unchanged version even when its tag is absent", () => {
    const decision = decideAutoTag({ ...base, versionBefore: "0.5.4" });
    expect(decision).toEqual({ release: false, tag: "v0.5.4", reason: "version unchanged at 0.5.4" });
  });

  it("skips when the before version is unknown", () => {
    for (const input of [
      { ...base, beforeKnown: false },
      { ...base, versionBefore: null },
      { ...base, versionBefore: undefined },
    ]) {
      const decision = decideAutoTag(input);
      expect(decision.release).toBe(false);
      expect(decision.reason).toContain("cannot prove a version change");
    }
  });

  it("skips when the version tag already exists", () => {
    const decision = decideAutoTag({ ...base, remoteTagExists: true });
    expect(decision.release).toBe(false);
    expect(decision.tag).toBe("v0.5.4");
  });

  it("stays off unless the repo variable enables it", () => {
    for (const autoReleaseEnabled of [undefined, "", "0", "false"]) {
      expect(decideAutoTag({ ...base, autoReleaseEnabled }).release).toBe(false);
    }
  });

  it("never releases pull requests, tag pushes, or manual dispatches", () => {
    expect(decideAutoTag({ ...base, eventName: "pull_request", ref: "refs/pull/1/merge" }).release).toBe(
      false,
    );
    expect(decideAutoTag({ ...base, ref: "refs/tags/v0.5.4" }).release).toBe(false);
    expect(decideAutoTag({ ...base, eventName: "workflow_dispatch" }).release).toBe(false);
  });

  it("rejects a non-version string", () => {
    expect(decideAutoTag({ ...base, versionAfter: "master" }).release).toBe(false);
  });
});

let haveGit = true;
try {
  execFileSync("git", ["--version"], { stdio: "ignore" });
} catch {
  haveGit = false;
}

function git(args: string[], cwd: string) {
  return execFileSync("git", args, { cwd, encoding: "utf8" }).trim();
}

function makeFixture(beforeVersion: string, afterVersion: string) {
  const dir = mkdtempSync(join(tmpdir(), "pkb-autotag-"));
  const bare = join(dir, "remote.git");
  const work = join(dir, "work");
  execFileSync("git", ["init", "--bare", "-q", bare]);
  execFileSync("git", ["init", "-q", "-b", "master", work]);
  execFileSync("git", ["config", "user.email", "fixture@example.com"], { cwd: work });
  execFileSync("git", ["config", "user.name", "fixture"], { cwd: work });
  execFileSync("git", ["remote", "add", "origin", bare], { cwd: work });
  writeFileSync(join(work, "package.json"), `${JSON.stringify({ version: beforeVersion })}\n`);
  git(["add", "."], work);
  git(["commit", "-qm", "before"], work);
  const before = git(["rev-parse", "HEAD"], work);
  writeFileSync(join(work, "package.json"), `${JSON.stringify({ version: afterVersion })}\n`);
  git(["add", "."], work);
  // --allow-empty: an unchanged version still needs a distinct pushed SHA.
  git(["commit", "-qm", "after", "--allow-empty"], work);
  const after = git(["rev-parse", "HEAD"], work);
  const outputFile = join(dir, "gh-output");
  writeFileSync(outputFile, "");
  return { dir, bare, work, before, after, outputFile };
}

function runMain(work: string, outputFile: string, env: Record<string, string | undefined>) {
  return spawnSync(process.execPath, [script], {
    cwd: work,
    env: { PATH: process.env.PATH ?? "", ...env, GITHUB_OUTPUT: outputFile },
    encoding: "utf8",
  });
}

function readOutputs(outputFile: string) {
  return Object.fromEntries(
    readFileSync(outputFile, "utf8")
      .split("\n")
      .filter((line) => line.includes("="))
      .map((line) => line.split("=", 2) as [string, string]),
  );
}

function bareTags(bare: string) {
  return execFileSync("git", ["--git-dir", bare, "tag", "-l"], { encoding: "utf8" }).trim();
}

function bareTagSha(bare: string, tag: string) {
  return execFileSync("git", ["--git-dir", bare, "rev-parse", `${tag}^{}`], { encoding: "utf8" }).trim();
}

let fixtureDir = "";
afterEach(() => {
  if (fixtureDir) rmSync(fixtureDir, { recursive: true, force: true });
  fixtureDir = "";
});

describe.runIf(haveGit)("auto-tag-release main against a local fixture remote", () => {
  it("tags the exact pushed commit on a version change and reports outputs", () => {
    const f = makeFixture("0.5.3", "0.5.4");
    fixtureDir = f.dir;
    const result = runMain(f.work, f.outputFile, {
      GITHUB_EVENT_NAME: "push",
      GITHUB_REF: "refs/heads/master",
      GITHUB_SHA: f.after,
      BEFORE_SHA: f.before,
      AUTO_RELEASE_ENABLED: "1",
    });
    expect(result.status, result.stderr).toBe(0);
    expect(readOutputs(f.outputFile)).toEqual({ released: "true", release_tag: "v0.5.4" });
    expect(bareTagSha(f.bare, "refs/tags/v0.5.4")).toBe(f.after);
  });

  it("skips an unchanged version and creates no tag", () => {
    const f = makeFixture("0.5.4", "0.5.4");
    fixtureDir = f.dir;
    const result = runMain(f.work, f.outputFile, {
      GITHUB_EVENT_NAME: "push",
      GITHUB_REF: "refs/heads/master",
      GITHUB_SHA: f.after,
      BEFORE_SHA: f.before,
      AUTO_RELEASE_ENABLED: "1",
    });
    expect(result.status, result.stderr).toBe(0);
    expect(readOutputs(f.outputFile)).toEqual({ released: "false", release_tag: "" });
    expect(bareTags(f.bare)).toBe("");
  });

  it("skips a missing or all-zero before SHA without tagging", () => {
    for (const beforeSha of [undefined, "0000000000000000000000000000000000000000"]) {
      const f = makeFixture("0.5.3", "0.5.4");
      fixtureDir = f.dir;
      const result = runMain(f.work, f.outputFile, {
        GITHUB_EVENT_NAME: "push",
        GITHUB_REF: "refs/heads/master",
        GITHUB_SHA: f.after,
        BEFORE_SHA: beforeSha,
        AUTO_RELEASE_ENABLED: "1",
      });
      expect(result.status, result.stderr).toBe(0);
      expect(readOutputs(f.outputFile)).toEqual({ released: "false", release_tag: "" });
      expect(bareTags(f.bare)).toBe("");
      rmSync(f.dir, { recursive: true, force: true });
      fixtureDir = "";
    }
  });

  it("never moves a pre-existing tag", () => {
    const f = makeFixture("0.5.3", "0.5.9");
    fixtureDir = f.dir;
    git(["tag", "-a", "v0.5.9", "-m", "taken", f.before], f.work);
    git(["push", "origin", "refs/tags/v0.5.9"], f.work);
    const taken = bareTagSha(f.bare, "refs/tags/v0.5.9");
    expect(taken).toBe(f.before);
    const result = runMain(f.work, f.outputFile, {
      GITHUB_EVENT_NAME: "push",
      GITHUB_REF: "refs/heads/master",
      GITHUB_SHA: f.after,
      BEFORE_SHA: f.before,
      AUTO_RELEASE_ENABLED: "1",
    });
    expect(result.status, result.stderr).toBe(0);
    expect(readOutputs(f.outputFile)).toEqual({ released: "false", release_tag: "" });
    expect(bareTagSha(f.bare, "refs/tags/v0.5.9")).toBe(taken);
  });
});
