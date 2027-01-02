"""Preload the recording speechd client before Orca inserts site-packages.

Orca's launcher inserts /usr/lib/python3.14/site-packages at sys.path[1],
ahead of PYTHONPATH. Registering the recording module in sys.modules during
site initialization keeps the real Orca process but records every utterance
instead of connecting to a speech-dispatcher daemon.
"""
import importlib.util
import os
import sys

_path = os.path.join(os.path.dirname(__file__), "speechd", "__init__.py")
_spec = importlib.util.spec_from_file_location("speechd", _path)
_module = importlib.util.module_from_spec(_spec)
sys.modules["speechd"] = _module
_spec.loader.exec_module(_module)
