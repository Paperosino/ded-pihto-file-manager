pragma ComponentBehavior: Bound
import QtQuick

// A bookmark retains only the original order of stable keys, never delegates.
QtObject {
    id: route
    required property Item scope

    function remember(before: var, key: string): var {
        if (!scope || !key.length)
            return null
        const keys = before.map(action => action.key)
        const index = keys.indexOf(key)
        return index < 0 ? null : {owner: route, keys: keys, index: index}
    }

    function resolve(bookmark: var, after: var): var {
        if (!scope || !bookmark || bookmark.owner !== route)
            return null
        const keys = bookmark.keys
        const index = bookmark.index
        const available = new Map()
        for (const action of after) {
            let item = action.control
            if (!item || item === route.scope || !item.enabled || !item.visible || !action.key)
                continue
            while (item && item !== route.scope)
                item = item.parent
            if (item === route.scope)
                available.set(action.key, action)
        }
        let next = available.get(keys[index])
        // Equal distances prefer the following action in the original order.
        for (let d = 1; !next && d < keys.length; ++d)
            next = available.get(keys[index + d]) ?? available.get(keys[index - d])
        if (!next && available.size) {
            const start = Math.min(index, after.length - 1)
            for (let d = 0; !next && d < after.length; ++d)
                next = available.get(after[start + d]?.key) ?? available.get(after[start - d]?.key)
        }
        return next ?? null
    }
}
