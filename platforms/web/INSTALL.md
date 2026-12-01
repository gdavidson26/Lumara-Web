# Using Lumara Web

Lumara Web comes with the **Lumara Companion** plugin for Jellyfin 10.11 and 12:

1. In Jellyfin, open **Dashboard → Plugins → Manage Repositories** and add
   `https://raw.githubusercontent.com/gdavidson26/Lumara-Companion-Jellyfin/main/manifest.json`.
2. Install **Lumara Companion** from the **Available** tab and restart Jellyfin.
3. Open **Dashboard → Plugins → Lumara Companion → Settings** and choose a web mode:
   - **Side by side**: open Lumara at `https://your-server/Lumara/Web/`.
   - **Replace**: Lumara opens at your server's normal address. You can switch back to the
     standard Jellyfin app from Lumara's settings, or any time at `/web/?stock=1`.

To host it yourself instead, unzip `Lumara-Web-<version>.zip` from the release into the root of
any static web server and enter your Jellyfin server's address when it opens.

Supported browsers: current versions of Chrome, Edge, Firefox and Safari, on desktop and mobile.
