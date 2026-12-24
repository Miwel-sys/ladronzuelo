# Ladronzuelo

<img src="src-tauri/icons/128x128.png" alt="" width="128" align="right">

**English** · [Español](README.es.md)

Video and audio downloader for Windows. Paste a link from YouTube, X, TikTok, Twitch, Instagram, SoundCloud or almost any other site, and it saves it as MP4 or MP3. The name is Spanish for “little thief”.

**[Download for Windows](https://github.com/Miwel-sys/ladronzuelo/releases/latest/download/Ladronzuelo-setup.exe)**

![Ladronzuelo with downloads in progress](docs/screenshot.png)

It runs on [yt-dlp](https://github.com/yt-dlp/yt-dlp) and [ffmpeg](https://ffmpeg.org) under the hood. The app is written in Rust with [Tauri](https://tauri.app).

## What it does

- A queue with pause, retries and several downloads at once. If you close it halfway, it picks up where you left off.
- Whole playlists and channels, letting you choose which videos you want.
- Trimming over the video's own frames, with its chapters marked.
- Subtitles inside the video or as an SRT file.
- Uses your browser session for sites that need an account.
- `Ctrl+Shift+D` downloads the copied link without opening the window.
- From your phone, with nothing to install: “Phone” shows a QR code; scan it, paste the link and the video is saved on the phone. If the link has several videos, it gets the first one. Both have to be on the same wifi.
- Each download takes on the colour of its thumbnail.
- In English or Spanish: it follows Windows, and you can change it in Settings.

The first time you open it, it downloads yt-dlp and ffmpeg from their GitHub releases and checks their SHA-256. If it can't find Node 22 or later, it also downloads Deno, because YouTube needs a JavaScript engine.

## Development

You need Rust, Node and the Visual Studio C++ build tools.

```sh
npm install
npm run tauri dev      # open in development mode
npm run tauri build    # build the installer
cd src-tauri && cargo test
```

The phone page is served by the app itself from `dist`: in development mode, run `npm run build` first.

| Where | What |
|---|---|
| `src/link.ts` | Link panel: read it, choose the quality and download |
| `src/trim.ts` | Frame strip and trimming |
| `src/queue.ts` | Queue cards |
| `src/pixel.ts` | The pixel drawing: relief, light, dithering and pieces |
| `src/scene.ts` | The wall, the headline and the thief: colour, gestures and gaze |
| `src/sprites.ts` | Loose interface pieces: hands, eyes, sack, edges |
| `src/phone.ts`, `src/qr.ts` | Phone tab and the QR code |
| `phone.html`, `src/phone-page.ts` | The page the phone sees |
| `src/i18n.ts`, `src-tauri/src/lang.rs` | Texts in both languages |
| `src-tauri/src/queue.rs` | Queue and commands sent to yt-dlp |
| `src-tauri/src/info.rs` | Reading links and playlists |
| `src-tauri/src/art.rs` | Saved thumbnails and their dominant colour |
| `src-tauri/src/engines.rs` | Downloading and updating yt-dlp, ffmpeg and Deno |
| `src-tauri/src/cookies.rs` | Browser session and error messages |
| `src-tauri/src/phone.rs` | The server for the phone: key, requests and files |
| `src-tauri/src/leash.rs` | Whatever is launched underneath closes with the app |
| `src-tauri/src/splash.rs` | Loading screen and window icon |
| `src-tauri/src/store.rs` | Settings, history and queue on disk |

Data is stored in `%APPDATA%\com.miwel.ladronzuelo`. The first time, it copies the settings and history from version 1 if it finds them.

The icons, the loading screen and the installer images are painted with the same drawing you see in the window: `npm run icono` rebuilds them (it needs Node 22.18 or later).

The typeface used for titles is custom: it is drawn in `tools/letra.mjs`, and `npm run letra` rebuilds it. Buttons and numbers use [Jersey 10](https://fonts.google.com/specimen/Jersey+10), under the OFL licence. The films in the screenshot are by [Blender Studio](https://studio.blender.org) (CC BY).
