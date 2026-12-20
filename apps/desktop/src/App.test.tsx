// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import type { AppStatus } from "@sentinel/shared-types";
import { afterEach, describe, expect, it } from "vitest";
import appStatusFixtures from "../../../tests/fixtures/AppStatus.json";
import { App, SECTIONS } from "./App";
import { expectNoAxeViolations } from "./test/axe";

afterEach(cleanup);

const mockStatus = (appStatusFixtures as AppStatus[])[0];
const loadMock = async (): Promise<AppStatus> => mockStatus;
const loadReal = async (): Promise<AppStatus> => ({ ...mockStatus, provenance: "real" });
const loadFails = async (): Promise<AppStatus> => Promise.reject({ code: "transport_unavailable", message: "down" });

describe("App shell", () => {
  it("puts the skip link first and points it at #main", async () => {
    render(<App loadStatus={loadMock} />);
    await screen.findByRole("img", { name: "Data provenance: mock" });

    const skip = screen.getByRole("link", { name: "Skip to main content" });
    const firstFocusable = document.querySelector<HTMLElement>(
      'a[href], button, input, select, textarea, [tabindex]:not([tabindex="-1"])',
    );
    expect(firstFocusable).toBe(skip);
    expect(skip.getAttribute("href")).toBe("#main");
    expect(document.getElementById("main")?.tagName).toBe("MAIN");
  });

  it("has header, navigation and main landmarks", async () => {
    render(<App loadStatus={loadMock} />);
    await screen.findByRole("img", { name: "Data provenance: mock" });
    expect(screen.getByRole("banner")).toBeTruthy();
    expect(screen.getByRole("navigation", { name: "Sections" })).toBeTruthy();
    expect(screen.getByRole("main")).toBeTruthy();
  });

  it("lists all seven sections in order", async () => {
    render(<App loadStatus={loadMock} />);
    await screen.findByRole("img", { name: "Data provenance: mock" });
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
    render(<App loadStatus={loadMock} />);
    await screen.findByRole("img", { name: "Data provenance: mock" });

    const approvals = screen.getByRole("button", { name: "Approvals" });
    fireEvent.click(approvals);

    expect(approvals.getAttribute("aria-current")).toBe("page");
    expect(screen.getByRole("button", { name: "Status" }).getAttribute("aria-current")).toBeNull();
    const heading = screen.getByRole("heading", { level: 1, name: "Approvals" });
    expect(within(screen.getByRole("main")).getByText("Not built yet.")).toBeTruthy();
    expect(document.activeElement).toBe(heading);
  });

  it("shows the mock banner and the demo title for mock provenance", async () => {
    render(<App loadStatus={loadMock} />);
    await screen.findByRole("img", { name: "Data provenance: mock" });
    expect(screen.getByRole("status").textContent).toBe("Demo mode: mock data. This is not real protection.");
    expect(document.title).toBe("SENTINEL (DEMO: mock data)");
  });

  it("shows real data with a neutral badge", async () => {
    render(<App loadStatus={loadReal} />);
    await screen.findByRole("img", { name: "Data provenance: real" });
    expect(screen.getByText("REAL DATA").className).toBe("badge badge-real");
  });

  it("shows the error code in an alert when the backend is unavailable", async () => {
    render(<App loadStatus={loadFails} />);
    const alert = await screen.findByRole("alert");
    expect(alert.textContent).toBe("Error: transport_unavailable");
  });

  it("passes an axe check on the shell", async () => {
    const { container } = render(<App loadStatus={loadMock} />);
    await screen.findByRole("img", { name: "Data provenance: mock" });
    await expectNoAxeViolations(container);
  });
});
