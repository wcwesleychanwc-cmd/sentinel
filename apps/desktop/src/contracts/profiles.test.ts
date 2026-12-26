// @vitest-environment jsdom
import type { PolicyRuleInput } from "@sentinel/shared-types";
import { afterEach, describe, expect, it, vi } from "vitest";
import { deleteProfile, fillFolder, grantOf, KIND_TEXT, LEVELS, loadProfiles, saveProfile } from "./profiles";

afterEach(() => {
  vi.restoreAllMocks();
  localStorage.clear();
});

const RANK = { Denied: 0, "Asks you": 1, Allowed: 2 };
const id = (r: PolicyRuleInput): string => `${r.actionKind} ${r.resource}`;
const allowRule: PolicyRuleInput = { effect: "allow", actionKind: "file_read", resource: "/ws/a/src/**", enabled: true };

describe("safety levels", () => {
  it("each level allows less than the one before it, and never something new", () => {
    expect(LEVELS.map((l) => l.name)).toEqual(["Loose", "Tensioned", "Tense", "Strict", "Lockdown"]);
    for (let i = 1; i < LEVELS.length; i++) {
      const [looser, stricter] = [LEVELS[i - 1]!, LEVELS[i]!];
      const rank = (level: typeof looser): number[] => KIND_TEXT.map(([kind]) => RANK[grantOf(level, kind)]);
      const [a, b] = [rank(looser), rank(stricter)];
      expect(b.every((r, k) => r <= a[k]!), stricter.name).toBe(true);
      expect(b, stricter.name).not.toEqual(a);
      const granted = looser.rules.filter((r) => r.effect !== "deny").map(id);
      for (const rule of stricter.rules.filter((r) => r.effect !== "deny")) expect(granted).toContain(id(rule));
    }
  });

  it("every level denies secret files and keys for each file action it opens, and what git runs for changes", () => {
    for (const level of LEVELS) {
      for (const { actionKind } of level.rules.filter((r) => r.effect !== "deny" && r.actionKind.startsWith("file_"))) {
        const denied = level.rules.filter((r) => r.effect === "deny" && r.actionKind === actionKind).map((r) => r.resource);
        for (const file of [".env", "*.pem", "id_rsa*"]) expect(denied).toContain(`{folder}/**/${file}`);
        if (actionKind === "file_read") continue;
        expect(denied).toEqual(expect.arrayContaining(["{folder}/.git/config", "{folder}/.git/hooks/**"]));
        // Denying all of .git stops git itself on macOS, so an approved commit would fail.
        expect(denied).not.toContain("{folder}/.git/**");
      }
    }
  });

  it("fills in the folder in every file rule and leaves no placeholder", () => {
    for (const level of LEVELS) {
      const rules = fillFolder(level.rules, "/ws/a");
      expect(JSON.stringify(rules)).not.toContain("{folder}");
      for (const rule of rules.filter((r) => r.actionKind.startsWith("file_"))) expect(rule.resource).toMatch(/^\/ws\/a\//);
    }
  });
});

describe("own profiles", () => {
  it("moves a saved profile to another folder and keeps other paths as they are", () => {
    const other: PolicyRuleInput = { ...allowRule, resource: "/ws/ab/x", enabled: false };
    expect(saveProfile("  Mine ", [allowRule, other], "/ws/a")).toBe("");
    const [profile] = loadProfiles();
    expect(profile?.name).toBe("Mine");
    expect(fillFolder(profile!.rules, "/ws/b")).toEqual([{ ...allowRule, resource: "/ws/b/src/**" }, other]);
  });

  it("refuses an empty name, no rules and a taken name, also a level's", () => {
    expect(saveProfile(" ", [allowRule], "/ws/a")).toBe("Give the profile a name.");
    expect(saveProfile("Mine", [], "/ws/a")).toBe("Add a rule first.");
    expect(saveProfile("tense", [allowRule], "/ws/a")).toBe("There is already a profile named tense.");
    expect(saveProfile("Mine", [allowRule], "/ws/a")).toBe("");
    expect(saveProfile("mine", [allowRule], "/ws/a")).toBe("There is already a profile named mine.");
    expect(loadProfiles()).toHaveLength(1);
  });

  it("drops a whole profile when one rule is broken, so a lost deny rule never loosens it", () => {
    const good = { name: "Good", rules: [allowRule] };
    const bad = { name: "Bad", rules: [allowRule, { ...allowRule, effect: "block" }] };
    localStorage.setItem("sentinel-profiles", JSON.stringify([bad, good, null, { name: "No rules" }]));
    expect(loadProfiles()).toEqual([good]);
    for (const junk of ["{", "{}", "null"]) {
      localStorage.setItem("sentinel-profiles", junk);
      expect(loadProfiles()).toEqual([]);
    }
  });

  it("deletes by name, and says so when storage is blocked", () => {
    saveProfile("Mine", [allowRule], "/ws/a");
    expect(deleteProfile("Mine")).toBe(true);
    expect(loadProfiles()).toEqual([]);
    vi.spyOn(Storage.prototype, "setItem").mockImplementation(() => {
      throw new Error("blocked");
    });
    expect(saveProfile("Mine", [allowRule], "/ws/a")).toBe("This computer did not let the app save the profile.");
    expect(deleteProfile("Mine")).toBe(false);
  });
});
