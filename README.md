<p align="center"><img src="assets/thumb.png" alt="Lumara Web" width="640"></p>

# Lumara Web

Lumara Web is a web app for your Jellyfin library: films, shows, music and live TV, with direct
play first, in a desktop, tablet or phone browser. Your own Jellyfin server serves it through
the **[Lumara Companion](https://github.com/gdavidson26/Lumara-Companion-Jellyfin)** plugin, so
there's nothing to install on the devices that use it.

This repository holds Lumara Web's source code and its releases. To use Lumara Web, install the
plugin; it carries the matching Lumara Web build.

[Install](#install) · [Building from source](#building-from-source) ·
[Privacy](#privacy) · [Security](SECURITY.md) · [License](#license) · [Changelog](CHANGELOG.md)

## Install

1. On your Jellyfin server (10.11 or 12), add the plugin repository
   `https://raw.githubusercontent.com/gdavidson26/Lumara-Companion-Jellyfin/main/manifest.json`
   under **Dashboard → Plugins → Manage Repositories**.
2. Install **Lumara Companion** from the **Available** tab and restart Jellyfin.
3. In the plugin's settings, choose **Side by side** (Lumara Web at `/Lumara/Web/`) or
   **Replace** (Lumara Web opens at your server's address; the standard app stays at
   `/web/?stock=1`).

The plugin's [README](https://github.com/gdavidson26/Lumara-Companion-Jellyfin#readme) has the
details. Updates arrive with plugin updates.

Each release here also has `Lumara-Web-<version>.zip`, the same app built for the root of any
static web server, with a `SHA256SUMS.txt` to check it against.

Supported browsers: current Chrome, Edge, Firefox and Safari, on desktop and mobile.

## Privacy

Lumara Web only talks to your Jellyfin server. It has no analytics, no telemetry and no crash
reporting. Its recommendations come from a taste profile kept in your browser, which you can
look at, pause or erase in Settings → Privacy. Checking for updates is off until you turn it
on. The full text is in [legal/PRIVACY_POLICY.md](legal/PRIVACY_POLICY.md).

## Building from source

Lumara is written in Rust with [Dioxus](https://dioxuslabs.com) and compiled to WebAssembly.

You need:

- Rust through [rustup](https://rustup.rs) (`rust-toolchain.toml` picks the exact version and
  the WebAssembly target),
- the Dioxus CLI: `cargo install --locked dioxus-cli --version 0.7.10`.

Then:

```bash
cargo test --workspace          # unit tests
cargo xtask package web         # dist/web/Lumara-Web-<version>.zip, for the site root
dx serve --package lumara-app   # a local development build at http://127.0.0.1:8080
```

`cargo xtask mock-server` starts a small stand-in Jellyfin server with a sample library
(user `demo`, password `demo`) to sign in to while developing.

How the code is laid out:

| Folder | What's in it |
|---|---|
| `crates/lumara-core` | Server-neutral types, settings, the network guard that only lets requests reach your server |
| `crates/lumara-jellyfin` | The Jellyfin client |
| `crates/lumara-playback` | Device capabilities, the direct-play decision and the subtitle renderer |
| `crates/lumara-taste` | The on-device taste profile |
| `crates/lumara-secure` | Token encryption and log redaction |
| `crates/lumara-platform` | Browser glue: video, storage, locale |
| `crates/lumara-ui` | Every screen and the component library |
| `crates/lumara-app` | The app's entry point and web page |
| `xtask` | Build and packaging commands |

Lumara's TV and Android apps will be built from the same crates.

## Contributing

This repository is a published copy of the source each release is built from, so pull requests
can't be merged here directly. Bug reports and ideas are welcome as
[issues](https://github.com/gdavidson26/Lumara-Web/issues). Please report security problems
privately (see [SECURITY.md](SECURITY.md)).

## License

Lumara Web is under the **[Mozilla Public License 2.0](LICENSE)** (see also [NOTICE](NOTICE)).
The Lumara name and logo aren't covered by that license: see
[legal/TRADEMARKS.md](legal/TRADEMARKS.md). The Companion plugin is a separate program under the
GPL-3.0 in its own repository.

Lumara isn't affiliated with Jellyfin.
