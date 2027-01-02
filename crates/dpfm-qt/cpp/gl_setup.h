#pragma once
#include <qsurfaceformat.h>
namespace hics {
/// True when the SDF membrane smoke probe requested a GPU scene graph.
[[nodiscard]] bool blob_probe_requested();
/// Desktop OpenGL 3.3 core profile used by the membrane probe.
[[nodiscard]] QSurfaceFormat blob_probe_surface_format();
/// Install the probe format and force the OpenGL RHI backend. Must run before windows.
void prepare_blob_probe_graphics();
} // namespace hics

using hics::blob_probe_requested;
using hics::blob_probe_surface_format;
using hics::prepare_blob_probe_graphics;
