# Security and privacy

> The rules for originals and names are implemented in the engine and tested on computers and in Android emulators. The rest is planned.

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

**Files engineering** owns every line. “Tested” means on Linux computers and in emulators for Android 11 and 16, with app storage, shared storage and a FAT card. No real phone was used. The names are tests in [`engine/src/test`](engine/src/test/kotlin/com/goreecloud/files/engine).

| Threat | Rule | Test | State |
| --- | --- | --- | --- |
| The app stops, the phone restarts or the battery dies in the middle | The whole plan is in the journal first. Originals go last | `nothingIsLostAtAnyStep`, `aKilledProcessLosesNothing` | Tested |
| The storage reports an error at any step | One failure keeps every original. Nothing is repeated without being asked | `oneErrorAtAnyStepLosesNothingAndCanBeContinued` | Tested |
| A card or drive is pulled out | The operation waits and continues when it is back | `aCardPulledOutAtAnyStepLosesNothing` | Tested |
| A card or drive is damaged or lies about its size | Every copy is read back and compared before its original goes | `aDamagedCopyIsFoundAndTheOriginalStays` | Tested. See the limits |
| A file is overwritten | Nothing is ever replaced. The old file goes to Trash first, and only if the person chose that | `neverReplaces`, `aNameTakenAtTheLastMomentIsAskedAbout`, `skipDuringAMoveChangesNeitherFile` | Tested |
| Someone changes the original during the move | A changed original stays. A fresh file is read again before it goes | `anOriginalThatChangedAfterItsCopyStays`, `aFileThatNeverRestsIsLeftAlone` | Tested |
| A name leads outside the chosen folder | Every part of a path is checked | `aNameCanNeverLeadOutside`, `dangerousNamesFromAServerStayThere` | Tested |
| A link leads outside the chosen folder | Links are never followed, copied or emptied | `linksNeverLeadOutside`, `trashThatIsALinkIsRefused`, `linksStayWhereTheyAre` | Tested. See the limits |
| A server invents folders without end | More than a million items or 1,000 levels are refused before the start | `foldersWithoutEndAreRefused` | Tested |
| The journal is damaged | An unfinished last line is dropped. Any other damage stops the operation, and no file is touched | `aDamagedJournalIsNeverActedOn`, `aTornJournalEndIsRepaired` | Tested |
| Undo overwrites something newer | Undo never replaces. What is in the way is named | `undoSaysWhatIsInTheWayAndNeverReplacesIt` | Tested |
| Trash is emptied too early | Items without a date, or with a date in the future, are never deleted on their own | `onlyOldThingsLeaveTrashForGood` | Tested |
| Private names reach a log | Error messages contain no name or path | `anErrorNeverContainsAName` | Tested |

## Known limits of the engine
- **Reading back** can be answered from the phone's memory instead of the card. A fake card may then pass. Files must be able to read a card again after it was reconnected. Open, before the first usable app.
- **A link swap:** another app with the same rights could replace a folder with a link between the check and the use. Open, before the first usable app.
- **Memory cards formatted as FAT or exFAT** cannot promise that a rename survives a power loss. The test storage imitates this. The tests pass on the emulated card of an emulator, but a real card has not been tested.
- **No real phone was tested.** Android ran in emulators only.
- **File dates** are exact to one second on Android and to two seconds on a FAT card.
- **An empty file of another app** can disappear in one rare case: it appears under exactly the name that a move is about to take, and Files is stopped at that moment. A file with contents is never touched.
- **Very deep folders** are slow in the shared storage of Android 11: 400 levels took three minutes. Android 16 needed two seconds.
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
Security problems in Files go to **GoreeCloud Support**, like those of every GoreeCloud product. Please don't open a public issue.

1. Open the [private form](https://github.com/GoreeCloud/support/security/advisories/new). Only GoreeCloud can read what you write there. You need a GitHub account.
2. Write "Files", and the version or the commit.
3. Say what happens and how to make it happen again. Leave out passwords, keys and personal data, yours and those of other people.

Support has no server of its own yet. Until it has, this form on GitHub takes its place.

| Document control | Value |
| --- | --- |
| Status | In development |
| Internal document revision | rev.4 |
| External document version | 1.0.0 |
| Last edited | 2027-01-02T02:43:24+00:00 |
