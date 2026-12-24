import { defineConfig } from 'vite';

export default defineConfig({
  clearScreen: false,
  server: { port: 5183, strictPort: true, watch: { ignored: ['**/src-tauri/**'] } },
  // WebView2 se actualiza solo: no hace falta traducir nada para navegadores viejos.
  build: { target: 'esnext', rolldownOptions: { input: ['index.html', 'phone.html'] } },
  // La página del móvil cuelga de su llave, no de la raíz.
  base: './',
});
