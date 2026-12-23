import QtQuick
import QtTest
import Hics.Files 1.0 as Files
import Hics.Test 1.0

TestCase {
    name: "BatchEstimate"
    Files.DurationText { id: estimate }
    Rectangle {
        id: card
        color: Theme.surface
        radius: Theme.corner
        Text {
            id: label
            text: estimate.remaining(1.5)
            font.pixelSize: Theme.bodySize
            color: Theme.foreground
        }
    }

    function test_fixed_theme() {
        compare(card.color.toString(), "#18121b")
        compare(label.color.toString(), "#ecdfed")
        compare(label.font.pixelSize, 16)
        compare(card.radius, 12)
    }

    function test_plural_categories() {
        const ru = Qt.locale().name.startsWith("ru")
        compare(estimate.remaining(1), ru ? "До завершения — примерно 1 секунда" : "All items: about 1 second left")
        compare(estimate.remaining(2), ru ? "До завершения — примерно 2 секунды" : "All items: about 2 seconds left")
        compare(estimate.remaining(5), ru ? "До завершения — примерно 5 секунд" : "All items: about 5 seconds left")
        compare(label.text, ru ? "До завершения — примерно 1,5 секунды" : "All items: about 1.5 seconds left")
        compare(estimate.remaining(5.2), ru ? "До завершения — примерно 5,2 секунды" : "All items: about 5.2 seconds left")
        compare(estimate.remaining(NaN), "")
        compare(estimate.remaining(Infinity), "")
        compare(estimate.remaining(-1), "")
    }
}
