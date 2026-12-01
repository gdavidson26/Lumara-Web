//! Strings for Settings > About > Updates (opt-in update checks, CLAUDE.md
//! §10a). Same writing rules as the main catalog (CLAUDE.md §12a).

/// English strings, `(key, text)`.
pub(super) const EN: &[(&str, &str)] = &[
    (
        "settings.about.check_updates",
        "Check for updates automatically",
    ),
    (
        "settings.about.check_updates.help",
        "Each time you open About, Lumara asks your server whether a newer version is out. Nothing is checked while this is off.",
    ),
    ("updates.title", "Updates"),
    ("updates.check", "Check for updates"),
    ("updates.checking", "Checking"),
    ("updates.checked", "Last checked {when}."),
    ("updates.current", "You have the latest version ({v})."),
    ("updates.available", "Version {v} is available."),
    (
        "updates.ask_admin",
        "Your server's administrator can install it.",
    ),
    ("updates.update_now", "Update now"),
    (
        "updates.installed_restart",
        "Downloaded. Restart the server from the Server screen to finish updating.",
    ),
    (
        "updates.install_failed",
        "The server couldn't download the update. Try again from Server > Plugins.",
    ),
    ("updates.auto", "Install updates automatically"),
    (
        "updates.auto_help",
        "The server installs new versions of the Lumara Companion plugin, and with it Lumara Web, by itself once a day. They take effect after the next restart.",
    ),
    (
        "updates.change_failed",
        "The server didn't accept that change. Try again.",
    ),
    (
        "updates.no_plugin",
        "This server doesn't have the Lumara Companion plugin, so there's nothing to check.",
    ),
    (
        "updates.old_plugin",
        "The Lumara Companion plugin on this server is too old to check for updates. Server > Plugins shows whether a newer one is available.",
    ),
    (
        "updates.failed",
        "Couldn't reach your server to check. Try again in a moment.",
    ),
    (
        "updates.catalogue_unreachable",
        "Your server couldn't read the plugin catalogue just now. Try again later.",
    ),
    (
        "updates.store",
        "This app is updated by your device's app store.",
    ),
    (
        "updates.not_yet",
        "There's no public release of this app yet, so there's nothing to check.",
    ),
];
