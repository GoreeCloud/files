# GoreeCloud Files

**My files. My devices. My control.**

A native Android file manager that never loses a file. It copies, checks every copy, and only then removes the original. Every change is listed with an Undo button beside it.

It is free and open source, and it works without an account or the internet. There are no ads, trackers or paid features, and AI is optional and off.

> **Early development.** The safety engine exists and is tested on computers and in Android emulators. There is no app to install yet, and nothing has run on a real phone.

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
| Engine | A separate module without screens, tested by failing on purpose at every step. Built |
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

There is nothing to install yet. The engine is built and tested with JDK 21 and Gradle 9.4.1:

```
gradle :engine:test
python3 scripts/check_docs.py
```

The tests stop the engine at every single step, pull out the storage, damage copies and end the process by force. They use made-up files in a temporary folder and take about three minutes.

The same tests run on Android itself with `scripts/test_on_android.sh emulator-5554`. The script installs nothing and refuses a real phone unless it is told that the owner agreed.

## License

[Apache-2.0](LICENSE). No outside source was copied. The engine uses the Kotlin standard library (Apache-2.0). JUnit 4 (EPL-1.0) is used for tests only and is not part of the app. The name and icon are not covered by the code license. An earlier Linux app of the same name was GPL-3.0-or-later. None of its code is here.

| Document control | Value |
| --- | --- |
| Status | In development |
| Internal document revision | rev.3 |
| External document version | 1.0.0 |
| Last edited | 2026-12-26T10:53:30+00:00 |
