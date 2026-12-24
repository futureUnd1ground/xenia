"""One-time macOS attachment for the Xenia 0.3.0-alpha.1 prerelease."""
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import tarfile
import tempfile
import time
import zipfile

TAG = 'v0.3.0-alpha.1'
PRIMARY = 51634143817
FALLBACK = 51634858641
TARGET = 'c559181370e6581e1d2feda1afe6bd4fe186b5de'
REPO = os.environ["GITHUB_REPOSITORY"]
PLATFORMS = {
    'xenia-macos-arm64': ('arm64', 'Apple Silicon', (PRIMARY, FALLBACK)),
    'xenia-macos-x86_64': ('x86_64', 'Intel', (PRIMARY,)),
}


def gh(*args, **kwargs):
    return subprocess.run(['gh', *map(str, args)], check=True, timeout=100, **kwargs)


def metadata(*args):
    return json.loads(gh(*args, capture_output=True).stdout)


def download(name, candidates, cache, arch):
    for run in candidates:
        artifacts = metadata('api', f'repos/{REPO}/actions/runs/{run}/artifacts')['artifacts']
        source = next((item for item in artifacts if item['name'] == name and not item['expired']), None)
        if source is None:
            continue
        envelope = cache / 'artifact.zip'
        with envelope.open('wb') as out:
            gh('api', f"repos/{REPO}/actions/artifacts/{source['id']}/zip", stdout=out)
        archive = cache / f'{name}.tar.gz'
        with zipfile.ZipFile(envelope) as bundle, archive.open('wb') as out:
            out.write(bundle.read(archive.name))
        with tarfile.open(archive, 'r:gz') as tar, tempfile.TemporaryFile() as binary:
            item = tar.getmember('./xenia')
            assert item.isfile() and item.mode & 0o111
            binary.write(tar.extractfile(item).read())
            binary.seek(0)
            description = subprocess.check_output(['file', '-b', '-'], stdin=binary, text=True)
            assert 'Mach-O' in description and 'executable' in description and re.search(rf'\b{arch}\b', description), description
        return archive
    return None


def update_release(cache, verified):
    release = metadata('release', 'view', TAG, '--repo', REPO, '--json', 'body,isDraft,targetCommitish,assets')
    assert not release['isDraft'] and release['targetCommitish'] == TARGET
    assets = {asset['name'] for asset in release['assets']}
    for archive in verified.values():
        if archive.name not in assets:
            gh('release', 'upload', TAG, archive, '--repo', REPO)
        assets.add(archive.name)
    manifest = cache / 'SHA256SUMS'
    gh('release', 'download', TAG, '--repo', REPO, '--pattern', 'SHA256SUMS', '--dir', cache, '--clobber')
    hashes = dict(line.split('  ')[::-1] for line in manifest.read_text().splitlines() if line)
    for archive in verified.values():
        with archive.open('rb') as binary:
            hashes[archive.name] = hashlib.file_digest(binary, 'sha256').hexdigest()
    manifest.write_text(''.join(f'{digest}  {name}\n' for name, digest in sorted(hashes.items())))
    gh('release', 'upload', TAG, manifest, '--repo', REPO, '--clobber')
    notes = release['body']
    mac_archives = []
    windows_row = '| Windows x64 | `xenia-windows-x86_64.zip` |'
    for name, (_, label, _) in PLATFORMS.items():
        filename = f'{name}.tar.gz'
        row = f'| macOS {label} | `{filename}` |'
        if filename in assets:
            mac_archives.append(label)
            if row not in notes:
                notes = notes.replace(windows_row, windows_row + '\n' + row)
    mac = ('**macOS** — установите GTK 4 командой `brew install gtk4`, распакуйте архив для своего '
           'процессора и запустите `./xenia`. Для TUI используйте `./xenia --tui`.')
    if len(mac_archives) == 1:
        pending = 'Intel' if 'Apple Silicon' in mac_archives else 'Apple Silicon'
        mac += f' Сборка {pending} пока ожидается.'
    notes = re.sub(r'^\*\*macOS\*\*[^\n]*', lambda _: mac, notes, flags=re.MULTILINE)
    body = cache / 'release-notes.md'
    body.write_text(notes)
    gh('release', 'edit', TAG, '--repo', REPO, '--notes-file', body)


def retry_cancelled_builds(pending):
    candidates = {run for _, _, runs in pending.values() for run in runs}
    for run in sorted(candidates):
        status = metadata('api', f'repos/{REPO}/actions/runs/{run}')
        if status['status'] != 'completed' or status['run_attempt'] >= 4:
            continue
        jobs = metadata('api', f'repos/{REPO}/actions/runs/{run}/jobs')['jobs']
        if not any('macos' in job['name'] and job['conclusion'] == 'cancelled' for job in jobs):
            continue
        print(f'Retrying cancelled macOS jobs in {run}', flush=True)
        try:
            gh('run', 'rerun', run, '--repo', REPO, '--failed')
        except subprocess.CalledProcessError:
            print(f'GitHub did not accept the retry for {run}; will check again', flush=True)


with tempfile.TemporaryDirectory() as directory:
    cache = Path(directory)
    pending = dict(PLATFORMS)
    verified = {}
    while pending:
        for name, (arch, label, candidates) in list(pending.items()):
            try:
                artifact = download(name, candidates, cache, arch)
                if artifact is None:
                    continue
                verified[name] = artifact
                update_release(cache, verified)
            except (subprocess.SubprocessError, OSError, zipfile.BadZipFile, tarfile.TarError) as error:
                print(f'{label}: {error}', flush=True)
                continue
            print(f'Attached macOS {label}', flush=True)
            pending.pop(name)
        if pending:
            retry_cancelled_builds(pending)
            print('Waiting for: ' + ', '.join(pending), flush=True)
            time.sleep(60)
