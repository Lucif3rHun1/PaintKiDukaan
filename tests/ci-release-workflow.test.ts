import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";

// Structural guard for the release path in .github/workflows/ci.yml: a
// skipped needed job plus an implicit success() silently skips the build,
// and a missing tag_name leaves the master-run release untargeted. These
// text assertions catch those regressions without a YAML dependency.
// Single-quoted YAML scalars double their quotes, so normalize first.
const workflow = readFileSync(".github/workflows/ci.yml", "utf8").replace(/''/g, "'");

function block(name: string) {
  const match = workflow.match(new RegExp(`^  ${name}:\\n(?:^    .*\\n|\\n)+`, "m"));
  expect(match, `job ${name} not found`).not.toBeNull();
  return match![0];
}

describe("ci release workflow structure", () => {
  it("build needs auto-tag and requires every check explicitly", () => {
    const build = block("build");
    expect(build).toContain("auto-tag");
    // An explicit status function is required: needs.*.result comparisons
    // alone do not suppress the implicit success(), so a skipped auto-tag
    // would still block manual tag builds.
    expect(build, "build.if needs an explicit status function (!cancelled() or always())").toMatch(
      /if:.*(!cancelled\(\)|always\(\))/,
    );
    for (const job of [
      "typecheck",
      "rust-check",
      "sql-schema",
      "release-parity",
      "windows-ship-target",
    ]) {
      expect(build, `build must require ${job}`).toContain(`needs.${job}.result == 'success'`);
    }
    expect(build).toContain("(needs.auto-tag.result == 'success' || needs.auto-tag.result == 'skipped')");
    expect(build).toContain("needs.auto-tag.outputs.released == 'true'");
  });

  it("latest-json publishes only on successful builds with an explicit tag", () => {
    const latest = block("latest-json");
    expect(latest).toContain("needs.build.result == 'success'");
    expect(latest).toContain("pattern: '{windows,macos}-*'");
    expect(latest).toContain("needs.auto-tag.outputs.released == 'true'");
    expect(latest).toContain("tag_name: ${{ needs.auto-tag.outputs.release_tag || github.ref_name }}");
    expect(latest).toContain(
      "GITHUB_REF_NAME: ${{ needs.auto-tag.outputs.release_tag || github.ref_name }}",
    );
  });

  it("publishes the manifest's versioned notes alongside generated GitHub release notes", () => {
    const steps = block("latest-json").split(/^ {6}- /m);
    const manifest = steps.find((step) => step.includes("run: node scripts/write-updater-manifest.cjs"));
    const release = steps.find((step) => step.includes("uses: softprops/action-gh-release@"));
    expect(manifest).toMatch(/^\s*id: manifest$/m);
    expect(release).toMatch(/^\s*body_path: \$\{\{ steps\.manifest\.outputs\.notes_file \}\}$/m);
    expect(release).toMatch(/^\s*generate_release_notes: true$/m);
  });

  it("auto-tag gates on version comparison inputs and bot identity", () => {
    const autoTag = block("auto-tag");
    expect(autoTag).toContain("contents: write");
    expect(autoTag).toContain("vars.AUTO_RELEASE_ENABLED == '1'");
    expect(autoTag).toContain("BEFORE_SHA: ${{ github.event.before }}");
    expect(autoTag).toContain("AUTO_RELEASE_ENABLED: ${{ vars.AUTO_RELEASE_ENABLED }}");
    expect(autoTag).toContain('git config user.name "github-actions[bot]"');
    expect(autoTag).toContain("github-actions[bot]@users.noreply.github.com");
  });

  it("runs the signing-secret preflight on automatic master releases too", () => {
    expect(workflow).toContain("Verify updater secrets decrypt before build (non-Windows, release builds only)");
    expect(workflow).toContain(
      "runner.os != 'Windows' && (startsWith(github.ref, 'refs/tags/v') || needs.auto-tag.outputs.released == 'true')",
    );
  });
});
