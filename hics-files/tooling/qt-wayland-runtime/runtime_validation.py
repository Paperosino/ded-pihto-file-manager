"""Validate the private, exact-version HICS Wayland runtime before loading it."""
from dataclasses import dataclass
import hashlib
import json
import os
from pathlib import Path
import stat
import subprocess

SUPPORTED_VERSIONS = ('6.12.0', '6.12.1')
API = 'hics_wayland_clipboard_receive_v2'


class RuntimeValidationError(ValueError):
    pass


@dataclass(frozen=True)
class ValidatedRuntime:
    prefix: Path
    libdir: Path
    manifest: dict
    host_libdirs: tuple[Path, ...]

    @property
    def qpa_platform_plugin_path(self):
        return self.prefix / 'plugins' / 'platforms'

    @property
    def library_path(self):
        return os.pathsep.join(map(str, (self.libdir, *self.host_libdirs)))


def _fail(message):
    raise RuntimeValidationError(message)


def _private(path, directory=False):
    info = path.lstat()
    expected = stat.S_ISDIR if directory else stat.S_ISREG
    if not expected(info.st_mode) or info.st_uid != os.getuid() or info.st_mode & 0o022:
        _fail(f'Runtime path must be owned by this user and not writable by others: {path}')


def _sha256(path):
    digest = hashlib.sha256()
    with path.open('rb') as stream:
        for chunk in iter(lambda: stream.read(1024 * 1024), b''):
            digest.update(chunk)
    return digest.hexdigest()


def _installed_qt(expected):
    """Derive trusted host locations from installed Qt packages, never the manifest."""
    result = {}
    for module in ('Core', 'Gui'):
        package = f'Qt6{module}'
        def query(option):
            return subprocess.check_output(['pkg-config', option, package], text=True).strip()
        version = query('--modversion')
        if version != expected:
            _fail(f'{package} version mismatch: expected {expected}, found {version}')
        prefix = Path(query('--variable=prefix')).resolve(strict=True)
        libdir = Path(query('--variable=libdir')).resolve(strict=True)
        path = (libdir / f'libQt6{module}.so.{expected}').resolve(strict=True)
        if not path.is_relative_to(prefix) or not path.is_file():
            _fail(f'{package} library is outside its installed Qt prefix')
        result[module] = path
    return result


def _runtime_library(libdir, name, filename):
    """Accept only the staged flat library graph, never a link outside lib/."""
    path = libdir / name
    for _ in range(40):
        if not path.is_symlink():
            break
        info = path.lstat()
        if info.st_uid != os.getuid():
            _fail(f'Runtime library link is owned by another user: {path}')
        path = Path(os.path.abspath(path.parent / os.readlink(path)))
        if path.parent != libdir:
            _fail('Runtime library symlink leaves its private lib directory')
    else:
        _fail('Runtime library symlink loop')
    if path != libdir / filename:
        _fail('Runtime library symlink does not name the versioned library')
    _private(path)
    if path.stat().st_size > 128 * 1024 * 1024:
        _fail('Runtime library exceeds the 128 MiB validation limit')
    return path


def validate_runtime(prefix):
    """Return ValidatedRuntime, or raise RuntimeValidationError without loading Qt."""
    try:
        prefix = Path(prefix).resolve(strict=True)
        _private(prefix, directory=True)
        libdir = prefix / 'lib'
        _private(libdir, directory=True)
        if {path.name for path in prefix.iterdir()} != {'lib', 'plugins', 'manifest.json'}:
            _fail('Runtime prefix must contain only lib, plugins and manifest.json')
        plugins = prefix / 'plugins'
        platforms = plugins / 'platforms'
        _private(plugins, directory=True)
        _private(platforms, directory=True)
        if {path.name for path in plugins.iterdir()} != {'platforms'} or \
                {path.name for path in platforms.iterdir()} != {'libqwayland.so'}:
            _fail('Runtime plugin directory must contain only its validated Wayland QPA plugin')
        plugin = platforms / 'libqwayland.so'
        _private(plugin)
        if plugin.stat().st_size > 16 * 1024 * 1024:
            _fail('Runtime QPA plugin exceeds the 16 MiB validation limit')
        manifest_path = prefix / 'manifest.json'
        _private(manifest_path)
        if manifest_path.stat().st_size > 65536:
            _fail('Runtime manifest exceeds 64 KiB')
        manifest = json.loads(manifest_path.read_text())
        if not isinstance(manifest, dict):
            _fail('Runtime manifest must be an object')
        version = manifest.get('qt_version')
        if manifest.get('api') != API or version not in SUPPORTED_VERSIONS:
            _fail(f'Runtime requires API {API} and a supported exact Qt version')
        if manifest.get('host_gui_version') != version:
            _fail('Runtime host Qt version mismatch')
        filename = f'libQt6WaylandClient.so.{version}'
        allowed_files = {filename, 'libQt6WaylandClient.so.6', 'libQt6WaylandClient.so'}
        if {path.name for path in libdir.iterdir()} != allowed_files:
            _fail('Runtime lib directory must contain only the validated Wayland library and its aliases')
        library = _runtime_library(libdir, filename, filename)
        for alias in ('libQt6WaylandClient.so.6', 'libQt6WaylandClient.so'):
            _runtime_library(libdir, alias, filename)
        if _sha256(library) != manifest.get('library_sha256'):
            _fail('Runtime Wayland library SHA256 mismatch; rebuild the private runtime')
        if _sha256(plugin) != manifest.get('platform_plugin_sha256'):
            _fail('Runtime Wayland QPA plugin SHA256 mismatch; rebuild the private runtime')
        host_paths = _installed_qt(version)
        recorded_paths = manifest.get('host_library_paths')
        recorded_hashes = manifest.get('host_libraries')
        if not isinstance(recorded_paths, dict) or not isinstance(recorded_hashes, dict):
            _fail('Runtime manifest lacks exact host library paths/hashes; rebuild it')
        for module, path in host_paths.items():
            # Compare strings to trusted resolved paths before opening anything from
            # the manifest. Traversal and alternative host-library paths are refused.
            if recorded_paths.get(module) != str(path):
                _fail(f'Runtime host Qt {module} path mismatch; rebuild it for this installation')
            if _sha256(path) != recorded_hashes.get(path.name):
                _fail(f'Runtime host Qt {module} SHA256 mismatch; rebuild it after the Qt update')
        return ValidatedRuntime(prefix, libdir, manifest, tuple(dict.fromkeys(path.parent for path in host_paths.values())))
    except RuntimeValidationError:
        raise
    except (OSError, ValueError, TypeError, subprocess.SubprocessError) as error:
        raise RuntimeValidationError(f'Cannot validate private Qt runtime: {error}') from error
