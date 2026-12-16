#!/usr/bin/env python3
"""Real M03/M06 controls and render objects, with a private disk fixture."""
from fixture_checks import fixture_check
import argparse
import hashlib
import json
import os
from pathlib import Path
import subprocess

parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument('--binary', type=Path, required=True)
parser.add_argument('--output', type=Path, required=True)
parser.add_argument('--language', choices=('en', 'ru'), default='en')
parser.add_argument('--scenario', choices=('menu', 'views', 'view-menu', 'both'), default='both')
parser.add_argument('--renderer', choices=('software', 'opengl'), default='software')
parser.add_argument('--narrow', action='store_true')
parser.add_argument('--reduced', action='store_true')
parser.add_argument('--large-text', action='store_true', help='Controlled double-size menu text stress; not a product text-scale setting')
parser.add_argument('--capture-frames', action='store_true',
    help='Controlled pause for old/outgoing/incoming/blend pixel inspection')
a = parser.parse_args()
output = a.output.resolve()
if not str(output).startswith('/var/tmp/dpfm/') or output.exists():
    parser.error('output must be fresh below /var/tmp/dpfm/')
binary = a.binary.resolve(strict=True)
output.mkdir(mode=0o700)
(output/'view-motion-fixture').write_text('private view motion acceptance\n')
home = output/'home'
home.mkdir()
(home/'folder').mkdir()
(home/'file2.txt').write_text('two')
(home/'file10.txt').write_text('ten')
environment = {key: value for key, value in os.environ.items()
               if not key.startswith('HICS_FM_')}
locale = 'ru_RU.UTF-8' if a.language == 'ru' else 'en_US.UTF-8'
environment.update(HOME=str(home), XDG_CONFIG_HOME=str(output/'config'),
    XDG_STATE_HOME=str(output/'state'), XDG_DATA_HOME=str(output/'data'),
    XDG_CACHE_HOME=str(output/'cache'), TMPDIR='/var/tmp/dpfm/tmp',
    QT_QPA_PLATFORM='offscreen', QT_QUICK_BACKEND=a.renderer,
    QT_FORCE_STDERR_LOGGING='1', DBUS_SESSION_BUS_ADDRESS='unix:path='+str(output/'absent-bus'),
    LANG=locale, LC_ALL=locale, LANGUAGE=a.language, HICS_FM_EXPECTED_ROWS='3',
    HICS_FM_REDUCED_MOTION=str(int(a.reduced)))
if a.renderer == 'opengl':
    # Qt 6 uses its default RHI adaptation for OpenGL; "opengl" is not an
    # installed QT_QUICK_BACKEND adaptation plugin. Select the RHI explicitly.
    environment.update(QT_QUICK_BACKEND='rhi', EGL_PLATFORM='surfaceless', QSG_RHI_BACKEND='opengl',
        HICS_FM_SMOKE_GPU='1', QSG_INFO='1')
if a.narrow:
    environment['HICS_FM_SMOKE_NARROW'] = '1'
result = dict(status='running', appSha256=hashlib.sha256(binary.read_bytes()).hexdigest(),
    language=a.language, narrow=a.narrow, reduced=a.reduced, requestedRenderer=a.renderer, phases=[])
result['controlledFrameCapture'] = a.capture_frames
result['controlledLargeText'] = a.large_text
try:
    for phase, flag, marker in (
        ('views', 'HICS_FM_SMOKE_VIEW_MOTION', 'PASS: M06 actual frozen/live layers'),
        ('menu', 'HICS_FM_SMOKE_MENU_INTERRUPT', 'PASS: observed popup open-close-open phases'),
        ('view-menu', 'HICS_FM_SMOKE_VIEW_MENU', 'PASS: five native HICS view choices')):
        if a.scenario not in ('both', phase):
            continue
        frame = output/(phase+'.png')
        phase_environment = dict(environment, **{flag: '1', 'HICS_FM_SMOKE_OUTPUT': str(frame)})
        if a.large_text and phase == 'view-menu':
            phase_environment['HICS_FM_SMOKE_MENU_LARGE_TEXT'] = '1'
        if a.capture_frames and phase == 'views':
            phase_environment['HICS_FM_SMOKE_CAPTURE_VIEW_FRAMES'] = '1'
        with (output/(phase+'.log')).open('w') as log:
            completed = subprocess.run([str(binary), '--smoke-test'],
                env=phase_environment,
                stdout=log, stderr=log, timeout=30)
        text = (output/(phase+'.log')).read_text()
        assert completed.returncode == 0, (phase, completed.returncode, text[-5000:])
        assert marker in text, text
        if a.renderer == 'opengl':
            assert 'Creating QRhi with backend OpenGL' in text and 'Created OpenGL context' in text, text
        assert not any(error in text for error in (
            'hics-fm-qml:', 'ReferenceError:', 'TypeError:', 'failed to load component')), text
        fixture_check(frame.read_bytes().startswith(b'\x89PNG\r\n\x1a\n'))
        if a.capture_frames and phase == 'views' and not a.reduced:
            for suffix in ('.old.png', '.outgoing.png', '.incoming.png', '.blend.png'):
                fixture_check(Path(str(frame)+suffix).read_bytes().startswith(b'\x89PNG\r\n\x1a\n'))
        phase_result = dict(phase=phase, returncode=0,
            frameSha256=hashlib.sha256(frame.read_bytes()).hexdigest())
        if phase == 'view-menu':
            assert 'PASS: controlled queued mode handoff preserves newer popup focus and Escape' in text, text
            assert 'PASS: labelled closed View control normal/narrow, native mouse/Right/Left/Escape submenu, actual zoom and hidden commands' in text, text
            phase_result['states'] = {}
            for state in ('icons', 'list', 'columns', 'gallery', 'tree', 'hover', 'focus', 'pressed'):
                state_frame = Path(str(frame) + '.menu-' + state + '.png')
                pixels = state_frame.read_bytes()
                fixture_check(pixels.startswith(b'\x89PNG\r\n\x1a\n'))
                phase_result['states'][state] = hashlib.sha256(pixels).hexdigest()
            for suffix in ('.view-button.png', '.view-button-narrow.png', '.view-options.png', '.menu-selected-focus-hover.png'):
                pixels = Path(str(frame) + suffix).read_bytes()
                fixture_check(pixels.startswith(b'\x89PNG\r\n\x1a\n'))
                phase_result['states'][suffix] = hashlib.sha256(pixels).hexdigest()
        result['phases'].append(phase_result)
    result['status'] = 'passed'
    print('PASS: view motion controls and runtime contracts; '+a.language)
except BaseException as error:
    result['status'] = 'failed'
    result['error'] = dict(type=type(error).__name__, message=str(error))
    raise
finally:
    (output/'result.json').write_text(json.dumps(result, indent=2)+'\n')
