import { useEffect, useRef, useState } from "react";
import type { AppStatus, Transport } from "@sentinel/shared-types";
import { ProvenanceBadge } from "./components/ProvenanceBadge";
import { Approvals } from "./screens/Approvals";
import { Contracts } from "./screens/Contracts";
import { Evidence } from "./screens/Evidence";
import { createTransport, isMockMode } from "./transport";

export const SECTIONS = ["Status", "Contracts", "Approvals", "Live Lens", "Sessions", "Evidence", "Settings"] as const;
type Section = (typeof SECTIONS)[number];

type Load = { state: "loading" } | { state: "ready"; status: AppStatus } | { state: "error"; code: string };

const DEMO_TITLE = "SENTINEL (DEMO: mock data)";
const MOCK_BANNER = "Demo mode: mock data. This is not real protection.";

const errorCode = (err: unknown): string =>
  typeof err === "object" && err !== null && "code" in err ? String(err.code) : "internal";

export function App({ transport: injected }: { transport?: Transport }) {
  const [section, setSection] = useState<Section>("Status");
  const [load, setLoad] = useState<Load>({ state: "loading" });
  const [transport, setTransport] = useState<Transport | undefined>(injected);
  const headingRef = useRef<HTMLHeadingElement>(null);

  useEffect(() => {
    let active = true;
    (async () => {
      try {
        const resolved = injected ?? (await createTransport());
        if (!active) return;
        setTransport(resolved);
        const status = await resolved.getAppStatus({});
        if (active) setLoad({ state: "ready", status });
      } catch (err: unknown) {
        if (active) setLoad({ state: "error", code: errorCode(err) });
      }
    })();
    return () => {
      active = false;
    };
  }, [injected]);

  const status = load.state === "ready" ? load.status : undefined;
  const showMock = isMockMode() || (status !== undefined && status.provenance !== "real");

  useEffect(() => {
    document.title = showMock ? DEMO_TITLE : "SENTINEL";
  }, [showMock]);

  const select = (name: Section) => {
    setSection(name);
    headingRef.current?.focus();
  };

  return (
    <div className="shell">
      <a className="skip-link" href="#main">
        Skip to main content
      </a>
      {showMock && (
        <output className="mock-banner">
          {MOCK_BANNER}
        </output>
      )}
      <header className="app-header">
        <span className="app-name">SENTINEL</span>
        {load.state === "loading" && <span className="muted">Loading…</span>}
        {load.state === "error" && <p role="alert">Error: {load.code}</p>}
        {status !== undefined && (
          <>
            <ProvenanceBadge provenance={status.provenance} />
            <span className="muted">
              Backend {status.backendVersion}, platform {status.platform}
            </span>
          </>
        )}
      </header>
      <div className="body">
        <nav aria-label="Sections">
          <ul className="nav-list">
            {SECTIONS.map((name) => (
              <li key={name}>
                <button
                  type="button"
                  aria-current={name === section ? "page" : undefined}
                  onClick={() => select(name)}
                >
                  {name}
                </button>
              </li>
            ))}
          </ul>
        </nav>
        <main id="main" tabIndex={-1}>
          <h1 ref={headingRef} tabIndex={-1}>
            {section}
          </h1>
          {section !== "Contracts" && section !== "Approvals" && section !== "Evidence" && <p>Not built yet.</p>}
          {section === "Contracts" && (transport !== undefined ? (
              <Contracts transport={transport} />
            ) : load.state === "error" ? (
              <p>Error: {load.code}</p>
            ) : (
              <p>Loading…</p>
            ))}
          {section === "Approvals" && (transport !== undefined ? (
              <Approvals transport={transport} />
            ) : load.state === "error" ? (
              <p>Error: {load.code}</p>
            ) : (
              <p>Loading…</p>
            ))}
          {section === "Evidence" && (transport !== undefined ? (
              <Evidence transport={transport} />
            ) : load.state === "error" ? (
              <p>Error: {load.code}</p>
            ) : (
              <p>Loading…</p>
            ))}
        </main>
      </div>
    </div>
  );
}
