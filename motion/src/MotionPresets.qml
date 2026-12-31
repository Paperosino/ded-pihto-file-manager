import QtQuick

QtObject {
    readonly property var expressive: ({
        canvas: "#20191e", surface: "#392d35", field: "#2b2128",
        ink: "#fff2f8", secondary: "#e5ccd9", outline: "#a48b98",
        accent: "#ffafd3", onAccent: "#47122e", focus: "#ffda99",
        family: Qt.application.font.family, mono: "monospace",
        headline: 24, weight: Font.DemiBold, body: 15, metric: 14,
        margin: 24, gap: 16, radius: 24, controlRadius: 20,
        control: 42, knob: 32, track: 120, inset: 16, marker: 72,
        endWidth: 96, endHeight: 88, dot: 4, arrow: 30, border: 1, focusWidth: 2
    })
    readonly property var neutral: ({
        canvas: "#f6f7f9", surface: "#e2e7ee", field: "#ffffff",
        ink: "#182330", secondary: "#364760", outline: "#65748a",
        accent: "#125ba4", onAccent: "#ffffff", focus: "#004384",
        family: Qt.application.font.family, mono: "monospace",
        headline: 21, weight: Font.Medium, body: 14, metric: 13,
        margin: 20, gap: 14, radius: 5, controlRadius: 4,
        control: 38, knob: 28, track: 112, inset: 14, marker: 64,
        endWidth: 88, endHeight: 80, dot: 3, arrow: 26, border: 1, focusWidth: 2
    })
}
