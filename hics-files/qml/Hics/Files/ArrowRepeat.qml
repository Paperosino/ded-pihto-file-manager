import QtQuick
import Hics.Files 1.0

// One gate per focus scope. No timer or accumulated movement after release.
QtObject {
    property int direction: 0
    property int modifiers: 0
    property double started: 0
    property double last: 0

    function blocked(key: int, mods: int, repeat: bool, now: double): bool {
        if (key !== Qt.Key_Down && key !== Qt.Key_Up && key !== Qt.Key_Left && key
                !== Qt.Key_Right) {
            direction = 0;
            return false;
        }
        if (!repeat || direction !== key || modifiers !== mods || now - last > 800) {
            direction = key;
            modifiers = mods;
            started = last = now;
            return false;
        }
        const held = now - started;
        const interval = held < 450 ? 80 : held < 900 ? 40 : 1000 / 60;
        if (now - last < interval)
            return true;
        last = now;
        return false;
    }

    function consume(event): bool {
        if (event.modifiers & (Qt.AltModifier | Qt.MetaModifier))
            return false;
        return blocked(event.key, event.modifiers, event.isAutoRepeat, Format.dragClockMs());
    }
}
