#!/usr/bin/env python3
"""Upload each edition to the version GitHub Release; publish it only after R2."""
import argparse
import base64
import hashlib
import importlib.util
import json
import os
from pathlib import Path
import re
import subprocess
import tempfile
import time
import tomllib

# GraphQL finds drafts by pending tag name. REST /releases/tags/{tag} 404s, and
# listing releases right after create is racy (cli/cli#6599).
RELEASE_ID_BY_TAG = (
    'query($owner:String!,$name:String!,$tagName:String!){'
    'repository(owner:$owner,name:$name){release(tagName:$tagName){databaseId}}}'
)


TRANSIENT_GH_ERROR = re.compile(
    r'HTTP 5\d\d|HTTP 429|timed? ?out|timeout|connection (reset|refused)|EOF|TLS handshake|'
    r'temporar(y|ily)|i/o timeout|no such host|network is unreachable', re.IGNORECASE)


def is_read_only(arguments):
    """Queries and downloads may be repeated; creating, uploading, editing or deleting may not."""
    if arguments[:1] == ('api',):
        return '--method' not in arguments
    return arguments[:2] == ('release', 'download')


def gh(*arguments, check=True, attempts=3, delay=15):
    retries = attempts if is_read_only(arguments) else 1
    for attempt in range(1, retries + 1):
        try:
            result = subprocess.run(['gh', *arguments], check=False, text=True,
                                    capture_output=True, timeout=600)
        except subprocess.TimeoutExpired:
            if attempt == retries:
                raise
            result = None
        if result is not None and (result.returncode == 0
                                   or not TRANSIENT_GH_ERROR.search(result.stderr or '')):
            break
        if attempt == retries:
            break
        print(f'[github-release] transient gh failure, retrying in {delay}s '
              f'({attempt}/{retries}): gh {" ".join(arguments[:2])}', flush=True)
        time.sleep(delay)
        delay *= 2
    if check and result.returncode:
        raise subprocess.CalledProcessError(result.returncode, result.args, result.stdout, result.stderr)
    return result


def digest(path):
    with path.open('rb') as handle:
        return hashlib.file_digest(handle, 'sha256').hexdigest()


def is_public_package(record):
    # Native updater EXEs remain in Actions/R2, never in the public release downloads.
    return record['platform'] != 'windows' or record['format'] == 'inno-exe'


def read_edition(manifest):
    records = json.loads(manifest.read_text())
    if not records:
        raise ValueError('Empty artifact manifest')
    selectors = {(r['version'], r['platform'], r['arch'], r['edition']) for r in records}
    if len(selectors) != 1:
        raise ValueError('Expected one edition/platform/architecture per manifest')
    files = []
    seen = set()
    for record in records:
        name = record['file_name']
        if not re.fullmatch(r'[A-Za-z0-9._-]+', name) or name in {'.', '..'} or name in seen:
            raise ValueError('Invalid or duplicate asset name')
        seen.add(name)
        path = manifest.parent / name
        if not path.is_file() or path.stat().st_size != record['size'] or digest(path) != record['sha256']:
            raise ValueError(f'Asset hash/size mismatch: {name}')
        if is_public_package(record):
            files.append(path)
    if not files:
        raise ValueError('No public installer was generated')
    return next(iter(selectors)), files


def release(repository, tag):
    result = gh('api', f'repos/{repository}/releases/tags/{tag}', check=False)
    if result.returncode == 0:
        return json.loads(result.stdout)
    if '404' not in result.stderr:
        raise RuntimeError('Cannot query GitHub release: ' + result.stderr)
    owner, name = repository.split('/', 1)
    payload = json.loads(gh('api', 'graphql',
                            '-F', f'owner={owner}', '-F', f'name={name}',
                            '-F', f'tagName={tag}', '-f', f'query={RELEASE_ID_BY_TAG}').stdout)
    node = ((payload.get('data') or {}).get('repository') or {}).get('release') or {}
    database_id = node.get('databaseId')
    if not database_id:
        return None
    return json.loads(gh('api', f'repos/{repository}/releases/{database_id}').stdout)


def ensure_release(repository, tag, commit, title, notes, *, draft):
    existing = release(repository, tag)
    if existing is None:
        payload = {
            'tag_name': tag,
            'target_commitish': commit,
            'name': title,
            'body': notes,
            'draft': draft,
            'prerelease': False,
            'make_latest': 'false',
        }
        with tempfile.TemporaryDirectory() as temp:
            body = Path(temp) / 'release.json'
            body.write_text(json.dumps(payload))
            created = gh('api', '--method', 'POST', f'repos/{repository}/releases',
                         '--input', str(body), check=False)
        if created.returncode == 0:
            existing = json.loads(created.stdout)
        elif '422' in created.stderr:
            existing = release(repository, tag)
        else:
            raise RuntimeError('Cannot create GitHub release: ' + created.stderr)
    if not existing or 'id' not in existing:
        raise RuntimeError('Created GitHub release cannot be found; refusing to upload packages')
    return existing


def upload_files(repository, tag, existing, files):
    assets = {a['name']: a for a in existing['assets']}
    for path in files:
        previous = assets.get(path.name)
        if previous:
            expected = 'sha256:' + digest(path)
            if previous.get('digest') == expected and previous['size'] == path.stat().st_size:
                continue
            # Older assets may not expose a digest; verify the actual bytes.
            with tempfile.TemporaryDirectory() as temp:
                gh('release', 'download', tag, '--repo', repository, '--pattern', path.name, '--dir', temp)
                if digest(Path(temp) / path.name) != digest(path):
                    raise ValueError(f'Existing release asset has different bytes: {path.name}')
        else:
            upload_asset(repository, tag, path)
    print(f'Packages available: https://github.com/{repository}/releases/tag/{tag}')


