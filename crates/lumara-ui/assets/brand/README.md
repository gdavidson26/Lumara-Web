# Lumara brand images

The Lumara logo comes in two forms:

- **The mark**: the L with the play triangle, on its own. Used for every icon: browser tab,
  home-screen icon, the top bar, and later the Android, TV launcher and store icons.
- **The full logo**: the mark above the LUMARA wordmark, on its dark green and amber art.
  Used as the start-up splash in Lumara Web (shown while the app loads and signs back in to
  the server) and as the launch screen of the TV apps.

The logo is a trademark (see `legal/TRADEMARKS.md`). These files aren't licensed under the
MPL-2.0 like the code around them.

## Files

| File | What it's for |
|---|---|
| `source/lumara-mark.webp` | Source art for the mark (transparent background). Edit this, not the derived files. |
| `source/lumara-logo-full.webp` | Source art for the full logo (1536x1024). |
| `favicon.ico` | Browser tab icon, 16/32/48 px. |
| `favicon-32.png` | Tab icon for browsers that prefer PNG. |
| `apple-touch-icon.png` | iPhone/iPad home-screen icon, 180 px on Lumara's dark background (iOS rounds the corners). |
| `lumara-mark-96.png` | The mark beside the name in the top bar. |
| `icon-192.png`, `icon-512.png` | Square icons for web app manifests and Android launcher work. |
| `lumara-mark-1024.png` | Large square master for store listings and TV launcher icons. |
| `lumara-splash.webp` | The full logo for the web, inlined into both HTML shells as the start-up splash. |
| `lumara-splash-1920x1080.png` | The full logo cropped to 16:9 for TV launch screens. |

Only the files referenced with `asset!()` in `src/app.rs` are bundled into Lumara Web; the
rest are masters for the platform phases.

## Changing the logo

Replace the files in `source/`, then from the repository root run:

```
python crates/lumara-ui/assets/brand/make_brand.py
```

It rebuilds every derived file and rewrites the splash image inlined in
`crates/lumara-app/index.html` and `crates/lumara-app/tv/index.html`. It needs Python 3 with
Pillow and NumPy.
