# Profiles: several viewers on one account, synced without a server change

Decided 2026-11-29. An account has a main profile and up to four more. Each profile has its own My List, progress, watched marks, Not interested, settings, theme and own themes. Addons, the sign-in, the username, friends, Watch Together and this device's downloads belong to the whole account.

Modelled on Stremio's profiles (free for 3 profiles since 2026-11-26): a main profile, an optional PIN per profile, an "ask for PIN again after" setting, and a per-profile "can manage addons" permission. Stremio's blog doesn't describe the last one; it shows in its profile data (`isMaster`, `hasPin`, `canManageAddons`) as read by third-party tools.

## How it's stored

- The main profile is the one every install already has. Its records sync under their plain kinds, as before.
- The other profiles are records of the main profile: kind `profiles`, key the profile's id, value its name, colour, PIN hash and permission (`null` once deleted). The main profile's own entry has the key `main`.
- Another profile's data is stored locally under its id, and synced under the kind `p/<id>/<kind>`. The server stores kinds as plain text, so it needs no change and no migration. Versions before profiles keep working: they see the main profile and ignore the rest.

Rejected: a profile column on the server. It needs a migration and a protocol change, and old apps would have to be taught about it; the prefixed kind gives the same result.

Rejected: addons per profile (Stremio's choice, per third-party reports). A household installs addons once; the permission covers the case of someone who shouldn't change them.

## Consequences

- The PIN is a 4-digit code hashed with the profile's id. It keeps people out of each other's profiles in the app; it is not protection against someone with the device's files or the account's password. A PIN needs a signed-in account, because the account's password is how a forgotten PIN is reset.
- Only the main profile manages profiles, signs in and out, and deletes the account. A profile without "can manage addons" sees the Addons page without its controls.
- Deleting a profile empties its records (each becomes `null` and syncs up), so the account keeps nothing of it; other devices forget its records when they see it deleted.
- Switching profiles rebuilds the app's state from scratch (the session is keyed by the profile), so nothing of one profile can show in another.
- Kids profiles (content filtering by age rating) are not part of this.
