// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, expect, it, vi } from "vitest";
import { App } from "./App";

// createTransport itself fails, so no transport ever exists.
vi.mock("./transport", () => ({
  createTransport: () => Promise.reject({ code: "transport_unavailable", message: "down" }),
  isMockMode: () => false,
}));

afterEach(cleanup);

it("shows the transport error in Contracts instead of loading forever", async () => {
  render(<App />);
  await screen.findByRole("alert");
  fireEvent.click(screen.getByRole("button", { name: "Contracts" }));
  expect(screen.getByText("Error: transport_unavailable", { selector: "main p" })).toBeTruthy();
  expect(screen.queryByText("Loading…")).toBeNull();
});
