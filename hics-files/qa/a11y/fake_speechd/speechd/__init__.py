"""Recording Speech Dispatcher client used only by the isolated Orca stand.

The real Orca process imports this package through PYTHONPATH, processes the
real AT-SPI2 tree and generates its normal SSML speech; only the final
speech-dispatcher connection is replaced by a recorder writing every spoken
utterance to HICS_ORCA_SPEECH_LOG. No network or audio device is used.
"""
import json
import os
import time


def _record(kind, **fields):
    path = os.environ.get("HICS_ORCA_SPEECH_LOG")
    if not path:
        return
    row = {"time": time.time(), "kind": kind, **fields}
    with open(path, "a", encoding="utf-8") as stream:
        stream.write(json.dumps(row, ensure_ascii=False) + "\n")


class SSIPCommunicationError(Exception):
    pass


class SSIPCommandError(Exception):
    pass


class SpawnError(Exception):
    pass


class Priority:
    IMPORTANT = 1
    MESSAGE = 2
    TEXT = 3
    NOTIFICATION = 4
    INTERRUPT = 5


class DataMode:
    TEXT = 0
    SSML = 1


class PunctuationMode:
    NONE = 0
    SOME = 1
    MOST = 2
    ALL = 3


class CallbackType:
    BEGIN = 1
    END = 2
    CANCEL = 3
    INDEX_MARK = 4


class SSIPClient:
    def __init__(self, name, component=None, **kwargs):
        self.name = name
        self.component = component
        _record("connect", name=name, component=component)

    def set_priority(self, value):
        return True

    def list_output_modules(self):
        return ["espeak-ng"]

    def get_output_module(self):
        return "espeak-ng"

    def set_output_module(self, value):
        return True

    def set_data_mode(self, value):
        return True

    def set_punctuation(self, value):
        return True

    def set_cap_let_recogn(self, value):
        return True

    def set_rate(self, value):
        return True

    def set_pitch(self, value):
        return True

    def set_pitch_range(self, value):
        return True

    def set_volume(self, value):
        return True

    def set_language(self, value):
        return True

    def set_synthesis_voice(self, value):
        return True

    def get_rate(self):
        return 0

    def get_pitch(self):
        return 0

    def get_volume(self):
        return 0

    def get_language(self):
        return "ru"

    def list_synthesis_voices(self):
        return []

    def speak(self, text, callback=None, **kwargs):
        _record("speak", text=text)
        if callback is not None:
            try:
                callback(CallbackType.BEGIN)
                callback(CallbackType.END)
            except Exception as error:  # keep the recorder from crashing Orca
                _record("callback-error", error=str(error))
        return True

    def char(self, text):
        return self.speak(text)

    def cancel(self, *args, **kwargs):
        return True

    def close(self):
        return True
