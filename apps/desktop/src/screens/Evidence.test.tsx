// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import type { EvidenceReport, PolicyDecision, SecurityEvent, Transport } from "@sentinel/shared-types";
import { afterEach, describe, expect, it, vi } from "vitest";
import decisionFixtures from "../../../../tests/fixtures/PolicyDecision.json";
import eventFixtures from "../../../../tests/fixtures/SecurityEvent.json";
import { expectNoAxeViolations } from "../test/axe";
import { MockTransport } from "../transport/mock";
import { Evidence } from "./Evidence";

// Synthetic fixtures only, with spec-shaped ids.
const event = (n: number, message: string): SecurityEvent => ({
  id: `evt_01J9Z3K8V0XQ7T5R2M4NEVT${String(n).padStart(3, "0")}`,
  occurredAt: `2026-12-20T10:0${n}:00Z`,
  category: "decision",
  severity: "warning",
  sessionId: "ses_01J9Z3K8V0XQ7T5R2M4NSES101",
  message,
  provenance: "mock",
});

const stub = (overrides: Partial<Transport>): Transport =>
  Object.assign(new MockTransport(), overrides) as unknown as Transport;

const rows = (): string[] =>
  within(screen.getByRole("table"))
    .getAllByRole("row")
    .slice(1)
    .map((row) => row.textContent ?? "");

afterEach(cleanup);

describe("Evidence: audit history", () => {
  it("lists the backend's events in its order, with redacted messages and provenance as-is", async () => {
    const { container } = render(<Evidence transport={new MockTransport()} />);
    await screen.findByRole("table");
    const messages = (eventFixtures as SecurityEvent[]).map((e) => e.message);
    expect(rows()).toHaveLength(messages.length);
    rows().forEach((text, i) => expect(text).toContain(messages[i]));
    expect(screen.getAllByText("Simulated", { selector: ".badge" })).toHaveLength(messages.length);
    // The fixture fits in one page, so there is nothing more to load.
    expect(screen.queryByRole("button", { name: "Load more" })).toBeNull();
    await expectNoAxeViolations(container);
  });

  it("pages with the backend's cursor and appends the next page", async () => {
    const getAuditHistory = vi
      .fn()
      .mockResolvedValueOnce({ items: [event(1, "First page")], nextCursor: "c1" })
      .mockResolvedValueOnce({ items: [event(2, "Second page")], nextCursor: null });
    render(<Evidence transport={stub({ getAuditHistory })} />);
    fireEvent.click(await screen.findByRole("button", { name: "Load more" }));
    await screen.findByText("Second page");
    expect(getAuditHistory).toHaveBeenLastCalledWith({ cursor: "c1" });
    expect(rows()).toEqual([expect.stringContaining("First page"), expect.stringContaining("Second page")]);
    expect(screen.queryByRole("button", { name: "Load more" })).toBeNull();
  });

  it("Refresh reads the first page again and shows what it returns", async () => {
    const getAuditHistory = vi
      .fn()
      .mockResolvedValueOnce({ items: [event(1, "Old event")], nextCursor: null })
      .mockResolvedValueOnce({ items: [event(2, "New event")], nextCursor: null });
    render(<Evidence transport={stub({ getAuditHistory })} />);
    await screen.findByText("Old event");

    fireEvent.click(screen.getByRole("button", { name: "Refresh" }));

    await screen.findByText("New event");
    expect(getAuditHistory).toHaveBeenLastCalledWith({});
    expect(screen.queryByText("Old event")).toBeNull();
  });

  it("keeps a newer Refresh when an older page arrives late", async () => {
    let finishPage: (page: { items: SecurityEvent[]; nextCursor: string | null }) => void = () => {};
    const getAuditHistory = vi
      .fn()
      .mockResolvedValueOnce({ items: [event(1, "Old event")], nextCursor: "c1" })
      .mockReturnValueOnce(new Promise((resolve) => (finishPage = resolve)))
      .mockResolvedValueOnce({ items: [event(3, "New event")], nextCursor: null });
    render(<Evidence transport={stub({ getAuditHistory })} />);
    fireEvent.click(await screen.findByRole("button", { name: "Load more" }));
    fireEvent.click(screen.getByRole("button", { name: "Refresh" }));
    await screen.findByText("New event");

    await act(async () => finishPage({ items: [event(2, "Late page")], nextCursor: null }));

    expect(rows()).toEqual([expect.stringContaining("New event")]);
  });

  it("opens the backend's decision from a decision event, and adds nothing to an event without one", async () => {
    const decision = (decisionFixtures as PolicyDecision[])[0];
    const items: SecurityEvent[] = [
      { ...event(1, "With decision"), details: { decision } },
      { ...event(2, "Malformed decision"), details: { decision: null } },
      { ...event(3, "Other category"), category: "approval", details: { decision } },
    ];
    const getAuditHistory = vi.fn().mockResolvedValue({ items, nextCursor: null });
    const { container } = render(<Evidence transport={stub({ getAuditHistory })} />);
    const toggle = await screen.findByRole("button", { name: "With decision" });
    expect(container.querySelectorAll("[aria-expanded]")).toHaveLength(1);
    expect(rows()[1]).toContain("Malformed decision");
    expect(toggle.getAttribute("aria-expanded")).toBe("false");
    fireEvent.click(toggle);
    expect(toggle.getAttribute("aria-expanded")).toBe("true");
    expect(rows()[1]).toContain(decision.reasonCode);
    await expectNoAxeViolations(container);
  });

  it("filters the loaded events, says how many are shown, and clears", async () => {
    const items = [event(1, "Blocked a write"), { ...event(2, "Session active"), category: "session", severity: "info" }];
    render(<Evidence transport={stub({ getAuditHistory: vi.fn().mockResolvedValue({ items, nextCursor: "c1" }) })} />);
    await screen.findByText("Session active");
    fireEvent.change(screen.getByLabelText("Search messages and sessions"), { target: { value: "WRITE" } });
    expect(rows()).toEqual([expect.stringContaining("Blocked a write")]);
    expect(screen.getByText("Showing 1 of 2 loaded events. Load more to search older ones.")).toBeTruthy();
    fireEvent.change(screen.getByLabelText("Category"), { target: { value: "session" } });
    expect(screen.queryByRole("table")).toBeNull();
    // Nothing matching is not the same as an empty log.
    expect(screen.queryByText("No events recorded.")).toBeNull();
    expect(screen.getByRole("button", { name: "Load more" })).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Clear filters" }));
    expect(rows()).toHaveLength(2);
    fireEvent.change(screen.getByLabelText("Severity"), { target: { value: "info" } });
    expect(rows()).toEqual([expect.stringContaining("Session active")]);
  });

  it("puts the table in a keyboard-focusable scroll region with a name, and gives the buttons the button class", async () => {
    render(<Evidence transport={new MockTransport()} />);
    const region = await screen.findByRole("region", { name: "Audit events" });
    expect(region.tabIndex).toBe(0);
    expect(region.contains(screen.getByRole("table"))).toBe(true);
    expect(screen.getByRole("button", { name: "Refresh" }).className).toBe("button");
    expect(screen.getByRole("button", { name: "Export evidence report" }).className).toBe("button");
  });

  it("keeps the shown rows and allows a retry when a later page fails", async () => {
    const getAuditHistory = vi
      .fn()
      .mockResolvedValueOnce({ items: [event(1, "First page")], nextCursor: "c1" })
      .mockRejectedValueOnce({ code: "transport_unavailable", message: "Backend unreachable." });
    render(<Evidence transport={stub({ getAuditHistory })} />);
    fireEvent.click(await screen.findByRole("button", { name: "Load more" }));
    expect((await screen.findByRole("alert")).textContent).toBe(
      "Error: transport_unavailable: Backend unreachable.",
    );
    expect(rows()).toEqual([expect.stringContaining("First page")]);
    expect(screen.getByRole("button", { name: "Load more" })).toHaveProperty("disabled", false);
  });

  it("shows the backend's error when the first page fails", async () => {
    const getAuditHistory = vi.fn().mockRejectedValue({ code: "internal", message: "Audit log unreadable." });
    render(<Evidence transport={stub({ getAuditHistory })} />);
    expect((await screen.findByRole("alert")).textContent).toBe("Error: internal: Audit log unreadable.");
    expect(screen.queryByRole("table")).toBeNull();
  });
});

