# Architecture

> Planned. Nothing here is built.

## Modules

| Module | Job |
| --- | --- |
| `app` | Screens, navigation, widgets and settings |
| `engine` | Copy, move, check, journal, trash and undo. It contains no Android screens, so it can be tested alone and moved to Codi later |
| `storage` | One adapter for each kind of place: local, SD card and USB, SMB, SFTP and WebDAV |
| `index` | The search database on the phone, which can be deleted and rebuilt |
| `provider` | Makes connected places available to other apps through Android's file picker |

## Safe Move
1. Write the plan to the journal.
2. On the same storage, rename the file in one step.
3. Between two places, copy to a temporary name, save it to disk, and compare SHA-256 values.
4. Give the copy its final name without overwriting anything.
5. Remove the original, then mark the journal entry as finished.

**After an interruption,** the journal says what was planned and what was checked. The engine looks at the real files again before it continues. If it cannot tell what happened, it keeps both files and says so.

**A server that cannot return a checksum** is read back once and compared. This costs time, so the app shows it.

## Name conflicts

| Choice | Existing file | Moving file |
| --- | --- | --- |
| Keep both | Unchanged | Gets a new name |
| Replace | Goes to Trash first | Takes the name |
| Skip | Unchanged | Stays where it was |

## Data on the phone

| Record | Holds |
| --- | --- |
| Place | Name, kind, address, and a reference to a protected password |
| Operation | Kind, time, state, and whether it can be undone |
| Operation item | Source, destination, size, checksum and step reached |
| Trash item | Original folder, storage and expiry date |
| Pin and saved search | Order, name and query |
| Search entry | Name, type, size, date and extracted text. Can be rebuilt |

Settings, pins and saved searches can be exported and imported. Passwords are never exported.

## Android limits
- **All-files access** is a special permission that a person grants in system settings. Without it, Files works in the folders that the person picks. [Android documentation](https://developer.android.com/training/data-storage/manage-all-files)
- **Other apps' folders** under `Android/data` stay closed even with that permission. Files explains this instead of showing an empty folder.
- **The local network** needs a permission in apps built for Android 17. Files asks when the first server is added, not at startup. [Android documentation](https://developer.android.com/privacy-and-security/local-network-permission)
- **Long transfers** use the background services that Android offers for them, with a visible notification and a stop button.

## Language
The engine starts in Kotlin. Codi, GoreeCloud's own language, is not a Candidate yet, so it blocks nothing today. When it is, everything beneath the interface follows the Codi rule. Libraries for SMB, SFTP and WebDAV are outside code. Whether each one can be rewritten is answered in the library audit.

## Speed goals

| Measurement | Goal | Now |
| --- | --- | --- |
| Cold start | Under 1.5 seconds on a mid-range phone | Not measured |
| Folder with 100,000 items | Scrolls smoothly, first items in under 1 second | Not measured |
| SMB transfer | At least 80% of a plain SMB test on the same phone and network | Not measured |

| Document control | Value |
| --- | --- |
| Status | Planning |
| Internal document revision | rev.1 |
| External document version | 1.0.0 |
| Last edited | 2026-12-25T15:52:41+00:00 |
