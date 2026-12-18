"""Euclidean OKLab distance in 100x units. Inputs are opaque sRGB."""
import numpy as np


def oklab(rgb):
    x = np.asarray(rgb, dtype=np.float32) / 255
    linear = np.where(x <= .04045, x / 12.92, ((x + .055) / 1.055)**2.4)
    lms = linear @ np.array([[.4122214708,.5363325363,.0514459929],
                             [.2119034982,.6806995451,.1073969566],
                             [.0883024619,.2817188376,.6299787005]], dtype='f').T
    return np.cbrt(lms) @ np.array([[.2104542553,.7936177850,-.0040720468],
                                    [1.9779984951,-2.4285922050,.4505937099],
                                    [.0259040371,.7827717662,-.8086757660]], dtype='f').T


def delta(a, b):
    return 100 * np.linalg.norm(oklab(a)-oklab(b), axis=-1)


def distances(a, b):
    out = np.empty(a.shape[:2], dtype='f')
    # Bound temporary matrix sizes for high-DPI captures.
    for y in range(0, len(out), 96):
        out[y:y+96] = delta(a[y:y+96], b[y:y+96])
    return out
