import { createTransport } from "./transport";

const app = document.getElementById("app");
if (app === null) throw new Error("missing #app element");

const status = document.createElement("p");
app.append(status);

try {
  const transport = await createTransport();
  const appStatus = await transport.getAppStatus({});
  // The mock labels every object provenance "mock", so the label follows the data itself.
  if (appStatus.provenance === "mock") {
    document.title = "SENTINEL (DEMO: mock data)";
    const label = document.createElement("p");
    label.textContent = "MOCK DATA: not real protection";
    app.prepend(label);
  }
  status.textContent = `Backend ${appStatus.backendVersion}, platform ${appStatus.platform}`;
} catch (err) {
  const code = typeof err === "object" && err !== null && "code" in err ? String(err.code) : "internal";
  status.textContent = `Error: ${code}`;
}