describe("Evidence: report export", () => {
  it("exports in the chosen format and shows the path, counts, limitations and provenance as-is", async () => {
    const transport = new MockTransport();
    const spy = vi.spyOn(transport, "exportEvidenceReport");
    const { container } = render(<Evidence transport={transport} />);
    await screen.findByRole("table");
    fireEvent.click(screen.getByRole("radio", { name: "JSON" }));
    fireEvent.click(screen.getByRole("button", { name: "Export evidence report" }));
    const report = await screen.findByText(/Written to/);
    expect(spy).toHaveBeenCalledWith({ format: "json" });
    const view = report.closest("output") as HTMLElement;
    expect(report.textContent).toBe("Written to /ws/reports/evidence-demo.json");
    expect(view.textContent).toContain("format json");
    expect(within(view).getByText("Mock data", { selector: ".badge" })).toBeTruthy();
    expect(within(view).getAllByRole("listitem").map((li) => li.textContent)).toEqual([
      "action_authorization: enforced, not verified",
      "file_access_control: advisory, not verified",
      "network_egress_control: unsupported",
      "process_isolation: unsupported",
      "env_secret_scrubbing: advisory, not verified",
      "approval_gate: advisory, not verified",
    ]);
    await expectNoAxeViolations(container);
  });

  it("refuses to show a report that is not redacted", async () => {
    const real = await new MockTransport().exportEvidenceReport({ format: "markdown" });
    const unredacted: EvidenceReport = { ...real, redacted: false };
    render(<Evidence transport={stub({ exportEvidenceReport: vi.fn().mockResolvedValue(unredacted) })} />);
    fireEvent.click(screen.getByRole("button", { name: "Export evidence report" }));
    expect((await screen.findByRole("alert")).textContent).toBe(
      "Error: internal: The report is not redacted, so it is refused.",
    );
    expect(screen.queryByText(/Written to/)).toBeNull();
    await waitFor(() => expect(document.activeElement).toBe(screen.getByRole("button", { name: "Export evidence report" })));
  });

  it("says no file was written when the backend gives no output path", async () => {
    const report = await new MockTransport().exportEvidenceReport({ format: "markdown" });
    delete report.outputPath;
    render(<Evidence transport={stub({ exportEvidenceReport: vi.fn().mockResolvedValue(report) })} />);
    fireEvent.click(screen.getByRole("button", { name: "Export evidence report" }));
    expect(await screen.findByText("No file was written.")).toBeTruthy();
  });
});

describe("MockTransport: getAuditHistory", () => {
  it("rejects a page limit above 200 as the spec says", async () => {
    await expect(new MockTransport().getAuditHistory({ limit: 201 })).rejects.toMatchObject({
      code: "invalid_argument",
    });
  });
});
