// Fails the build if a release bundle contains the mock transport. Plain Node, no dependencies.
import { existsSync, readdirSync, readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const MARKER = "SENTINEL_MOCK_TRANSPORT_9F3C";
const dist = join(dirname(fileURLToPath(import.meta.url)), "..", "dist");

function fail(message) {
  console.error(`release-bundle check: FAILED. ${message}`);
  process.exit(1);
}

if (process.env.VITE_SENTINEL_MOCK !== undefined) {
  fail("VITE_SENTINEL_MOCK is set. A release build must never be a mock build.");
}
if (!existsSync(dist)) {
  fail(`${dist} does not exist. Run the build first.`);
}

function scan(dir) {
  for (const entry of readdirSync(dir, { withFileTypes: true })) {
    const path = join(dir, entry.name);
    if (entry.isDirectory()) {
      scan(path);
    } else if (readFileSync(path).includes(MARKER)) {
      fail(`${path} contains the mock marker.`);
    }
  }
}

scan(dist);
console.log("release-bundle check: OK (no mock marker in dist)");
