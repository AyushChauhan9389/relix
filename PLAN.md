# Relix plan

A Netflix-style desktop streaming app built with Freya. It talks to Stremio addons directly (no stremio-core) and has its own local-first account and sync system.
Vocabulary is in [GLOSSARY.md](./GLOSSARY.md). Decisions that are hard to reverse are in [docs/adr](./docs/adr).

## Stack

| Layer | Pick |
|---|---|
| UI | `freya = "=0.5.0-rc.13"` (router, radio, remote-asset, sdk-tokio) |
| Addons | own client in `relix-proto` + `relix-app`, reqwest (rustls) + serde_json |
| Player | libmpv2 drawing inside Relix's window (`wid`), Relix's own Netflix-style Lua controls (embedded) |
| Local data | SQLite via rusqlite (bundled), `records(profile, kind, key, value, seq, dirty)` |
| Server | axum + SQLite (WAL), single binary, Server-Sent Events push |

Workspace crates: `relix-app` (Freya client), `relix-server` (sync/account), `relix-proto` (shared addon + sync types).

## Product decisions

- **Platforms:** Linux, Windows and macOS from day one. No mobile.
- **Home:** featured title (cross-fades between the first 5 items, falls back to a text title when there's no logo), Continue Watching, catalog rows (each profile can reorder or hide them, synced in settings), My List. Catalogs that need input never appear on Home. Rows page through with `skip` as you scroll.
- **Detail page:** streams grouped by addon, in addon order, filling in as each addon answers.
- **Search:** queries every catalog that supports `search` in parallel, one row per catalog, debounced at 300ms.
- **Addon install:** paste a manifest URL, or open a `stremio://` deep link (registered as a URL handler on all three OSes). "Configure" opens the addon's `/configure` page in the system browser.
- **Stremio import/export:** connect a Stremio account on the Addons screen (password sent only to Stremio; its session key is kept on the device). Import merges Stremio's addons into Relix (same addon takes Stremio's config, nothing removed, Stremio's Local Files addon skipped). Export merges the user's own addons into Stremio with their original manifests, leaving Stremio's protected built-ins and Stremio-only addons alone.
- **Torrents:** not supported ([ADR 0008](docs/adr/0008-no-built-in-torrent-playback.md)). Torrent streams are hidden; debrid-configured addons provide URL streams instead.
- **Profiles:** see "Profiles and themes" below (ADR 0011). Kids mode is still deferred.
- **Navigation:** spatial focus from phase 1. Arrow keys, Enter and Esc work on every screen.
- **Look:** dark, Netflix-like. All colours, spacing and type live in one theme module so a designed theme can drop in later.
- **Looks:** Settings → Appearance switches between Netflix (top bar, hero, red) and Stremio (black, icon sidebar, search bar on every page, titled posters; purple only on Play and progress). The choice is a synced setting; every colour comes from `theme.rs`.
- **Player:** plays inside Relix's window (separate window only on Wayland), not forced fullscreen, with Relix's own Netflix-style controls (`player.lua`, embedded in the app): back + title, centre play/pause and ±10s, red timeline, subtitles & audio panel, speed, next episode and a countdown card near the end. Finishing an episode (or pressing Next) auto-plays the next one from the same release (`bingeGroup`). Progress comes back from libmpv events.
- **Defaults:** Cinemeta and OpenSubtitles v3 come preinstalled.

## Accounts and sync

- **Local-first:** the app works fully without an account. Signing in only enables sync, to the Relix server (address fixed at build time with `RELIX_SERVER`; no URL field in the app).
- **What syncs, per profile:** the addon list (one record), library items, progress, watched flags and settings.
- **Conflicts:** the latest write wins per record, ordered by server sequence numbers. Watched flags only grow, and unwatching is an explicit entry ([ADR 0004](docs/adr/0004-sync-conflict-rules.md)).
- **Account data:** stored readable on the server like Stremio ([ADR 0005](docs/adr/0005-server-side-account-data.md)): addons, library, progress, watched marks and settings. The server checks passwords (Argon2id hashes).
- **Login:** email and password on every device. QR/pairing deferred until a phone or TV app exists. No OAuth or passkeys in v1.
- **Email:** the official server verifies the email address with a code over SMTP. Self-hosters can turn verification off.
- **Admin addons:** the server admin publishes addons (`relix-server admin add|list|remove`, `RELIX_ADMIN_TOKEN`) that every signed-in account receives live. Users have one switch, on by default and synced; their own copy of an addon wins. Signed-out users get none.

## Shipping

- **CI:** GitHub Actions runs clippy and the tests on all three OSes.
- **Releases:**
  - Windows: NSIS installer with `libmpv-2.dll` bundled.
  - Linux: Flatpak and AUR.
  - macOS: `.app` with the libmpv dylibs bundled, unsigned until an Apple Developer account exists.
- **Updates:** signed self-update from the Relix server: downloads in the background, "Restart" banner ([ADR 0009](docs/adr/0009-signed-self-update.md)).
- **Telemetry:** none. Rotating local log file, with an "Open logs" button.
- **Licence:** GPL-3.0 for the app, AGPL-3.0 for the server.

## Performance budgets

- Cold start under 500ms: Home renders from SQLite before any network request.
- Frame time under 8ms while scrolling a Home screen with 20 rows (Freya hotpath bench).
- Idle RAM under 200MB, with the poster LRU cache bounded by size.
- Under 2s from picking a URL stream to its first frame, not counting the addon's own response time.

How to get there: request small posters, decode them off the main thread and shrink them to display size, keep a memory LRU plus a disk cache, virtualize rows and the row list, use one signal per data slice, and build release with `lto = "fat"` and `codegen-units = 1`.

## Testing

Targeted tests only: addon routing and extra encoding, sync merge rules, and server integration tests on in-memory SQLite. No UI tests.

## Phases

0. **Spikes:** the workspace builds; the addon client fetches Cinemeta's home rows and a stream list, with the routing tests passing; a Freya window shows Cinemeta rows; the app launches mpv on a URL stream.
1. **MVP:** Home, detail page with seasons and episodes, stream list, URL playback, installing addons, spatial focus.
2. **Library:** library, continue-watching, search, discover, subtitles.
3. **Accounts:** server, sync, password login on every device.
4. **Polish:** auto-play the next episode, more player features, design pass.

## Watch Together (closed preview), decided 2026-11-05

Built and released in one go, after testing on a real machine. ADR 0010.

- **Usernames:** unique, 3-20 characters (letters, digits, `_`), changeable. New sign-ups pick one, and existing accounts are asked once.
- **Friends:**
  - Requests by username: send, accept, decline, remove, block.
  - Presence: friends see you online and what you're watching. Either can be hidden in Settings.
  - Invites: invite friends to a party.
  - No direct messages.
- **Who can host:** only accounts enabled with `relix-server admin preview add <username>`. Anyone signed in and invited can join.
- **Party:** "Watch together" on a movie or episode page asks for a link and shows the title's poster and name. The party is private: join by invite link or code, or by invite from the friends list. No public parties in the preview.
- **Links:** a video in the host's Google Drive, never made public: each member signs in to Google in Relix, and the host's Relix shares the file with just their account (viewer, no email). Everyone streams it through a local relay with their own token. Direct `http(s)` video URLs also work. The link is checked before the party starts. While the Google Cloud project is in testing mode, every member's Gmail must be a listed test user.
- **Sync:**
  - Host-only control by default; the host can open control to everyone.
  - Drift beyond about 1.5 s is corrected, and late joiners jump to the party's position.
  - Everyone waits while anyone buffers.
  - The host role passes to the longest-present member, and the party ends when everyone leaves.
- **Chat:** a side panel in the player. Messages live in server memory only, while the party lasts.
- **After a party:** the host can delete the Drive file by hand. It goes to Drive's trash. This needs Relix connected to the host's Google Drive (OAuth, full Drive scope, Google Cloud project in testing mode).
- **Transport:** one WebSocket per signed-in app (presence, parties, chat). Party state is held in the server's memory, so a server restart ends running parties.

## Profiles and themes, decided 2026-11-29

ADR 0011. Built and released as nightlies, tested on real devices by the user.

- **Profiles:** a main profile and up to four more, each with a name and an avatar (a letter on a colour, or one of 32 CC0 pictures in four themes: People, Sketch, Pixel, Buddies).
  - **Separate per profile:** My List, Continue Watching and progress, watched marks, Not interested, For You, settings, theme and own themes.
  - **Shared by the account:** addons, sign-in, username, friends, Watch Together, this device's downloads.
  - **Who's watching?** shows at startup when there is more than one profile or the only one has a PIN, and from Switch profile (profile menu, phone side menu, Account page).
  - **Main profile only:** adding, editing and deleting profiles (Settings, Profiles tab); signing in and out; deleting the account.
  - **PIN:** optional, 4 digits, per profile; needs a signed-in account. Asked when the profile is chosen, and again after the time set in "Ask for PIN again" (every time, 15 minutes away, 1 hour away, never on this device). Forgotten: reset with the account's password.
  - **Can manage addons:** per profile, on by default. Off: the Addons page shows what's installed, without controls, and the admin addons switch is hidden.
  - **Sync:** profiles and their data sync with the account; the server is unchanged (other profiles' records use a prefixed kind).
- **Themes:** an Appearance tab in Settings. Each theme is a card with a preview in its colours and layout: built-in ones, then the viewer's own with Edit, Duplicate and Delete. The theme in use and own themes are per profile.
  - **Liquid Glass:** a built-in theme whose top bar or sidebar, buttons and the title page's panel are glass that bends the page behind them (`glass.rs`, the `liquid-glass` crate kept in `third_party/`). It needs a GPU: on software OpenGL, and in the web version, the theme is painted instead.
