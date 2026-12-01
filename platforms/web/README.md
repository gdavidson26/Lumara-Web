# Lumara Web

Lumara in your browser, on a desktop, laptop, tablet or phone. It's served by your own Jellyfin
server through the **Lumara Companion** plugin, so there's nothing to install on the devices.

- **Runtime:** the same Rust UI as the TV apps, compiled to WebAssembly.
- **Playback:** the browser's own video pipeline (HTML5 video with Media Source Extensions) with
  direct play first, and hls.js only when the server has to convert a file.
- **Hosting modes** (set by the server admin in the plugin):
  - **Off**: Lumara Web isn't served.
  - **Side-by-side**: Lumara Web at `/Lumara/Web/`, plus a button in the stock Jellyfin UI.
  - **Replace**: Lumara Web is what opens at your server's address. Each user can switch back to
    the stock UI, and the stock UI always stays reachable at a fallback address.

Releases are tagged `web-v<version>` here and published, with the source they were built from,
at [gdavidson26/Lumara-Web](https://github.com/gdavidson26/Lumara-Web). The Companion plugin
carries the matching build. `repo/` holds that repository's own front page (README, security
policy, CI), which `cargo xtask web-repo` puts at its root.
