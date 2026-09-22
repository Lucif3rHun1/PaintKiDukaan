/**
 * ESLint config for PaintKiDukaan. Run with `pnpm lint`.
 *
 * eslintrc (not flat) format — pinned to eslint 8.x in devDependencies.
 *
 * @type {import('eslint').Linter.Config}
 */
module.exports = {
  root: true,
  parser: "@typescript-eslint/parser",
  extends: ["eslint:recommended"],
  env: { browser: true, es2022: true, node: true },
  parserOptions: { ecmaVersion: 2022, sourceType: "module" },
  rules: {
    // tsc already does undefined-symbol resolution, and it understands TS types
    // and globals that eslint:recommended does not. Off to avoid false positives.
    "no-undef": "off",

    // Same reason: the base rule cannot see TS type positions, so it reports
    // every type-only import and every `interface` member as unused (223 false
    // positives at 0.3.3). tsconfig has noUnusedLocals/noUnusedParameters for
    // the real thing. Off until @typescript-eslint/eslint-plugin is installed.
    "no-unused-vars": "off",

    // Guard: ban raw queryClient.invalidateQueries(...) calls outside the
    // src/lib/query/ helper. The umbrella "use the helper instead" message is
    // enforced; the override below exempts the helper itself.
    //
    // Matches any `something.invalidateQueries(...)` CallExpression. The
    // selector uses the property-name form, so computed access
    // (obj["invalidateQueries"]()) is intentionally not matched.
    "no-restricted-syntax": [
      "error",
      {
        selector: "CallExpression[callee.property.name='invalidateQueries']",
        message:
          "Use invalidateList(qc, endpoint) or invalidateListMetrics(qc, endpoint) from src/lib/query/invalidateList.ts instead of raw invalidateQueries",
      },
    ],
  },
  overrides: [
    {
      // Helper file calls invalidateQueries internally — exempt by design.
      files: ["src/lib/query/invalidateList.ts"],
      rules: { "no-restricted-syntax": "off" },
    },
  ],
};
