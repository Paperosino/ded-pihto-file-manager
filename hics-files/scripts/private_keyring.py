"""Temporary Secret Service for GUI acceptance. Never use the desktop session bus."""
from fixture_checks import fixture_check
import contextlib
import os
import secrets
import subprocess
from xml.sax.saxutils import escape


@contextlib.contextmanager
def isolated(env, case):
    address = 'unix:path=' + str(case / 'private-secrets')
    config = case / 'secrets.conf'
    config.write_text(f"""<busconfig><type>session</type><listen>{escape(address)}</listen>
        <policy context="default"><allow user="*"/><allow own="*"/>
        <allow send_destination="*"/><allow receive_sender="*"/></policy></busconfig>""")
    control = case / 'keyring'
    control.mkdir(mode=0o700)
    env.update(DBUS_SESSION_BUS_ADDRESS=address, GNOME_KEYRING_CONTROL=str(control))
    env.pop('SSH_AUTH_SOCK', None)
    with subprocess.Popen(['dbus-daemon', '--nofork', '--config-file=' + str(config),
                           '--print-address=1'], stdout=subprocess.PIPE, env=env) as daemon:
        try:
            fixture_check(daemon.stdout.readline().startswith(address.encode()))
            with subprocess.Popen(['gnome-keyring-daemon', '--foreground', '--unlock',
                                   '--components=secrets', '--control-directory', control],
                                  env=env, stdin=subprocess.PIPE, stdout=subprocess.DEVNULL,
                                  stderr=subprocess.DEVNULL) as keyring:
                try:
                    keyring.stdin.write(secrets.token_hex(24).encode())
                    keyring.stdin.close()
                    subprocess.run(['gdbus', 'wait', '--session', '--timeout', '6',
                                    'org.freedesktop.secrets'], env=env, check=True, timeout=8)
                    fixture_check(keyring.poll(), 'is', None)
                    yield
                finally:
                    keyring.terminate()
                    try:
                        keyring.wait(timeout=3)
                    except subprocess.TimeoutExpired:
                        keyring.kill()
        finally:
            daemon.terminate()
