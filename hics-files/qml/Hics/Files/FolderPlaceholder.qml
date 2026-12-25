pragma ComponentBehavior: Bound
import QtQuick
import Hics.Files 1.0

EmptyState {
    id: placeholder
    required property var owner
    required property bool allowPaste
    property string query: ""
    readonly property string issue: owner ? owner.listingFailure : ""
    readonly property string action: issue === "missing" || issue === "archiveLimit" ? "up" : issue
                                                                                       === "denied"
                                                                                       ? "properties" :
                                                                                         issue ? "retry" :
                                                                                                 query.length
                                                                                                 ? "clear" :
                                                                                                   owner && owner.totalCount
                                                                                                   ? "hidden" :
                                                                                                     "create"
    signal requested(string action)
    function syncFilter() {
        query = owner ? JSON.parse(owner.filterStateJson()).text : "";
    }
    onOwnerChanged: syncFilter()
    Component.onCompleted: syncFilter()
    onPrimaryRequested: requested(action)
    onSecondaryRequested: requested(query.length && !issue ? "search" : issue ? (action === "retry"
                                                                                 ? "up" : "retry") :
                                                                                "paste")
    reason: !owner ? "" : issue === "missing" ? qsTr("This folder no longer exists.") : issue
                                                === "timeout" ? qsTr(
                                                                    "The folder did not respond in time. Retry or go to the parent folder.") :
                                                                issue === "stale" ? qsTr(
                                                                                        "The server lost the file handle. Reopen the folder.") :
                                                                                    issue === "disconnected"
                                                                                    ? qsTr("The file system disconnected. Remount it and retry.") :
                                                                                      issue === "denied"
                                                                                      ? qsTr("Access denied to this folder.") :
                                                                                        issue ? owner.error :
                                                                                                //: %1 is the literal search query.
                                                                                                query.length
                                                                                                ? qsTr("No matches for “%1”").arg(
                                                                                                      query) : owner.totalCount
                                                                                                  ? qsTr("All items are hidden") :
                                                                                                    qsTr("Empty folder")
    primaryText: action === "properties" ? qsTr("Properties") : action === "up" ? qsTr(
                                                                                      "Go to parent folder") :
                                                                                  action
                                                                                  === "retry" ? qsTr(
                                                                                                    "Retry") :
                                                                                                action
                                                                                                === "clear"
                                                                                                ? qsTr("Clear filter") :
                                                                                                  action
                                                                                                  === "hidden"
                                                                                                  ? qsTr("Show hidden files") :
                                                                                                    qsTr("Create folder")
    primarySymbol: action === "properties" ? "info" : action === "up" ? "arrow_upward" : action
                                                                        === "retry" ? "refresh" :
                                                                                      action
                                                                                      === "clear"
                                                                                      ? "close" :
                                                                                        action
                                                                                        === "hidden"
                                                                                        ? "visibility" :
                                                                                          "create_new_folder"
    secondaryText: issue === "archiveLimit" ? "" : query.length && !issue ? qsTr(
                                                                                "Search home folder") :
                                                                            issue ? (action
                                                                                     === "retry"
                                                                                     ? qsTr("Go to parent folder") :
                                                                                       qsTr("Retry")) :
                                                                                    visible
                                                                                    && action
                                                                                    === "create"
                                                                                    && allowPaste
                                                                                    && typeof fileClipboardReader
                                                                                    !== "undefined"
                                                                                    && fileClipboardReader.offersFiles
                                                                                    ? qsTr("Paste") :
                                                                                      ""
    secondarySymbol: query.length && !issue ? "search" : issue ? (action === "retry"
                                                                  ? "arrow_upward" : "refresh") :
                                                                 "content_paste"
    Connections {
        function onFilterStateChanged() {
            placeholder.syncFilter();
        }
        target: placeholder.owner
    }
}
