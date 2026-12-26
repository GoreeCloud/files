# Architecture

> The `engine` module exists and is tested on computers and in Android emulators. Everything else is planned.

## Modules

| Module | Job |
| --- | --- |
| `app` | Screens, navigation, widgets and settings |
| `engine` | Copy, move, check, journal, trash and undo. It contains no Android screens, so it can be tested alone and moved to Codi later |
| `storage` | One adapter for each kind of place: local, SD card and USB, SMB, SFTP and WebDAV |
| `index` | The search database on the phone, which can be deleted and rebuilt |
| `provider` | Makes connected places available to other apps through Android's file picker |

## Safe Move
1. Look at everything, ask about every name that is taken, and write the whole plan to the journal.
2. On the same storage, move each file in one step.
3. Between two places, copy to a temporary name, save it to disk, read it back, and compare SHA-256 values.
4. Give the copy its final name without overwriting anything.
5. Remove the originals after **every** copy was checked. One failure keeps all of them.
6. Mark the operation as finished.

**After an interruption,** the journal says what was planned and what was checked. The engine looks at the real files again before it continues. If it cannot tell what happened, it keeps both files and says so.

**Nothing repeats itself.** After an error the person decides whether to continue or to stop. Stopping keeps every original that is still there, and what was finished can be undone.

## How the engine works

| Part | What it does |
| --- | --- |
| Plan | Never changes after the start, except for a new name or answer that the journal records first |
| Journal | One file for each operation, only ever added to. Each line has a checksum. What must be known later is saved to disk before the next step. Finished steps are saved in groups, because the real files prove them |
| Temporary copy | A hidden file in the target folder, named after the operation. It is removed if the operation stops |
| Name | Java cannot rename without replacing. So the engine first takes the free name with a tiny file of its own, and replaces only that file. If an interruption cuts that file off, the engine recognizes the rest by the journal and removes it |
| Trash | A hidden folder, `.goreecloud-trash`, on the same storage. Each item keeps a note with its old place and date, so it can be restored without the journal |
| Undo | An operation like any other. It is written down, can be interrupted, and never replaces anything |
| Links | Stay where they are. They are never followed |

Only one engine uses a journal at a time, and it runs one operation after the other.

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
| Operation item | Source, destination, size, date, checksum and step reached |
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
| Safe Move of many small files between two places | Still to be set on a real phone | About 1 ms each inside the app's storage, 12 ms in shared storage and on a card, in an Android 16 emulator. Not measured on a phone |

| Document control | Value |
| --- | --- |
| Status | In development |
| Internal document revision | rev.3 |
| External document version | 1.0.0 |
| Last edited | 2026-12-26T10:53:30+00:00 |
