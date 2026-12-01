//! Strings for the app chrome, connecting to a server and signing in. Same writing rules as the main
//! catalog (CLAUDE.md §12a).

/// English strings, `(key, text)`.
pub(super) const EN: &[(&str, &str)] = &[
    // App chrome
    ("app.name", "Lumara"),
    ("nav.home", "Home"),
    ("nav.settings", "Settings"),
    ("nav.search", "Search"),
    ("nav.admin", "Server"),
    ("common.loading", "Loading"),
    ("common.back", "Back"),
    ("common.unavailable", "not available yet"),
    // Home (no server connected yet)
    ("home.welcome.title", "Your library, on every screen"),
    (
        "home.welcome.body",
        "Connect your Jellyfin server to start watching. You can also set up the home screen and appearance first.",
    ),
    (
        "home.welcome.body_hosted",
        "Sign in with your Jellyfin account to start watching. You can also set up the home screen and appearance first.",
    ),
    ("home.welcome.connect", "Connect a server"),
    ("home.welcome.customize", "Customize"),
    ("home.restoring", "Signing you back in"),
    ("home.more_info", "More info"),
    // Connect
    ("connect.title", "Connect a server"),
    (
        "connect.body",
        "Enter the address of your Jellyfin server. You'll find it in Jellyfin under Dashboard, then Networking.",
    ),
    ("connect.address", "Server address"),
    (
        "connect.hint",
        "On your home network this is usually an IP address and port, like 192.168.1.20:8096. From outside, use your https address.",
    ),
    ("connect.continue", "Continue"),
    ("connect.checking", "Checking"),
    ("connect.hosted_title", "Connecting to your server"),
    ("connect.retry", "Try again"),
    ("hosted.standard_app", "Use the standard Jellyfin app"),
    // Sign in
    ("signin.title", "Sign in"),
    ("signin.quick_connect", "Quick Connect"),
    ("signin.password_method", "Password"),
    (
        "signin.qc_body",
        "On a phone or computer that's signed in to Jellyfin, open Quick Connect in your user settings and enter this code.",
    ),
    (
        "signin.qc_waiting",
        "Waiting for approval. This screen moves on by itself.",
    ),
    ("signin.user", "User name"),
    ("signin.password", "Password"),
    ("signin.submit", "Sign in"),
    ("signin.signing_in", "Signing in"),
    ("signin.remember", "Keep me signed in on this device"),
    ("privacy.saved_signins_title", "Saved sign-ins"),
    (
        "privacy.saved_signins_one",
        "1 sign-in is saved unencrypted in this browser, because this page doesn't use HTTPS.",
    ),
    (
        "privacy.saved_signins_many",
        "{n} sign-ins are saved unencrypted in this browser, because this page doesn't use HTTPS.",
    ),
    ("privacy.forget_signins", "Forget saved sign-ins"),
    (
        "privacy.forget_signins_done",
        "Saved sign-ins forgotten. You'll sign in again next time.",
    ),
    (
        "signin.remember_help",
        "Your sign-in is saved unencrypted in this browser, because this page doesn't use HTTPS.",
    ),
    (
        "signin.not_persistent",
        "This page isn't using a secure connection, so Lumara won't keep you signed in after you close it.",
    ),
    ("signin.no_server", "Choose a server first."),
];
