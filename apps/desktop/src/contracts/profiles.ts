import type { ActionKind, Effect, PolicyRuleInput } from "@sentinel/shared-types";

/**
 * A profile is a named set of rules that fills in the New contract form. It grants nothing by itself: the user still
 * reads and creates the contract, and the backend checks every rule.
 */
export type Profile = { name: string; rules: PolicyRuleInput[] };
export type Level = Profile & { hint: string };

// Stands for the folder Claude works in. A pattern can't contain braces, so one left unfilled is refused by the backend.
const FOLDER = "{folder}";

const EFFECTS: Effect[] = ["allow", "deny", "require_approval"];
const FILE_KINDS: ActionKind[] = ["file_read", "file_write", "file_delete"];
/** Also the order of the summary under the slider. */
export const KIND_TEXT: [ActionKind, string][] = [
  ["file_read", "Read files"],
  ["file_write", "Edit files"],
  ["file_delete", "Delete files"],
  ["shell_exec", "Run commands"],
  ["network_connect", "Open sites"],
];

const COMMANDS = ["git", "npm", "pnpm", "cargo"];
const SITES = ["docs.rs:443", "en.wikipedia.org:443"];
// The secret files of the built-in templates, and private keys.
const SECRET_FILES = [
  ".env",
  ".env.local",
  ".env.development",
  ".env.production",
  ".env.test",
  "*.pem",
  "*.key",
  "id_rsa*",
  "id_ed25519*",
];
// Only what makes git run other programs. On macOS a deny also binds git itself, so all of .git would stop every commit.
const GIT_FILES = [".git/config", ".git/hooks/**"];

const rule = (effect: Effect, actionKind: ActionKind, resource: string, description: string): PolicyRuleInput => ({
  effect,
  actionKind,
  resource,
  description,
  enabled: true,
});

/** `grants` leaves out a kind that the level never allows. */
function levelRules(grants: Partial<Record<ActionKind, "allow" | "require_approval">>): PolicyRuleInput[] {
  const rules: PolicyRuleInput[] = [];
  const add = (kind: ActionKind, resources: string[], text: string): void => {
    const effect = grants[kind];
    if (effect === undefined) return;
    const suffix = effect === "allow" ? "" : " after approval";
    for (const resource of resources) rules.push(rule(effect, kind, resource, text + suffix));
  };
  add("file_read", [`${FOLDER}/**`], "Read files in the folder");
  add("file_write", [`${FOLDER}/**`], "Create and edit files in the folder");
  add("file_delete", [`${FOLDER}/**`], "Delete files in the folder");
  add("shell_exec", COMMANDS, "Run this program");
  add("network_connect", SITES, "Open this site");
  for (const kind of FILE_KINDS.filter((k) => grants[k] !== undefined)) {
    if (kind !== "file_read")
      for (const file of GIT_FILES) rules.push(rule("deny", kind, `${FOLDER}/${file}`, "Never change what git runs"));
    for (const file of SECRET_FILES) rules.push(rule("deny", kind, `${FOLDER}/**/${file}`, "Never touch secret files"));
  }
  return rules;
}

const ASK = "require_approval";
/** Loosest first. Each level allows no more than the one before it; profiles.test.ts checks this. */
export const LEVELS: Level[] = [
  {
    name: "Loose",
    hint: "Claude works without asking. That includes npm, pnpm and cargo, which run other people's code.",
    rules: levelRules({ file_read: "allow", file_write: "allow", file_delete: "allow", shell_exec: "allow", network_connect: "allow" }),
  },
  {
    name: "Tensioned",
    hint: "Claude edits freely, and asks before anything riskier.",
    rules: levelRules({ file_read: "allow", file_write: "allow", file_delete: ASK, shell_exec: ASK, network_connect: ASK }),
  },
  {
    name: "Tense",
    hint: "Claude asks before every change, and opens no sites.",
    rules: levelRules({ file_read: "allow", file_write: ASK, file_delete: ASK, shell_exec: ASK }),
  },
  {
    name: "Strict",
    hint: "Claude reads, and asks before each edit.",
    rules: levelRules({ file_read: "allow", file_write: ASK }),
  },
  { name: "Lockdown", hint: "Claude can only read.", rules: levelRules({ file_read: "allow" }) },
];

