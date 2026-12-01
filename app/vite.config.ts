import { fileURLToPath } from 'node:url';
import { defineConfig } from 'vite';
import { svelte } from '@sveltejs/vite-plugin-svelte';

const page = (file: string) => fileURLToPath(new URL(file, import.meta.url));

export default defineConfig(({ command }) => ({
  // Dev injects component CSS from the component's JS: separate CSS modules can be requested
  // before the component compiled on a cold start (two windows load at once), which leaves the
  // app unstyled ("failed to load virtual css module").
  plugins: [svelte({ emitCss: command === 'build' })],
  clearScreen: false,
  // `fs.allow`: the templates live in `library/` at the repo root.
  server: { port: 5174, strictPort: true, fs: { allow: ['..'] }, watch: { ignored: ['**/src-tauri/**'] } },
  // Two windows: the app (index.html) and the switch toast near the tray (overlay.html).
  build: { rollupOptions: { input: { main: page('index.html'), overlay: page('overlay.html') } } },
}));
