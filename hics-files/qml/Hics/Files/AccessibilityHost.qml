pragma ComponentBehavior: Bound
import QtQuick

/// The accessible container of a file view (REQ-A11Y-003/011).
///
/// Qt publishes the accessibility tree from `QAccessibleInterface`s, and `Accessible`
/// attached properties reach the tree only when they are set on a `Control`, on an item
/// that owns a block of them, or on an item with a visible accessibility child. A bare
/// `Item` that stores only its own name/role in attached properties stays invisible to a
/// screen reader, and a role can never be set on the `ListView` itself because the view
/// would then stop publishing its rows as children.
///
/// This element is that container: it carries the role, the name and the description of
/// the folder view, and the view is its child. The role therefore belongs to the
/// container while every row delegate stays an accessible child of it. `role` is a plain
/// string so the view can pick the role from its mode; an unknown value falls back to
/// `List`.
Item {
    id: host
    implicitWidth: childrenRect.width
    implicitHeight: childrenRect.height
    /// "table" for the Details view, "list" for the icon grid and the tree (spec 21 §3.2,
    /// REQ-A11Y-011: a grid of icons is never announced as a table).
    property string role: "list"
    Accessible.role: host.role === "table" ? Accessible.Table : Accessible.List
}