import { useEffect, useId, useRef, useState } from "react";
import type { LocalModelState, LocalModelStatus, Transport } from "@sentinel/shared-types";
import { errorLine } from "../components/errorLine";
import { EXACT_TEXT } from "../components/exactText";
import { Icon } from "../components/Icon";
import { useReturnFocus } from "../components/useReturnFocus";
import { CloudKeys } from "./CloudKeys";
import { setTheme, THEME_TEXT, THEMES, useTheme } from "../theme";

const DEFAULT_ENDPOINT = "http://127.0.0.1:1234";
const HINT =
  "Works with LM Studio or Ollama running on this computer. Only local addresses are accepted. The local model only drafts contracts and never decides. Settings are forgotten when the app closes.";
const STATE_TEXT: Record<LocalModelState, string> = {
  disabled: "Off. Contracts are drafted without a local model.",
  not_installed: "Model not found. Check the model name, and that the model is loaded in the server.",
  unreachable: "Server not reachable. Start LM Studio or Ollama on this computer, then save and check again.",
  ready: "Ready. Runs on this computer.",
  error: "The local model could not be checked. Try again.",
};
const UNKNOWN_STATE = "Not ready. The state is not recognised.";

export function Settings({ transport }: { transport: Transport }) {
  return (
    <div className="stack">
      <Appearance />
      <LocalModel transport={transport} />
      <CloudKeys transport={transport} />
      <Shortcuts />
    </div>
  );
}

/** Turns the local model on or off. The backend checks the server and reports its state; this screen only shows it. */
function LocalModel({ transport }: { transport: Transport }) {
  const idBase = useId();
  const [enabled, setEnabled] = useState(false);
  const [endpoint, setEndpoint] = useState(DEFAULT_ENDPOINT);
  const [modelName, setModelName] = useState("");
  // Set by an edit, cleared by a save. A status that arrives after an edit leaves the typed values alone.
  const typed = useRef(false);
  const [status, setStatus] = useState<LocalModelStatus | undefined>(undefined);
  const [loadError, setLoadError] = useState("");
  const [saving, setSaving] = useState(false);
  const [saveError, setSaveError] = useState("");
  const saveRef = useReturnFocus<HTMLButtonElement>(saving);

  useEffect(() => {
    let active = true;
    transport.getLocalModelStatus({}).then(
      (current) => {
        if (!active) return;
        setStatus(current);
        if (typed.current) return;
        setEnabled(current.state !== "disabled");
        setEndpoint(current.endpoint);
        setModelName(current.modelName ?? "");
      },
      (err: unknown) => {
        if (active) setLoadError(errorLine(err));
      },
    );
    return () => {
      active = false;
    };
  }, [transport]);

  const save = async (): Promise<void> => {
    setSaving(true);
    setSaveError("");
    // Cleared first, so an earlier "Ready" is never left beside a failed save.
    setStatus(undefined);
    typed.current = false;
    try {
      const name = modelName.trim();
      const next = await transport.configureLocalModel({
        enabled,
        endpoint: endpoint.trim(),
        ...(name === "" ? {} : { modelName: name }),
      });
      setStatus(next);
      // A blank name keeps the saved one, so the form shows what the backend kept.
      if (typed.current) return;
      setEndpoint(next.endpoint);
      setModelName(next.modelName ?? "");
    } catch (err: unknown) {
      setSaveError(errorLine(err));
    } finally {
      setSaving(false);
    }
  };

  const enabledField = `${idBase}-enabled`;
  const endpointField = `${idBase}-endpoint`;
  const modelField = `${idBase}-model`;

  return (
    <section className="editor card" aria-labelledby={`${idBase}-heading`}>
      <h2 id={`${idBase}-heading`}>Local AI model</h2>
      <p className="hint">{HINT}</p>
      <div className="field field-inline">
        <input
          id={enabledField}
          type="checkbox"
          checked={enabled}
          onChange={(e) => {
            typed.current = true;
            setEnabled(e.target.checked);
          }}
        />
        <label htmlFor={enabledField}>Use a local AI model</label>
      </div>
      <div className="field">
        <label htmlFor={endpointField}>Server address</label>
        <input
          id={endpointField}
          type="text"
          {...EXACT_TEXT}
          value={endpoint}
          onChange={(e) => {
            typed.current = true;
            setEndpoint(e.target.value);
          }}
        />
      </div>
      <div className="field">
        <label htmlFor={modelField}>Model name</label>
        <input
          id={modelField}
          type="text"
          {...EXACT_TEXT}
          value={modelName}
          onChange={(e) => {
            typed.current = true;
            setModelName(e.target.value);
          }}
        />
      </div>
      <div className="editor-actions">
        <button type="button" className="button" ref={saveRef} disabled={saving} onClick={() => void save()}>
          {saving ? "Checking…" : "Save and check"}
        </button>
      </div>
      <output className="check-status">{status === undefined ? "" : (STATE_TEXT[status.state] ?? UNKNOWN_STATE)}</output>
      {loadError !== "" && (
        <p role="alert" className="notice-error">
          {loadError}
        </p>
      )}
      {saveError !== "" && (
        <p role="alert" className="notice-error">
          {saveError}
        </p>
      )}
    </section>
  );
}

function Appearance() {
  const theme = useTheme();
  return (
    <section className="editor card" aria-labelledby="appearance-heading">
      <h2 id="appearance-heading">Appearance</h2>
      <p className="hint">System follows this computer&apos;s setting. Your choice is kept on this computer.</p>
      <fieldset className="choices">
        <legend>Theme</legend>
        {THEMES.map((value) => (
          <label key={value}>
            <input type="radio" name="theme" value={value} checked={theme === value} onChange={() => setTheme(value)} />
            <Icon name={value} />
            {THEME_TEXT[value]}
          </label>
        ))}
      </fieldset>
    </section>
  );
}

function Shortcuts() {
  return (
    <section className="editor card" aria-labelledby="shortcuts-heading">
      <h2 id="shortcuts-heading">Keyboard shortcuts</h2>
      <dl className="shortcuts">
        <dt>
          <kbd>Ctrl K</kbd> or <kbd>⌘ K</kbd>
        </dt>
        <dd>Go to a screen or change the theme</dd>
        <dt>
          <kbd>Alt</kbd> and a number
        </dt>
        <dd>Open a screen: 1 is the first in the menu</dd>
      </dl>
      <p className="hint">No shortcut approves, creates, revokes or clears anything.</p>
    </section>
  );
}
