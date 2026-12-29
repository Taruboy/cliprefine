import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";
import tailwindcss from "@tailwindcss/vite";

export default defineConfig({
  root: "site",
  // GitHub Pages serves the site from a folder.
  base: "./",
  plugins: [react(), tailwindcss()],
  build: {
    outDir: "../dist-site",
    emptyOutDir: true,
    rollupOptions: { input: ["site/index.html", "site/popup.html"] },
  },
});
