import QtQuick
import Hics.Motion 1.0

QtObject {
    id: flow
    required property MotionHost host
    readonly property MotionValue profile: MotionValue { profile: MotionProfile.Spatial }
    Component.onCompleted: host.track(profile)
    readonly property int count: Object.keys(state.paths).length
    readonly property Component factory: Component { MotionGroup {} }
    readonly property QtObject storage: QtObject {
        id: state
        property var paths: ({})
        property bool applying: false
        property MotionHost owner
    }

    function key(id: string, generation: string): string {
        return JSON.stringify([id, generation])
    }

    function geometry(id: string, generation: string, fallback: rect): rect {
        const path = state.paths[key(id, generation)]
        return path?.running ? path.snapshot.windowRect : fallback
    }

    function valid(r: rect): bool {
        return isFinite(r.x) && isFinite(r.y) && isFinite(r.width) && isFinite(r.height)
            && r.width > 0 && r.height > 0
    }

    function indexVisible(entries: var, viewport: rect): var {
        const result = {}
        if (!Array.isArray(entries))
            return null
        for (const entry of entries) {
            if (!entry || typeof entry.motionKey !== "string" || !entry.motionKey
                || typeof entry.generation !== "string" || !entry.generation
                || !entry.rect || !valid(entry.rect))
                return null
            const r = entry.rect
            if (entry.available === false || r.x >= viewport.x + viewport.width
                || r.y >= viewport.y + viewport.height || r.x + r.width <= viewport.x
                || r.y + r.height <= viewport.y)
                continue
            const k = key(entry.motionKey, entry.generation)
            if (result[k] !== undefined)
                return null
            result[k] = r
        }
        return result
    }

    function apply(before: var, after: var, viewport: rect): bool {
        if (!host || state.applying || !valid(viewport) || (state.owner && state.owner !== host))
            return false
        const old = indexVisible(before, viewport)
        const next = indexVisible(after, viewport)
        if (!old || !next)
            return false

        state.applying = true
        state.owner = host
        const paths = {}
        for (const k of Object.keys(next)) {
            if (!old[k])
                continue
            let path = state.paths[k]
            if (!path?.running && old[k] === next[k])
                continue
            if (!path) {
                path = factory.createObject(flow)
                if (!host.trackGroup(path)) {
                    path.destroy()
                    continue
                }
            }
            path.morphPath(old[k], next[k], profile.frequency)
            paths[k] = path
        }
        const previous = state.paths
        state.paths = paths
        for (const k of Object.keys(previous)) {
            if (paths[k] !== previous[k]) {
                previous[k].cancel()
                previous[k].destroy()
            }
        }
        state.applying = false
        return true
    }
}
