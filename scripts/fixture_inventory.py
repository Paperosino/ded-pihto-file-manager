"""Independent byte-preserving namespace oracle; never follows symbolic links."""
import os
import stat


def inventory(root):
    result = {}

    def visit(directory, prefix=b''):
        with os.scandir(directory) as entries:
            for entry in entries:
                relative = prefix + entry.name
                metadata = entry.stat(follow_symlinks=False)
                kind = stat.S_IFMT(metadata.st_mode)
                if stat.S_ISREG(metadata.st_mode):
                    with open(entry.path, 'rb') as stream:
                        payload = stream.read()
                elif stat.S_ISLNK(metadata.st_mode):
                    payload = os.readlink(entry.path)
                else:
                    payload = None
                result[relative] = (kind, metadata.st_dev, metadata.st_ino, payload)
                if stat.S_ISDIR(metadata.st_mode):
                    visit(entry.path, relative + b'/')

    visit(os.fsencode(root))
    return result
