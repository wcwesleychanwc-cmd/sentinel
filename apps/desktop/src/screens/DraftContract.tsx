import { useEffect, useId, useRef, useState } from "react";
import type {
  Agent,
  AiAccountStatus,
  CloudModelStatus,
  CloudProvider,
  LocalModelStatus,
  PolicyRule,
  SecurityContract,
  Transport,
} from "@sentinel/shared-types";
import { BlastRadiusSection, type BlastRadiusEntry } from "../components/BlastRadius";
import { ConfirmControl } from "../components/ConfirmControl";
import { errorLine } from "../components/errorLine";
import { ProvenanceBadge } from "../components/ProvenanceBadge";
import { COMPANY } from "../contracts/company";
import { REPLACE_CONSEQUENCE } from "../contracts/consequence";
import { acceptProposal, generateProposal } from "../contracts/proposal";
import { SOURCE_TEXT } from "../contracts/sourceText";

type Account = "claude_code" | "codex" | "antigravity";
type Engine = Account | `cloud:${CloudProvider}` | "local_model" | "template";
const ACCOUNT_NAME: Record<Account, string> = {
  claude_code: "Claude Code",
  codex: "Codex",
  antigravity: "Google Antigravity",
};
// The signed-in tools come first: they are the main way. API keys, when turned on, go between them and these.
const ACCOUNTS: { id: Engine; label: string }[] = [
  { id: "claude_code", label: "Claude Code" },
  { id: "codex", label: "Codex" },
  { id: "antigravity", label: "Google Antigravity (not tested yet)" },
];
const OTHERS: { id: Engine; label: string }[] = [
  { id: "local_model", label: "Local model" },
  { id: "template", label: "Built-in template (no AI)" },
];
// The account engines send the task and workspace path, so they ask for consent here. API keys ask in Settings.
const CONSENT: Partial<Record<Engine, { label: string; hint: string }>> = {
  claude_code: {
    label: "Send this task description and the workspace path to Anthropic (Claude Code)",
    hint: "Asked for every draft.",
  },
  codex: {
    label: "Send this task description and the workspace path to OpenAI (Codex)",
    hint: "Asked for every draft. Codex also sends your own global AGENTS.md.",
  },
  antigravity: {
    label: "Send this task description and the workspace path to Google (Google Antigravity)",
    hint: "Asked for every draft. Antigravity keeps its own record of the conversation, and your own Antigravity hooks and plugins still run.",
  },
};
const CHECK_FAILED = "Could not check. Try again.";
const DRAFTING = "Drafting. This usually takes a few seconds and can take up to 90.";
const NO_RULES = "This draft has no rules, so everything would be denied.";
const nextStep = (ruleCount: number): string =>
  ruleCount === 0
    ? "Next: this draft has no rules, so creating it would deny everything."
    : `Next: check the ${ruleCount} ${ruleCount === 1 ? "rule" : "rules"} below, then create the contract to start using it.`;

type Probe<T> = { state: "loading" } | { state: "done"; value: T } | { state: "failed" };
type Readiness = { state: "checking" | "ready" | "blocked"; text: string };
type AgentsLoad = { state: "loading" } | { state: "ready"; agents: Agent[] } | { state: "error"; text: string };

/** Fail closed: only "ready" can be chosen. Unknown states and failed checks are blocked and say why. */
function readiness(
  engine: Engine,
  accounts: Probe<AiAccountStatus[]>,
  local: Probe<LocalModelStatus>,
  cloud: Probe<CloudModelStatus[]>,
): Readiness {
  if (engine === "template") return { state: "ready", text: "Makes a simple starting point without AI." };
  if (engine === "local_model") {
    if (local.state === "loading") return { state: "checking", text: "Checking…" };
    if (local.state === "failed") return { state: "blocked", text: CHECK_FAILED };
    if (local.value.state !== "ready") return { state: "blocked", text: "Not set up. Go to Settings to turn it on." };
    return {
      state: "ready",
      text: local.value.modelName
        ? `Ready: ${local.value.modelName}. Runs on this computer.`
        : "Ready. Runs on this computer.",
    };
  }
  if (engine.startsWith("cloud:")) {
    if (cloud.state === "loading") return { state: "checking", text: "Checking…" };
    const status = cloud.state === "done" ? cloud.value.find((s) => `cloud:${s.provider}` === engine) : undefined;
    if (status?.state === "ready") {
      return {
        state: "ready",
        text: `Ready. Sends the task description to ${COMPANY[status.provider]} with your API key and may cost money.`,
      };
    }
    if (status?.state === "unreachable") return { state: "blocked", text: "The provider could not be reached." };
    return { state: "blocked", text: "The key was refused or could not be checked. Go to Settings." };
  }
  if (accounts.state === "loading") return { state: "checking", text: "Checking…" };
  if (accounts.state === "failed") return { state: "blocked", text: CHECK_FAILED };
  const name = ACCOUNT_NAME[engine as Account];
  switch (accounts.value.find((account) => account.provider === engine)?.state) {
    case "ready":
      return { state: "ready", text: "Ready. Uses your existing sign-in." };
    case "signed_out":
      return { state: "blocked", text: `Not signed in. Sign in inside ${name}, then check again.` };
    case "not_installed":
      if (engine === "antigravity") {
        return { state: "blocked", text: "Not installed. Install the agy command line tool and sign in, then check again." };
      }
      return { state: "blocked", text: `Not installed. Install and sign in to ${name}, then check again.` };
    default:
      return { state: "blocked", text: CHECK_FAILED };
  }
}

