// Plain .mjs so the TypeScript project (no Node types) does not compile it.
import { spawnSync } from "node:child_process";
import { mkdirSync, mkdtempSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { describe, expect, it } from "vitest";
import { FIXTURE_ID_BODY, MOCK_TRANSPORT_MARKER } from "../src/transport/marker.mjs";
import { MockTransport } from "../src/transport/mock.ts";

const script = join(import.meta.dirname, "check-release-bundle.mjs");

/** Runs the real check script against a dist holding one file with the given content. */
function check(content) {
  const dist = mkdtempSync(join(tmpdir(), "sentinel-dist-"));
  mkdirSync(join(dist, "assets"));
  writeFileSync(join(dist, "assets", "app.js"), content);
  return spawnSync("node", [script, dist]).status;
}

describe("release bundle check", () => {
  it("scans for the same marker the mock exposes", () => {
    expect(new MockTransport().marker).toBe(MOCK_TRANSPORT_MARKER);
    expect(check(`x="${MOCK_TRANSPORT_MARKER}"`)).toBe(1);
  });

  it("fails on fixture data and passes on a clean bundle", () => {
    expect(check(`id:"agt_${FIXTURE_ID_BODY}AGT001"`)).toBe(1);
    expect(check("console.log('clean')")).toBe(0);
  });

  it("fails when dist does not exist", () => {
    expect(spawnSync("node", [script, join(tmpdir(), "sentinel-no-such-dist")]).status).toBe(1);
  });
});
