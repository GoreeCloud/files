# Linux copy operation journal (development)

Create a separate existing directory owned by the effective user with exact mode 0700, outside the selected copy root where practical. The journal does not initialize directories or accept symbolic links. Example with synthetic data:

```sh
mkdir -m 700 ./private-journal
gc-files copy-journaled ./private-journal op-001 ./fixture source copied --apply
gc-files journal-status ./private-journal op-001
```

The immutable v1 intent includes operation ID, root device/inode, byte limit and hex-encoded source/destination path bytes. Hex is not encryption. The outcome records only ID, publication state and byte count. Each record is written to an unnamed temporary inode, synchronized, linked without replacement and followed by directory sync. Intent must be committed before copy starts. Duplicate operation IDs are permanently refused within the same retained journal. No automatic retry, cleanup, deletion, replay or destination inference. A missing outcome means interrupted OR still in progress, even when a destination exists. A copy error is conservatively unconfirmed. A journal outcome write error must be investigated, not retried. Status reads and validates records without writing; a recorded publication does not prove the destination still exists or has not changed. Retain the journal; do not reuse IDs or relocate records between journals.

The CLI uses a 64 MiB limit and explicit apply. It returns 0 for recorded publication or a successful read reporting Missing, 4 for ambiguous state, 1 for status IO/invalid record failures (copy execution errors after opening the root and journal conservatively return 4), 2 for invalid command syntax. The old copy-new command is unjournaled. Only this narrow Linux regular-file copy is supported. No network listener, remote authorization, general move/delete, queue, cancellation, content hashes, metadata preservation, automatic repair or power-loss guarantee. Kernel/filesystem support for openat2, O_TMPFILE, link and fsync is required. Trusted owner and local filesystem only: same-UID tampering, pre-existing hard links, root relocation, concurrent source modification and filesystem durability semantics are not fully controlled. A failed directory sync may leave a visible outcome that is not proven durable across power loss. Tests cover abrupt process exit before/after publication, concurrent duplicate claims, malformed/orphan records, permissions, symlinks and collisions. They are not power-cut or malicious-owner tests.
