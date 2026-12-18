import { defineConfig } from "vite";

// In sviluppo: `TYPST_IDE_TOKEN=dev typst-ide --port 7878 --no-open` e
// `npm run dev`, poi aprire http://127.0.0.1:5173/#token=dev
const backend = "http://127.0.0.1:7878";
const proxy = (ws = false) => ({
  target: backend,
  ws,
  changeOrigin: true,
  headers: { origin: backend },
});

export default defineConfig({
  build: { target: "es2023" },
  server: {
    host: "127.0.0.1",
    proxy: {
      "/ws": proxy(true),
      "/upload": proxy(),
      "/export": proxy(),
      "/file": proxy(),
    },
  },
});
