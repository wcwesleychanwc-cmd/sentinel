import { useEffect, useRef, useState } from "react";
import type { AppStatus } from "@sentinel/shared-types";
import { ProvenanceBadge } from "./components/ProvenanceBadge";
import { createTransport, isMockMode } from "./transport";

export const SECTIONS = ["Status", "Contracts", "Approvals", "Live Lens", "Sessions", "Evidence", "Settings"] as const;
type Section = (typeof SECTIONS)[number];

type Load = { state: "loading" } | { state: "ready"; status: AppStatus } | { state: "error"; code: string };

const DEMO_TITLE = "SENTINEL (DEMO: mock data)";
const MOCK_BANNER = "Demo mode: mock data. This is not real protection.";

const loadAppStatus = async (): Promise<AppStatus> => (await createTransport()).getAppStatus({});

const errorCode = (err: unknown): string =>
  typeof err === "object" && err !== null && "code" in err ? String(err.code) : "internal";

export function App({ loadStatus = loadAppStatus }: { loadStatus?: () => Promise<AppStatus> }) {
  const [section, setSection] = useState<Section>("Status");
  const [load, setLoad] = useState<Load>({ state: "loading" });
  const headingRef = useRef<HTMLHeadingElement>(null);

  useEffect(() => {
    let active = true;
    loadStatus().then(
      (status) => {
        if (active) setLoad({ state: "ready", status });
      },
      (err: unknown) => {
        if (active) setLoad({ state: "error", code: errorCode(err) });
      },
    );
    return () => {
      active = false;
    };
  }, [loadStatus]);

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
        <div className="mock-banner" role="status">
          {MOCK_BANNER}
        </div>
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
          <p>Not built yet.</p>
        </main>
      </div>
    </div>
  );
}
