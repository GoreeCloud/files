# Security and privacy

> The rules for originals and names are implemented in the engine and tested on computers. The rest is planned.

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

## Threats to the engine

**Files engineering** owns every line. The names are tests in [`engine/src/test`](engine/src/test/kotlin/com/goreecloud/files/engine).

| Threat | Rule | Test | State |
| --- | --- | --- | --- |
| The app stops, the phone restarts or the battery dies in the middle | The whole plan is in the journal first. Originals go last | `nothingIsLostAtAnyStep`, `aKilledProcessLosesNothing` | Tested on a computer |
| The storage reports an error at any step | One failure keeps every original. Nothing is repeated without being asked | `oneErrorAtAnyStepLosesNothingAndCanBeContinued` | Tested on a computer |
| A card or drive is pulled out | The operation waits and continues when it is back | `aCardPulledOutAtAnyStepLosesNothing` | Tested on a computer |
| A card or drive is damaged or lies about its size | Every copy is read back and compared before its original goes | `aDamagedCopyIsFoundAndTheOriginalStays` | Tested on a computer. See the limits |
| A file is overwritten | Nothing is ever replaced. The old file goes to Trash first, and only if the person chose that | `neverReplaces`, `aNameTakenAtTheLastMomentIsAskedAbout`, `skipDuringAMoveChangesNeitherFile` | Tested on a computer |
| Someone changes the original during the move | A changed original stays. A fresh file is read again before it goes | `anOriginalThatChangedAfterItsCopyStays`, `aFileThatNeverRestsIsLeftAlone` | Tested on a computer |
| A name leads outside the chosen folder | Every part of a path is checked | `aNameCanNeverLeadOutside`, `dangerousNamesFromAServerStayThere` | Tested on a computer |
| A link leads outside the chosen folder | Links are never followed, copied or emptied | `linksNeverLeadOutside`, `trashThatIsALinkIsRefused`, `linksStayWhereTheyAre` | Tested on a computer. See the limits |
| A server invents folders without end | More than a million items or 1,000 levels are refused before the start | `foldersWithoutEndAreRefused` | Tested on a computer |
| The journal is damaged | An unfinished last line is dropped. Any other damage stops the operation, and no file is touched | `aDamagedJournalIsNeverActedOn`, `aTornJournalEndIsRepaired` | Tested on a computer |
| Undo overwrites something newer | Undo never replaces. What is in the way is named | `undoSaysWhatIsInTheWayAndNeverReplacesIt` | Tested on a computer |
| Trash is emptied too early | Items without a date, or with a date in the future, are never deleted on their own | `onlyOldThingsLeaveTrashForGood` | Tested on a computer |
| Private names reach a log | Error messages contain no name or path | `anErrorNeverContainsAName` | Tested on a computer |

## Known limits of the engine
- **Reading back** can be answered from the phone's memory instead of the card. A fake card may then pass. Files must be able to read a card again after it was reconnected. Open, before the first usable app.
- **A link swap:** another app with the same rights could replace a folder with a link between the check and the use. Open, before the first usable app.
- **Memory cards formatted as FAT or exFAT** cannot promise that a rename survives a power loss. The test storage imitates this, a real card has not been tested.
- **Android itself is untested.** All tests ran on Linux computers.
- **The journal contains file names.** It stays in the app's private storage and is never sent or backed up.

## Threats that belong to later parts

| Threat | Rule | Planned test | Needed before |
| --- | --- | --- | --- |
| Someone picks up an unlocked phone | Optional lock with Android's own screen lock | The app stays locked after switching apps and restarting | First usable app |
| Another app asks for more than it was given | Access to single files and folders only | A test app tries other paths | First usable app |
| An app file or a disguised file is opened | A warning before opening | Files whose contents and names differ | First usable app |
| Someone reads the stored server passwords | A key in Android's protected keystore, never in logs or backups | Search of the app's data, logs and backup | Servers |
| A server is replaced by an impostor | A changed key stops the connection and asks | A test server with a new key | Servers |
| A server sends endless lists or never answers | Limits for time, names and sizes | A test server that misbehaves | Servers |

## Report a problem
Use [private vulnerability reporting](https://github.com/GoreeCloud/files/security/advisories/new). Please do not open a public issue for a security problem.

| Document control | Value |
| --- | --- |
| Status | In development |
| Internal document revision | rev.2 |
| External document version | 1.0.0 |
| Last edited | 2026-12-26T05:31:48+00:00 |
