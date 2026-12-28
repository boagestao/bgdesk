import shutil
import tempfile
import unittest
from pathlib import Path

import bridge
import rust_cache

ROOT = Path(__file__).resolve().parents[2]
HASH = '0123456789abcdef'


class BridgeTest(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        for name in (*bridge.FILES, *bridge.INPUTS):
            self.write(name, 'fn a() {}\n')
        self.write('src/other.rs', 'fn body() { 1 }\n#[no_mangle]\npub extern "C" fn c_call(a: i32) -> i32 { a }\n')
        self.write(bridge.FINGERPRINT, bridge.fingerprint(self.root) + '\n')

    def write(self, name, text):
        path = self.root / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(text.encode())

    def test_only_what_the_generator_reads_makes_it_outdated(self):
        self.assertIsNone(bridge.stale_reason(self.root))
        self.write('src/other.rs', 'fn body() { 2 }\r\n#[no_mangle]\r\npub extern "C" fn c_call(a: i32) -> i32 { a + 1 }\r\n')
        self.assertIsNone(bridge.stale_reason(self.root))
        self.write('src/flutter_ffi.rs', 'fn a() {}\r\n')
        self.assertIsNone(bridge.stale_reason(self.root))

    def test_ffi_generator_and_c_functions_make_it_outdated(self):
        for name in bridge.INPUTS:
            before = (self.root / name).read_text()
            self.write(name, 'fn b() {}\n')
            self.assertIsNotNone(bridge.stale_reason(self.root), name)
            self.write(name, before)
        self.write('src/other.rs', 'pub extern "C" fn c_call(a: i64) -> i32 { 0 }\n')
        self.assertIsNotNone(bridge.stale_reason(self.root))

    def test_missing_file_makes_it_outdated(self):
        (self.root / bridge.FILES[0]).unlink()
        self.assertIsNotNone(bridge.stale_reason(self.root))


class RustCacheTest(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)

    def manifests(self):
        for path in (ROOT / 'Cargo.toml', ROOT / '.cargo/config.toml', *(ROOT / 'libs').rglob('Cargo.toml'),
                     *(ROOT / lock for lock in rust_cache.LOCKS)):
            target = self.root / path.relative_to(ROOT)
            target.parent.mkdir(parents=True, exist_ok=True)
            shutil.copy(path, target)

    def test_app_version_keeps_the_key_and_a_dependency_changes_it(self):
        self.manifests()
        before = rust_cache.key(self.root)
        version = rust_cache.load_toml(self.root / 'Cargo.toml')['package']['version']
        for name in ('Cargo.toml', 'Cargo.lock'):
            path = self.root / name
            path.write_text(path.read_text().replace(f'version = "{version}"', 'version = "9.9.9"'))
        self.assertEqual(rust_cache.key(self.root), before)
        lock = self.root / 'Cargo.lock'
        lock.write_text(lock.read_text().replace('checksum = "', 'checksum = "0', 1))
        self.assertNotEqual(rust_cache.key(self.root), before)

    def test_prune_keeps_only_third_party_crates(self):
        target = self.root / 'target'
        for profile in (target / 'release', target / 'i686-pc-windows-msvc/release'):
            deps = profile / 'deps'
            deps.mkdir(parents=True)
            (profile / 'liblibrustdesk.so').write_text('app')
            for crate, source in (('serde', '/c/registry/src/x/serde/src/lib.rs'),
                                  ('hbb_common', '/w/libs/hbb_common/src/lib.rs'),
                                  ('renamed', '/w/libs/renamed/src/lib.rs')):
                (profile / '.fingerprint' / f'{crate}-{HASH}').mkdir(parents=True)
                (deps / f'lib{crate}-{HASH}.rlib').write_text('x')
                (deps / f'{crate}-{HASH}.d').write_text(f'{deps}/lib{crate}-{HASH}.rlib: {source}\n')
        (target / 'package').mkdir()
        rust_cache.prune(ROOT, target)
        left = {path.name for path in target.rglob('*')}
        self.assertIn(f'libserde-{HASH}.rlib', left)
        self.assertFalse([name for name in left if 'hbb_common' in name or 'librustdesk' in name or name == 'package'])
        self.assertFalse((target / 'release/deps' / f'renamed-{HASH}.d').exists())


if __name__ == '__main__':
    unittest.main()
