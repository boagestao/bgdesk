#!/usr/bin/env python3
"""Keep compiled third-party crates between releases.

`--key` identifies the dependency set; the version of BGDesk is not part of it.
`--prune` leaves only third-party crates in target/. BGDesk's own crates are compiled in every
release, and the private configuration compiled into them must never reach a cache.
`--age-sources` runs after `cargo fetch`: a Git dependency is identified by its commit, but Cargo
compares dates and would run its build script again for a new checkout.
"""
import argparse
import hashlib
import os
from pathlib import Path
import re
import shutil

ROOT = Path(__file__).resolve().parents[2]
AGED = 1_000_000_000
LOCKS = ('Cargo.lock', 'libs/portable/Cargo.lock')
UNIT = re.compile(r'^(?:lib)?(?P<crate>.+)-(?P<hash>[0-9a-f]{16})(?:$|[.-])')


def load_toml(path):
    import tomllib  # Missing in the Python of the Linux build image, which only ages the sources.
    return tomllib.loads(path.read_text(encoding='utf-8'))


def packages(root):
    for lock in LOCKS:
        yield from load_toml(root / lock)['package']


def key(root):
    digest = hashlib.sha256()
    third_party = sorted({(p['name'], p['version'], p['source'], p.get('checksum', ''))
                          for p in packages(root) if 'source' in p})
    digest.update(repr(third_party).encode())
    manifests = [root / 'Cargo.toml', root / '.cargo/config.toml', *(root / 'libs').rglob('Cargo.toml')]
    for path in sorted(manifests, key=lambda path: path.as_posix()):
        # Features and profiles select what is compiled; BGDesk's version does not.
        text = re.sub(r'(?m)^version\s*=.*$', '', path.read_text(encoding='utf-8').replace('\r\n', '\n'))
        digest.update(path.relative_to(root).as_posix().encode() + b'\0' + text.encode())
    return digest.hexdigest()[:20]


def normalized(name):
    return name.replace('-', '_')


def own_crates(root):
    names = {normalized(p['name']) for p in packages(root) if 'source' not in p}
    for manifest in [root / 'Cargo.toml', *(root / 'libs').rglob('Cargo.toml')]:
        data = load_toml(manifest)
        targets = [data.get('package', {}), data.get('lib', {}), *data.get('bin', [])]
        names |= {normalized(target['name']) for target in targets if 'name' in target}
    return names


def remove(path):
    if path.is_dir() and not path.is_symlink():
        shutil.rmtree(path)
    else:
        path.unlink()


def from_a_registry(depinfo):
    """Whether every source of a crate comes from Cargo's downloads or from a build script."""
    for line in depinfo.read_text(encoding='utf-8', errors='replace').splitlines():
        if line.startswith('#') or ': ' not in line:
            continue
        for source in re.split(r'(?<!\\) ', line.split(': ', 1)[1].strip()):
            source = source.replace('\\ ', ' ').replace('\\', '/')
            if not re.search(r'/(registry/src|git/checkouts)/|/build/[^/]+-[0-9a-f]{16}/out/', source):
                return False
    return True


def prune_profile(profile, own):
    for path in list(profile.iterdir()):
        if path.name not in ('.fingerprint', 'build', 'deps'):
            remove(path)
    for folder in ('.fingerprint', 'build', 'deps'):
        directory = profile / folder
        if not directory.is_dir():
            continue
        entries = [(path, UNIT.match(path.name)) for path in directory.iterdir()]
        rejected = {path.stem for path, _ in entries
                    if folder == 'deps' and path.suffix == '.d' and not from_a_registry(path)}
        for path, unit in entries:
            # Unknown names are dropped: at worst that crate is compiled again.
            if unit is None or normalized(unit['crate']) in own or f"{unit['crate']}-{unit['hash']}" in rejected:
                remove(path)


def prune(root, target):
    own = own_crates(root)
    profiles = [path.parent for path in target.glob('**/.fingerprint') if path.parent.name == 'release']
    for path in list(target.iterdir()):
        if not any(profile == path or path in profile.parents for profile in profiles):
            remove(path)
    for profile in profiles:
        prune_profile(profile, own)
    left = [path for path in target.rglob('*')
            if (unit := UNIT.match(path.name)) and normalized(unit['crate']) in own]
    if left:
        raise SystemExit(f'Refusing to cache BGDesk crates: {left[0].name}')
    size = sum(path.stat().st_size for path in target.rglob('*') if path.is_file() and not path.is_symlink())
    print(f'[rust-cache] {len(profiles)} profiles, {size / 1e6:.0f} MB of third-party crates')


def age_sources(cargo_home):
    count = 0
    for folder, _, names in os.walk(cargo_home / 'git/checkouts'):
        for path in [folder, *(os.path.join(folder, name) for name in names)]:
            if not os.path.islink(path):
                os.utime(path, (AGED, AGED))
                count += 1
    print(f'[rust-cache] {count} files of Git dependencies aged')


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    group = parser.add_mutually_exclusive_group(required=True)
    group.add_argument('--key', action='store_true')
    group.add_argument('--prune', type=Path, metavar='TARGET')
    group.add_argument('--age-sources', action='store_true')
    args = parser.parse_args()
    if args.key:
        print(key(ROOT))
    elif args.age_sources:
        age_sources(Path(os.environ.get('CARGO_HOME') or Path.home() / '.cargo'))
    elif args.prune.is_dir():
        prune(ROOT, args.prune.resolve())


if __name__ == '__main__':
    main()