// A missing source counts as a template, so a suggestion is never called an AI one without a source to say so.
const headingFor = (c: SecurityContract): string =>
  `${c.proposalSource === undefined || c.proposalSource === "template" ? "Template" : "AI"} suggestion: ${c.name}`;

/** Drafts a contract with an AI tool or a template. The result is a proposal only: it is created by a second, confirmed step. */
export function DraftContract({
  transport,
  visible = true,
  onCreated,
  onCancel,
}: {
  transport: Transport;
  /** False while the screen is kept mounted but hidden: no checks run and nothing takes focus. */
  visible?: boolean;
  onCreated: (contract: SecurityContract) => void;
  onCancel: () => void;
}) {
  const idBase = useId();
  const [agents, setAgents] = useState<AgentsLoad>({ state: "loading" });
  const [agentId, setAgentId] = useState("");
  const [task, setTask] = useState("");
  const [accounts, setAccounts] = useState<Probe<AiAccountStatus[]>>({ state: "loading" });
  const [local, setLocal] = useState<Probe<LocalModelStatus>>({ state: "loading" });
  const [cloud, setCloud] = useState<Probe<CloudModelStatus[]>>({ state: "loading" });
  const [round, setRound] = useState(0);
  const [selected, setSelected] = useState<Engine | null>(null);
  const [consented, setConsented] = useState(false);
  const [drafting, setDrafting] = useState(false);
  // State lags a second click; the ref stops a double submit before React re-renders.
  const draftingRef = useRef(false);
  const [draftError, setDraftError] = useState("");
  const [proposal, setProposal] = useState<SecurityContract | undefined>(undefined);
  const [creating, setCreating] = useState(false);
  const [createError, setCreateError] = useState("");
  const [blastCache] = useState(() => new Map<string, BlastRadiusEntry>());
  const headingRef = useRef<HTMLHeadingElement>(null);
  const draftErrorRef = useRef<HTMLParagraphElement>(null);

  useEffect(() => {
    let active = true;
    transport.listAgents({}).then(
      (list) => {
        if (!active) return;
        setAgents({ state: "ready", agents: list });
        // Preselect the first agent, as the contract editor does.
        setAgentId((id) => (id === "" && list[0] !== undefined ? list[0].id : id));
      },
      (err: unknown) => {
        if (active) setAgents({ state: "error", text: errorLine(err) });
      },
    );
    return () => {
      active = false;
    };
  }, [transport]);

  // The two checks are independent, so a failed or slow one leaves the other's engines usable. They run again
  // when the screen is shown again, so a sign-in or a local model turned on in Settings is picked up.
  useEffect(() => {
    if (!visible) return;
    let active = true;
    transport.listAiAccounts({}).then(
      (list) => {
        if (active) setAccounts({ state: "done", value: list });
      },
      () => {
        if (active) setAccounts({ state: "failed" });
      },
    );
    return () => {
      active = false;
    };
  }, [transport, round, visible]);

  useEffect(() => {
    if (!visible) return;
    let active = true;
    transport.getLocalModelStatus({}).then(
      (status) => {
        if (active) setLocal({ state: "done", value: status });
      },
      () => {
        if (active) setLocal({ state: "failed" });
      },
    );
    return () => {
      active = false;
    };
  }, [transport, round, visible]);

  useEffect(() => {
    if (!visible) return;
    let active = true;
    transport.getCloudModelStatus({}).then(
      (list) => {
        if (active) setCloud({ state: "done", value: list });
      },
      () => {
        if (active) setCloud({ state: "failed" });
      },
    );
    return () => {
      active = false;
    };
  }, [transport, round, visible]);

  // Consent is asked again for each engine, so it never carries over from another choice.
  const choose = (engine: Engine | null): void => {
    setSelected(engine);
    setConsented(false);
  };

  const checkAgain = (): void => {
    setAccounts({ state: "loading" });
    setLocal({ state: "loading" });
    setCloud({ state: "loading" });
    setRound((n) => n + 1);
  };

  const selectedReadiness = selected === null ? undefined : readiness(selected, accounts, local, cloud);
  const engineReady = selectedReadiness?.state === "ready";
  // A re-check can make the chosen engine unusable. Drop it during render, so it is never left ticked.
  if (selectedReadiness?.state === "blocked") choose(null);

  // Listed only when the user saved a key and turned the provider on.
  const apiKeys: { id: Engine; label: string }[] =
    cloud.state === "done"
      ? cloud.value
          .filter((s) => s.keyConfigured && s.consentedAt !== undefined && s.state !== "disabled")
          .map((s) => ({
            id: `cloud:${s.provider}`,
            label: `API key: ${COMPANY[s.provider]} (not tested with the live service yet)`,
          }))
      : [];
  const engines = [...ACCOUNTS, ...apiKeys, ...OTHERS];

  const consentText = selected === null ? undefined : CONSENT[selected];
  const canDraft =
    agentId !== "" &&
    task.trim() !== "" &&
    selected !== null &&
    engineReady &&
    (consentText === undefined || consented) &&
    !drafting &&
    !creating;

  const draft = async (): Promise<void> => {
    if (!canDraft || draftingRef.current || selected === null) return;
    draftingRef.current = true;
    setDrafting(true);
    setProposal(undefined);
    setDraftError("");
    setCreateError("");
    const result = await generateProposal(transport, {
      agentId,
      intent: task,
      ...(selected.startsWith("cloud:")
        ? { engine: "cloud_model", cloudProvider: selected.slice("cloud:".length) as CloudProvider }
        : { engine: selected as Account | "local_model" | "template" }),
      consentToSendIntent: consentText !== undefined && consented,
    });
    draftingRef.current = false;
    setDrafting(false);
    // Consent covers one request only, whatever the answer.
    setConsented(false);
    if (result.ok) setProposal(result.proposal);
    else setDraftError(`Error: ${result.code}: ${result.message}`);
  };

  // Read by the focus effect below. Visibility is not a dependency there, so showing the section again never moves focus.
  const visibleRef = useRef(visible);
  useEffect(() => {
    visibleRef.current = visible;
  }, [visible]);

  // A draft that finishes while the section is hidden must not pull focus there.
  useEffect(() => {
    if (proposal !== undefined && visibleRef.current) headingRef.current?.focus();
  }, [proposal]);

  // The Draft button stays disabled after a failure until consent is given again, so the error takes the focus it lost.
  useEffect(() => {
    if (draftError !== "" && visibleRef.current) draftErrorRef.current?.focus();
  }, [draftError]);

  const create = async (suggestion: SecurityContract): Promise<void> => {
    setCreating(true);
    setCreateError("");
    const result = await acceptProposal(transport, suggestion, true);
    if (result.ok) {
      // The parent unmounts this screen here, so nothing below runs after success.
      onCreated(result.contract);
      return;
    }
    setCreating(false);
    setCreateError(`Error: ${result.code}: ${result.message}`);
  };

  const agentsReady = agents.state === "ready" && agents.agents.length > 0;
  const agentField = `${idBase}-agent`;
  const taskField = `${idBase}-task`;
  const taskHint = `${taskField}-hint`;
  const consentField = `${idBase}-consent`;
  const consentHint = `${consentField}-hint`;
  const draftMissingId = `${idBase}-draft-missing`;

  // Names the first missing item in form order, so a disabled Draft button always says why.
  const missing = (): string | undefined => {
    if (canDraft || drafting || creating) return undefined;
    if (agents.state === "loading") return "Wait for the agent list to load.";
    if (!agentsReady) return "No agent is available to draft with.";
    if (task.trim() === "") return "Describe the task first.";
    if (selected === null) return "Choose who drafts it.";
    if (!engineReady) return "Wait for the check to finish.";
    return "Tick the consent box to draft.";
  };
  const draftMissing = missing();

  return (
    <section className="editor" aria-labelledby={`${idBase}-heading`}>
      <h2 id={`${idBase}-heading`}>Draft with AI</h2>

      <div className="field">
        <label htmlFor={agentField}>Agent</label>
        <select
          id={agentField}
          value={agentId}
          disabled={!agentsReady || drafting}
          onChange={(e) => setAgentId(e.target.value)}
        >
          {agents.state === "loading" && <option value="">Loading agents…</option>}
          {agents.state === "ready" &&
            agents.agents.map((agent) => (
              <option key={agent.id} value={agent.id}>
                {agent.displayName}
              </option>
            ))}
        </select>
        {agents.state === "error" && (
          <p role="alert" className="field-error">
            {agents.text}
          </p>
        )}
        {agents.state === "ready" && agents.agents.length === 0 && <p className="muted">No agents registered.</p>}
      </div>

      <div className="field">
        <label htmlFor={taskField}>Describe the task</label>
        <textarea
          id={taskField}
          rows={4}
          maxLength={4000}
          value={task}
          disabled={drafting}
          aria-describedby={taskHint}
          onChange={(e) => setTask(e.target.value)}
        />
        <p id={taskHint} className="hint">
          Say what the agent should be allowed to do. SENTINEL never logs this text.
        </p>
      </div>

      <fieldset className="rule">
        <legend>Who drafts it</legend>
        {engines.map(({ id, label }) => {
          const status = readiness(id, accounts, local, cloud);
          const engineField = `${idBase}-engine-${id}`;
          const statusId = `${engineField}-status`;
          return (
            <div key={id} className="field">
              <div className="field field-inline">
                <input
                  id={engineField}
                  type="radio"
                  name={`${idBase}-engine`}
                  value={id}
                  checked={selected === id}
                  disabled={status.state !== "ready" || drafting}
                  aria-describedby={statusId}
                  onChange={() => choose(id)}
                />
                <label htmlFor={engineField}>{label}</label>
              </div>
              <p id={statusId} className="hint">
                {status.text}
              </p>
            </div>
          );
        })}
        {cloud.state === "failed" && <p className="hint">API keys could not be checked.</p>}
      </fieldset>
      <div className="editor-actions">
        <button type="button" className="button" disabled={drafting} onClick={checkAgain}>
          Check again
        </button>
      </div>

      {consentText !== undefined && (
        <div className="field">
          <div className="field field-inline">
            <input
              id={consentField}
              type="checkbox"
              checked={consented}
              disabled={drafting}
              aria-describedby={consentHint}
              onChange={(e) => setConsented(e.target.checked)}
            />
            <label htmlFor={consentField}>{consentText.label}</label>
          </div>
          <p id={consentHint} className="hint">
            {consentText.hint}
          </p>
        </div>
      )}

      <output className="check-status">{drafting ? DRAFTING : ""}</output>
      {draftMissing !== undefined && (
        <p id={draftMissingId} className="hint">
          {draftMissing}
        </p>
      )}
      <div className="editor-actions">
        <button
          type="button"
          className="button"
          disabled={!canDraft}
          aria-describedby={draftMissing === undefined ? undefined : draftMissingId}
          onClick={() => void draft()}
        >
          {drafting ? "Drafting…" : "Draft contract"}
        </button>
        <button type="button" className="button" onClick={onCancel}>
          Cancel
        </button>
      </div>
      {draftError !== "" && (
        <p role="alert" className="notice-error" ref={draftErrorRef} tabIndex={-1}>
          {draftError}
        </p>
      )}

      {proposal !== undefined && (
        <div className="contract">
          <h3 ref={headingRef} tabIndex={-1}>
            {headingFor(proposal)}
          </h3>
          <p className="contract-meta">
            <span className="status status-proposed">Proposed — not authorized</span>{" "}
            <ProvenanceBadge provenance={proposal.provenance} />
            <span className="muted"> Source: {SOURCE_TEXT[proposal.proposalSource ?? "template"]}</span>
          </p>
          <p className="muted">This is a suggestion. It protects nothing and allows nothing until you create the contract.</p>
          {proposal.intent && <p>Drafted from this task: {proposal.intent}</p>}
          <p>{nextStep(proposal.rules.length)}</p>
          <ConfirmControl
            label="Create contract…"
            busyLabel="Creating…"
            title="Create and activate this contract?"
            consequence={`${REPLACE_CONSEQUENCE} Check every rule first: the draft may be wrong.`}
            confirmLabel="Create"
            busy={creating}
            onConfirm={() => create(proposal)}
          />
          {createError !== "" && (
            <p role="alert" className="notice-error">
              {createError}
            </p>
          )}
          {proposal.rules.length === 0 ? (
            <p>{NO_RULES}</p>
          ) : (
            <ul className="rule-list">
              {proposal.rules.map((rule: PolicyRule) => (
                <li key={rule.id}>
                  <span>
                    Effect: <code>{rule.effect}</code>, action: <code>{rule.actionKind}</code>, resource:{" "}
                    <code>{rule.resource}</code>, {rule.enabled ? "enabled" : "disabled"}
                  </span>
                  {rule.description !== undefined && <span className="muted">{rule.description}</span>}
                </li>
              ))}
            </ul>
          )}
          <BlastRadiusSection transport={transport} contract={proposal} cache={blastCache} revision={0} />
        </div>
      )}
    </section>
  );
}
