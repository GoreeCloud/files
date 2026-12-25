# Planned features

Everything here is planned. Nothing is built. Stages are in the [roadmap](ROADMAP.md).

## Signature features

| Feature | What it does | Accepted when | Stage |
| --- | --- | --- | --- |
| Safe Move | Copies, checks every copy against the original, and only then removes the original | No interruption loses an original, and the move continues from the last checked file | 1 and 2 |
| Undo timeline | Lists every move, rename, unpack and deletion with Undo | Undo restores names, folders and dates, or says beforehand why it cannot | 1 and 2 |
| Storage folder | Draws storage as sheets standing in the folder from the app icon. The height is the space used | The figures match Android's own, and a tap lists what fills the space | 2 |
| Compare | Shows what is missing, newer or different in two folders before anything is copied | A prepared pair of folders gives the exact expected list | 4 |
| One namespace | Phone, SD card, USB, home server and Drive behave the same way, also for other apps through Android's file picker | The same tests pass for every kind of place | 3 |

## Advanced

| Feature | Accepted when | Stage |
| --- | --- | --- |
| Transfer queue with pause and resume | A paused transfer continues after a restart without copying finished files again | 2 and 3 |
| Two panels on tablets and foldables, tabs on phones | Both work with touch, keyboard and a screen reader | 4 |
| Batch rename with a live preview | Name conflicts appear before the start, and one tap undoes all of it | 4 |
| Trash on every writable place, 30 days by default | Restoring works after a restart. A place without trash says so before deleting | 1 and 2 |
| Checksums, hidden files, saved searches, pinned places | Each works on every kind of place that supports it | 2 to 4 |
| Keyboard shortcuts | A move can be completed without touch | 4 |

## Intelligent, on the phone

| Feature | Accepted when | Stage |
| --- | --- | --- |
| Duplicate finder | Only files with equal contents are called duplicates | 4 |
| Large and forgotten files | Nothing is ever deleted without a choice | 4 |
| Suggested folders based on past moves | Suggestions stay on the phone and can be turned off and cleared | 4 |
| Search inside documents | The search database can be deleted and rebuilt | 4 |

## AI, off until someone connects a server

| Feature | Accepted when | Stage |
| --- | --- | --- |
| Find a file by describing it | The app says what is sent before the first use | 5 |
| Suggest names and folders | Every suggestion is shown first and can be undone | 5 |

The AI settings accept a self-hosted GoreeCloud AI server or an OpenRouter key. Nothing essential needs AI.

## In every GoreeCloud app
Grouped and searchable settings, a support center with help, FAQ and troubleshooting, bug reports and feature requests, verified links, the version, build, channel, date and revision, an About page with license and acknowledgments, a changelog, updates and known issues. Shared GoreeCloud parts are reused. Stage 6.

## Left out on purpose
- Ads, tracking, paid features and accounts for local use.
- Unencrypted FTP in the first version, and SMB 1 in every version.
- Direct connections to commercial cloud services in the first version. WebDAV and Drive come first.
- Root access. Privileged access belongs to Android Access.

| Document control | Value |
| --- | --- |
| Status | Planning |
| Internal document revision | rev.1 |
| External document version | 1.0.0 |
| Last edited | 2026-12-25T15:52:41+00:00 |
