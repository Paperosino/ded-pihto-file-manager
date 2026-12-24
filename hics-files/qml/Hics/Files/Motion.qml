pragma Singleton
import QtQuick
import Hics.Files 1.0

// Motion passports M01–M12 from ../docs/DESIGN_REQUIREMENTS.md §19.1 (repository root).
//
// Every animation in the app goes through this object, so the contract stays in one
// place (VIS-171): each passport fixes which properties may animate, the HICS profile
// and duration, and how it behaves under reduced motion. Components must not declare
// ad-hoc NumberAnimation/Behavior durations; scripts/check-motion.py enforces that.
//
// Reduced motion behaviour is "instant": durations collapse to 0, which in Qt jumps
// straight to the target value, while the final geometry and focus stay correct
// (VIS-181). Nothing here queues work behind an animation (VIS-172).
QtObject {
    id: motion

    readonly property bool reduced: Theme.reducedMotion
    // Indeterminate progress rotation: one turn per second (below the 3 Hz flash limit),
    // collapsed to 0 under reduced motion and owned by the Motion contract.
    readonly property int spinnerDuration: Theme.extraLargeDuration

    /// Duration for a passport, already reduced-motion aware.
    function duration(passport) {
        if (motion.reduced)
            return 0;
        switch (passport) {
        case "M01":
            return Theme.fastEffectsDuration;
        case "M02":
            return Theme.effectsDuration;
        case "M03":
            return Theme.fastSpatialDuration;
        case "M04":
            return Theme.fastSpatialDuration;
        case "M05":
            return Theme.defaultSpatialDuration;
        case "M06":
            return Theme.fastEffectsDuration;
        case "M07":
            return 120;
        case "M08":
            return Theme.fastEffectsDuration;
        case "M09":
            return 0; // job progress interpolates on the backend side (M09)
        case "M10":
            return Theme.fastEffectsDuration;
        case "M11":
            return Theme.fastEffectsDuration;
        case "M12":
            return Theme.effectsDuration;
        default:
            return Theme.effectsDuration;
        }
    }

    /// HICS curve for a passport. Effects curves for colour/opacity, spatial for
    /// position/size/shape (VIS-173: never overshoot a bounded property).
    function curve(passport) {
        switch (passport) {
        case "M01":
            return Theme.fastEffectsCurve;
            // The concrete HICS ButtonBase radius uses DefaultEffects (200 ms),
            // distinct from StateLayer's standard-curve ripple. Follow that M02 branch.
        case "M02":
            return Theme.effectsCurve;
        case "M03":
            return Theme.fastSpatialCurve;
        case "M04":
            return Theme.fastSpatialCurve;
        case "M05":
            return Theme.defaultSpatialCurve;
        case "M06":
            return Theme.fastEffectsCurve;
        case "M07":
            return Theme.fastEffectsCurve;
        case "M08":
            return Theme.fastEffectsCurve;
        case "M09":
            return Theme.standardCurve;
        case "M10":
            return Theme.fastEffectsCurve;
        case "M11":
            return Theme.fastEffectsCurve;
        case "M12":
            return Theme.effectsCurve;
        default:
            return Theme.effectsCurve;
        }
    }

    /// Whether a passport is decorative and must stop without a consumer (VIS-185).
    function stopsWhenHidden(passport) {
        return passport !== "M09";
    }

    // --- Passport aliases used by components -------------------------------------
    /// M01 hover state layer (opacity only, no layout).
    readonly property int hoverDuration: duration("M01")
    readonly property var hoverCurve: curve("M01")
    /// M02 press/state change; the command itself waits for nothing (VIS-172).
    readonly property int pressDuration: duration("M02")
    readonly property var pressCurve: curve("M02")
    /// M03 popup chrome: opacity plus a short spatial grow from the anchor.
    readonly property int popupSpatialDuration: duration("M03")
    readonly property var popupSpatialCurve: curve("M03")
    // M03 combines two profiles: bounded opacity must not inherit spatial overshoot.
    readonly property int popupEffectsDuration: motion.reduced ? 0 : Theme.fastEffectsDuration
    readonly property var popupEffectsCurve: Theme.fastEffectsCurve
    /// M04 inspector width/content reveal.
    readonly property int inspectorDuration: duration("M04")
    readonly property var inspectorCurve: curve("M04")
    /// M05 settings disclosure (height/opacity).
    readonly property int disclosureDuration: duration("M05")
    readonly property var disclosureCurve: curve("M05")
    /// M06 view change crossfade.
    readonly property int viewDuration: duration("M06")
    readonly property var viewCurve: curve("M06")
    /// M07 thumbnail ready fade (only a confirmed target).
    readonly property int thumbnailDuration: duration("M07")
    readonly property var thumbnailCurve: curve("M07")
    /// M08 error message reveal; the text stays until the hide finishes.
    readonly property int messageDuration: duration("M08")
    readonly property var messageCurve: curve("M08")
    /// M10 drag destination feedback.
    readonly property int dropDuration: duration("M10")
    readonly property var dropCurve: curve("M10")
    /// M11 tab reorder indicator (no spatial layout change).
    readonly property int tabDuration: duration("M11")
    readonly property var tabCurve: curve("M11")
    /// M12 theme palette change.
    readonly property int themeDuration: duration("M12")
    readonly property var themeCurve: curve("M12")
    /// Enabled flag for `Behavior { enabled: ... }` — reduced motion turns effects off.
    readonly property bool effectsEnabled: !motion.reduced
}