def upload_asset(repository, tag, path):
    result = None
    for attempt in range(6):
        result = gh('release', 'upload', tag, str(path), '--repo', repository, check=False)
        if result.returncode == 0:
            return
        if 'not found' not in result.stderr.lower():
            break
        time.sleep(2 ** attempt)
    raise RuntimeError('Cannot upload package: ' + (result.stderr if result else ''))


def is_validation_prerelease(item):
    tag = item.get('tag_name') or ''
    return tag.startswith('build-v') and (item.get('prerelease') or item.get('draft'))


def delete_validation_prereleases(repository):
    pages = json.loads(gh('api', '--paginate', '--slurp',
                          f'repos/{repository}/releases?per_page=100').stdout)
    removed = []
    for item in [entry for page in pages for entry in page]:
        if not is_validation_prerelease(item):
            continue
        tag = item['tag_name']
        gh('release', 'delete', tag, '--repo', repository, '--yes', '--cleanup-tag')
        removed.append(tag)
    if removed:
        print(f'Removed {len(removed)} validation pre-releases after the stable GitHub Release.')
    return removed


def reconcile_stable(repository, version, records):
    """Complete an existing version without replacing its tag or package bytes."""
    tag = f'v{version}'
    existing = release(repository, tag)
    if not existing or existing.get('draft') or existing.get('prerelease'):
        raise ValueError('Expected an existing published stable release')
    source = json.loads(gh('api', f'repos/{repository}/contents/Cargo.toml?ref={tag}').stdout)
    if tomllib.loads(base64.b64decode(source['content']).decode('utf-8'))['package']['version'] != version:
        raise ValueError('Existing stable tag belongs to another application version')
    public = {path.name: path for record, path in records if is_public_package(record)}
    internal = {path.name: path for record, path in records if not is_public_package(record)}
    assets = {asset['name']: asset for asset in existing['assets']}
    extras = assets.keys() - public.keys()
    if extras - internal.keys():
        raise ValueError('Stable release contains unexpected assets; refusing to remove unrelated files')
    # Verify ALL existing bytes before uploads/deletions, including the legacy
    # native updater assets which must leave the public Windows downloads.
    upload_files(repository, tag, existing,
                 [public.get(name, internal.get(name)) for name in assets])
    upload_files(repository, tag, existing, list(public.values()))
    for name in sorted(extras):
        gh('api', '--method', 'DELETE', f"repos/{repository}/releases/assets/{assets[name]['id']}")
    final = release(repository, tag)
    final_assets = {asset['name']: asset for asset in final['assets']}
    if final_assets.keys() != public.keys():
        raise ValueError('Stable release is missing public installers or contains extra assets')
    upload_files(repository, tag, final, list(public.values()))
    if final['target_commitish'] != existing['target_commitish']:
        raise ValueError('Existing stable target changed during synchronization')
    print(f'Stable {tag} verified: {len(public)} public packages, including the required Windows Setups. Existing tag preserved.')


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--manifest', type=Path)
    parser.add_argument('--stable', action='store_true')
    parser.add_argument('--reconcile-existing', action='store_true',
                        help='complete an already published stable version without replacing existing bytes/tag')
    parser.add_argument('--artifacts', type=Path, default=Path('artifacts'))
    parser.add_argument('--version')
    parser.add_argument('--repo', default=os.environ.get('GITHUB_REPOSITORY', 'boagestao/bgdesk'))
    parser.add_argument('--commit', default=os.environ.get('GITHUB_SHA'))
    parser.add_argument('--run-id', default=os.environ.get('GITHUB_RUN_ID'))
    parser.add_argument('--attempt', default=os.environ.get('GITHUB_RUN_ATTEMPT', '1'))
    args = parser.parse_args()
    if not args.commit or not re.fullmatch(r'[0-9a-f]{40}', args.commit):
        parser.error('An exact source commit is required')
    if args.stable:
        spec = importlib.util.spec_from_file_location('r2_publish', Path(__file__).with_name('r2-publish.py'))
        r2 = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(r2)
        records = r2.read_records(args.artifacts, args.version)
        if args.reconcile_existing:
            reconcile_stable(args.repo, args.version, records)
        else:
            tag = f'v{args.version}'
            published = release(args.repo, tag)
            # GitHub state is independent of R2's completion marker. Adding Android
            # may be the first R2 publication of an existing stable GitHub version.
            if published and not published.get('draft') and not published.get('prerelease'):
                reconcile_stable(args.repo, args.version, records)
            else:
                existing = ensure_release(args.repo, tag, args.commit, f'BGDesk {args.version}',
                                          'Todas as plataformas validadas e publicação R2 concluída.', draft=True)
                public_files = [path for record, path in records if is_public_package(record)]
                if {asset['name'] for asset in existing['assets']} - {path.name for path in public_files}:
                    raise ValueError('Stable release contains unexpected assets; refusing to publish non-Setup Windows packages')
                upload_files(args.repo, tag, existing, public_files)
                gh('release', 'edit', tag, '--repo', args.repo, '--draft=false', '--prerelease=false', '--latest')
        delete_validation_prereleases(args.repo)
        return
    if not args.manifest:
        parser.error('Edition manifest is required')
    (version, _, _, _), files = read_edition(args.manifest)
    tag = f'v{version}'
    existing = ensure_release(args.repo, tag, args.commit, f'BGDesk {version}',
                              'Pacotes publicados na release da versão assim que cada edição termina.',
                              draft=True)
    upload_files(args.repo, tag, existing, files)


if __name__ == '__main__':
    main()
