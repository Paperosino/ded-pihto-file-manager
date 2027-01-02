#include "palette.h"
#include "palette_display.h"

QVariantMap HicsPalette::display(int mode, bool light, bool high) const {
    return displayPalette(m_shellSession && m_saved ? m_colours : QVariantMap{}, mode, light, high);
}
