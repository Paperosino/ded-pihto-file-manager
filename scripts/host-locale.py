"""Only missing libc locale data is a skip. All other failures propagate."""
import locale
import sys

def available(name):
    for category in (locale.LC_CTYPE, locale.LC_TIME, locale.LC_COLLATE):
        try:
            locale.setlocale(category, name)
        except locale.Error:
            print("SKIP unavailable host locale", name)
            return False
    return True

if __name__ == "__main__":
    sys.exit(0 if all(available(name) for name in sys.argv[1:]) else 77)
