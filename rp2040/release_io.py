# SPDX-License-Identifier: MIT
"""Cooperative, recoverable publication of immutable release bytes."""
from contextlib import contextmanager
import hashlib
import json
import os
from pathlib import Path
import struct
import uuid

def sha(data):
    return hashlib.sha256(data).hexdigest()


def canonical(data):
    if b'\0' not in data:
        try:
            data.decode('utf-8')
        except UnicodeDecodeError:
            pass
        else:
            return data.replace(b'\r\n', b'\n')
    return data


def files_digest(files):
    digest = hashlib.sha256()
    for name, data in sorted(files.items()):
        name, data = name.encode('utf-8'), canonical(data)
        digest.update(struct.pack('<QQ', len(name), len(data)) + name + data)
    return digest.hexdigest()


@contextmanager
def exclusive_lock(path):
    path = path.resolve()
    path.parent.mkdir(parents=True, exist_ok=True)
    token = f'{os.getpid()}:{uuid.uuid4()}'
    try:
        descriptor = os.open(path, os.O_CREAT | os.O_EXCL | os.O_WRONLY, 0o600)
    except FileExistsError:
        raise RuntimeError(f'Another build/package operation owns {path}. If it crashed, confirm it has stopped before removing the lock.') from None
    try:
        with os.fdopen(descriptor, 'w', encoding='ascii') as handle:
            handle.write(token)
            handle.flush()
            os.fsync(handle.fileno())
        yield
    finally:
        if path.is_file() and path.read_text(encoding='ascii') == token:
            path.unlink()


def atomic_write(path, data):
    path.parent.mkdir(parents=True, exist_ok=True)
    temporary = path.with_name(f'.{path.name}.{uuid.uuid4().hex}.tmp')
    try:
        with temporary.open('xb') as handle:
            handle.write(data)
            handle.flush()
            os.fsync(handle.fileno())
        os.replace(temporary, path)
    finally:
        if temporary.exists():
            temporary.unlink()


def verify_publication(directory, token=None):
    marker = json.loads((directory / '.publication.json').read_text(encoding='utf-8'))
    if marker.get('format') != 'pandakb-publication-v1' or token is not None and marker.get('token') != token:
        raise ValueError('Publication commit marker mismatch')
    actual = {p.relative_to(directory).as_posix(): sha(p.read_bytes())
              for p in directory.rglob('*') if p.is_file() and p.name != '.publication.json'}
    if actual != marker['files']:
        raise ValueError('Publication snapshot checksum mismatch')


def recover_publication(destination):
    destination = destination.resolve()
    journal = destination.with_name(f'.{destination.name}.transaction.json')
    if not journal.exists():
        return
    transaction = json.loads(journal.read_text(encoding='utf-8'))
    backup = Path(transaction['backup']).resolve()
    stage = Path(transaction['stage']).resolve()
    parent = destination.parent
    if backup.parent != parent or stage.parent != parent or not backup.name.startswith(f'.{destination.name}.backup-') or not stage.name.startswith(f'.{destination.name}.stage-'):
        raise ValueError('Invalid publication recovery paths')
    if destination.exists():
        try:
            verify_publication(destination, transaction['token'])
        except (ValueError, FileNotFoundError):
            # The old directory still exists if interruption preceded its move.
            if backup.exists():
                raise ValueError('Publication recovery needs inspection: destination and backup both exist')
        journal.unlink()
        return
    if backup.exists():
        backup.rename(destination)
    elif stage.exists():
        verify_publication(stage, transaction['token'])
        stage.rename(destination)
    else:
        raise ValueError('Publication recovery cannot find either snapshot')
    journal.unlink()


def publish_directory(stage, destination):
    """Publish under a cooperative lock, with a durable recovery journal.

    Windows cannot replace a nonempty directory in one atomic operation. A
    complete marker and journal make the rename transaction recoverable. The
    previous directory is retained, so unrelated legacy output is never erased.
    """
    destination = destination.resolve()
    stage = stage.resolve()
    if stage.parent != destination.parent or not stage.name.startswith(f'.{destination.name}.stage-'):
        raise ValueError('Publication staging directory must be a named sibling')
    recover_publication(destination)
    token = uuid.uuid4().hex
    marker = {'format': 'pandakb-publication-v1', 'token': token,
              'files': {p.relative_to(stage).as_posix(): sha(p.read_bytes()) for p in stage.rglob('*') if p.is_file()}}
    atomic_write(stage / '.publication.json', (json.dumps(marker, indent=2) + '\n').encode())
    verify_publication(stage, token)
    backup = destination.with_name(f'.{destination.name}.backup-{token}')
    journal = destination.with_name(f'.{destination.name}.transaction.json')
    atomic_write(journal, json.dumps({'backup': str(backup), 'stage': str(stage), 'token': token}).encode())
    try:
        if destination.exists():
            destination.rename(backup)
        stage.rename(destination)
        verify_publication(destination, token)
    except BaseException:
        if not destination.exists() and backup.exists():
            backup.rename(destination)
            journal.unlink()
        raise
    journal.unlink()
