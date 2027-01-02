# Privacy Policy — Pumpkin Launcher

Last updated: December 29, 2026

**Pumpkin Launcher** is an open-source, portable Minecraft: Java Edition launcher developed for the **Pumpkin Project** community (`https://pumpkinproject.my.id`). We respect your privacy and do not collect, sell, or share personal telemetry or tracking data.

## 1. Data Stored Locally on Your Device
All launcher configuration, instance data, mods, screenshots, and caches are stored strictly locally inside the portable launcher directory (`configs/`, `instances/`, `jre/`, `cache/`):
- **Launcher & Instance Settings:** Stored locally in `configs/launcher_config.json`.
- **Microsoft Authentication Tokens:** When signing in with a Microsoft (Premium) account, OAuth refresh tokens are stored securely in your operating system's native credential store (**Windows Credential Manager** on Windows, **Secret Service / Keyring** on Linux). Pumpkin Launcher never transmits your Microsoft credentials or tokens to Pumpkin Project servers.
- **Skin & Asset Caches:** Mojang player skins, official Minecraft panoramas, and patch note banners are cached locally under `cache/` to support offline usage.

## 2. Third-Party Network Connections
Pumpkin Launcher only initiates outbound network requests strictly required to perform user-requested functionality:
- **Microsoft / Xbox Live / Mojang Services** (`login.microsoftonline.com`, `user.auth.xboxlive.com`, `xsts.auth.xboxlive.com`, `api.minecraftservices.com`, `api.mojang.com`, `sessionserver.mojang.com`, `piston-meta.mojang.com`): Used for Microsoft OAuth 2.0 PKCE authentication, skin/cape retrieval, and downloading official Minecraft game files.
- **Fabric Meta & Modrinth** (`meta.fabricmc.net`, `api.modrinth.com`): Used to list Fabric Loader versions, search/browse mods, and download selected mod files.
- **Pumpkin Project Website & GitHub Releases** (`pumpkinproject.my.id`, `github.com/LowScarlet/pumpkin-launcher`): Used to fetch launcher patch notes, update metadata, official slideshow backgrounds, and community vote/store links.
- **Discord** (`discord.com/api/guilds/.../widget.json` & local Discord IPC): Used to display the community Discord widget and optional local Discord Rich Presence (can be disabled in Settings).
- **Configured Minecraft Servers:** Standard Server List Ping (SLP) to display online status, MOTD, icon, and online player count for instances that have a server address configured.

## 3. Telemetry & Analytics
Pumpkin Launcher contains **no analytics, advertising SDKs, crash reporters, or background telemetry**.

## 4. Data Removal
Because Pumpkin Launcher is portable, you can remove all locally stored data at any time by deleting the launcher folder and removing any saved `pumpkin-launcher` credentials from your OS credential manager (or by clicking Logout / Delete Account inside the launcher).

## 5. Contact
If you have questions about this Privacy Policy, please open an issue at:
https://github.com/LowScarlet/pumpkin-launcher/issues
