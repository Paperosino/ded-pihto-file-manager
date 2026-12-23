"""Scan upload inputs in bounded chunks before publishing diagnostics."""
import os
from pathlib import Path
import re
import stat
import sys

SECRET = re.compile(
    rb"fixture-secret-check|hics-fm-qml:|-----BEGIN (?:OPENSSH |RSA |EC )?PRIVATE KEY-----"
    rb"|(?:smb|sftp|ftp|ftps|https?|dav[s]?)://[^/\s@]{1,256}(?::|%3a)[^/\s@]{1,512}@"
    rb"|(?:authorization\s{0,8}:\s{0,8}(?:basic|bearer)\s{1,8}|(?:access_token|refresh_token|id_token|password|client_secret|x-api-key|api_key)[\"']?\s{0,8}[:=]\s{0,8}[\"']?)[\w+/%.~-]{4,}"
    rb"|eyJ[a-z0-9_-]{6,512}\.eyJ[a-z0-9_-]{4,512}\.[a-z0-9_-]{8,}"
    rb"|gh[pousr]_[a-z0-9]{30,}|github_pat_[a-z0-9_]{40,}", re.I)


def inspect(path):
    if path.is_symlink() or SECRET.search(os.fsencode(path)):
        raise ValueError
    if path.is_dir():
        for entry in path.iterdir():
            inspect(entry)
        return
    fd = os.open(path, os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK)
    with os.fdopen(fd, 'rb') as stream:
        if not stat.S_ISREG(os.fstat(fd).st_mode):
            raise ValueError
        tail = b''
        while block := stream.read(65536):
            data = tail + block
            if SECRET.search(data):
                raise ValueError
            tail = data[-2048:]


def main():
    if len(sys.argv) < 2:
        return 2
    try:
        for raw in sys.argv[1:]:
            path = Path(raw)
            if path.is_absolute() and path == Path('/'):
                raise ValueError
            inspect(path)
    except (OSError, ValueError, RecursionError):
        print('BLOCK unsafe, unreadable or sensitive artifact', file=sys.stderr)
        return 1
    print('PASS artifact privacy')
    return 0


if __name__ == '__main__':
    sys.exit(main())
