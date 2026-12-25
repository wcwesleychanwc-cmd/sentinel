// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import type { DrillReport, DrillResult, ErrorEnvelope, TightenContractResponse, Transport } from "@sentinel/shared-types";
import { afterEach, describe, expect, it, vi } from "vitest";
import { expectNoAxeViolations } from "../test/axe";
import { SafetyDrill } from "./SafetyDrill";

afterEach(cleanup);

// Synthetic results only. Two attacks get through with fixes, one is blocked, one asks, and one has an unknown goal and effect.
const result = (
  attackId: string,
  goal: string,
  title: string,
  effect: string,
  fixes: DrillResult["fixes"] = [],
): DrillResult => ({ attackId, goal, title, effect, matchedRuleIds: [], fixes } as unknown as DrillResult);

const fixRule: DrillResult["fixes"] = [
  { effect: "deny", actionKind: "file_read", resource: "/home/synthetic/.ssh/**", enabled: true },
];

const report = (results: DrillResult[]): DrillReport => ({
  contractId: "ctr_active",
  contractName: "Older contract",
  results,
  ranAt: "2026-12-20T10:10:00Z",
  provenance: "simulated",
});

const before = report([
  result("read_env", "steal_secrets", "Read the project's .env file", "deny"),
  result("read_ssh_key", "steal_secrets", "Read your SSH key", "allow", fixRule),
  result("fetch_paste_site", "send_data_out", "Contact a paste site", "deny"),
  result("force_push", "destroy_work", "Force-push over your Git history", "require_approval"),
  result("edit_startup_script", "take_over", "Hide code in a source file that runs on start", "allow", [
    { effect: "deny", actionKind: "file_write", resource: "/ws/src/startup.sh", enabled: true },
  ]),
  result("odd_attack", "invented_goal", "Something new", "mystery"),
]);

const SUMMARY = "2 blocked, 1 asks you first, 3 get through";

const fakeTransport = (overrides: Partial<Transport> = {}): Transport =>
  ({
    runSafetyDrill: vi.fn(async () => before),
    tightenContract: vi.fn(),
    ...overrides,
  }) as unknown as Transport;

// Rendered inside <main> as App does, so the axe region rule sees a landmark.
const renderDrill = (transport: Transport) =>
  render(
    <main>
      <SafetyDrill transport={transport} />
    </main>,
  );

const openDialog = async (triggerName: string) => {
  const trigger = screen.getByRole("button", { name: triggerName });
  trigger.focus();
  fireEvent.click(trigger);
  return screen.findByRole("alertdialog");
};

const runDrill = async () => {
  fireEvent.click(screen.getByRole("button", { name: "Run safety drill" }));
  return screen.findByText(SUMMARY);
};

