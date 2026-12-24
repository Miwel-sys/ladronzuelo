# Ladronzuelo

<img src="src-tauri/icons/128x128.png" alt="" width="128" align="right">

[English](README.md) · **Español**

Descargador de vídeo y audio para Windows. Pegas un enlace de YouTube, X, TikTok, Twitch, Instagram, SoundCloud o casi cualquier otro sitio y lo guarda en MP4 o MP3.

**[Descargar para Windows](https://github.com/Miwel-sys/ladronzuelo/releases/latest/download/Ladronzuelo-setup.exe)**

![Ladronzuelo con una descarga en marcha](docs/captura.png)

Por debajo usa [yt-dlp](https://github.com/yt-dlp/yt-dlp) y [ffmpeg](https://ffmpeg.org). La aplicación está hecha en Rust con [Tauri](https://tauri.app).

## Qué hace

- Cola con pausa, reintentos y varias descargas a la vez. Si la cierras a medias, al volver sigues por donde ibas.
- Listas y canales enteros, eligiendo qué vídeos quieres.
- Recorte sobre los fotogramas del vídeo, con sus capítulos marcados.
- Subtítulos dentro del vídeo o en un SRT.
- Sesión del navegador para sitios que piden cuenta.
- `Ctrl+Mayús+D` descarga el enlace copiado sin abrir la ventana.
- Desde el móvil, sin instalar nada: en «Móvil» sale un código QR, lo escaneas, pegas el enlace y el vídeo se guarda en el teléfono. Si el enlace lleva varios vídeos, baja el primero. Los dos tienen que estar en la misma wifi.
- Cada descarga se tiñe con el color de su miniatura.
- En español o en inglés: sigue al idioma de Windows y se cambia en Ajustes.

La primera vez que se abre descarga yt-dlp y ffmpeg de sus publicaciones de GitHub y comprueba su SHA-256. Si no encuentra Node 22 o posterior, también descarga Deno, porque YouTube necesita un motor de JavaScript.

## Desarrollo

Hace falta Rust, Node y las herramientas de compilación de C++ de Visual Studio.

```sh
npm install
npm run tauri dev      # abrir en modo desarrollo
npm run tauri build    # crear el instalador
cd src-tauri && cargo test
```

La página del móvil la sirve la propia aplicación desde `dist`: en modo desarrollo hay que hacer antes `npm run build`.

| Dónde | Qué |
|---|---|
| `src/link.ts` | Panel del enlace: leer, elegir calidad y descargar |
| `src/trim.ts` | Tira de fotogramas y recorte |
| `src/queue.ts` | Tarjetas de la cola |
| `src/pixel.ts` | El dibujo en píxeles: relieve, luz, trama y piezas |
| `src/scene.ts` | La pared, el titular y el ladrón: color, gestos y mirada |
| `src/sprites.ts` | Piezas sueltas de la interfaz: manos, ojos, saco, bordes |
| `src/phone.ts`, `src/qr.ts` | Pestaña del móvil y el código QR |
| `phone.html`, `src/phone-page.ts` | La página que ve el móvil |
| `src/i18n.ts`, `src-tauri/src/lang.rs` | Los textos en los dos idiomas |
| `src-tauri/src/queue.rs` | Cola y órdenes a yt-dlp |
| `src-tauri/src/info.rs` | Lectura de enlaces y listas |
| `src-tauri/src/art.rs` | Miniaturas guardadas y su color dominante |
| `src-tauri/src/engines.rs` | Descarga y actualización de yt-dlp, ffmpeg y Deno |
| `src-tauri/src/cookies.rs` | Sesión del navegador y mensajes de error |
| `src-tauri/src/phone.rs` | El servidor para el móvil: llave, peticiones y ficheros |
| `src-tauri/src/leash.rs` | Lo que se lanza por debajo se cierra con la aplicación |
| `src-tauri/src/splash.rs` | Cartel de carga e icono de la ventana |
| `src-tauri/src/store.rs` | Ajustes, historial y cola en disco |

Los datos se guardan en `%APPDATA%\com.miwel.ladronzuelo`. La primera vez copia los ajustes y el historial de la versión 1, si los encuentra.

Los iconos, el cartel de carga y las imágenes del instalador se pintan con el mismo dibujo que sale en la ventana: `npm run icono` los rehace (hace falta Node 22.18 o posterior).

La letra de los títulos es propia: se dibuja en `tools/letra.mjs` y `npm run letra` la rehace. La de botones y números es [Jersey 10](https://fonts.google.com/specimen/Jersey+10), con licencia OFL. Las películas de la captura son de [Blender Studio](https://studio.blender.org) (CC BY).
