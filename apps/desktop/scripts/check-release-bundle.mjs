// Fails the build if a release bundle contains the mock transport or fixture data. Plain Node, no dependencies.
// No env check on purpose: Vite also reads .env files that process.env never sees, so the marker and
// fixture-id scan of the built output is the only check that catches every way a mock can get in.
import { existsSync, readdirSync, readFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { FIXTURE_ID_BODY, MOCK_TRANSPORT_MARKER } from "../src/transport/marker.mjs";

const here = dirname(fileURLToPath(import.meta.url));
// Optional dist path argument lets tests and the demo-build check point at another output.
const dist = process.argv[2] === undefined ? join(here, "..", "dist") : resolve(process.argv[2]);

function fail(message) {
  console.error(`release-bundle check: FAILED. ${message}`);
  process.exit(1);
}

if (!existsSync(dist)) {
  fail(`${dist} does not exist. Run the build first.`);
}

function scan(dir) {
  for (const entry of readdirSync(dir, { withFileTypes: true })) {
    const path = join(dir, entry.name);
    if (entry.isDirectory()) {
      scan(path);
      continue;
    }
    const content = readFileSync(path);
    if (content.includes(MOCK_TRANSPORT_MARKER)) fail(`${path} contains the mock marker.`);
    if (content.includes(FIXTURE_ID_BODY)) fail(`${path} contains fixture data.`);
  }
}

scan(dist);
console.log("release-bundle check: OK (no mock marker or fixture data in dist)");
