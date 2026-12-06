# Shared env files

People who can push to the same GitHub repo share its env files from the env view ("Team"), end to end encrypted: the
API keeps only ciphertext and public keys, and never sees a value or a key that opens one.

Where things are:

- **API**: `orbiterm-api` `src/envshare.ts`, `migrations/077_env_share.sql`.
- **Mac**: `EnvCrypto.swift` (the primitives below, CryptoKit), `EnvShare.swift` (`EnvTeam`, the model and its API
  calls), `EnvTeamView` and the "Team" button in `EnvView.swift`; `EnvFiles.create` makes a pulled file that isn't there.
- **Windows**: `src/envcrypto.js` (node:crypto), `src/envshare.js` (main process: keys, API calls), `pages/env.js` (the
  view). The page never holds a key: it asks the main process, as it does for the env files themselves.
- **Vectors**: `mac/tests/envcrypto-vectors.json`, checked by `mac/tests/envcrypto.selfcheck.js` (node) and
  `mac/tests/envcrypto/run.sh` (Swift, built with `EnvCrypto.swift`). Each side opens what the other made.
- **Flow check**: `windows/tests/envshare.selfcheck.js`, two PCs against a stand-in API: start, ask, approve, push, pull,
  remove, rotate, a tampered file refused. The API's own: `orbiterm-api` `src/envshare.test.ts` (local database).

## The API

| Call | Who | What |
| --- | --- | --- |
| `PUT /v1/env/device {pub}` | any computer | its public key; a new one leaves every team it was in (rotation) |
| `POST /v1/env/verify {repo}` | linked to GitHub | the GitHub address to open |
| `GET /v1/env/state?repo=` | any | membership; to a member, the team: computers, files (no ciphertext) |
| `POST /v1/env/:id/init {box}` | member | generation 1, wrapped to itself |
| `POST /v1/env/:id/join` | member | asks |
| `POST /v1/env/:id/approve {device, box, gen}` | approved | lets an asking computer in |
| `DELETE /v1/env/:id/devices/:device` | itself, or approved | out; an approved one marks the team for rotation |
| `GET /v1/env/:id/key` | approved | its box of the current generation and who made it |
| `GET`, `PUT`, `DELETE /v1/env/:id/files` | approved | the ciphertext; a write names the version it read (`conflict` otherwise) |
| `POST /v1/env/:id/rotate {gen, boxes, files}` | approved | the next generation for exactly the computers still in, every file again |

At most 20 files a team, 256 KB a file. Every member's apps get `{type: "env", repo}` on the live socket when the team
changes; the views also look again every 6 seconds while open.

## Who is in a team

A team is a GitHub repo, by its numeric id (a rename or a transfer keeps it). An Orbiterm account is a member while it
has a verification younger than 7 days:

1. The app asks `POST /v1/env/verify {repo: "owner/name"}` and opens the GitHub sign-in it gets back (scope `repo`, the
   narrowest that sees a private repo, with PKCE and a sealed state, as the account's GitHub sign-in).
2. The callback exchanges the code, reads `GET /user` and `GET /repos/{owner}/{name}`, and revokes the token at once
   (`DELETE /applications/{client_id}/token`). The token is never written anywhere: not to the database, not to a log
   (the callback's `code` and `state` are redacted from the request log).
3. Only when GitHub's user is the account's own linked GitHub account (`devices.github_id`) and `permissions.push` is
   true is the membership written: repo id, name, the login, and when.

A verification that comes back without push access ends the membership: that account's computers lose their access
and the team's key is rotated (below). One that only grew old just waits for the next verification; nothing rotates.

## Keys

| Key | What | Where it lives |
| --- | --- | --- |
| device key | X25519, one per computer | Mac: `KeyFile` `env-device-<api>` (0600). Windows: `safeStorage`, `env-device-<api>.bin` in userData |
| team key | 32 random bytes, one per repo and generation | only wrapped to each approved computer (`env_keys`) |
| file key | HKDF of the team key | derived when used, never stored |

Fingerprints (shown when asking and approving): `SHA-256("orbiterm env fp v1\n" ‖ pub)`, the first 10 bytes as 5 groups
of 4 upper-case hex digits. The team's code (shown to every member, the same everywhere when nobody tampered with
anything): `SHA-256("orbiterm env team v1\n" ‖ repoId ‖ "\n" ‖ gen ‖ "\n" ‖ teamKey)`, the first 6 bytes as 3 groups of 4.

### Wrapping a team key for a computer

Authenticated both ways: the box opens only with the receiver's key, and only if the sender's device key made it.

```
eph            = new X25519 key
s1             = X25519(eph.priv, receiver.pub)       s2 = X25519(sender.priv, receiver.pub)
(either all zero: refused)
k              = HKDF-SHA256(ikm = s1 ‖ s2, salt = eph.pub ‖ sender.pub ‖ receiver.pub, info = "orbiterm env wrap v1", 32)
aad            = "orbiterm env key v1\n" repoId "\n" gen "\n" receiverDeviceId "\n" senderDeviceId
box            = eph.pub (32) ‖ nonce (12, random) ‖ AES-256-GCM(k, nonce, teamKey, aad) (32 + 16 tag)   = 92 bytes
```

The receiver opens with `s1 = X25519(receiver.priv, eph.pub)`, `s2 = X25519(receiver.priv, sender.pub)`.

### A file

```
fk   = HKDF-SHA256(ikm = teamKey, salt = "", info = "orbiterm env file v1\n" repoId "\n" gen, 32)
aad  = "orbiterm env file v1\n" repoId "\n" gen "\n" path "\n" version
ct   = nonce (12, random) ‖ AES-256-GCM(fk, nonce, the file's bytes, aad)
```

`version` is the one the file has once this write lands (the API counts up by one and refuses any other base), so a
ciphertext can't be served under another file's name, generation or version.

## Joining, approving, leaving

- The first verified member to open the team makes generation 1 and wraps it to their own computer (`init`).
- Another computer asks (`join`). Any approved computer of any member sees the ask with the asker's GitHub login and
  fingerprint, and the asker's view shows its own fingerprint to read out. Approving wraps the current team key to it.
  The API can't approve anyone: approving takes the team key.
- Removing a computer (yours, or a teammate's who left) or a lost membership marks the team for rotation. The next
  approved computer that opens the view makes generation n+1, wraps it to every computer still approved whose account is
  still a member, and encrypts every file again, all in one call that the API takes only whole.

## What this does and doesn't protect against

- A copy of the database, a log or a backup: no value, no team key, no file key in it.
- A malicious API that hands out its own public keys: it can't approve a computer (no team key). It could put its own
  key forward as an approver's and give a new computer a team key of its own: that computer then can't open any file the
  team already has (the view says the team key doesn't match) and shows another team code than everyone else's. Compare
  the fingerprint when approving, and the team code once.
- Rolling back: the API could serve an older version of a file, whole and consistent. It can't change one.
- Someone removed keeps what they already saw. Rotation protects what comes after; change the secrets themselves when
  someone leaves (the view says so).
- Nothing of a file reaches a log, a note or an AI tool: on the Mac the values stay in the env model, on Windows in the
  main process and the env page of the window that asked, as for the local env files.
