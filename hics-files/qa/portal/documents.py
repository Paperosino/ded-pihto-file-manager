"""Private Documents service. Never export anything on the desktop session bus."""
import os
from pathlib import Path
import dbus

APP = 'org.hics.Files'
SERVICE = 'org.freedesktop.portal.Documents'


class Documents:
    def __init__(self):
        self.bus = dbus.bus.BusConnection(os.environ.pop('DOCUMENT_BUS'))
        self.api = dbus.Interface(self.bus.get_object(SERVICE, '/org/freedesktop/portal/documents'), SERVICE)
        mount = Path(os.fsdecode(bytes(self.api.GetMountPoint()).rstrip(b'\0')))
        if mount != Path.cwd()/'run/doc':
            raise RuntimeError('unexpected Documents mount')
        self.root = mount/'by-app'/APP
        self.entries = []

    def export(self, source):
        fd = os.open(source, os.O_RDONLY | os.O_NOFOLLOW)
        try:
            ids, _ = self.api.AddFull([dbus.types.UnixFd(fd)], 8 if source.is_dir() else 0,
                                      APP, ['read'])
        finally:
            os.close(fd)
        entry = self.root/ids[0]/source.name
        self.entries.append((ids[0],entry))
        if not entry.exists() or entry.is_dir() != source.is_dir():
            raise RuntimeError('wrong exported object')
        return entry

    def revoke(self):
        for key, entry in self.entries:
            self.api.RevokePermissions(key, APP, ['read'])
            if entry.exists():
                raise RuntimeError('revoked document still accessible')
        print('PASS Documents real file directory read grant and revoke')

    def remove_exports(self):
        for key, _ in self.entries:
            self.api.Delete(key)