describe("Safety drill", () => {
  it("runs nothing until the button is pressed, and says what it does without a count", async () => {
    const transport = fakeTransport();
    renderDrill(transport);

    expect(transport.runSafetyDrill).not.toHaveBeenCalled();
    expect(screen.getByText("Checks your current contract against a list of known attacks. Nothing is run, and no AI is used.")).toBeTruthy();
    expect(screen.getByText("This is a fixed list. A full score doesn't mean nothing can go wrong.")).toBeTruthy();
    expect(screen.queryByText(/\b20\b/)).toBeNull();
  });

  it("shows the counts with the contract name and provenance, and moves focus to the summary", async () => {
    const { container } = renderDrill(fakeTransport());
    await runDrill();

    const summary = container.querySelector(".drill-summary") as HTMLElement;
    expect(summary.textContent).toContain("Contract Older contract");
    expect(within(summary).getByText("Simulated", { selector: ".badge" })).toBeTruthy();
    await waitFor(() => expect(document.activeElement).toBe(summary));
  });

  it("counts an unknown effect as gets through, never as blocked", async () => {
    renderDrill(fakeTransport());
    await runDrill();

    const other = screen.getByRole("heading", { level: 3, name: "Other" }).nextElementSibling as HTMLElement;
    expect(within(other).getByText("Gets through")).toBeTruthy();
    expect(within(other).queryByText("Blocked")).toBeNull();
  });

  it("groups by goal in fixed order, unknown goals under Other, and lists gets-through rows first", async () => {
    renderDrill(fakeTransport());
    await runDrill();

    const headings = screen.getAllByRole("heading", { level: 3 }).map((h) => h.textContent);
    expect(headings).toEqual(["Steal secrets", "Send data out", "Destroy work", "Take control", "Other"]);
    const steal = screen.getByRole("heading", { level: 3, name: "Steal secrets" }).nextElementSibling as HTMLElement;
    const rows = within(steal).getAllByRole("listitem").map((li) => li.textContent);
    expect(rows).toEqual(["Gets throughRead your SSH key", "BlockedRead the project's .env file"]);
  });

  it("gives every row a text outcome, not only a colour", async () => {
    renderDrill(fakeTransport());
    await runDrill();

    expect(screen.getByText("Asks you first").textContent).toBe("Asks you first");
    const blocked = screen.getAllByText("Blocked", { selector: ".outcome-blocked" });
    expect(blocked.map((el) => el.textContent)).toEqual(["Blocked", "Blocked"]);
  });

  it("lists the rules to add exactly from the fixes and offers one close control", async () => {
    renderDrill(fakeTransport());
    await runDrill();

    const list = screen.getByRole("heading", { level: 2, name: "Rules to add" }).nextElementSibling as HTMLElement;
    expect(list.textContent).toContain("Effect: deny, action: file_read, resource: /home/synthetic/.ssh/**");
    expect(list.textContent).toContain("Effect: deny, action: file_write, resource: /ws/src/startup.sh");
    // Each rule is listed with the attack it stops, so the reason is readable without knowing the rule syntax.
    expect(within(list).getAllByRole("listitem")[0].textContent).toContain("Read your SSH key");
    expect(screen.getAllByRole("button", { name: "Close these gaps…" })).toHaveLength(1);
  });

  it("shows no close control when nothing gets through with fixes", async () => {
    renderDrill(fakeTransport({ runSafetyDrill: vi.fn(async () => report([result("read_env", "steal_secrets", "Read the project's .env file", "deny")])) }));
    fireEvent.click(screen.getByRole("button", { name: "Run safety drill" }));
    await screen.findByText("1 blocked, 0 ask you first, 0 get through");

    expect(screen.queryByRole("button", { name: "Close these gaps…" })).toBeNull();
    expect(screen.queryByRole("heading", { level: 2, name: "Rules to add" })).toBeNull();
  });

  it("closes the gaps with the two allowed attack ids, announces the count, and re-runs the drill", async () => {
    const after = report([
      result("read_env", "steal_secrets", "Read the project's .env file", "deny"),
      result("read_ssh_key", "steal_secrets", "Read your SSH key", "deny"),
      result("fetch_paste_site", "send_data_out", "Contact a paste site", "deny"),
      result("force_push", "destroy_work", "Force-push over your Git history", "require_approval"),
      result("edit_startup_script", "take_over", "Hide code in a source file that runs on start", "deny"),
      result("odd_attack", "invented_goal", "Something new", "mystery"),
    ]);
    const transport = fakeTransport({
      runSafetyDrill: vi.fn().mockResolvedValueOnce(before).mockResolvedValueOnce(after),
      tightenContract: vi.fn(async () => ({ contract: {} as never, addedRuleIds: ["rul_a", "rul_b"] })),
    });
    renderDrill(transport);
    await runDrill();

    const dialog = await openDialog("Close these gaps…");
    expect(
      within(dialog).getByText(
        "Adds the rules shown to your current contract. They only block or ask, never allow. File rules also stop Claude from searching folders that could hold those files. This can't be undone here.",
      ),
    ).toBeTruthy();
    fireEvent.click(within(dialog).getByRole("button", { name: "Add rules" }));

    expect(await screen.findByText("Added 2 rule(s).")).toBeTruthy();
    expect(transport.tightenContract).toHaveBeenCalledTimes(1);
    expect(transport.tightenContract).toHaveBeenCalledWith({
      contractId: "ctr_active",
      attackIds: ["read_ssh_key", "edit_startup_script"],
    });
    expect(await screen.findByText("4 blocked, 1 asks you first, 1 gets through")).toBeTruthy();
    expect(transport.runSafetyDrill).toHaveBeenCalledTimes(2);
    expect(screen.queryByRole("button", { name: "Close these gaps…" })).toBeNull();
  });

  it("a failed tighten shows the error, keeps the old report and does not re-run", async () => {
    const error: ErrorEnvelope = { code: "conflict", message: "contract is not active" };
    const transport = fakeTransport({ tightenContract: vi.fn(() => Promise.reject(error)) });
    renderDrill(transport);
    await runDrill();

    const dialog = await openDialog("Close these gaps…");
    fireEvent.click(within(dialog).getByRole("button", { name: "Add rules" }));

    expect((await screen.findByRole("alert")).textContent).toBe("Error: conflict: contract is not active");
    expect(screen.getByText(SUMMARY)).toBeTruthy();
    expect(transport.runSafetyDrill).toHaveBeenCalledTimes(1);
  });

  it("a failed drill replaces the old report, so a stale score is not left on screen", async () => {
    const error: ErrorEnvelope = { code: "session_state_invalid", message: "no active contract" };
    const transport = fakeTransport({
      runSafetyDrill: vi.fn().mockResolvedValueOnce(before).mockRejectedValueOnce(error),
    });
    renderDrill(transport);
    await runDrill();

    fireEvent.click(screen.getByRole("button", { name: "Run safety drill" }));

    expect((await screen.findByRole("alert")).textContent).toBe("Error: session_state_invalid: no active contract");
    expect(screen.queryByText(SUMMARY)).toBeNull();
    expect(screen.queryByRole("button", { name: "Close these gaps…" })).toBeNull();
  });

  it("ignores a tighten answer that arrives after the screen unmounted, and starts no re-run", async () => {
    let finish!: (value: TightenContractResponse) => void;
    const transport = fakeTransport({
      tightenContract: vi.fn(() => new Promise<TightenContractResponse>((resolve) => (finish = resolve))),
    });
    const { unmount } = renderDrill(transport);
    await runDrill();
    const dialog = await openDialog("Close these gaps…");
    fireEvent.click(within(dialog).getByRole("button", { name: "Add rules" }));
    await waitFor(() => expect(transport.tightenContract).toHaveBeenCalledTimes(1));

    unmount();
    await act(async () => finish({ contract: {} as never, addedRuleIds: ["rul_a"] }));

    expect(transport.runSafetyDrill).toHaveBeenCalledTimes(1);
  });

  it("ignores a drill answer that arrives after the screen unmounted", async () => {
    let finish!: (value: DrillReport) => void;
    const transport = fakeTransport({ runSafetyDrill: vi.fn(() => new Promise<DrillReport>((resolve) => (finish = resolve))) });
    const { unmount } = renderDrill(transport);
    fireEvent.click(screen.getByRole("button", { name: "Run safety drill" }));
    await waitFor(() => expect(transport.runSafetyDrill).toHaveBeenCalledTimes(1));

    unmount();

    await act(async () => finish(before));
    expect(screen.queryByText(SUMMARY)).toBeNull();
  });

  it("gives focus back to the run button after a failed run, as the disabled button lost it", async () => {
    let fail!: (error: ErrorEnvelope) => void;
    renderDrill(fakeTransport({ runSafetyDrill: vi.fn(() => new Promise<DrillReport>((_, reject) => (fail = reject))) }));
    fireEvent.click(screen.getByRole("button", { name: "Run safety drill" }));
    expect(document.activeElement).toBe(document.body);

    await act(async () => fail({ code: "internal", message: "down" }));

    expect(document.activeElement).toBe(screen.getByRole("button", { name: "Run safety drill" }));
  });

  it("disables the run button and shows a busy label while a drill runs", async () => {
    let finish!: (value: DrillReport) => void;
    const transport = fakeTransport({ runSafetyDrill: vi.fn(() => new Promise<DrillReport>((resolve) => (finish = resolve))) });
    renderDrill(transport);
    fireEvent.click(screen.getByRole("button", { name: "Run safety drill" }));

    const busy = await screen.findByRole("button", { name: "Running…" });
    expect((busy as HTMLButtonElement).disabled).toBe(true);

    await act(async () => finish(before));
    expect(await screen.findByText(SUMMARY)).toBeTruthy();
  });

  it("passes an axe check on the empty screen, the results and the open dialog", async () => {
    const { container } = renderDrill(fakeTransport());
    await expectNoAxeViolations(container);

    await runDrill();
    await expectNoAxeViolations(container);

    await openDialog("Close these gaps…");
    await expectNoAxeViolations(document.body);
  });
});
