# Security and privacy

> Planned. Nothing here is implemented or tested yet.

## Rules
1. **Originals are protected.** A file is removed only after its copy was checked, or after it is in Trash.
2. **Names are untrusted.** A file name from a server, an archive or another app can never lead outside the chosen folder. Links to other folders are not followed during a move or a deletion.
3. **Passwords for servers** are encrypted with a key in Android's protected keystore. They never appear in logs, backups, exports or sync.
4. **Connections** are encrypted. SMB 1 is refused, unencrypted FTP is left out, and a changed server key stops the connection and asks.
5. **Permissions** are asked for when they are needed. Refusing one leaves the rest of the app working.
6. **Other apps** get only the file or folder that the person picked for them.
7. **Risky files:** an APK and a file whose contents do not match its name get a warning before they are opened.
8. **No cryptography of our own.** Proven libraries only.

## Privacy
- No ads, trackers or paid features. No account for local use.
- Nothing leaves the phone except to a place that the person added.
- Activity stays on the phone, and the person can clear it.
- Before sharing a photo, Files offers to remove its location and other hidden details.
- Analytics belongs to this app alone, is off, and starts only after someone agrees.
- AI is off. The app says what is sent, and where, before the first use.
- Widgets hide file names until the person allows them.

## Threats to work through first

| Threat | First answer |
| --- | --- |
| The app stops in the middle of a move | Journal, checked copies, originals last |
| An SD card or USB drive is damaged or lies about its size | Checksums after writing |
| A harmful server sends dangerous names or endless lists | Path rules and limits |
| Someone picks up an unlocked phone | Optional lock with Android's own screen lock |
| Another app asks for more than it was given | Access to single files and folders only |

## Report a problem
Use [private vulnerability reporting](https://github.com/GoreeCloud/files/security/advisories/new). Please do not open a public issue for a security problem.

| Document control | Value |
| --- | --- |
| Status | Planning |
| Internal document revision | rev.1 |
| External document version | 1.0.0 |
| Last edited | 2026-12-25T15:52:41+00:00 |
