const fs = require("node:fs");

const outPath = process.argv[2] || "updater-config.json";
const pubkey = process.env.TAURI_UPDATER_PUBKEY;

if (!pubkey) {
  console.error("TAURI_UPDATER_PUBKEY is not set");
  process.exit(1);
}

const config = {
  plugins: {
    updater: {
      pubkey,
    },
  },
  build: {
    // The repo's `pnpm build` runs `check:sql`, which needs a sqlite3 CLI
    // WITH fts5. The release runners do not have one: windows-latest ships
    // no sqlite3 at all and macos-latest ships one built without fts5, so
    // the schema validation fails there and every release leg dies before
    // the bundler runs. The schema is gated on the same commit by the
    // `sql-schema` job that this build needs, so the release build only has
    // to compile the frontend.
    beforeBuildCommand: "tsc -b && vite build",
  },
};

fs.writeFileSync(outPath, JSON.stringify(config));
