# File paste on macOS

MacOS cannot use `fuse` because of [macfuse is not supported by default](https://github.com/macfuse/macfuse/wiki/Getting-Started#enabling-support-for-third-party-kernel-extensions-apple-silicon-macs).

1. Use a temporary file `/tmp/rustdesk_<uuid>` as a placeholder in the pasteboard.
2. Uses `fsevent` to observe files paste operation. Then perform pasting files.

Clipboard file contents use the remote session's transport, including when the
source is Windows. macOS requests at most 1 MiB per reply and allows 60 seconds
for each reply, so video traffic or a slow connection does not hit the former
five-second deadline for a 4 MiB block. Failed sends propagate immediately.

The placeholder and observer remain available for repeated Finder pastes until
the remote file clipboard is replaced, cleared, or its context is shut down.
Only the pasted placeholder is removed when the actual download starts. Arboard
returns a filesystem path, so both `/tmp` and its macOS alias `/private/tmp` must
be recognized as our own placeholder to prevent clipboard feedback to the source.

Regression tests (run on macOS):

```sh
cargo test -p clipboard --features unix-file-copy-paste --lib
cargo test --features flutter,unix-file-copy-paste --lib macos_file_url_tests
```

## Files

### `pasteboard_context.rs`

The context manager of the paste operations.

### `item_data_provider.rs`

1. Set pasteboard item.
2. Create temp file in `/tmp/.rustdesk_*`.

### `paste_observer.rs`

Use `fsevent` to observe the paste operation with the source file `/tmp/.rustdesk_*`.

### `paste_task.rs`

Perform the paste.
