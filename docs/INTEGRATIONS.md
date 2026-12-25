# Integrations

Everything here is planned. Nothing is connected or tested.

## The six platform systems

| System | Use in Files | Needed for local use |
| --- | --- | --- |
| GoreeCloud UI | Screens, widgets, setup wizard and tips | Yes, built in |
| GoreeCloud Identity | Sign-in for Drive only | No |
| GoreeCloud Mesh | Optional: other apps may list and search folders that the person approves. Off by default | No |
| Open Sync | Settings, pinned places and saved searches. Never files or passwords | No |
| Wardveil | Checks APKs and disguised file types before they are opened | No |
| GoreeShield | Removes location and hidden details from photos before sharing | No |

## Other GoreeCloud products

| Product | Connection |
| --- | --- |
| Drive | A place in Files, through its supported file access |
| Compress | Opens and makes archives. Android's ZIP support covers unpacking until then |
| Viewer | Opens documents after the quick preview |
| APK Installer | Receives APK files |
| Android Access | Blocked folders, only within a permission given there |
| Spaces | Keeps files of separate spaces apart. To be assessed |
| Backup | Shows whether a folder is covered |
| GoreeCloud AI | Optional, with the person's own server or key |
| Support | Bug reports and requests, once it exists |

## Android
File picker provider, share menu, opening files from other apps, widgets, app shortcuts, and notifications for transfers.

## Open standards
SMB 2 and 3, SFTP and WebDAV. The libraries are chosen after the audit.

## Control from outside
An Android app has no command line of its own. Scoped listing and searching through Mesh covers that need. Remote changes to files belong to Mobile Commander, not to Files.

| Document control | Value |
| --- | --- |
| Status | Planning |
| Internal document revision | rev.1 |
| External document version | 1.0.0 |
| Last edited | 2026-12-25T15:52:41+00:00 |
