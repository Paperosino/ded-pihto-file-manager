"""Scan upload inputs in bounded chunks before publishing diagnostics."""
import os
from pathlib import Path
import re
import stat
import sys

# ASCII credentials in UTF-16 logs and colorized console reports.
SGR = re.compile(rb"\x1b\[[0-9;:]{0,64}m")
SECRET = re.compile(
    rb"--(?:password|passwd|access-token|client-secret)(?:=|[ \t]{1,8})[^\s]+|"
    rb"fixture-secret-check|hics-fm-qml:|-----BEGIN (?:OPENSSH |RSA |EC |DSA |ENCRYPTED )?PRIVATE KEY-----"
    rb"|(?:smb|sftp|ftp|ftps|https?|dav[s]?)://[^/\s@]{1,256}(?::|%3a)[^/\s@]{1,512}@"
    rb"|(?:authorization\s{0,8}:\s{0,8}(?:basic|bearer)\s{1,8}|(?:access_token|refresh_token|id_token|password|client_secret|x-api-key|api_key)[\"']?\s{0,8}[:=]\s{0,8}[\"']?)[\w+/%.~-]{4,}"
    rb"|eyJ[a-z0-9_-]{6,512}\.eyJ[a-z0-9_-]{4,512}\.[a-z0-9_-]{8,}"
    rb"|(?:proxy-authorization|authorization)\s{0,8}:\s{0,8}(?:digest|token)\s"
    rb"|(?:aws_secret_access_key|private_token|api-token|session_token|passwd)[\"']?\s{0,8}[:=]\s{0,8}[\"']?[^\s\"']{4,}"
    rb"|gh[pousr]_[a-z0-9]{30,}|github_pat_[a-z0-9_]{40,}", re.I)


def scan(parent, name):
    if SECRET.search(os.fsencode(name)):
        raise ValueError
    # Compare observations before reading. Never follow a replaced component,
    # open a known special file or leave a scanner blocked on a FIFO.
    before = os.stat(name, dir_fd=parent, follow_symlinks=False)
    directory = stat.S_ISDIR(before.st_mode)
    if not directory and not stat.S_ISREG(before.st_mode):
        raise ValueError
    flags = os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK | os.O_NOCTTY
    fd = os.open(name, flags | (os.O_DIRECTORY if directory else 0), dir_fd=parent)
    try:
        if not os.path.samestat(before, os.fstat(fd)):
            raise ValueError
        if directory:
            with os.scandir(fd) as children:
                for child in children:
                    scan(fd, child.name)
        else:
            tail = normalized = b''
            while block := os.read(fd, 65536):
                data = tail + block
                if SECRET.search(data):
                    raise ValueError
                tail = data[-2048:]
                # Carry the normalized window separately. Color spans can
                # occupy an entire block, including a split escape sequence.
                plain = SGR.sub(b"", normalized + block.replace(b"\x00", b""))
                if plain != data and SECRET.search(plain):
                    raise ValueError
                normalized = plain[-2048:]
        after = os.stat(name, dir_fd=parent, follow_symlinks=False)
        if not os.path.samestat(before, after) or before.st_ctime_ns != after.st_ctime_ns:
            raise ValueError
    finally:
        os.close(fd)


def inspect(path):
    parts = path.parts[1:] if path.is_absolute() else path.parts
    if not parts or '..' in parts or SECRET.search(os.fsencode(path)):
        raise ValueError
    flags = os.O_PATH | os.O_DIRECTORY | os.O_NOFOLLOW
    parent = os.open(path.anchor or '.', flags)
    try:
        for component in parts[:-1]:
            child = os.open(component, flags, dir_fd=parent)
            os.close(parent)
            parent = child
        scan(parent, parts[-1])
    finally:
        os.close(parent)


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
