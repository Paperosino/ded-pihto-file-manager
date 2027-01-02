"""Private synthetic fixtures: no GUI, Wayland connection, or installed Qt needed."""
import contextlib
import hashlib
import io
import json
import mmap
import os
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

import run
from build import atomic_publish, require_disk_path
from runtime_validation import API, RuntimeValidationError, validate_runtime

QT_VERSION = '6.12.0'
LIBRARY = f'libQt6WaylandClient.so.{QT_VERSION}'


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


class RuntimeValidationTests(unittest.TestCase):
    def setUp(self):
        self.temporary = tempfile.TemporaryDirectory()
        self.addCleanup(self.temporary.cleanup)
        self.base = Path(self.temporary.name)
        self.prefix = self.base / 'runtime'
        self.libdir = self.prefix / 'lib'
        self.libdir.mkdir(parents=True, mode=0o700)
        self.library = self.libdir / LIBRARY
        self.library.write_bytes(b'synthetic private library')
        for alias in ('libQt6WaylandClient.so', 'libQt6WaylandClient.so.6'):
            (self.libdir / alias).symlink_to(LIBRARY)
        self.host = {}
        for module in ('Core', 'Gui'):
            path = self.base / f'libQt6{module}.so.{QT_VERSION}'
            path.write_bytes(module.encode())
            self.host[module] = path
        self.plugin = self.prefix / 'plugins' / 'platforms' / 'libqwayland.so'
        self.plugin.parent.mkdir(parents=True)
        self.plugin.write_bytes(b'synthetic QPA plugin')
        self.manifest = {'api': API, 'qt_version': QT_VERSION, 'host_gui_version': QT_VERSION,
                         'library_sha256': digest(self.library),
                         'platform_plugin_sha256': digest(self.plugin),
                         'host_library_paths': {key: str(path) for key, path in self.host.items()},
                         'host_libraries': {path.name: digest(path) for path in self.host.values()}}
        self.write_manifest()
        self.host_mock = patch('runtime_validation._installed_qt', return_value=self.host)
        self.host_mock.start()
        self.addCleanup(self.host_mock.stop)

    def write_manifest(self):
        (self.prefix / 'manifest.json').write_text(json.dumps(self.manifest))

    def test_valid_fixture_and_exec_replaces_python_without_mutating_environment(self):
        self.assertEqual(validate_runtime(self.prefix).libdir, self.libdir)
        executable = self.base / 'app'
        executable.write_text('fixture')
        executable.chmod(0o700)
        before = dict(os.environ)
        argv = ['run.py', '--runtime', str(self.prefix), '--binary', str(executable),
                '--args', '--some-app-flag', 'value']
        with patch('sys.argv', argv), patch('os.execve') as execute:
            run.main()
        binary, arguments, environment = execute.call_args.args
        self.assertEqual(binary, executable)
        self.assertEqual(arguments, [str(executable), '--some-app-flag', 'value'])
        self.assertEqual(environment['LD_LIBRARY_PATH'], os.pathsep.join(map(str, (self.libdir, self.base))))
        self.assertEqual(environment['QT_QPA_PLATFORM_PLUGIN_PATH'], str(self.plugin.parent))
        self.assertEqual(dict(os.environ), before)

    def test_builder_rejects_ram_before_creating_work(self):
        work = self.base / 'not-created' / 'work'
        for filesystem in ('tmpfs', 'ramfs', ''):
            with self.subTest(filesystem=filesystem), patch('build.subprocess.check_output', return_value=filesystem):
                with self.assertRaisesRegex(ValueError, 'verified disk'):
                    require_disk_path(work)
                self.assertFalse(work.parent.exists())
        with patch('build.subprocess.check_output', return_value='btrfs'):
            self.assertEqual(require_disk_path(work), work)
            self.assertFalse(work.parent.exists())
        with patch('build.subprocess.check_output') as mount_query:
            with self.assertRaisesRegex(ValueError, '/tmp is forbidden'):
                require_disk_path('/tmp/hics-forbidden-small-file')
            mount_query.assert_not_called()

    def test_rejects_unpinned_patch_and_mixed_gui_versions(self):
        for version, gui in [('6.12.2', '6.12.2'), ('6.12.0', '6.12.1')]:
            with self.subTest(version=version, gui=gui):
                self.manifest.update(qt_version=version, host_gui_version=gui)
                self.write_manifest()
                with self.assertRaises(RuntimeValidationError):
                    validate_runtime(self.prefix)

    def test_v1_only_manifest_cannot_claim_primary_support(self):
        self.manifest['api'] = 'hics_wayland_clipboard_receive_v1'
        self.write_manifest()
        with self.assertRaisesRegex(RuntimeValidationError, 'requires API'):
            validate_runtime(self.prefix)

    def test_rejects_changed_library_and_host_hash(self):
        self.library.write_bytes(b'changed')
        with self.assertRaisesRegex(RuntimeValidationError, 'Wayland library SHA256 mismatch'):
            validate_runtime(self.prefix)
        self.manifest['library_sha256'] = digest(self.library)
        self.write_manifest()
        self.host['Core'].write_bytes(b'updated host')
        with self.assertRaisesRegex(RuntimeValidationError, 'Core SHA256 mismatch'):
            validate_runtime(self.prefix)

    def test_manifest_cannot_choose_arbitrary_host_path_or_traversal(self):
        for bad in ('/etc/passwd', str(self.base / 'not-read'), str(self.base / '..' / self.base.name / self.host['Core'].name)):
            with self.subTest(path=bad):
                self.manifest['host_library_paths']['Core'] = bad
                self.write_manifest()
                with self.assertRaisesRegex(RuntimeValidationError, 'Core path mismatch'):
                    validate_runtime(self.prefix)

    def test_rejects_external_library_symlink_even_with_matching_bytes(self):
        alias = self.libdir / 'libQt6WaylandClient.so.6'
        alias.unlink()
        outside = self.base / LIBRARY
        outside.write_bytes(self.library.read_bytes())
        alias.symlink_to(outside)
        with self.assertRaisesRegex(RuntimeValidationError, 'symlink leaves'):
            validate_runtime(self.prefix)

    def test_rejects_unsafe_permissions_api_and_missing_paths(self):
        self.prefix.chmod(0o777)
        with self.assertRaisesRegex(RuntimeValidationError, 'not writable by others'):
            validate_runtime(self.prefix)
        self.prefix.chmod(0o700)
        self.manifest['api'] = 'different'
        self.write_manifest()
        with self.assertRaisesRegex(RuntimeValidationError, 'requires API'):
            validate_runtime(self.prefix)
        self.manifest['api'] = API
        del self.manifest['host_library_paths']
        self.write_manifest()
        with self.assertRaisesRegex(RuntimeValidationError, 'lacks exact host'):
            validate_runtime(self.prefix)

    def test_unvalidated_library_cannot_shadow_validated_host_qt(self):
        (self.libdir / 'libQt6Core.so.6').write_bytes(b'unvalidated host shadow')
        with self.assertRaisesRegex(RuntimeValidationError, 'only the validated Wayland library'):
            validate_runtime(self.prefix)

    def test_rejects_changed_qpa_plugin_and_unvalidated_extra_plugins(self):
        self.plugin.write_bytes(b'changed QPA plugin')
        with self.assertRaisesRegex(RuntimeValidationError, 'QPA plugin SHA256 mismatch'):
            validate_runtime(self.prefix)
        self.manifest['platform_plugin_sha256'] = digest(self.plugin)
        self.write_manifest()
        (self.plugin.parent / 'libqother.so').write_bytes(b'extra plugin')
        with self.assertRaisesRegex(RuntimeValidationError, 'only its validated Wayland QPA plugin'):
            validate_runtime(self.prefix)

    def test_atomic_publication_keeps_open_fd_and_mapping_on_old_inode(self):
        original = self.library.read_bytes()
        with self.library.open('rb') as old_file, mmap.mmap(old_file.fileno(), 0, access=mmap.ACCESS_READ) as mapping:
            old_inode = os.fstat(old_file.fileno()).st_ino
            atomic_publish(self.library, io.BytesIO(b'new bytes'), 0o755)
            self.assertEqual(old_file.read(), original)
            self.assertEqual(mapping[:], original)
            self.assertEqual(self.library.read_bytes(), b'new bytes')
            self.assertNotEqual(self.library.stat().st_ino, old_inode)
        # Manifest was not published yet: new launches must refuse this partial pair.
        with self.assertRaisesRegex(RuntimeValidationError, 'Wayland library SHA256 mismatch'):
            validate_runtime(self.prefix)
        self.assertFalse(list(self.libdir.glob('.*')))

    def test_failed_atomic_publication_keeps_original_and_cleans_own_temp(self):
        original = self.library.read_bytes()
        with patch('build.os.replace', side_effect=OSError('fixture replace failure')):
            with self.assertRaisesRegex(OSError, 'fixture replace failure'):
                atomic_publish(self.library, io.BytesIO(b'new bytes'))
        self.assertEqual(self.library.read_bytes(), original)
        self.assertFalse(list(self.libdir.glob('.*')))
        validate_runtime(self.prefix)

    def test_launcher_refuses_mismatch_without_exec(self):
        self.library.write_bytes(b'changed')
        with patch('sys.argv', ['run.py', '--runtime', str(self.prefix), '--binary', '/bin/true']), \
                patch('os.execve') as execute, contextlib.redirect_stderr(io.StringIO()) as errors:
            self.assertEqual(run.main(), 2)
        execute.assert_not_called()
        self.assertIn('SHA256 mismatch', errors.getvalue())


if __name__ == '__main__':
    unittest.main()
