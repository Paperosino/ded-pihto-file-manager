pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import Hics.Files 1.0
import Hics.Native

Dialog {
    id: dialog
    required property var renameModel
    property int page: 0
    property bool tableMode: false
    property string transformLocale: Qt.locale().name
    property bool initializing: false
    // Pattern syntax is data, not UI prose: translators keep the token grammar.
    readonly property string defaultPatternTemplate: "{name}-#"
    readonly property var presets: JSON.parse(hicsPreferences.renamePresetsJson)
    readonly property bool existingPreset: presets.some(row => row.name === presetName.text.trim())
    property Item presetWriter: null
    readonly property bool writingPreset: presetWriter !== null && hicsPreferences.canCancelSave
    property bool stoppingPreset: false
    property var sourceOwner: null
    property string sourceFolder: ""
    readonly property bool composing: (sheetInput && sheetInput.inputMethodComposing) || pattern.inputMethodComposing || find.inputMethodComposing
                                      || replacement.inputMethodComposing
    readonly property bool pasteBusy: (sheetInput && sheetInput.pasteBusy) || (presetName ? presetName.pasteBusy : false) || (pattern
                                                                                      ? pattern.pasteBusy :
                                                                                        false) || (
                                          find ? find.pasteBusy : false) || (replacement
                                                                             ? replacement.pasteBusy :
                                                                               false)
    readonly property bool pasteFailed: (sheetInput && sheetInput.pasteFailed) || (presetName ? presetName.pasteFailed : false) || (pattern
                                                                                          ? pattern.pasteFailed :
                                                                                            false) || (
                                            find ? find.pasteFailed : false) || (replacement
                                                                                 ? replacement.pasteFailed :
                                                                                   false)
    readonly property var report: renameModel.operationReport
    readonly property var rows: report.rows || []
    // Project the frozen preview only. Never feed a filtered subset back to preview/apply.
    property string rowFilter: ""
    property int problemIndex: -1
    property bool photoSelection: false
    property bool musicSelection: false
    readonly property var problemRows: rows.filter(entry => ["Error", "Conflict", "Excluded"].includes(entry.verdict))
    readonly property int changeCount: rows.filter(entry => entry.verdict === "Changed").length
    readonly property var errorRows: rows.filter(entry => entry.verdict === "Error")
    readonly property var conflictRows: rows.filter(entry => entry.verdict === "Conflict" ||
                                                    entry.verdict === "Excluded")
    readonly property var unchangedRows: rows.filter(entry => entry.verdict === "Unchanged")
    readonly property var visibleRows: rowFilter === "Problems" ? problemRows :
                                       rowFilter === "Error" ? errorRows : rowFilter === "Conflict"
                                       ? conflictRows : rowFilter === "Unchanged" ? unchangedRows : rows
    onRowsChanged: resetProjection("")
    function resetProjection(filter) {
        rowFilter = filter;
        problemIndex = -1;
        page = 0;
        if (preview)
            preview.positionViewAtBeginning();
    }
    function nextProblem() {
        if (rowFilter === "Unchanged")
            resetProjection("");
        const list = visibleRows;
        const start = problemIndex >= 0 ? problemIndex + 1 : page * 200;
        for (let offset = 0; offset < list.length; ++offset) {
            const index = (start + offset) % list.length;
            if (["Conflict", "Error", "Excluded"].includes(list[index].verdict)) {
                page = Math.floor(index / 200);
                problemIndex = index;
                preview.currentIndex = index % 200;
                preview.positionViewAtIndex(preview.currentIndex, ListView.Contain);
                return;
            }
        }
    }
    readonly property bool canSubmit: (!tableMode || !sheetInput.pasteFailed) && !pasteBusy && !initializing && !composing && !renameModel.busy &&
                                      !writingPreset && renameModel.canApply && !!sourceOwner
                                      && sourceOwner.writableLocation
                                      && sourceOwner.activeDirectoryModel.location === sourceFolder
    function describeIssue(reason) {
        switch (reason) {
        case "rename.reserved_device":
            return qsTr("This name is reserved by the file system.");
        case "rename.forbidden_character":
            return qsTr("This character is not allowed on this file system.");
        case "rename.invalid_range":
            return qsTr("Use a range from 1 to the last character, for example {name:1-3}.");
        case "rename.invalid_width":
            return qsTr("Use a counter width from 1 to 128, for example {n:03}.");
        case "rename.unclosed_token":
        case "rename.unescaped_brace":
        case "rename.unknown_token":
            return qsTr("Check the pattern tokens and braces.");
        case "rename.byte_limit":
            return qsTr("The resulting name exceeds the folder’s byte limit.");
        case "rename.bidi":
            return qsTr("Remove bidirectional controls from the name.");
        case "rename.empty":
            return qsTr("The transformation left the name empty.");
        case "rename.utf8_required":
            return qsTr("This transformation requires a UTF-8 name.");
        case "rename.conflict":
            return qsTr("The target name is already taken.");
        case "rename.number_overflow":
            return qsTr("The number is outside the supported range.");
        case "rename.taken_missing":
            return qsTr("Capture date unavailable.");
        case "rename.camera_missing":
            return qsTr("Camera model unavailable.");
        case "rename.artist_missing":
            return qsTr("Artist unavailable.");
        case "rename.track_missing":
            return qsTr("Track number unavailable.");
        case "rename.metadata_invalid":
            return qsTr("Unsafe characters in metadata.");
        case "rename.date_missing":
            return qsTr("The modification date is unavailable.");
        case "rename.date_invalid":
            return qsTr("The modification date is invalid.");
        case "rename.expansion_limit":
            return qsTr("The expanded name is too long.");
        case "rename.source_limit":
            return qsTr("The original name is too long.");
        case "rename.excluded":
            return qsTr("Skipped because of a name conflict.");
        case "rename.transform_failed":
            return qsTr("Could not transform the name.");
        case "name.reserved":
            return qsTr("Enter a name other than “.” or “..”.");
        case "name.separator":
            return qsTr("A name cannot contain a slash or NUL.");
        default:
            return reason || "";
        }
    }
    function settings() {
        return {
            mode: ["Pattern", "FindReplace", "Numbering", "Case"][mode.currentIndex],
            pattern: pattern.text,
            find: find.text,
            replacement: replacement.text,
            regex: regex.checked,
            start: start.value,
            step: step.value,
            padding: numberPadding.value,
            reverse: reverse.checked,
            case: ["None", "Upper", "Lower", "Title", "Sentence"][letterCase.currentIndex],
            scope: ["Name", "Ext", "Both"][scope.currentIndex],
            translit: translit.checked,
            conflict: ["Block", "Suffix", "Exclude"][conflicts.currentIndex],
            locale: transformLocale
        };
    }
    function updatePreview() {
        if (initializing || !visible)
            return;
        page = 0;
        // No debounce window: invalidation and worker admission happen in the edit's stack.
        if (composing) {
            renameModel.preview("{");
            return;
        }
        renameModel.preview(tableMode ? "TSV:" + sheetInput.text : JSON.stringify(settings()));
    }
    function loadPreset(index) {
        const saved = presets[index];
        if (!saved)
            return;
        const spec = saved.spec;
        transformLocale = spec.locale || Qt.locale().name;
        initializing = true;
        mode.currentIndex = Math.max(0, ["Pattern", "FindReplace", "Numbering", "Case"].indexOf(
                                         spec.mode));


        pattern.text = spec.pattern || "";
        find.text = spec.find || "";
        replacement.text = spec.replacement || "";
        regex.checked = !!spec.regex;
        start.value = spec.start === undefined ? 1 : spec.start;
        step.value = spec.step === undefined ? 1 : spec.step;
        numberPadding.value = spec.padding || 0;
        reverse.checked = !!spec.reverse;
        letterCase.currentIndex = Math.max(0, ["None", "Upper", "Lower", "Title", "Sentence"].indexOf(
                                               spec.case));
        scope.currentIndex = Math.max(0, ["Name", "Ext", "Both"].indexOf(spec.scope));
        translit.checked = !!spec.translit;
        conflicts.currentIndex = Math.max(0, ["Block", "Suffix", "Exclude"].indexOf(spec.conflict));
        initializing = false;
        updatePreview();
    }
    function submit() {
        if (canSubmit)
            renameModel.apply();
    }
    function showFor(sources, owner, folder) {
        if (renameModel.busy)
            return;
        initializing = true;
        tableMode = false
        sheetInput.clear()
        sourceOwner = owner;
        sourceFolder = folder;
        page = 0;
        // Extensions only rank suggestions. The engine verifies the actual tags.
        const selection = JSON.parse(sources);
        photoSelection = selection.some(entry => /\.jpe?g$/i.test(entry.uri));
        musicSelection = selection.some(entry => /\.mp3$/i.test(entry.uri));
        allTags.checked = false;
        chips.source = "name";
        chips.caption = qsTr("Name");
        chips.steps = [];
        renameModel.begin(sources);
        open();
        initializing = false;
        updatePreview();
    }
    function writePreset(control) {
        if (hicsPreferences.busy || !hicsPreferences.ready)
            return;
        if (control === restorePreset)
            hicsPreferences.restoreRenamePreset();
        else if (control === savePreset)
            hicsPreferences.saveRenamePreset(presetName.text, JSON.stringify(settings()));
        else if (control === deletePreset && presets[presetPicker.currentIndex])
            hicsPreferences.removeRenamePreset(presets[presetPicker.currentIndex].name);
        else
            return;
        // Only the writer admitted by this dialog owns the shared cancellation action.
        if (hicsPreferences.canCancelSave)
            presetWriter = control;
    }
    function stopPreset() {
        if (writingPreset && !stoppingPreset) {
            stoppingPreset = true;
            hicsPreferences.cancelPreferenceSave();
        }
    }
    onOpened: {
        // REQ-A11Y-015/016/070: focus a visible control; the pattern field is hidden
        // when the dialog reopens in Find-and-replace mode.
        if (pattern.visible && pattern.enabled)
            pattern.forceActiveFocus();
        else if (find.visible && find.enabled)
            find.forceActiveFocus();
        else if (mode.visible && mode.enabled)
            mode.forceActiveFocus();
        else
            closeButton.forceActiveFocus();
    }
    onAboutToHide: {
        stopPreset();
        presetName.cancelPaste();
        pattern.cancelPaste();
        find.cancelPaste();
        replacement.cancelPaste();
    }
    onClosed: {
        presetName.cancelPaste();
        pattern.cancelPaste();
        find.cancelPaste();
        replacement.cancelPaste();
        if (sourceOwner && sourceOwner.visible)
            sourceOwner.forceActiveFocus();
        if (!renameModel.busy)
            renameModel.reset();
        sourceOwner = null;
    }
    // Observe the writer directly. Clearing presetWriter from the notification
    // of its own derived binding re-enters writingPreset on completion.
    Connections {
        target: hicsPreferences
        function onCanCancelSaveChanged() {
            if (hicsPreferences.canCancelSave || !dialog.presetWriter)
                return;
            const previous = dialog.presetWriter;
            const restore = cancelPreset.activeFocus;
            dialog.stoppingPreset = false;
            dialog.presetWriter = null;
            if (restore)
                Qt.callLater(() => {
                    if (dialog.opened && !dialog.writingPreset)
                        (previous && previous.enabled ? previous : presetName).forceActiveFocus();
                });
        }
    }

    onComposingChanged: updatePreview()
    objectName: "batchRenameDialog"
    title: qsTr("Rename selected items")
    parent: Overlay.overlay
    anchors.centerIn: parent
    width: Math.min(900, parent ? parent.width - Theme.space3XL : 900)
    height: Math.min(800, parent ? parent.height - Theme.space3XL : 800)
    padding: Theme.padXL
    modal: true
    palette.base: Theme.surfaceContainerHigh
    palette.button: Theme.surfaceContainerHigh
    palette.buttonText: Theme.mOnSurface
    palette.text: Theme.mOnSurface
    palette.windowText: Theme.mOnSurface
    palette.placeholderText: Theme.mOnSurfaceVariant
    // REQ-KBD-068: Escape closes the dialog in ordinary states (including busy/undo
    // progress); only an explicit confirmation step may require answering first.
    closePolicy: Popup.CloseOnEscape | Popup.CloseOnPressOutside
    font.family: Theme.fontFamily
    font.pixelSize: Theme.fontLarger
    palette.highlight: Theme.primary
    palette.highlightedText: Theme.onPrimary
    background: Rectangle {
        color: Theme.surfaceContainerHigh
        radius: Theme.radiusLarge
        border.color: Theme.outline
    }
    header: Label {
        text: dialog.title
        font.family: Theme.fontFamily
        font.pixelSize: Theme.fontExtraLarge
        color: Theme.mOnSurface
        padding: Theme.padXL
        wrapMode: Text.Wrap
    }
    contentItem: ColumnLayout {
        spacing: Theme.spaceM
        ScrollView {
            id: settingsScroll
            readonly property bool building: mode.currentIndex === 0 && builder.checked
            readonly property real sectionEnd: building ? chainRow.y + chainRow.height :
                presetGroup.y + presetGroup.height
            function showEditor(): void {
                contentItem.contentY = 0
            }
            onBuildingChanged: Qt.callLater(showEditor)
            objectName: "renameSettingsScroll"
            Layout.minimumHeight: 0
            Layout.fillHeight: true
            Layout.verticalStretchFactor: 2
            Layout.fillWidth: true
            Layout.maximumHeight: Math.min(dialog.height * 0.58, !dialog.tableMode && mode.currentIndex === 0 ? Math.max(Theme.scaled(150), sectionEnd) : settingsColumn.implicitHeight)
            Layout.preferredHeight: Layout.maximumHeight
            ScrollBar.vertical: ScrollBar { policy: ScrollBar.AsNeeded }
            contentWidth: availableWidth
            clip: true
            ColumnLayout {
                FormFocus { viewport: settingsScroll.contentItem }
                id: settingsColumn
                width: settingsScroll.availableWidth
                spacing: Theme.spaceS
                GridLayout {
                    visible: !settingsScroll.building && !dialog.tableMode
                    Layout.fillWidth: true
                    columns: dialog.width > 720 ? 5 : dialog.width > 450 ? 2 : 1
                    Label {
                        id: modeLabel
                        text: qsTr("Mode")
                        color: Theme.mOnSurfaceVariant
                    }
                    Choice {
                        id: mode
                        onActivated: dialog.updatePreview()
                        Accessible.name: modeLabel.text
                        Accessible.labelledBy: modeLabel
                        objectName: "batchRenameMode"
                        Layout.fillWidth: true
                        model: [qsTr("Pattern"), qsTr("Find and replace"), qsTr("Numbering"), qsTr(
                                "Letter case")]
                        enabled: !dialog.renameModel.busy || dialog.renameModel.canApply
                    }
                    Label {
                        id: scopeLabel
                        text: qsTr("Apply to")
                        color: Theme.mOnSurfaceVariant
                    }
                    Choice {
                        id: scope
                        onActivated: dialog.updatePreview()
                        Accessible.name: scopeLabel.text
                        Accessible.labelledBy: scopeLabel
                        objectName: "batchRenameScope"
                        Layout.fillWidth: true
                        model: [qsTr("Name"), qsTr("Extension"), qsTr("Name and extension")]
                    }
                    ActionButton {
                        onClicked: {
                            rawTable.checked = false
                            sheetInput.text = dialog.report.sheet
                            dialog.tableMode = true
                            settingsScroll.showEditor()
                            dialog.updatePreview()
                        }
                        objectName: "renameSheet"
                        text: qsTr("Table…")
                        enabled: !dialog.renameModel.busy && !!dialog.report.sheet
                        toolTipText: enabled ? text : qsTr("A preview up to 16 KiB is required.")
                    }
                }
                ColumnLayout {
                    visible: dialog.tableMode
                    Layout.fillWidth: true
                    Label {
                        Layout.fillWidth: true
                        text: qsTr("Copy to a spreadsheet. Edit only result, keeping the initial colon. Paste all three columns with the header. Each name stays in its folder.")
                        color: Theme.onSurface
                        wrapMode: Text.Wrap
                    }
                    Field {
                        id: sheetInput
                        property bool transferring: false
                        function finishTransfer(): void {
                            if (!transferring || pasteBusy) return
                            if (pasteFailed || !text.length) rawTable.checked = true
                            transferring = false
                            if (dialog.tableMode && !rawTable.checked)
                                pasteSheet.forceActiveFocus()
                        }
                        onPasteBusyChanged: if (!pasteBusy) Qt.callLater(finishTransfer)
                        onTextChanged: if (dialog.tableMode) dialog.updatePreview()
                        onVisibleChanged: if (!visible) cancelPaste()
                        visible: rawTable.checked || transferring
                        objectName: "renameSheetInput"
                        Layout.fillWidth: true
                        Layout.minimumWidth: 0
                        maximumLength: 2147483647
                        selectByMouse: true
                        Accessible.name: qsTr("Rename table (TSV)")
                    }
                    Flow {
                        Layout.fillWidth: true
                        spacing: Theme.spaceS
                        ActionButton {
                            onClicked: {
                                sheetInput.cancelPaste()
                                dialog.tableMode = false
                                dialog.updatePreview()
                                settingsScroll.showEditor()
                            }
                            objectName: "leaveRenameSheet"
                            text: qsTr("Back to rules")
                        }
                        ActionButton {
                            onClicked: {
                                sheetInput.transferring = true
                                sheetInput.copyTable()
                                sheetInput.transferring = false
                                forceActiveFocus()
                            }
                            objectName: "copyRenameSheet"
                            text: qsTr("Copy table")
                            enabled: !!dialog.report.sheet && !dialog.renameModel.busy && !sheetInput.pasteBusy
                        }
                        ActionButton {
                            id: pasteSheet
                            onClicked: {
                                sheetInput.transferring = true
                                sheetInput.clear()
                                sheetInput.pasteTable()
                                Qt.callLater(sheetInput.finishTransfer)
                            }
                            objectName: "pasteRenameSheet"
                            text: qsTr("Paste table")
                            prominent: true
                            enabled: !sheetInput.pasteBusy
                        }
                        ActionButton {
                            id: rawTable
                            objectName: "renameRawTable"
                            checkable: true
                            prominent: checked
                            text: qsTr("TSV details")
                        }
                    }
                }
                GridLayout {
                    id: editor
                    visible: !dialog.tableMode && mode.currentIndex === 0
                    Layout.fillWidth: true
                    columns: settingsColumn.width >= Theme.scaled(600) ? 2 : 1
                    columnSpacing: Theme.spaceS
                    Flow {
                        Layout.fillWidth: editor.columns === 1
                        spacing: Theme.spaceXS
                        Label {
                            text: qsTr("Pattern")
                            height: builder.height
                            verticalAlignment: Text.AlignVCenter
                            color: Theme.mOnSurfaceVariant
                        }
                        ActionButton {
                            id: builder
                            objectName: "renameBuilder"
                            checkable: true
                            prominent: checked
                            text: qsTr("Build a chain")
                        }
                        ActionButton {
                            id: help
                            objectName: "renameHelp"
                            checkable: true
                            prominent: checked
                            text: qsTr("Syntax help")
                        }
                    }
                    Field {
                        id: pattern
                        function put(token: string): void {
                            const at = selectionStart
                            remove(at, selectionEnd)
                            insert(at, "{" + token + "}")
                            cursorPosition = at + token.length + 2
                            forceActiveFocus()
                        }
                        onVisibleChanged: if (!visible)
                                              cancelPaste()
                        onTextChanged: dialog.updatePreview()
                        objectName: "batchRenamePattern"
                        onAccepted: if (!inputMethodComposing)
                                        dialog.submit()
                        Layout.fillWidth: true
                        Layout.minimumWidth: 0
                        text: dialog.defaultPatternTemplate
                        persistentSelection: true
                        selectByMouse: true
                        Accessible.name: qsTr("Pattern")
                        Item {
                            anchors.fill: parent
                            anchors.leftMargin: pattern.leftPadding
                            anchors.rightMargin: pattern.rightPadding
                            clip: true
                            visible: !pattern.inputMethodComposing
                            Repeater {
                                model: {
                                    const parts = []
                                    const re = /\{\{|\}\}|\{[^{}]*\}?|\}|#+/g
                                    let match
                                    while ((match = re.exec(pattern.text)) && parts.length < 256) {
                                        const token = match[0]
                                        if (token === "{{" || token === "}}") continue
                                        const valid = /^#+$|^\{(?:(?:name|ext)(?::\d+-\d+)?|nn?|n:0?\d+|date|parent|taken|camera|artist|track)(?:\|(?:lower|upper|title|trim|slug|translit)){0,8}\}$/.test(token)
                                        let start = match.index
                                        for (const piece of token.split(/(?=\|)/)) {
                                            parts.push({begin:start, end:start + piece.length, valid:valid, op:piece.startsWith("|")})
                                            start += piece.length
                                        }
                                    }
                                    return parts
                                }
                                delegate: Rectangle {
                                    required property var modelData
                                    readonly property real scrollX: pattern.cursorRectangle.x
                                    property real a: 0
                                    property real b: 0
                                    function syncEdges(): void {
                                        a = edge(modelData.begin, scrollX)
                                        b = edge(modelData.end, scrollX)
                                    }
                                    Component.onCompleted: Qt.callLater(syncEdges)
                                    onScrollXChanged: Qt.callLater(syncEdges)
                                    onModelDataChanged: Qt.callLater(syncEdges)
                                    function edge(pos: int, scroll: real): real {
                                        return pattern.positionToRectangle(pos).x - pattern.leftPadding
                                    }
                                    objectName: "renameSyntax"
                                    x: Math.min(a,b)
                                    width: Math.abs(a-b)
                                    height: pattern.contentHeight
                                    anchors.verticalCenter: parent.verticalCenter
                                    color: Qt.alpha(line.color, 0.13)
                                    Rectangle {
                                        id: line
                                        anchors.bottom: parent.bottom
                                        width: parent.width
                                        height: 2
                                        color: !modelData.valid ? Theme.error : modelData.op ? Theme.onSurface : Theme.primary
                                    }
                                }
                            }
                        }
                    }
                }
                Flow {
                    id: chips
                    readonly property var examples: ({
                        name: "IMG_042", ext: "jpg", nn: "01", date: "2026-03-14",
                        parent: "Photos", taken: "2024-02-01", camera: "Camera Alpha",
                        track: "01", artist: "Test Band"
                    })
                    property string source: "name"
                    property string caption: qsTr("Name")
                    property var steps: []
                    Layout.fillWidth: true
                    visible: pattern.visible
                    spacing: Theme.spaceXS
                    Repeater {
                        model: [["name",qsTr("Name")],["ext",qsTr("Extension")],["nn",qsTr("Counter")],["date",qsTr("Modified")],["parent",qsTr("Parent folder")],["taken",qsTr("Date taken")],["camera",qsTr("Camera")],["track",qsTr("Track")],["artist",qsTr("Artist")]]
                        delegate: ActionButton {
                            required property var modelData
                            onClicked: {
                                if (!builder.checked) return pattern.put(modelData[0])
                                chips.source = modelData[0]
                                chips.caption = text
                            }
                            objectName: "chip_" + modelData[0]
                            visible: allTags.checked || (["camera", "taken"].includes(modelData[0])
                                     ? dialog.photoSelection : !["track", "artist"].includes(modelData[0])
                                       || dialog.musicSelection)
                            text: modelData[1]
                            Accessible.description: ToolTip.text
                            ToolTip.text: "{" + modelData[0] + "} → " + chips.examples[modelData[0]]
                            ToolTip.visible: hovered || activeFocus
                            ToolTip.delay: 450
                            prominent: builder.checked && chips.source === modelData[0]
                        }
                    }
                    ActionButton {
                        id: allTags
                        objectName: "batchAllTags"
                        visible: !dialog.photoSelection || !dialog.musicSelection
                        checkable: true
                        text: checked ? qsTr("Suggested fields") : qsTr("All metadata fields")
                    }
                }
                Flow {
                    Layout.fillWidth: true
                    visible: chips.visible && builder.checked
                    spacing: Theme.spaceXS
                    Repeater {
                        model: [["trim",qsTr("Trim spaces")],["lower",qsTr("Lowercase")],["upper",qsTr("Uppercase")],["title",qsTr("Title case")],["slug",qsTr("Hyphenate")],["translit",qsTr("Transliterate")]]
                        delegate: ActionButton {
                            required property var modelData
                            onClicked: chips.steps = chips.steps.concat([modelData])
                            objectName: "transform_" + modelData[0]
                            text: "+ " + modelData[1]
                            enabled: chips.steps.length < 8
                        }
                    }
                }
                Flow {
                    id: chainRow
                    Layout.fillWidth: true
                    visible: chips.visible && builder.checked
                    spacing: Theme.spaceXS
                    Label {
                        text: chips.caption
                        height: builder.height
                        color: Theme.mOnSurfaceVariant
                        verticalAlignment: Text.AlignVCenter
                    }
                    ActionButton {
                        onClicked: chips.steps = []
                        text: qsTr("Clear chain")
                    }
                    Repeater {
                        model: chips.steps
                        delegate: ActionButton {
                            required property var modelData
                            required property int index
                            text: "→ " + modelData[1] + " ×"
                            onClicked: chips.steps = chips.steps.filter((step,i) => i !== index)
                            objectName: "removeStep" + index
                        }
                    }
                    ActionButton {
                        onClicked: {
                            pattern.put([chips.source].concat(chips.steps.map(step => step[0])).join("|"))
                            builder.checked = false
                            chips.steps = []
                        }
                        objectName: "insertChain"
                        prominent: true
                        text: qsTr("Insert chain")
                    }
                }
                Label {
                    visible: pattern.visible && help.checked
                    Layout.fillWidth: true
                    text: qsTr(
                              "Tokens: {name}, {ext}, #, ##, {n}, {nn}, {date}, {parent}. Use {n:03} for 001 and {name:1-3} or {ext:1-3} for the first three characters. Use {{ and }} for braces.")
                    color: Theme.mOnSurfaceVariant
                    wrapMode: Text.Wrap
                }
                Label {
                    visible: pattern.visible && help.checked
                    Layout.fillWidth: true
                    //: Keep the literal template tokens and transform names unchanged.
                    text: qsTr("JPEG: {taken}, {camera}. ID3: {track}, {artist}. Chain: {artist|trim|lower|slug}. Also: upper, title, translit.")
                    color: Theme.mOnSurfaceVariant
                    wrapMode: Text.Wrap
                }
                Rectangle {
                    id: presetGroup
                    visible: !dialog.tableMode
                    objectName: "renamePresetGroup"
                    Layout.fillWidth: true
                    implicitHeight: presetControls.y + presetControls.implicitHeight + Theme.spaceS
                    color: Theme.surfaceContainer
                    radius: Theme.radiusSmall
                    Label {
                        id: presetTitle
                        x: Theme.spaceS
                        y: Theme.spaceS
                        text: qsTr("Rename presets")
                        color: Theme.mOnSurfaceVariant
                        font.weight: Font.DemiBold
                    }
                    Flow {
                        id: presetControls
                        width: parent.width - 2 * Theme.spaceS
                        x: Theme.spaceS
                        y: presetTitle.y + presetTitle.height + Theme.spaceXS
                        spacing: Theme.spaceS
                        Choice {
                            id: presetPicker
                            onActivated: index => dialog.loadPreset(index)
                            displayText: currentIndex < 0 ? Accessible.name : currentText
                            objectName: "batchRenamePresets"
                            width: Math.min(Theme.scaled(192), presetControls.width)
                            model: dialog.presets.map(preset => preset.name)
                            Accessible.name: qsTr("Rename presets")
                        }
                        Field {
                            id: presetName
                            objectName: "batchRenamePresetName"
                            width: Math.min(Theme.scaled(152), presetControls.width)
                            placeholderText: qsTr("Preset name")
                            Accessible.name: placeholderText
                            selectByMouse: true
                        }
                        ActionButton {
                            id: savePreset
                            onClicked: dialog.writePreset(savePreset)
                            objectName: "batchRenameSavePreset"
                            text: dialog.existingPreset ? qsTr("Update preset") : qsTr("Save preset")
                            enabled: presetName.text.trim().length > 0 && !hicsPreferences.busy &&
                                     !dialog.composing
                        }
                        ActionButton {
                            objectName: "batchRenameSaveCopy"
                            visible: dialog.existingPreset
                            enabled: !hicsPreferences.busy && !dialog.composing
                            text: qsTr("Save as copy…")
                            onClicked: {
                                const base = presetName.text.trim();
                                let number = 2;
                                while (dialog.presets.some(row => row.name === base + " (" + number + ")"))
                                    ++number;
                                presetName.text = base + " (" + number + ")";
                                presetName.forceActiveFocus();
                                presetName.selectAll();
                            }
                        }
                        ActionButton {
                            id: deletePreset
                            onClicked: dialog.writePreset(deletePreset)
                            objectName: "batchRenameDeletePreset"
                            symbol: "delete"
                            text: qsTr("Delete preset")
                            enabled: presetPicker.currentIndex >= 0 && !hicsPreferences.busy
                        }
                        ActionButton {
                            objectName: "batchReloadPresets"
                            visible: hicsPreferences.error === "preset_changed"
                            enabled: !hicsPreferences.busy
                            text: qsTr("Reload presets")
                            onClicked: hicsPreferences.reloadRenamePresets()
                        }
                        ActionButton {
                            id: restorePreset
                            objectName: "batchRenameRestorePreset"
                            visible: hicsPreferences.deletedPresetName.length > 0
                            enabled: !hicsPreferences.busy
                            symbol: "undo"
                            //: %1 is the user-defined name of the deleted preset.
                            text: qsTr("Restore deleted preset “%1”").arg(hicsPreferences.deletedPresetName)
                            onClicked: dialog.writePreset(restorePreset)
                        }
                    }
                }
                Label {
                    Layout.fillWidth: true
                    visible: hicsPreferences.error.length > 0
                    objectName: "batchPresetError"
                    //: %1 is diagnostic detail supplied by the operation or system service.
                    readonly property string failureText: qsTr("Could not save or load rename presets: %1").arg(hicsPreferences.details)
                    text: hicsPreferences.error === "preset_changed" ? qsTr(
                            "Presets changed on disk. Reload the list before saving again.") :
                          failureText
                    color: Theme.error
                    wrapMode: Text.Wrap
                    textFormat: Text.PlainText
                }
                GridLayout {
                    onVisibleChanged: if (!visible) {
                                          if (find)
                                              find.cancelPaste();
                                          if (replacement)
                                              replacement.cancelPaste();
                                      }
                    visible: !dialog.tableMode && mode.currentIndex === 1
                    Layout.fillWidth: true
                    columns: dialog.width > 720 ? 4 : dialog.width > 450 ? 2 : 1
                    Label {
                        text: qsTr("Find")
                        color: Theme.mOnSurfaceVariant
                    }
                    Field {
                        id: find
                        onTextChanged: dialog.updatePreview()
                        objectName: "batchRenameFind"
                        Layout.fillWidth: true
                        selectByMouse: true
                        Accessible.name: qsTr("Find")
                    }
                    Label {
                        text: qsTr("Replace with")
                        color: Theme.mOnSurfaceVariant
                    }
                    Field {
                        id: replacement
                        onTextChanged: dialog.updatePreview()
                        objectName: "batchRenameReplacement"
                        Layout.fillWidth: true
                        selectByMouse: true
                        Accessible.name: qsTr("Replace with")
                    }
                    Toggle {
                        id: regex
                        onToggled: dialog.updatePreview()
                        Layout.columnSpan: parent.columns
                        text: qsTr("Regular expression")
                    }
                }
                GridLayout {
                    visible: !dialog.tableMode
                    Layout.fillWidth: true
                    columns: dialog.width > 850 ? 6 : dialog.width > 450 ? 2 : 1
                    Label {
                        id: startLabel
                        text: qsTr("Start")
                        color: Theme.mOnSurfaceVariant
                    }
                    Counter {
                        id: start
                        onValueModified: dialog.updatePreview()
                        Accessible.name: startLabel.text
                        Accessible.labelledBy: startLabel
                        objectName: "batchRenameStart"
                        from: -1000000000
                        to: 1000000000
                        value: 1
                        editable: false
                    }
                    Label {
                        id: stepLabel
                        text: qsTr("Step")
                        color: Theme.mOnSurfaceVariant
                    }
                    Counter {
                        id: step
                        onValueModified: dialog.updatePreview()
                        Accessible.name: stepLabel.text
                        Accessible.labelledBy: stepLabel
                        objectName: "batchRenameStep"
                        from: -1000000
                        to: 1000000
                        value: 1
                        editable: false
                    }
                    Label {
                        id: paddingLabel
                        text: qsTr("Padding")
                        color: Theme.mOnSurfaceVariant
                    }
                    Counter {
                        id: numberPadding
                        onValueModified: dialog.updatePreview()
                        Accessible.name: paddingLabel.text
                        Accessible.labelledBy: paddingLabel
                        objectName: "batchRenamePadding"
                        from: 0
                        to: 32
                        value: 0
                        editable: false
                    }
                }
                Flow {
                    visible: !dialog.tableMode
                    Layout.fillWidth: true
                    spacing: Theme.spaceS
                    Toggle {
                        id: reverse
                        onToggled: dialog.updatePreview()
                        text: qsTr("Reverse numbering")
                    }
                    Toggle {
                        id: translit
                        onToggled: dialog.updatePreview()
                        text: qsTr("Transliterate")
                    }
                }
                GridLayout {
                    visible: !dialog.tableMode
                    Layout.fillWidth: true
                    columns: dialog.width > 720 ? 4 : dialog.width > 450 ? 2 : 1
                    Label {
                        id: caseLabel
                        text: dialog.transformLocale === Qt.locale().name ? qsTr("Letter case") :
                                                                            //: %1 is the locale used for case conversion.
                                                                            qsTr("Letter case (%1)").arg(
                                                                                dialog.transformLocale)
                        textFormat: Text.PlainText
                        Layout.maximumWidth: settingsColumn.width / 3
                        elide: Text.ElideRight
                        color: Theme.mOnSurfaceVariant
                    }
                    Choice {
                        id: letterCase
                        onActivated: dialog.updatePreview()
                        Accessible.name: caseLabel.text
                        Accessible.labelledBy: caseLabel
                        objectName: "batchRenameCase"
                        Layout.fillWidth: true
                        model: [qsTr("Unchanged"), qsTr("UPPERCASE"), qsTr("lowercase"), qsTr(
                                "Title Case"), qsTr("Sentence case")]
                    }
                    Label {
                        id: conflictsLabel
                        text: qsTr("Conflicts")
                        color: Theme.mOnSurfaceVariant
                    }
                    Choice {
                        id: conflicts
                        onActivated: dialog.updatePreview()
                        Accessible.name: conflictsLabel.text
                        Accessible.labelledBy: conflictsLabel
                        objectName: "batchRenameConflicts"
                        Layout.fillWidth: true
                        model: [qsTr("Block application"), qsTr("Add a suffix"), qsTr(
                                "Exclude conflicting items")]
                    }
                }
            }
        }
        TextPasteStatus {
            objectName: "batchRenamePasteStatus"
            busy: dialog.pasteBusy
            failed: dialog.pasteFailed
        }
        GridLayout {
            Layout.fillWidth: true
            columns: dialog.availableWidth < Theme.scaled(680) ? 2 : 6
            columnSpacing: Theme.spaceXS
            rowSpacing: Theme.spaceXS
            component PreviewFilter: ToolbarButton {
                required property string filter
                Layout.fillWidth: true
                Layout.minimumWidth: 0
                checked: dialog.rowFilter === filter
                wrapText: true
                onClicked: dialog.resetProjection(checked ? "" : filter)
            }
            PreviewFilter {
                objectName: "batchFilterAll"
                filter: ""
                //: %1 is the total row count and %2 counts names that would change.
                text: qsTr("All: %1 · Changes: %2").arg(Format.number(dialog.rows.length)).arg(Format.number(dialog.changeCount))
            }
            PreviewFilter {
                objectName: "batchFilterProblems"
                filter: "Problems"
                enabled: dialog.problemRows.length > 0
                //: %1 counts invalid, conflicting and excluded names.
                text: qsTr("Only problems: %1").arg(Format.number(dialog.problemRows.length))
            }
            PreviewFilter {
                objectName: "batchFilterErrors"
                filter: "Error"
                enabled: dialog.errorRows.length > 0
                //: %1 counts invalid rename results.
                text: qsTr("Errors: %1").arg(Format.number(dialog.errorRows.length))
            }
            PreviewFilter {
                objectName: "batchFilterConflicts"
                filter: "Conflict"
                enabled: dialog.conflictRows.length > 0
                //: %1 counts conflicting targets including excluded rows.
                text: qsTr("Conflicts: %1").arg(Format.number(dialog.conflictRows.length))
            }
            PreviewFilter {
                objectName: "batchFilterUnchanged"
                filter: "Unchanged"
                enabled: dialog.unchangedRows.length > 0
                //: %1 counts names that remain unchanged.
                text: qsTr("Unchanged: %1").arg(Format.number(dialog.unchangedRows.length))
            }
            ToolbarButton {
                objectName: "batchNextProblem"
                Layout.fillWidth: true
                Layout.minimumWidth: 0
                wrapText: true
                text: qsTr("Next problem")
                enabled: dialog.errorRows.length + dialog.conflictRows.length > 0
                onClicked: dialog.nextProblem()
            }
        }
        Label {
            Layout.fillWidth: true
            visible: dialog.renameModel.error.length > 0
            text: dialog.tableMode && dialog.renameModel.error.includes("rename.table_invalid")
                  ? qsTr("Invalid table. Check the header, row IDs, original names and destination names.")
                  : dialog.renameModel.error
            color: Theme.error
            wrapMode: Text.Wrap
            textFormat: Text.PlainText
        }
        Label {
            Layout.fillWidth: true
            visible: !!dialog.report.outcome
            text: dialog.report.outcome === "undone" ? qsTr("All renames were undone.") : qsTr(
                                                           "All items were renamed. You can undo the entire operation.")
            color: Theme.mOnSurface
            wrapMode: Text.Wrap
        }
        RowLayout {
            Layout.fillWidth: true
            Layout.leftMargin: Theme.spaceM
            Layout.rightMargin: Theme.spaceM
            spacing: Theme.spaceM
            Label {
                Layout.fillWidth: true
                Layout.preferredWidth: 1
                text: preview.width - 2 * Theme.spaceM < Theme.scaled(480) ? qsTr("Original name ↓ Result") : qsTr("Original name")
                color: Theme.mOnSurfaceVariant
                wrapMode: Text.Wrap
            }
            Label {
                Layout.fillWidth: true
                Layout.preferredWidth: 1
                visible: preview.width - 2 * Theme.spaceM >= Theme.scaled(480)
                text: qsTr("Result")
                color: Theme.mOnSurfaceVariant
                wrapMode: Text.Wrap
            }
        }
        ListView {
            id: preview
            spacing: Theme.spaceXS
            objectName: "batchRenamePreview"
            Layout.fillWidth: true
            Layout.fillHeight: true
            Layout.minimumHeight: Theme.scaled(110)
            Layout.preferredHeight: Theme.scaled(120)
            Layout.verticalStretchFactor: 1
            clip: true
            reuseItems: true
            model: dialog.visibleRows.slice(dialog.page * 200, (dialog.page + 1) * 200)
            ScrollBar.vertical: ScrollBar {}
            delegate: Rectangle {
                required property var modelData
                required property int index
                border.width: dialog.problemIndex === dialog.page * 200 + index ? Theme.focusStrokeWidth : 0
                border.color: Theme.focusRingColor
                width: preview.width
                height: Math.max(Theme.fileHeight, row.implicitHeight + Theme.itemGap * 2)
                color: modelData.verdict === "Conflict" || modelData.verdict === "Error"
                       ? Theme.errorContainer : Theme.surfaceContainer
                radius: Theme.radiusSmall
                ColumnLayout {
                    id: row
                    anchors {
                        left: parent.left
                        right: parent.right
                        verticalCenter: parent.verticalCenter
                        margins: Theme.spaceM
                    }
                    spacing: Theme.spaceXS
                    GridLayout {
                        id: nameChange
                        readonly property string before: modelData.old
                        readonly property string after: modelData.new === null ? "—" : modelData.new
                        readonly property bool stacked: width < Theme.scaled(480)
                        readonly property color markerText: problem ? Theme.onErrorContainer : Theme.primary
                        readonly property bool problem: modelData.verdict === "Conflict" ||
                                                        modelData.verdict === "Error"
                        //: %1 is the original name and %2 the proposed name.
                        readonly property string pairPattern: qsTr("%1 → %2")
                        readonly property color ink: problem ? Theme.onErrorContainer : Theme.onSurface
                        objectName: "batchNameChange"
                        Layout.fillWidth: true
                        Layout.minimumWidth: 0
                        columns: stacked ? 1 : 2
                        uniformCellWidths: true
                        rowSpacing: Theme.spaceXS
                        columnSpacing: Theme.spaceM
                        Accessible.role: Accessible.StaticText
                        Accessible.name: Format.pair(pairPattern, before, after)
                        component SideName: TextEdit {
                            required property bool original
                            readonly property string first: nameChange.before
                            readonly property string last: nameChange.after
                            readonly property color pen: nameChange.markerText
                            readonly property string isolatedName: "\u2068" + (original ? first : last) + "\u2069"
                            function highlight(): void {
                                Format.highlightRename(textDocument, first, last, pen, original)
                            }
                            Component.onCompleted: Qt.callLater(highlight)
                            onFirstChanged: Qt.callLater(highlight)
                            onLastChanged: Qt.callLater(highlight)
                            onPenChanged: Qt.callLater(highlight)
                            objectName: original ? "batchBefore" : "batchAfter"
                            Layout.fillWidth: true
                            Layout.minimumWidth: 0
                            Layout.preferredWidth: 1
                            readOnly: true
                            activeFocusOnTab: false
                            activeFocusOnPress: false
                            selectByMouse: false
                            textFormat: TextEdit.PlainText
                            wrapMode: TextEdit.Wrap
                            font.family: Theme.fontFamily
                            font.pixelSize: Theme.fontNormal
                            text: isolatedName
                            color: nameChange.ink
                            Accessible.ignored: true
                        }
                        SideName { original: true }
                        SideName { original: false }
                    }
                    Label {
                        Layout.fillWidth: true
                        objectName: "batchNameIssue"
                        visible: !!modelData.error
                        //: %1 is diagnostic detail supplied by the operation or system service.
                        text: qsTr("Cannot rename this item: %1").arg(dialog.describeIssue(
                                                                          modelData.error))
                        color: nameChange.problem ? Theme.onErrorContainer : Theme.error
                        wrapMode: Text.Wrap
                        textFormat: Text.PlainText
                    }
                    Label {
                        visible: modelData.verdict === "Excluded"
                        text: qsTr("Excluded")
                        color: Theme.mOnSurfaceVariant
                    }
                }
            }
        }
        RowLayout {
            visible: dialog.visibleRows.length > 200
            Layout.fillWidth: true
            ActionButton {
                onClicked: {
                    --dialog.page;
                    dialog.problemIndex = -1;
                    preview.positionViewAtBeginning();
                }
                text: qsTr("Previous")
                enabled: dialog.page > 0
            }
            //: %1 is the page number. %Ln counts pages unless %2 gives the page count, then it counts entries.
            Label {
                text: qsTr("Page %1 of %Ln", "", Number(Math.ceil(dialog.visibleRows.length / 200))
                           || 0).arg(Format.number(dialog.page + 1))
                color: Theme.mOnSurfaceVariant
                Layout.fillWidth: true
                horizontalAlignment: Text.AlignHCenter
            }
            ActionButton {
                onClicked: {
                    ++dialog.page;
                    dialog.problemIndex = -1;
                    preview.positionViewAtBeginning();
                }
                text: qsTr("Next")
                enabled: (dialog.page + 1) * 200 < dialog.visibleRows.length
            }
        }
        RowLayout {
            visible: dialog.renameModel.busy
            Layout.alignment: Qt.AlignHCenter
            BusyIndicator {
                running: dialog.renameModel.busy && !Motion.reduced
                visible: !Motion.reduced
                implicitHeight: Theme.space3XL
                implicitWidth: Theme.space3XL
            }
            Label {
                text: dialog.renameModel.undoPercent === -1 ? qsTr("Processing…") :
                                                              dialog.renameModel.undoPercent === -2
                                                              ? qsTr("Restoring names after interruption…") :
                                                                dialog.renameModel.undoPercent
                                                                === 100 ? qsTr(
                                                                              "Verifying changes…") :
                                                                          //: %1 is a percentage without the percent sign.
                                                                          qsTr("Undoing changes — %1%").arg(
                                                                              Format.number(
                                                                                  dialog.renameModel.undoPercent))
                color: Theme.mOnSurfaceVariant
            }
        }
    }
    footer: Flow {
        spacing: Theme.spaceS
        padding: Theme.padXL
        layoutDirection: Qt.RightToLeft
        ActionButton {
            id: cancelPreset
            onClicked: dialog.stopPreset()
            enabled: !dialog.stoppingPreset
            objectName: "batchPresetCancel"
            visible: dialog.writingPreset
            text: qsTr("Cancel operation")
            symbol: "close"
        }
        Label {
            objectName: "batchPresetProgress"
            visible: dialog.writingPreset
            text: dialog.stoppingPreset ? qsTranslate("PropertiesDialog",
                                                      "Cancellation requested. Waiting for the result…") :
                                          qsTranslate("HicsFileManager", "Saving preferences…")
            color: Theme.mOnSurfaceVariant
            width: Math.min(implicitWidth, parent.width - 2 * Theme.padXL)
            wrapMode: Text.Wrap
            height: Math.max(implicitHeight, Theme.rowHeights[3])
            verticalAlignment: Text.AlignVCenter
        }
        ActionButton {
            onClicked: dialog.close()
            objectName: "batchRenameClose"
            text: qsTr("Close")
            enabled: !dialog.renameModel.busy
        }
        ActionButton {
            onClicked: dialog.submit()
            objectName: "batchRenameApply"
            prominent: true
            text: qsTr("Apply")
            symbol: "check"
            enabled: dialog.canSubmit
        }
        ActionButton {
            onClicked: dialog.renameModel.undo()
            objectName: "batchRenameUndo"
            visible: dialog.width >= Theme.scaled(600) || dialog.renameModel.canUndo
            text: dialog.renameModel.trashUndo ? qsTranslate("BatchUndoBar", "Restore from Trash") :
                                                 dialog.renameModel.moveUndo ? qsTr("Undo move") :
                                                                               qsTr("Undo all renames")
            symbol: "undo"
            enabled: dialog.renameModel.canUndo && !dialog.renameModel.busy && !dialog.writingPreset
        }
        ActionButton {
            onClicked: dialog.renameModel.cancel()
            text: qsTr("Cancel operation")
            enabled: dialog.renameModel.undoPercent !== -2 && dialog.renameModel.undoPercent !== 100
            visible: dialog.renameModel.busy
        }
    }

    component FieldSurface: Rectangle {
        required property bool ownerHovered
        required property bool ownerActiveFocus
        implicitHeight: Theme.rowHeights[3]
        radius: Theme.radiusMedium
        color: ownerHovered ? Theme.surfaceContainerHighest : Theme.surfaceContainerLow
        border.width: ownerActiveFocus ? Theme.focusStrokeWidth : 1
        border.color: ownerActiveFocus ? Theme.focusRingColor : Theme.outline
        Behavior on color {
            enabled: Motion.effectsEnabled
            ColorAnimation {
                duration: Motion.hoverDuration
                easing.type: Easing.BezierSpline
                easing.bezierCurve: Motion.hoverCurve
            }
        }
    }
    component Field: TextField {
        id: field
        readonly property bool pasteBusy: fieldPaste ? fieldPaste.busy : false
        readonly property bool pasteFailed: fieldPaste ? fieldPaste.readError.length > 0
                                                         || fieldPaste.pasteRejected : false
        function copyTable(): void {
            forceActiveFocus()
            selectAll()
            fieldPaste.copy()
        }
        function pasteTable(): void {
            forceActiveFocus()
            selectAll()
            fieldPaste.paste()
        }
        function cancelPaste() {
            if (fieldPaste)
                fieldPaste.invalidateScope();
        }
        leftPadding: Theme.padM
        rightPadding: Theme.padM
        color: Theme.onSurface
        placeholderTextColor: Theme.onSurfaceVariant
        background: FieldSurface {
            ownerHovered: field.hovered
            ownerActiveFocus: field.activeFocus
        }
        ContextMenu.menu: TextPasteMenu {
            editor: field
            policy: fieldPaste
        }
        // REQ-UX-023: every batch-rename text field (preset name, pattern,
        // find and replacement) uses the bounded async clipboard policy.
        FilenamePastePolicy {
            id: fieldPaste
            target: field
            plainText: true
        }
    }
    component Choice: ComboBox {
        id: choice
        Accessible.role: Accessible.ComboBox
        // The native Quick combo exposes the selection as its default name,
        // not an accessible Value. Keep that information with the field label.
        Accessible.description: currentText === Accessible.name ? "" : currentText
        focusPolicy: Qt.StrongFocus
        leftPadding: Theme.padM
        rightPadding: Theme.rowHeights[3]
        background: FieldSurface {
            ownerHovered: choice.hovered
            ownerActiveFocus: choice.activeFocus
        }
        indicator: MaterialIcon {
            x: choice.width - width - Theme.padS
            anchors.verticalCenter: parent.verticalCenter
            symbol: "expand_more"
            color: Theme.primary
        }
        contentItem: Text {
            text: choice.displayText
            textFormat: Text.PlainText
            font: choice.font
            color: choice.currentIndex < 0 ? Theme.onSurfaceVariant : Theme.onSurface
            elide: Text.ElideRight
            verticalAlignment: Text.AlignVCenter
        }
        delegate: ItemDelegate {
            id: option
            required property int index
            width: ListView.view.width
            highlighted: choice.highlightedIndex === index
            text: choice.textAt(index)
            Accessible.role: Accessible.ListItem
            Accessible.name: text
            contentItem: Text {
                text: option.text
                textFormat: Text.PlainText
                font: choice.font
                color: option.highlighted ? Theme.onPrimaryContainer : Theme.onSurface
                wrapMode: Text.Wrap
            }
            background: Rectangle {
                implicitHeight: Theme.rowHeights[3]
                radius: Theme.radiusSmall
                color: option.highlighted ? Theme.primaryContainer : "transparent"
            }
        }
        popup: Popup {
            y: choice.height + Theme.spaceXS
            width: choice.width
            margins: Theme.spaceS
            padding: Theme.padXS
            implicitHeight: Math.min(contentItem.implicitHeight + 2 * padding, dialog.height / 2)
            background: Rectangle {
                radius: Theme.radiusLarge
                color: Theme.surfaceContainerHighest
                border.color: Theme.outline
            }
            contentItem: ListView {
                clip: true
                implicitHeight: contentHeight
                model: choice.delegateModel
                currentIndex: choice.highlightedIndex
                ScrollBar.vertical: ScrollBar {}
            }
        }
    }
    component StepIndicator: Rectangle {
        required property string glyph
        required property bool pressed
        width: Math.max(Theme.touchTargetSize, Theme.rowHeights[2], Theme.iconStandard
                        + Theme.spaceXS * 2)
        height: width
        anchors.verticalCenter: parent.verticalCenter
        radius: width / 2
        color: pressed ? Theme.primary : Theme.primaryContainer
        opacity: enabled ? 1 : 0.72
        MaterialIcon {
            anchors.centerIn: parent
            symbol: parent.glyph
            color: parent.pressed ? Theme.onPrimary : Theme.onPrimaryContainer
        }
    }
    component Counter: SpinBox {
        id: counter
        Accessible.role: Accessible.SpinBox
        focusPolicy: Qt.StrongFocus
        Layout.fillWidth: true
        implicitHeight: Math.max(implicitBackgroundHeight + topInset + bottomInset,
                                 implicitContentHeight + topPadding + bottomPadding, down.indicator
                                 ?.height || 0, up.indicator?.height || 0)
        leftPadding: Math.max(Theme.rowHeights[3], (down.indicator?.width || 0) + Theme.spaceXS)
        rightPadding: Math.max(Theme.rowHeights[3], (up.indicator?.width || 0) + Theme.spaceXS)
        background: FieldSurface {
            ownerHovered: counter.hovered
            ownerActiveFocus: counter.activeFocus
        }
        down.indicator: StepIndicator {
            glyph: "remove"
            pressed: counter.down.pressed
            x: Theme.spaceXS
        }
        up.indicator: StepIndicator {
            glyph: "add"
            pressed: counter.up.pressed
            x: counter.width - width - Theme.spaceXS
        }
        contentItem: Text {
            text: counter.displayText
            color: Theme.onSurface
            font: counter.font
            horizontalAlignment: Text.AlignHCenter
            verticalAlignment: Text.AlignVCenter
            fontSizeMode: Text.HorizontalFit
            minimumPixelSize: Theme.fontSmall
            elide: Text.ElideRight
        }
    }
    component Toggle: CheckBox {
        id: toggle
        focusPolicy: Qt.StrongFocus
        spacing: Theme.spaceS
        implicitWidth: Math.max(Theme.touchTargetSize, contentItem.implicitWidth + leftPadding
                                + rightPadding)
        implicitHeight: Math.max(Theme.touchTargetSize, contentItem.implicitHeight + topPadding
                                 + bottomPadding)
        indicator: Rectangle {
            x: toggle.leftPadding
            anchors.verticalCenter: parent.verticalCenter
            implicitWidth: Theme.spaceXL
            implicitHeight: Theme.spaceXL
            radius: Theme.radiusXS
            color: toggle.checked ? Theme.primary : Theme.surfaceContainerLow
            border.width: toggle.activeFocus ? Theme.focusStrokeWidth : 1
            border.color: toggle.activeFocus ? Theme.focusRingColor : toggle.checked
                                               || toggle.hovered ? Theme.primary : Theme.outline
            MaterialIcon {
                visible: toggle.checked
                anchors.centerIn: parent
                font.pixelSize: Theme.spaceXL
                symbol: "check"
                color: Theme.onPrimary
            }
        }
        contentItem: Text {
            leftPadding: toggle.indicator.width + toggle.spacing
            text: toggle.text
            font: toggle.font
            color: toggle.activeFocus || toggle.hovered ? Theme.primary : Theme.onSurface
            verticalAlignment: Text.AlignVCenter
            wrapMode: Text.Wrap
        }
    }
    component ActionButton: ToolbarButton {
        id: batchButton
        property bool prominent: false
        width: Math.min(implicitWidth, dialog.availableWidth)
        wrapText: true
        contentColor: prominent && enabled ? Theme.onPrimary : Theme.onSurface
        background: Rectangle {
            radius: batchButton.down ? Theme.radiusMedium : height / 2
            color: batchButton.prominent && batchButton.enabled ? Theme.primary :
                                                                  batchButton.hovered
                                                                  && batchButton.enabled
                                                                  ? Theme.surfaceContainerHighest :
                                                                    Theme.surfaceContainer
            border.color: batchButton.activeFocus ? (batchButton.prominent && batchButton.enabled
                                                     ? Theme.onPrimary : Theme.focusRingColor) :
                                                    "transparent"
            border.width: Theme.focusStrokeWidth
            Behavior on radius {
                enabled: Motion.effectsEnabled
                NumberAnimation {
                    duration: Motion.pressDuration
                    easing.type: Easing.BezierSpline
                    easing.bezierCurve: Motion.pressCurve
                }
            }
        }
    }
}
