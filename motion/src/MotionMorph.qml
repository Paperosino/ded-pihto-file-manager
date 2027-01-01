pragma ComponentBehavior: Bound
import QtQuick
import Hics.Motion 1.0

// Only the proxy belongs to the visual layer. Application items are borrowed.
Item {
    id: morph
    required property MotionHost host
    required property string motionKey
    property Item sourceItem: null
    property list<MotionAnchor> sourceAnchors
    property string sourceGeneration: ""
    property Item targetItem: null
    // Opt-in scene graph endpoints. Never read pixels back to the CPU.
    property Item sourceVisual: null
    property Item targetVisual: null
    function refreshTarget() {
        if (expanded && targetTexture.sourceItem) targetTexture.scheduleUpdate();
    }
    readonly property bool liveTransfer: presentation === MotionMorph.Proxy && !fading
        && !!sourceVisual && !!targetVisual && snapshotsAllowed
    readonly property real blend: Math.max(0, Math.min(1, phase.value))
    property rect sourceRect: Qt.rect(0, 0, 0, 0)
    property rect targetRect: Qt.rect(0, 0, 0, 0)
    property bool expanded: false
    property int profile: MotionProfile.Spatial
    enum Fallback { LocalFade, Instant }
    enum ContentMode { Surface, Contain, Cover }
    property int fallback: MotionMorph.LocalFade
    property real layerOrder: 0
    property int contentMode: MotionMorph.Surface
    property point cornerProfile: Qt.point(8, 24)
    property vector4d sourceRadii: uniformRadii(cornerProfile.x)
    property vector4d targetRadii: uniformRadii(cornerProfile.y)
    property rect sourceMask: Qt.rect(0, 0, 1, 1)
    property rect targetMask: Qt.rect(0, 0, 1, 1)
    readonly property vector4d radii: Qt.vector4d(mix(sourceRadii.x, targetRadii.x),
        mix(sourceRadii.y, targetRadii.y), mix(sourceRadii.z, targetRadii.z),
        mix(sourceRadii.w, targetRadii.w))
    readonly property rect maskRect: Qt.rect(mix(sourceMask.x, targetMask.x),
        mix(sourceMask.y, targetMask.y), mix(sourceMask.width, targetMask.width),
        mix(sourceMask.height, targetMask.height))
    function uniformRadii(r: real): vector4d { return Qt.vector4d(r, r, r, r) }
    function mix(a: real, b: real): real { return a + (b - a) * phase.value }

    readonly property MotionEffects effects: MotionEffects {}
    readonly property bool simpleSurface: effects.level >= MotionEffects.SimpleMask
    onSimpleSurfaceChanged: if (simpleSurface && stateData.owner) finishWithoutProxy()
    property color surfaceColor: "#675080"
    property string placeholderType: ""
    property Component placeholderIcon: null
    property color placeholderTextColor: "white"
    readonly property bool showingPlaceholder: placeholderType.trim().length > 0
    property Component content: null
    property alias focalPoint: raster.focalPoint
    property alias image: images.baseImage
    readonly property alias displayedImage: images.current
    readonly property bool snapshotsAllowed: host !== null && host.snapshotsAllowed
    MotionImageReply {
        id: images
        allowed: morph.snapshotsAllowed
    }
    onSnapshotsAllowedChanged: if (!snapshotsAllowed && stateData.owner) finishWithoutProxy()

    function beginImage(thumbnail: var): string {
        if (!snapshotsAllowed || !motionKey.length || !host || host !== stateData.owner) {
            images.discard()
            return ""
        }
        return images.start(morph, thumbnail)
    }

    function acceptImage(ticket: string, pixels: var): bool {
        return snapshotsAllowed && images.upgrade(ticket, pixels)
    }

    function discardImage(): void { images.discard() }

    readonly property bool running: path.running || phase.running
    // A single decision for all three renderers. Only the application can
    // bind its two endpoints, so focus and interaction remain its policy.
    enum Presentation { Source, Proxy, Target }
    readonly property int presentation: !simpleSurface && snapshotsAllowed && running && host && host === stateData.owner
        && motionKey.length > 0 && valid(windowRect)
        ? MotionMorph.Proxy : expanded ? MotionMorph.Target : MotionMorph.Source
    readonly property bool sourceVisible: presentation === MotionMorph.Source
    readonly property bool targetVisible: presentation === MotionMorph.Target
    readonly property bool fading: stateData.local && running
    readonly property point originVelocity: path.snapshot.originVelocity ?? Qt.point(0, 0)
    readonly property point sizeVelocity: path.snapshot.sizeVelocity ?? Qt.point(0, 0)
    readonly property rect windowRect: stateData.local ? stateData.frozen
        : path.snapshot.windowRect ?? Qt.rect(0, 0, 0, 0)
    readonly property real radius: Math.max(0, Math.min(windowRect.width / 2, windowRect.height / 2,
        cornerProfile.x + (cornerProfile.y - cornerProfile.x) * phase.value))

    QtObject {
        id: stateData
        property MotionHost owner
        property bool local: false
        property rect destination
        property rect frozen
        property MotionAnchor anchor
        property string token
        property real fadeStart: 1
    }
    Connections {
        target: morph.running && !stateData.local ? stateData.owner : null
        function onBeforeMotionSample(): void {
            const src = morph.currentSource()
            const dst = morph.resolve(morph.targetItem, morph.targetRect)
            if (!morph.syncClips()) {
                morph.finishWithoutProxy()
                return
            }
            if (!morph.valid(src) || !morph.valid(dst)) {
                morph.localFade(morph.windowRect)
                return
            }
            const goal = morph.expanded ? dst : src
            if (stateData.destination !== goal) {
                stateData.destination = goal
                path.morphPath(morph.windowRect, goal, phase.frequency)
            }
        }
    }
    MotionGroup { id: path }
    MotionValue { id: phase; profile: morph.profile }

    function syncClips(): bool {
        const source = stateData.token.length ? stateData.anchor?.item ?? null
            : valid(sourceRect) ? null : sourceItem
        return frame.sync(source, valid(targetRect) ? null : targetItem)
    }

    function valid(r: rect): bool {
        return isFinite(r.x) && isFinite(r.y) && isFinite(r.width) && isFinite(r.height)
            && r.width > 0 && r.height > 0
    }

    function resolve(item: Item, explicitRect: rect): rect {
        if (valid(explicitRect))
            return explicitRect
        if (!item || !host || !host.Window.window || item.Window.window !== host.Window.window)
            return Qt.rect(0, 0, 0, 0)
        return frame.endpoint(item)
    }

    // Resolve only after layout. Never fall back to a previous row's
    // coordinates when the application supplies a model identity.
    function resolveSource(): rect {
        stateData.anchor = null
        stateData.token = ""
        if (!sourceGeneration.length && !sourceAnchors.length)
            return resolve(sourceItem, sourceRect)
        const missing = Qt.rect(0, 0, 0, 0)
        let result = missing
        for (const anchor of sourceAnchors) {
            if (!anchor || anchor.motionKey !== motionKey || anchor.generation !== sourceGeneration)
                continue
            const snapshot = anchor.resolve()
            if (!snapshot.available || snapshot.window !== host.Window.window)
                continue
            if (valid(result))
                return missing
            stateData.anchor = anchor
            stateData.token = snapshot.token
            result = frame.endpoint(anchor.item)
        }
        return result
    }

    function currentSource(): rect {
        const missing = Qt.rect(0, 0, 0, 0)
        if (stateData.token.length) {
            const anchor = stateData.anchor
            if (!anchor || sourceAnchors.indexOf(anchor) < 0)
                return missing
            const snapshot = anchor.resolve()
            return snapshot.available && snapshot.window === host.Window.window
                && snapshot.token === stateData.token ? frame.endpoint(anchor.item) : missing
        }
        const rect = resolve(sourceItem, sourceRect)
        const win = host.Window.window
        // Scene coordinates include ApplicationWindow headers and footers.
        if (!win || !valid(rect) || rect.x >= win.width || rect.y >= win.height
            || rect.x + rect.width <= 0 || rect.y + rect.height <= 0)
            return missing
        if (!valid(sourceRect) && sourceItem) {
            for (let p = sourceItem.parent; p; p = p.parent) {
                if (!p.visible || p.opacity <= 0)
                    return missing
                if (p.clip) {
                    const local = p.mapFromItem(null, rect)
                    if (local.x >= p.width || local.y >= p.height
                        || local.x + local.width <= 0 || local.y + local.height <= 0)
                        return missing
                }
            }
        }
        return rect
    }

    function localFade(here: rect): void {
        const goal = expanded ? 1 : 0
        if (!stateData.local)
            stateData.fadeStart = running && !expanded ? Math.max(phase.value, 0.000001) : 1
        stateData.frozen = here
        stateData.local = true
        path.cancel()
        if (fallback === MotionMorph.Instant || !valid(here))
            phase.snap(goal)
        else
            phase.retarget(goal)
    }

    function refresh(): void {
        if (simpleSurface || !snapshotsAllowed || !host || host !== stateData.owner || !motionKey.length)
            return
        const src = resolveSource()
        const dst = resolve(targetItem, targetRect)
        const goal = expanded ? 1 : 0
        if (!syncClips()) {
            finishWithoutProxy()
            return
        }
        if (!valid(src) || !valid(dst) || !valid(currentSource())) {
            localFade(running && valid(windowRect) ? windowRect : valid(dst) ? dst : src)
            return
        }
        const start = stateData.local && running ? stateData.frozen : expanded ? src : dst
        stateData.local = false
        stateData.destination = expanded ? dst : src
        path.morphPath(start, stateData.destination, phase.frequency)
        phase.retarget(goal)
    }

    function reset(): void {
        images.discard()
        finishWithoutProxy()
    }

    function finishWithoutProxy(): void {
        path.cancel()
        phase.snap(expanded ? 1 : 0)
        stateData.local = false
    }

    Component.onCompleted: {
        if (host && host.trackGroup(path) && host.track(phase)) {
            stateData.owner = host
            reset()
        }
    }
    onExpandedChanged: refresh()
    onSourceGenerationChanged: if (stateData.owner) reset()
    onMotionKeyChanged: if (stateData.owner) reset()
    onHostChanged: if (stateData.owner && host !== stateData.owner) reset()
    onSourceItemChanged: if (running) refresh()
    onTargetItemChanged: if (running) refresh()
    onSourceRectChanged: if (running) refresh()
    onTargetRectChanged: if (running) refresh()

    MotionMorphClip {
        id: frame
        z: morph.layerOrder
        parent: morph.host ? morph.host.visualLayer : null
        width: morph.windowRect.width
        height: morph.windowRect.height
        visible: morph.presentation === MotionMorph.Proxy
        Accessible.ignored: true
    }
    Rectangle {
        id: proxy
        parent: frame.plane
        x: morph.windowRect.x
        y: morph.windowRect.y
        width: morph.windowRect.width
        height: morph.windowRect.height
        // Qt 6.9 software rendering reads the uniform radius for symmetric corners.
        radius: morph.radii.x === morph.radii.y && morph.radii.x === morph.radii.z
                && morph.radii.x === morph.radii.w ? morph.radii.x : 0
        topLeftRadius: morph.radii.x
        topRightRadius: morph.radii.y
        bottomRightRadius: morph.radii.z
        bottomLeftRadius: morph.radii.w
        color: raster.visible ? "transparent" : morph.surfaceColor
        visible: morph.presentation === MotionMorph.Proxy
        opacity: stateData.local ? Math.min(1, phase.value / stateData.fadeStart) : 1
        clip: true
        Accessible.ignored: true
        // The same nodes own drawing and suppression, including reversals.
        // Leave no offscreen producers behind after the handoff.
        ShaderEffectSource {
            objectName: "motionSourceVisual"
            anchors.horizontalCenter: parent.horizontalCenter
            width: parent.width
            height: sourceItem && sourceItem.width > 0 ? width * sourceItem.height / sourceItem.width : 0
            anchors.verticalCenter: parent.verticalCenter
            sourceItem: morph.liveTransfer ? morph.sourceVisual : null
            hideSource: !!sourceItem
            visible: !!sourceItem
            opacity: 1 - Math.min(1, morph.blend * 2)
            smooth: true
        }
        // A popup can leave its window synchronously on close. Release its
        // scene reference before detachment and retain only the last texture
        // for the return path. Neither layer samples the proxy itself.
        Item {
            id: endpoint
            width: morph.targetRect.width
            height: morph.targetRect.height
            visible: false

        }
        ShaderEffectSource {
            id: targetTexture
            objectName: "motionTargetVisual"
            // Keep the texture up to date even after the proxy leaves the
            // scene. An invisible ancestor would freeze the previous file.
            parent: morph.liveTransfer ? proxy : morph.host?.visualLayer ?? null
            x: morph.liveTransfer ? 0 : -width - 1
            width: morph.liveTransfer ? proxy.width : endpoint.width
            height: endpoint.width > 0 ? width * endpoint.height / endpoint.width : 0
            sourceItem: morph.targetVisual && morph.snapshotsAllowed && !morph.simpleSurface
                        && morph.host.policy !== MotionPolicy.Off && (morph.expanded || morph.liveTransfer)
                        ? (morph.expanded ? morph.targetVisual : endpoint) : null
            live: morph.expanded
            hideSource: morph.liveTransfer
            visible: !!sourceItem
            opacity: Math.min(1, Math.max(0, 2 * morph.blend - 0.6))
            smooth: true
        }
        MotionMorphImage {
            id: raster
            effects: morph.effects
            image: images.current
            anchors.fill: parent
            drawImage: !morph.showingPlaceholder && morph.contentMode !== MotionMorph.Surface
            visible: (ready && drawImage) || maskRect !== Qt.rect(0, 0, 1, 1)
            maskRect: morph.maskRect
            radii: morph.radii
            background: morph.surfaceColor
            radius: morph.radius
            cover: morph.contentMode === MotionMorph.Cover
        }
        Loader {
            anchors.fill: parent
            active: proxy.visible && morph.showingPlaceholder
            sourceComponent: MotionTypePlaceholder {
                typeName: morph.placeholderType
                icon: morph.placeholderIcon
                textColor: morph.placeholderTextColor
                progress: phase.value
            }
        }
        Loader {
            active: proxy.visible && !morph.showingPlaceholder && !raster.ready && morph.contentMode !== MotionMorph.Surface
            sourceComponent: morph.content
            readonly property rect destination: raster.placement(Qt.size(width, height),
                Qt.size(proxy.width, proxy.height), morph.focalPoint, raster.cover)
            transformOrigin: Item.TopLeft
            x: destination.x
            y: destination.y
            scale: width > 0 ? destination.width / width : 0
        }
    }
}
