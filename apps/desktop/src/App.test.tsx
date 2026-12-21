// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import type { AppStatus, SecurityContract, Transport } from "@sentinel/shared-types";
import { afterEach, describe, expect, it, vi } from "vitest";
import appStatusFixtures from "../../../tests/fixtures/AppStatus.json";
import { App, SECTIONS } from "./App";
import { expectNoAxeViolations } from "./test/axe";

afterEach(cleanup);

const mockStatus = (appStatusFixtures as AppStatus[])[0];
// Only getAppStatus is needed for the shell; the Contracts test below adds listContracts.
const transportWith = (getAppStatus: () => Promise<AppStatus>, extra: Partial<Transport> = {}): Transport =>
  ({ getAppStatus, ...extra }) as unknown as Transport;
const mockTransport = transportWith(async () => mockStatus);
const realTransport = transportWith(async () => ({ ...mockStatus, provenance: "real" }));
const failingTransport = transportWith(() => Promise.reject({ code: "transport_unavailable", message: "down" }));

describe("App shell", () => {
  it("puts the skip link first and points it at #main", async () => {
    render(<App transport={mockTransport} />);
    await screen.findByText("Mock data", { selector: ".badge" });

    const skip = screen.getByRole("link", { name: "Skip to main content" });
    const firstFocusable = document.querySelector<HTMLElement>(
      'a[href], button, input, select, textarea, [tabindex]:not([tabindex="-1"])',
    );
    expect(firstFocusable).toBe(skip);
    expect(skip.getAttribute("href")).toBe("#main");
    expect(document.getElementById("main")?.tagName).toBe("MAIN");
  });

  it("has header, navigation and main landmarks", async () => {
    render(<App transport={mockTransport} />);
    await screen.findByText("Mock data", { selector: ".badge" });
    expect(screen.getByRole("banner")).toBeTruthy();
    expect(screen.getByRole("navigation", { name: "Sections" })).toBeTruthy();
    expect(screen.getByRole("main")).toBeTruthy();
  });

  it("lists all seven sections in order", async () => {
    render(<App transport={mockTransport} />);
    await screen.findByText("Mock data", { selector: ".badge" });
    const nav = screen.getByRole("navigation", { name: "Sections" });
    expect(within(nav).getAllByRole("button").map((b) => b.textContent)).toEqual([
      "Status",
      "Contracts",
      "Approvals",
      "Live Lens",
      "Sessions",
      "Evidence",
      "Settings",
    ]);
    expect(SECTIONS).toHaveLength(7);
  });

  it("switches section on activation, marks it current and moves focus to its heading", async () => {
    render(<App transport={mockTransport} />);
    await screen.findByText("Mock data", { selector: ".badge" });

    // Live Lens is still a placeholder; Approvals is built and needs listApprovals (covered below).
    const liveLens = screen.getByRole("button", { name: "Live Lens" });
    fireEvent.click(liveLens);

    expect(liveLens.getAttribute("aria-current")).toBe("page");
    expect(screen.getByRole("button", { name: "Status" }).getAttribute("aria-current")).toBeNull();
    const heading = screen.getByRole("heading", { level: 1, name: "Live Lens" });
    expect(within(screen.getByRole("main")).getByText("Not built yet.")).toBeTruthy();
    expect(document.activeElement).toBe(heading);
  });

  it("shows the mock banner and the demo title for mock provenance", async () => {
    render(<App transport={mockTransport} />);
    await screen.findByText("Mock data", { selector: ".badge" });
    expect(screen.getByRole("status").textContent).toBe("Demo mode: mock data. This is not real protection.");
    expect(document.title).toBe("SENTINEL (DEMO: mock data)");
  });

  it("shows real data with a neutral badge", async () => {
    render(<App transport={realTransport} />);
    await screen.findByText("Real data", { selector: ".badge" });
    expect(screen.getByText("Real data").className).toBe("badge badge-real");
  });

  it("shows the error code in an alert when the backend is unavailable", async () => {
    render(<App transport={failingTransport} />);
    const alert = await screen.findByRole("alert");
    expect(alert.textContent).toBe("Error: transport_unavailable");
  });

  it("passes an axe check on the shell", async () => {
    const { container } = render(<App transport={mockTransport} />);
    await screen.findByText("Mock data", { selector: ".badge" });
    await expectNoAxeViolations(container);
  });

  it("gives the injected transport to the Contracts section", async () => {
    const listContracts = vi.fn(async () => [] as SecurityContract[]);
    render(<App transport={transportWith(async () => mockStatus, { listContracts })} />);
    await screen.findByText("Mock data", { selector: ".badge" });
    fireEvent.click(screen.getByRole("button", { name: "Contracts" }));
    expect(await screen.findByText("No contracts yet.")).toBeTruthy();
    expect(listContracts).toHaveBeenCalledWith({});
  });

  it("gives the injected transport to the Approvals section", async () => {
    const listApprovals = vi.fn(async () => []);
    render(<App transport={transportWith(async () => mockStatus, { listApprovals })} />);
    await screen.findByText("Mock data", { selector: ".badge" });
    fireEvent.click(screen.getByRole("button", { name: "Approvals" }));
    expect(await screen.findByText("No approval requests.")).toBeTruthy();
    expect(listApprovals).toHaveBeenCalledWith({});
    expect(screen.queryByText("Not built yet.")).toBeNull();
  });
});
