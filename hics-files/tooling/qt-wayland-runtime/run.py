#!/usr/bin/env python3
"""Launch hics-files with a validated private Qt Wayland runtime in this process."""
import argparse
import os
from pathlib import Path
import sys
from runtime_validation import RuntimeValidationError, validate_runtime


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--runtime', required=True, type=Path)
    parser.add_argument('--binary', required=True, type=Path)
    parser.add_argument('--args', nargs=argparse.REMAINDER, default=[], help='remaining arguments passed to the application')
    args = parser.parse_args()
    try:
        runtime = validate_runtime(args.runtime)
        binary = args.binary.resolve(strict=True)
        if not binary.is_file() or not os.access(binary, os.X_OK):
            raise RuntimeValidationError(f'Application is not executable: {binary}')
        environment = os.environ.copy()
        environment['LD_LIBRARY_PATH'] = runtime.library_path
        environment['QT_QPA_PLATFORM_PLUGIN_PATH'] = str(runtime.qpa_platform_plugin_path)
        os.execve(binary, [str(binary), *args.args], environment)
    except (RuntimeValidationError, OSError) as error:
        print(f'hics-files: {error}', file=sys.stderr)
        return 2


if __name__ == '__main__':
    sys.exit(main())
