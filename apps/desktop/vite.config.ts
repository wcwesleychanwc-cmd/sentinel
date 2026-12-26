import react from "@vitejs/plugin-react";
import { defineConfig } from "vitest/config";

export default defineConfig({
  plugins: [react()],
  test: {
    // Vitest blanks CSS by default; the emerald guard test reads styles.css?raw, so keep it.
    css: { include: [/styles\.css/] },
    // Component tests need a DOM; the transport tests stay in the faster node environment.
    projects: [
      { extends: true, test: { name: "node", include: ["src/**/*.test.ts"], environment: "node" } },
      { extends: true, test: { name: "dom", include: ["src/**/*.test.tsx"], environment: "jsdom" } },
    ],
  },
});
