# Security

This developer foundation is not a production service. Run only as the ordinary local user on trusted directories; path-based operations are not a hostile-writer or remote-access boundary. Do not expose CLI commands to arbitrary remote callers. Do not include private file names, contents, credentials or paths in public reports. Report suspected vulnerabilities privately through GitHub private vulnerability reporting if enabled, or contact the maintainer through a verified private channel. No security support or release status is claimed.

The scoped copy prototype is restricted to explicit local roots and new names; see docs/SCOPED-COPY.md for hard-link, concurrent modification, kernel/filesystem and crash-recovery limitations. Never expose as a remote endpoint.

The optional local journal stores hex-encoded path bytes (not encryption) in a private 0700 directory with 0600 records. Never use it as shared remote state or automatically replay interrupted intents. See docs/OPERATION-JOURNAL.md.

The in-process access registry is a policy foundation for trusted host administration and authenticated-principal dispatch, not authentication or a transport. Never expose registry administration or the existing CLI to remote callers; see docs/ACCESS.md.

The bounded JSON gateway contract is not a remote service. An authenticated caller and independent transport controls are required before exposure; see docs/GATEWAY-CONTRACT.md.

The reader harness requires a trusted verifier and does not authenticate by itself. Never bind it to a live listener or trust user-controlled session labels. See docs/TRANSPORT-BOUNDARY.md.

Client SDK response validation is defense in depth, not proof of authenticated origin or freshness. Render decoded names as untrusted text, retain exact path_hex for identity; see docs/CLIENT-SDK.md.

The web workspace has a fictional in-memory adapter and no live endpoint. The optional browser test serves allowlisted static assets on a transient loopback listener only. See docs/WEB-WORKSPACE.md.
