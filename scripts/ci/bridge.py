#!/usr/bin/env python3
"""The generated Flutter bridge is versioned; this tells when it must be generated again.

`--check` compares what the generator reads with the fingerprint stored beside the bridge.
`--stamp` stores the fingerprint and is called by scripts/generate-bridge.sh only.
"""
import argparse
import hashlib
from pathlib import Path
import re
import sys

ROOT = Path(__file__).resolve().parents[2]
FINGERPRINT = Path('flutter/bridge.sha256')
FILES = ('src/bridge_generated.rs', 'src/bridge_generated.io.rs',
         'flutter/lib/generated_bridge.dart', 'flutter/lib/generated_bridge.freezed.dart',
         'flutter/macos/Runner/bridge_generated.h', 'flutter/ios/Runner/bridge_generated.h')
INPUTS = ('src/flutter_ffi.rs', 'scripts/generate-bridge.sh')


def c_declarations(source):
    """cbindgen copies the C functions of the whole crate to the header, so a change to one of
    them needs a new bridge even when flutter_ffi.rs is the same."""
    found = re.findall(r'cbindgen:[^\n]*', source)
    for match in re.finditer(r'extern\s+"C"\s*(fn\b[^{;]*|\{)', source):
        text = match[1]
        if text == '{':
            depth, end = 1, match.end()
            while depth and end < len(source):
                depth += {'{': 1, '}': -1}.get(source[end], 0)
                end += 1
            text = source[match.start():end]
        found.append(text)
    return [re.sub(r'\s+', ' ', text).strip() for text in found]


def fingerprint(root):
    digest = hashlib.sha256()

    def add(name, data):
        digest.update(f'{name}\0{len(data)}\0'.encode() + data)

    for name in INPUTS:
        add(name, (root / name).read_bytes().replace(b'\r\n', b'\n'))
    for path in sorted((root / 'src').rglob('*.rs'), key=lambda path: path.as_posix()):
        name = path.relative_to(root).as_posix()
        if name in INPUTS or name in FILES:
            continue
        declarations = c_declarations(path.read_text(encoding='utf-8'))
        if declarations:
            add(name, '\n'.join(declarations).encode())
    return digest.hexdigest()


def stale_reason(root):
    missing = [name for name in FILES if not (root / name).is_file()]
    if missing:
        return 'missing ' + ', '.join(missing)
    path = root / FINGERPRINT
    if not path.is_file() or path.read_text().strip() != fingerprint(root):
        return 'the FFI, a C function or the generator changed'
    return None


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    group = parser.add_mutually_exclusive_group(required=True)
    group.add_argument('--check', action='store_true')
    group.add_argument('--stamp', action='store_true')
    args = parser.parse_args()
    if args.stamp:
        (ROOT / FINGERPRINT).write_text(fingerprint(ROOT) + '\n')
        return
    reason = stale_reason(ROOT)
    if reason:
        print(f'[bridge] outdated: {reason}. Run scripts/generate-bridge.sh and commit the result.')
        sys.exit(1)
    print('[bridge] the versioned bridge is up to date')


if __name__ == '__main__':
    main()