/** Says which commands, sites and files the levels are about, so "Run commands" doesn't read as every command. */
export const LEVEL_NOTE = `Commands means ${COMMANDS.join(", ")}. Sites means ${SITES.map((s) => s.replace(":443", "")).join(" and ")}. Secret files like .env and private keys stay denied at every level. After you create the contract, run the Safety drill to find what is still open.`;

/** What a level's own rules say about one kind of action. */
export function grantOf(level: Profile, kind: ActionKind): "Allowed" | "Asks you" | "Denied" {
  const effect = level.rules.find((r) => r.actionKind === kind && r.effect !== "deny")?.effect;
  return effect === "allow" ? "Allowed" : effect === "require_approval" ? "Asks you" : "Denied";
}

const isFile = (r: PolicyRuleInput): boolean => FILE_KINDS.includes(r.actionKind);

/** The profile's rules for this folder. */
export const fillFolder = (rules: PolicyRuleInput[], folder: string): PolicyRuleInput[] =>
  rules.map((r) =>
    isFile(r) && r.resource.startsWith(`${FOLDER}/`) ? { ...r, resource: folder + r.resource.slice(FOLDER.length) } : r,
  );

/** The reverse, so a saved profile works in other folders. Rules for other places keep their full path. */
const forAnyFolder = (rules: PolicyRuleInput[], folder: string): PolicyRuleInput[] =>
  rules.map(({ effect, actionKind, resource, description, enabled }) => ({
    effect,
    actionKind,
    resource:
      FILE_KINDS.includes(actionKind) && resource.startsWith(`${folder}/`) ? FOLDER + resource.slice(folder.length) : resource,
    ...(description ? { description } : {}),
    enabled,
  }));

const KEY = "sentinel-profiles";
const KINDS: ActionKind[] = [...KIND_TEXT.map(([kind]) => kind), "mcp_call", "secret_access"];

const isRule = (r: unknown): r is PolicyRuleInput => {
  if (typeof r !== "object" || r === null) return false;
  const { effect, actionKind, resource, description, enabled } = r as Record<string, unknown>;
  return (
    EFFECTS.includes(effect as Effect) &&
    KINDS.includes(actionKind as ActionKind) &&
    typeof resource === "string" &&
    (description === undefined || typeof description === "string") &&
    typeof enabled === "boolean"
  );
};

// One bad rule drops the whole profile: without a lost deny rule, the rest would allow more than the user saved.
const isProfile = (p: unknown): p is Profile => {
  if (typeof p !== "object" || p === null) return false;
  const { name, rules } = p as Record<string, unknown>;
  return typeof name === "string" && Array.isArray(rules) && rules.every(isRule);
};

/** The user's own profiles, kept on this computer. Storage can be blocked or hold anything. */
export function loadProfiles(): Profile[] {
  try {
    const stored: unknown = JSON.parse(localStorage.getItem(KEY) ?? "[]");
    return Array.isArray(stored) ? stored.filter(isProfile) : [];
  } catch {
    return [];
  }
}

const store = (profiles: Profile[]): boolean => {
  try {
    localStorage.setItem(KEY, JSON.stringify(profiles));
    return true;
  } catch {
    return false;
  }
};

const same = (a: string, b: string): boolean => a.toLowerCase() === b.toLowerCase();

/** Returns why it could not save, or "" when it did. A name is never overwritten. */
export function saveProfile(name: string, rules: PolicyRuleInput[], folder: string): string {
  const wanted = name.trim();
  if (wanted === "") return "Give the profile a name.";
  if (rules.length === 0) return "Add a rule first.";
  const profiles = loadProfiles();
  if ([...LEVELS, ...profiles].some((p) => same(p.name, wanted))) return `There is already a profile named ${wanted}.`;
  return store([...profiles, { name: wanted, rules: forAnyFolder(rules, folder) }])
    ? ""
    : "This computer did not let the app save the profile.";
}

export const deleteProfile = (name: string): boolean => store(loadProfiles().filter((p) => p.name !== name));
