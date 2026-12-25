# GoreeCloud Files

**My files. My devices. My control.**

A native Android file manager that never loses a file. It copies, checks every copy, and only then removes the original. Every change is listed with an Undo button beside it.

It is free and open source, and it works without an account or the internet. There are no ads, trackers or paid features, and AI is optional and off.

> **Planning.** This repository holds documents only. There is no application code, build or release yet.

## What will set it apart

| | |
| --- | --- |
| **Safe Move** | Originals stay until every copy has been checked, even if the phone restarts or the card is pulled out |
| **Undo timeline** | Moves, renames and deletions can be undone, or the app says beforehand why not |
| **Storage folder** | Storage drawn as sheets standing in a folder. Tap one to see what fills it |
| **Compare** | Two folders side by side, with what is missing, newer or different |
| **One namespace** | Phone, SD card, USB, home server and [Drive](https://github.com/GoreeCloud/drive) behave the same way |

## How it will be built

| Part | Technology |
| --- | --- |
| App | Kotlin and Jetpack Compose with [GoreeCloud UI](https://github.com/GoreeCloud/gc-ui) |
| Engine | A separate module without screens, tested by failing on purpose at every step |
| Places | Local storage, SD card and USB, SMB, SFTP and WebDAV |
| Platform | Android 11 and later. Planned and untested |

## Find your way around

- [Roadmap](docs/ROADMAP.md)
- [Planned features](docs/PLANNED%20FEATURES.md) and [implemented features](docs/IMPLEMENTED%20FEATURES.md)
- [Architecture](docs/ARCHITECTURE.md)
- [Integrations](docs/INTEGRATIONS.md)
- [Competitive objectives](docs/COMPETITIVE-OBJECTIVES.md)
- [Security and privacy](SECURITY.md)
- [Changelogs](docs/CHANGELOGS.md)

## Setup

There is nothing to install or build yet. To check the documents, run `python3 scripts/check_docs.py`.

## License

[Apache-2.0](LICENSE). No outside code is included yet. The name and icon are not covered by the code license. An earlier Linux app of the same name was GPL-3.0-or-later. None of its code is here.

| Document control | Value |
| --- | --- |
| Status | Planning |
| Internal document revision | rev.1 |
| External document version | 1.0.0 |
| Last edited | 2026-12-25T15:52:41+00:00 |
