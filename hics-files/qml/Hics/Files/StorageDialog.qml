pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import Hics.Files 1.0
import Hics.Native
import Hics.Motion 1.0 as HM

Dialog {
    id: dialog
    // The modal overlay owns pointer delivery. Resolve only sidebar pin zones.
    property PlacesSidebar pinSidebar: null
    readonly property point serverPoint: serverDrag.last
    property string serverPinOffer: ""
    property var localWork: []
    property bool hasPreviews: false
    property bool hasGallery: false
    property Item owner
    property PlacesModel favorites: null
    property list<string> pinnedUris
    readonly property var nfsPlan: service.nfsPlan.length ? JSON.parse(service.nfsPlan) : null
    readonly property bool showNfs: !!nfsPlan && nfsPlan.address === address.text.trim() && !listing
    readonly property bool gvfsListing: listing?.scheme === "gvfs"
    readonly property bool offline: !!listing?.offline
    readonly property var savedPlaces: service.places.length ? JSON.parse(service.places) : []
    readonly property bool anonymousAllowed: ftpFamily || s3Address || address.text.trim(
                                                 ).startsWith("davs://")
    readonly property bool anonymous: anonymousAllowed && publicMode.checked
    property string openingVolume: ""
    property var mountIssues: ({})
    property var unavailablePlaces: ({})
    property string activePlace: ""
    property bool needsLogin: false
    readonly property bool mountChallenge: service.mountPrompt !== 0
    readonly property bool mountUser: (service.mountPrompt & 5) !== 0
    readonly property bool mountSecret: (service.mountPrompt & 2) !== 0
    property var requestedNames: []
    property var highlightedRows: []
    property bool missingRequested: false
    property int revealEpoch: 0
    property string revealAddress: ""
    readonly property var routes: service.routes ? JSON.parse(service.routes) : ({})
    readonly property string scheme: address.text.trim().split(":")[0]
    readonly property bool s3Address: address.text.trim().startsWith("s3://")
    readonly property bool cameraListing: listing?.scheme === "mtp"
    readonly property bool sftpListing: listing?.scheme === "sftp"
    readonly property bool s3Listing: listing?.scheme === "s3"
    readonly property bool nativeScheme: /^(s3|sftp|davs|smb|ftps?):\/\//.test(address.text.trim())
    readonly property bool port990: /^ftps:\/\/[^/]+:990(\/|$)/.test(address.text.trim())
    readonly property bool plainFtp: address.text.trim().startsWith("ftp://")
    readonly property bool ftpFamily: plainFtp || address.text.trim().startsWith("ftps://")
    readonly property bool smbShare: listing?.scheme === "smb"
    readonly property bool basicTransfer: cameraListing || s3Listing || smbShare || ftpFamily
    readonly property bool useNative: nativeScheme && !systemMode.checked
    readonly property var listing: service.preliminary.length ? JSON.parse(service.preliminary) :
                                                                service.remote.length ? JSON.parse(
                                                                                            service.remote) :
                                                                                        null
    readonly property var document: service.preview.length ? JSON.parse(service.preview) : null
    property string localFolder: ""
    property string localPath: ""
    property string captured: ""
    property string draftSources: ""
    property string draftLabel: ""
    readonly property int exportCount: captured ? JSON.parse(captured).length : 0
    property string uploadName: ""
    property string editing: ""
    property int editIndex: -1
    readonly property bool confirming: editing === "renameReplace" || editing === "delete"
                                       || editing === "replace"
    property string confirmedName: ""
    property bool remoteSignaled: false
    property bool remoteFailureSignaled: false
    property bool autoConnectPending: false
    property bool remoteAttempted: false
    property string attemptedAddress: ""
    readonly property string offeredHash: service.failure.startsWith("certificate:")
                                          && attemptedAddress === address.text.trim()
                                          ? service.failure.slice(12) : ""
    readonly property bool sshOffer: offeredHash.startsWith("SHA256:")
                                     && attemptedAddress.startsWith("sftp://")
    // The closed dialog always enumerates afresh on open. Never replace
    // an active remote listing or interrupt a mount challenge on resume.
    property bool mountRefreshPending: false
    readonly property bool canReloadDrives: opened && !service.busy && !service.waiting && !listing &&
                                            !document && !editing && !confirming && !mountChallenge
    signal releasePreviews()
    signal navigate(string uri)
    signal remoteOpened(string uri)
    signal remoteFailed(string uri)
    function answerMount() {
        if (!mountChallenge || loginName.inputMethodComposing || password.inputMethodComposing)
            return;
        if (mountUser && !loginName.text.length) {
            loginName.forceActiveFocus();
            return;
        }
        service.answerMount(mountUser ? loginName.text : "", mountSecret ? password.text : "");
        password.clear();
    }
    function choosePlace(place) {
        password.clear();
        address.text = place.address;
        loginName.text = place.user;
        dialog.applyRoute();
        agentMode.checked = dialog.useNative && place.auth === "agent" && service.agentAvailable();
        publicMode.checked = place.auth === "anonymous";
        implicitMode.checked = place.implicit || port990;
        remember.checked = false;
        address.forceActiveFocus();
    }
    function applyRoute() {
        systemMode.checked = ["sftp", "smb", "davs"].includes(scheme) && routes[scheme] === true;
        if (systemMode.checked) {
            password.clear();
            agentMode.checked = false;
            remember.checked = false;
        }
    }
    function invalidatePasteScopes() {
        addressPaste.invalidateScope();
        loginNamePaste.invalidateScope();
        passwordPaste.invalidateScope();
        bridgeLocationPaste.invalidateScope();
        targetNamePaste.invalidateScope();
        filterTextPaste.invalidateScope();
    }
    function confirmChange(action, index, name) {
        if (service.busy || editing || !listing?.items[index]?.guarded)
            return;
        confirmedName = name;
        editIndex = index;
        if (smbShare) {
            service.transfer("prepare-" + action, index, "", name);
            return;
        }
        editing = action;
        safeCancel.forceActiveFocus();
    }
    function showFor(view) {
        owner = view;
        if (view?.motionStage)
            view.motionStage.track(connectionStatus.arrival);
        if (view?.motionStage)
            view.motionStage.track(removal.arrival);
        const model = view.activeDirectoryModel;
        localPath = view.activeLocation;
        localFolder = model.localDestination(localPath);
        captured = view.selectionSourcesJson();
        const names = JSON.parse(model.sourceNamesJson(captured) || "[]");
        uploadName = names.length === 1 ? names[0] : "";
        open();
    }
    function edit(action, index, label, sources = captured) {
        draftSources = action === "upload" ? sources : "";
        draftLabel = label;
        editing = action;
        editIndex = index;
        targetName.text = label;
        targetName.forceActiveFocus();
        targetName.selectAll();
    }
    function submitTransfer() {
        if (service.busy || !editing || !targetName.text.length || targetName.inputMethodComposing)
            return;
        if (sftpListing && editing === "rename" && listing.items.some(item => item.label
                                                                              === targetName.text)) {
            if (listing.items[editIndex]?.label === targetName.text)
                return;
            confirmedName = targetName.text;
            editing = "renameReplace";
            safeCancel.forceActiveFocus();
            return;
        }
        service.transfer(editing, editIndex, editing === "upload" ? draftSources : "",
                         targetName.text);
    }
    function markRemoteOpened() {
        if (remoteSignaled || !address.text.trim().length)
            return;
        remoteSignaled = true;
        remoteOpened(address.text.trim());
    }
    function tryAutoConnect() {
        if (!autoConnectPending || !opened || service.busy || service.waiting)
            return;
        autoConnectPending = false;
        connectServer("", true);
    }
    function showAddress(view, uri, names = []) {
        ++revealEpoch;
        autoConnectPending = false;
        if (visible)
            service.leave();
        requestedNames = names;
        highlightedRows = [];
        filterButton.checked = false;
        remoteSignaled = false;
        remoteFailureSignaled = false;
        autoConnectPending = false;
        remoteAttempted = false;
        loginName.text = "";
        password.text = "";
        showFor(view);
        const trimmed = uri.trim();
        const userinfo = /^([a-z0-9-]+):\/\/([^/@]+)@(.*)$/i.exec(trimmed);
        if (userinfo && /^(sftp|ftp|ftps|smb|davs):\/\//i.test(trimmed)) {
            address.text = userinfo[1] + "://" + userinfo[3];
            const credentials = userinfo[2].split(":");
            loginName.text = credentials[0];
            if (credentials.length > 1)
                password.text = credentials.slice(1).join(":");
        } else
            address.text = trimmed;
        revealAddress = address.text.trim();
        if (new RegExp("^(sftp|ftp|ftps|smb|davs|dav|nfs|s3|mtp|gphoto2|"
                       + "afc|obex|google-drive|onedrive|owncloud|nextcloud)://", "i").test(
                    address.text.trim())) {
            autoConnectPending = true;
            Qt.callLater(dialog.tryAutoConnect);
        }
    }
    function visitRemote(index) {
        if (!offline) {
            service.visit(index);
            return;
        }
        const item = listing.items[index];
        if (index < 0 && listing.back)
            service.request("snapshot", listing.id + "/" + listing.parent);
        else if (item?.cached)
            service.request("snapshot", listing.id + "/" + (listing.path ? listing.path + "/" : "")
                            + item.label);
    }
    function openUri(uri) {
        markRemoteOpened();
        close();
        navigate(uri);
    }
    function connectServer(fingerprint = "", automatic = false) {
        if (service.busy || address.inputMethodComposing || !address.text.trim())
            return;
        remoteAttempted = true;
        if (!service.validateServer(address.text.trim())) {
            needsLogin = false;
            password.clear();
            return;
        }
        if (useNative) {
            needsLogin = !automatic && !anonymous && !loginName.text;
            if (needsLogin) {
                service.cancel();
                return;
            }
            attemptedAddress = address.text.trim();
            activePlace = JSON.stringify([attemptedAddress, loginName.text]);
            service.login(attemptedAddress, anonymous && ftpFamily ? "anonymous" : loginName.text,
                          password.text, agentMode.visible && agentMode.checked, remember.checked
                          && !agentMode.checked, fingerprint);
            password.clear();
        } else
            service.request("connect", address.text.trim());
    }
    function revalidateMounts() {
        mountRefreshPending = visible;
        flushMountRefresh();
    }
    function flushMountRefresh() {
        if (!mountRefreshPending || !canReloadDrives)
            return;
        mountRefreshPending = false;
        service.request("list", "");
    }
    onListingChanged: {
        missingRequested = false;
        highlightedRows = [];
        const epoch = ++revealEpoch;
        if (!visible || !listing || listing.offline || !service.remote.length
                || service.preliminary.length)
            return;
        Qt.callLater(function () {
            if (epoch !== revealEpoch || !visible || !listing || listing.offline
                    || service.preliminary.length)
                return;
            if (requestedNames.length && address.text.trim() === revealAddress && !remoteSignaled) {
                const wanted = new Set(requestedNames);
                const rows = [];
                for (let i = 0; i < listing.items.length; ++i) {
                    const item = listing.items[i];
                    let leaf = item.label;
                    if (item.leaf !== undefined) {
                        try {
                            leaf = decodeURIComponent(item.leaf);
                        } catch (_) {
                            continue;
                        }
                    }
                    if (wanted.delete(leaf))
                        rows.push(i);
                }
                highlightedRows = rows;
                missingRequested = wanted.size > 0;
                if (rows.length) {
                    remoteList.currentIndex = rows[0];
                    remoteList.positionViewAtIndex(rows[0], ListView.Contain);
                    remoteList.forceActiveFocus();
                } else
                    remoteList.currentIndex = -1;
            }
            markRemoteOpened();
        });
    }
    onMountChallengeChanged: {
        password.clear();
        if (mountChallenge)
            Qt.callLater(function () {
                if (dialog.mountChallenge && dialog.visible)
                    (dialog.mountUser ? loginName : password).forceActiveFocus();
            });
    }
    onRoutesChanged: if (opened && !listing)
                         applyRoute()
    onSchemeChanged: applyRoute()
    onCanReloadDrivesChanged: if (canReloadDrives)
                                  Qt.callLater(flushMountRefresh)
    onOpened: {
        mountRefreshPending = false;
        service.request("list", "");
        // Wait for the initial mount refresh so it cannot clear a fast login failure.
        Qt.callLater(dialog.tryAutoConnect);
        // REQ-A11Y-015/016: listing marks the address field disabled while the
        // request is in flight; focus an enabled control inside the dialog.
        if (address.visible && address.enabled)
            address.forceActiveFocus();
        else
            closeButton.forceActiveFocus();
    }
    onAboutToHide: {
        workDetails.checked = false;
        ejectReview.close();
        serverPinOffer = "";
        ++revealEpoch;
        requestedNames = [];
        highlightedRows = [];
        revealAddress = "";
        autoConnectPending = false;
        mountRefreshPending = false;
        downloadPicker.dismiss();
        uploadPicker.close();
        dialog.invalidatePasteScopes();
        service.leave();
        password.clear();
        loginName.clear();
        address.clear();
        systemMode.checked = false;
        remember.checked = false;
        agentMode.checked = false;
        editing = "";
        captured = "";
        draftSources = "";
        draftLabel = "";
        uploadName = "";
    }
    onClosed: {
        removal.retryRow = null;
        dialog.invalidatePasteScopes();
        if (owner && owner.visible)
            owner.forceActiveFocus();
    }
    objectName: "storageDialog"
    parent: Overlay.overlay
    anchors.centerIn: parent
    modal: true
    closePolicy: Popup.CloseOnEscape | Popup.CloseOnPressOutside
    width: Math.min(660, parent.width - Theme.space3XL)
    // Keep the first remote rows reachable when actions wrap below the card.
    height: Math.min(parent.height - Theme.space3XL,
                     !dialog.listing && !dialog.showNfs && service.driveUnavailable && !volumes.count
                     ? contentItem.implicitHeight + topPadding + bottomPadding :
                     workPanel.conflict && remoteList.visible
                     ? Math.max(550, contentItem.implicitHeight + topPadding + bottomPadding
                                + Theme.rowHeights[4] * 2) : 550)
    padding: Theme.padXL
    background: Rectangle {
        color: Theme.surfaceContainerHigh
        radius: Theme.radiusLarge
        border.color: Theme.outline
    }
    contentItem: ColumnLayout {
        spacing: Theme.spaceM
        RowLayout {
            Layout.fillWidth: true
            Label {
                text: qsTr("Network and drives")
                Layout.fillWidth: true
                font.family: Theme.fontFamily
                font.pixelSize: Theme.fontExtraLarge
                color: Theme.onSurface
                wrapMode: Text.Wrap
            }
            ToolbarButton {
                id: closeButton
                onClicked: dialog.close()
                text: qsTr("Close")
                symbol: "close"
                compact: true
            }
        }
        Label {
            readonly property string example: {
                switch (dialog.scheme.toLowerCase()) {
                case "smb": return "smb://server/share/";
                case "s3": return "s3://server/bucket/";
                case "nfs": return "nfs://server/export/";
                case "davs": return "davs://server/files/";
                case "ftp": return "ftp://server/files/";
                case "ftps": return "ftps://server/files/";
                default: return "sftp://server/files/";
                }
            }
            objectName: "serverExample"
            visible: !dialog.listing
            //: %1 is a sample server URI without login credentials.
            text: qsTr("Server address without a password · Example: %1").arg(example)
            color: Theme.onSurfaceVariant
            Layout.fillWidth: true
            wrapMode: Text.Wrap
        }
        RowLayout {
            onVisibleChanged: if (!visible && addressPaste)
                                  addressPaste.invalidateScope()
            Layout.fillWidth: true
            visible: !dialog.listing
            TextField {
                id: address
                onTextChanged: {
                    if (!service.busy && !dialog.listing && service.failure)
                        service.cancel();
                    nfsOptions.checked = false;
                    publicMode.checked = false;
                    dialog.needsLogin = false;
                    password.clear();
                    implicitMode.checked = /^ftps:\/\/[^/]+:990(\/|$)/.test(text.trim());
                    if (dialog.ftpFamily || dialog.s3Address)
                        systemMode.checked = false;
                    agentMode.checked = !systemMode.checked && text.trim().startsWith("sftp://")
                            && service.agentAvailable();
                    remember.checked = false;
                }
                onAccepted: dialog.connectServer()
                ContextMenu.menu: TextPasteMenu {
                    editor: address
                    policy: addressPaste
                }
                enabled: !service.busy
                objectName: "serverAddress"
                inputMethodHints: Qt.ImhNoPredictiveText | Qt.ImhSensitiveData
                Layout.fillWidth: true
                Layout.minimumWidth: Theme.scaled(48)
                implicitHeight: Theme.rowHeights[4]
                leftPadding: Theme.padM
                rightPadding: Theme.padM
                placeholderText: qsTr("Server address without a password")
                Accessible.name: qsTr("Server address without a password")
                color: Theme.onSurface
                placeholderTextColor: Theme.onSurfaceVariant
                selectionColor: Theme.primaryContainer
                selectedTextColor: Theme.onPrimaryContainer
                font.family: Theme.fontFamily
                selectByMouse: true
                maximumLength: 4096
                background: Rectangle {
                    radius: height / 2
                    color: Theme.surfaceContainerLow
                    border.color: address.activeFocus ? Theme.focusRingColor : Theme.outline
                    border.width: address.activeFocus ? Theme.focusStrokeWidth : 1
                }
            }
            ToolbarButton {
                id: pinServer
                readonly property string targetUri: dialog.favorites?.remoteFavorite(
                                                        address.text.trim()) || ""
                onClicked: if (!checked && !dialog.serverPinOffer)
                               dialog.favorites.pinFavorite(targetUri)
                objectName: "pinServerFavorite"
                compact: true
                visible: !!dialog.favorites
                enabled: !checked && targetUri.length > 0 && !address.inputMethodComposing && !
                         !dialog.favorites?.ready && !dialog.favorites.busy
                checked: dialog.pinnedUris.includes(targetUri)
                text: checked ? qsTranslate("HicsFileManager", "Pinned to Favorites") : qsTranslate(
                                    "HicsFileManager", "Pin to Favorites")
                symbol: checked ? "bookmark" : "bookmark_add"
                DragHandler {
                    id: serverDrag
                    property point last: Qt.point(0, 0)
                    property bool released: false
                    onCentroidChanged: if (centroid.pressedButtons & Qt.LeftButton)
                                           last = centroid.scenePosition
                    onGrabChanged: (transition, point) => {
                        if (transition === PointerDevice.UngrabExclusive && point.state === EventPoint.Released) {
                            last = point.scenePosition;
                            released = true;
                        }
                    }
                    onActiveChanged: {
                        if (active) {
                            released = false;
                            dialog.serverPinOffer = pinServer.targetUri;
                            last = centroid.scenePosition;
                        } else {
                            Qt.callLater(() => {
                                if (active || !dialog.serverPinOffer)
                                    return;
                                const uri = dialog.serverPinOffer;
                                const pane = dialog.pinSidebar;
                                const group = released && dialog.opened && uri === pinServer.targetUri
                                              && pane ? pane.serverGroupAt(last) : "";
                                dialog.serverPinOffer = "";
                                if (group.length) {
                                    dialog.close();
                                    pane.addCurrent(uri, group);
                                }
                            });
                        }
                    }
                    onCanceled: dialog.serverPinOffer = ""
                    target: null
                    enabled: !!dialog.pinSidebar && !service.busy
                    acceptedButtons: Qt.LeftButton
                }
            }
            ToolbarButton {
                id: connectButton
                onClicked: if (service.busy)
                               service.cancel()
                           else
                               dialog.connectServer()
                objectName: "serverConnect"
                text: service.busy ? qsTr("Cancel") : qsTr("Connect")
                compact: dialog.width < 460
                symbol: service.busy ? "close" : "arrow_forward"
                enabled: service.busy || (address.text.trim().length > 0 &&
                                          !address.inputMethodComposing)
                contentColor: Theme.onPrimary
                background: Rectangle {
                    color: Theme.primary
                    radius: parent.down ? Theme.radiusMedium : height / 2
                    border.color: parent.activeFocus ? Theme.onPrimary : "transparent"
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
        Label {
            objectName: "ftpWarning"
            visible: dialog.plainFtp && !dialog.listing
            Layout.fillWidth: true
            color: Theme.error
            text: qsTr("FTP sends your password and files without encryption.")
            wrapMode: Text.Wrap
        }
        TextPasteStatus {
            objectName: "storageAddressPasteStatus"
            policy: addressPaste
        }
        RowLayout {
            onVisibleChanged: if (!visible) {
                                  if (loginNamePaste)
                                      loginNamePaste.invalidateScope();
                                  if (passwordPaste)
                                      passwordPaste.invalidateScope();
                              }
            visible: (dialog.nativeScheme || dialog.mountChallenge) && !dialog.listing
            Layout.fillWidth: true
            LoginField {
                id: loginName
                onVisibleChanged: if (!visible && loginNamePaste)
                                      loginNamePaste.invalidateScope()
                onTextChanged: dialog.needsLogin = false
                onAccepted: if (dialog.mountChallenge && !dialog.mountSecret)
                                dialog.answerMount()
                            else if (password.visible && password.enabled)
                                password.forceActiveFocus()
                            else if (!service.busy && connectButton.enabled)
                                connectButton.forceActiveFocus()
                ContextMenu.menu: TextPasteMenu {
                    editor: loginName
                    policy: loginNamePaste
                }
                objectName: "remoteUser"
                visible: dialog.mountChallenge ? dialog.mountUser : dialog.useNative
                enabled: dialog.mountChallenge || (!service.busy && !dialog.anonymous)
                placeholderText: (service.mountPrompt & 4) ? qsTr("Domain and username") :
                                                             dialog.s3Address ? qsTr(
                                                                                    "Access key ID") :
                                                                                qsTr("Username")
            }
            LoginField {
                id: password
                onVisibleChanged: if (!visible && passwordPaste)
                                      passwordPaste.invalidateScope()
                onAccepted: if (dialog.mountChallenge)
                                dialog.answerMount()
                            else
                                dialog.connectServer()
                objectName: "remoteSecret"
                ContextMenu.menu: TextPasteMenu {
                    editor: password
                    policy: passwordPaste
                }
                visible: dialog.mountChallenge ? dialog.mountSecret : dialog.useNative &&
                                                 !agentMode.checked && !dialog.anonymous
                enabled: dialog.mountChallenge || !service.busy
                placeholderText: dialog.s3Address ? qsTr("Secret access key") : qsTr("Password")
                echoMode: TextInput.Password
            }
            ToolbarButton {
                onClicked: dialog.answerMount()
                objectName: "mountSubmit"
                visible: dialog.mountChallenge
                text: qsTr("Connect")
                symbol: "arrow_forward"
                compact: dialog.width < 460
                enabled: !dialog.mountUser || loginName.text.length > 0
            }
            ToolbarButton {
                id: systemMode
                onToggled: {
                    password.clear();
                    agentMode.checked = false;
                    remember.checked = false;
                }
                objectName: "systemMode"
                visible: !dialog.mountChallenge && !dialog.ftpFamily && !dialog.s3Address
                text: qsTr("Use GVfs")
                checkable: true
                enabled: !service.busy && !(dialog.scheme === "sftp" && dialog.routes.sftpRequired)
            }
        }
        TextPasteStatus {
            objectName: "storageLoginPasteStatus"
            busy: (loginNamePaste ? loginNamePaste.busy : false) || (passwordPaste
                                                                     ? passwordPaste.busy : false)
            failed: (loginNamePaste ? loginNamePaste.readError.length > 0
                                      || loginNamePaste.pasteRejected : false) || (passwordPaste
                                                                                   ? passwordPaste.readError.length
                                                                                     > 0 || passwordPaste.pasteRejected :
                                                                                     false)
        }
        Flow {
            visible: dialog.useNative && !dialog.listing
            Layout.fillWidth: true
            spacing: Theme.spaceXS
            ToolbarButton {
                id: implicitMode
                onToggled: {
                    password.clear();
                    dialog.attemptedAddress = "";
                }
                objectName: "implicitMode"
                visible: address.text.trim().startsWith("ftps://")
                enabled: !service.busy && !dialog.port990
                checkable: true
                text: qsTr("Implicit TLS")
                symbol: "lock"
            }
            ToolbarButton {
                id: agentMode
                onToggled: {
                    password.clear();
                    remember.checked = false;
                }
                objectName: "sshAgent"
                text: qsTr("SSH agent")
                visible: address.text.trim().startsWith("sftp://")
                enabled: !service.busy
                checkable: true
            }
            ToolbarButton {
                id: publicMode
                onToggled: {
                    loginName.clear();
                    password.clear();
                    remember.checked = false;
                    dialog.needsLogin = false;
                }
                objectName: "anonymousAccess"
                visible: dialog.anonymousAllowed
                enabled: !service.busy
                checkable: true
                text: qsTr("Anonymous access")
                symbol: checked ? "check" : "lock_open"
            }
            ToolbarButton {
                onClicked: service.request("savePlace", JSON.stringify({
                                                                           address: address.text.trim(
                                                                                        ),
                                                                           user: loginName.text,
                                                                           auth: dialog.anonymous
                                                                                 ? "anonymous" :
                                                                                   agentMode.checked
                                                                                   ? "agent" :
                                                                                     "password",
                                                                           implicit: implicitMode.checked
                                                                       }))
                objectName: "savePlace"
                text: qsTr("Save place")
                symbol: "add"
                enabled: !service.busy && (!!loginName.text || dialog.anonymous)
            }
            ToolbarButton {
                id: remember
                visible: !dialog.anonymous
                objectName: "rememberPassword"
                checkable: true
                enabled: !agentMode.checked && !service.busy
                text: qsTr("Use keyring")
                symbol: checked ? "check" : "lock"
            }
            ToolbarButton {
                onClicked: {
                    password.clear();
                    service.forget(address.text.trim(), loginName.text);
                }
                objectName: "forgetPassword"
                visible: remember.checked
                enabled: !service.busy && loginName.text.length > 0
                text: qsTr("Forget password")
            }
        }
        Label {
            Layout.fillWidth: true
            visible: dialog.routes.invalid === true && !dialog.listing
            text: qsTr("Cannot read network.toml. Using default providers.")
            wrapMode: Text.Wrap
            color: Theme.onSurfaceVariant
        }
        Label {
            Layout.fillWidth: true
            visible: dialog.useNative && remember.checked && !dialog.listing
            wrapMode: Text.Wrap
            color: Theme.onSurfaceVariant
            text: qsTr(
                      "Leave the password blank to use the saved one. A new password is saved after sign-in.")
        }
        Pane {
            id: workPanel
            property string reason: ""
            property bool ownFailure: false
            readonly property bool conflict: service.workStatus === "conflict"
            onConflictChanged: {
                reason = conflict ? service.protocolReason : "";
                ownFailure = conflict;
                workDetails.checked = false;
            }
            Connections {
                target: service
                function onBusyChanged() {
                    if (service.busy)
                        workPanel.ownFailure = false;
                }
            }
            Layout.fillWidth: true
            visible: !!service.workPath
            padding: conflict ? Theme.spaceM : 0
            background: Rectangle {
                objectName: "workingConflictCard"
                visible: workPanel.conflict
                color: Theme.surfaceContainer
                border.color: Theme.error
                radius: Theme.radiusMedium
            }
            contentItem: ColumnLayout {
                spacing: Theme.spaceXS
                RowLayout {
                    Layout.fillWidth: true
                    visible: workPanel.conflict
                    MaterialIcon {
                        symbol: "warning"
                        color: Theme.error
                        font.pixelSize: Theme.iconMedium
                    }
                    Label {
                        Layout.fillWidth: true
                        text: qsTr("Version conflict")
                        font.family: Theme.fontFamily
                        font.pixelSize: Theme.fontLarge
                        font.bold: true
                        color: Theme.error
                        wrapMode: Text.Wrap
                        Accessible.role: Accessible.AlertMessage
                    }
                    ToolbarButton {
                        id: workDetails
                        objectName: "workingConflictDetails"
                        visible: !!workPanel.reason
                        checkable: true
                        compact: dialog.width < Theme.scaled(530)
                        symbol: checked ? "expand_less" : "expand_more"
                        text: checked ? qsTranslate("HicsFileManager", "Hide details")
                                      : qsTranslate("HicsFileManager", "Show details")
                    }
                }
                Label {
                    objectName: "workingConflictReason"
                    Layout.fillWidth: true
                    visible: workPanel.conflict && workDetails.checked && !!text
                    text: workPanel.reason
                    textFormat: Text.PlainText
                    color: Theme.mOnSurfaceVariant
                    wrapMode: Text.WrapAnywhere
                }
                Connections {
                    function onActiveChanged() {
                        if (dialog.opened && dialog.parent.Window.window.active && service.workPath)
                            service.workAction("check");
                    }
                    target: dialog.parent?.Window.window ?? null
                }
                Label {
                    readonly property bool workError: ["conflict", "uncertain", "local"].includes(service.workStatus)
                    Layout.fillWidth: true
                    objectName: "workingCopyStatus"
                    text: {
                        switch (service.workStatus) {
                        case "dirty": return qsTr("Working copy changed. Send changes to the original server?");
                        case "conflict": return qsTr("Your changes are saved locally. Reopen your copy or detach it before opening the server version.");
                        case "uncertain": return qsTr("Delivery not confirmed. Check the server before retrying.");
                        case "sent": return qsTr("Changes sent. The local file is retained.");
                        case "handler": return qsTr("Cannot open the editor. Open the saved file manually.");
                        case "local": return qsTr("Cannot read the working copy. Check the recovery path.");
                        default: return qsTr("Working copy · Save in the editor, then return here.");
                        }
                    }
                    font.family: Theme.fontFamily
                    wrapMode: Text.Wrap
                    color: workPanel.conflict ? Theme.mOnSurface : workError ?
                               Theme.error : Theme.primary
                }
                TextEdit {
                    Layout.fillWidth: true
                    objectName: "workingCopyPath"
                    Accessible.name: qsTr("Recovery path")
                    text: service.workPath
                    textFormat: TextEdit.PlainText
                    id: workingPathText
                    persistentSelection: true
                    ContextMenu.menu: ReadOnlyTextMenu { editor: workingPathText }
                    readOnly: true
                    selectByMouse: true
                    wrapMode: TextEdit.WrapAnywhere
                    color: Theme.mOnSurface
                    font.family: Theme.fontFamily
                }
                RowLayout {
                    Layout.fillWidth: true
                    enabled: !service.busy && !service.workChecking
                    ToolbarButton {
                        onClicked: service.workAction("reopen")
                        objectName: "reopenWorkingCopy"
                        symbol: "open_in_new"
                        compact: dialog.width < Theme.scaled(420)
                        contentColor: workPanel.conflict ? Theme.onPrimary : Theme.onSurface
                        background: Rectangle {
                            radius: Theme.radiusMedium
                            color: workPanel.conflict ? Theme.primary : parent.hovered ? Theme.surfaceContainer : "transparent"
                            border.width: parent.activeFocus ? Theme.focusStrokeWidth : 0
                            border.color: Theme.focusRingColor
                        }
                        text: qsTr("Reopen copy")
                    }
                    ToolbarButton {
                        onClicked: service.workAction("check")
                        objectName: "checkWorkingCopy"
                        symbol: "refresh"
                        compact: true
                        text: qsTr("Check changes")
                    }
                    ToolbarButton {
                        onClicked: service.transfer("sendDocument", -1, "", "")
                        objectName: "sendWorkingCopy"
                        visible: service.workStatus === "dirty"
                        enabled: !!dialog.listing && !dialog.offline && !service.waiting
                        symbol: "upload"
                        compact: dialog.width < Theme.scaled(400)
                        text: qsTr("Send changes")
                    }
                    ToolbarButton {
                        onClicked: service.workAction("detach")
                        objectName: "detachWorkingCopy"
                        compact: !workPanel.conflict || dialog.width < Theme.scaled(600)
                        symbol: "link_off"
                        text: qsTr("Keep file and detach")
                    }
                }
            }
        }
        ColumnLayout {
            onVisibleChanged: if (!visible && bridgeLocationPaste)
                                  bridgeLocationPaste.invalidateScope()
            Layout.fillWidth: true
            visible: service.bridgePath.length > 0
            spacing: Theme.spaceS
            Label {
                Layout.fillWidth: true
                text: qsTr("Read-only mount · closes after 10 minutes of inactivity")
                color: Theme.primary
                font.family: Theme.fontFamily
                wrapMode: Text.Wrap
            }
            RowLayout {
                Layout.fillWidth: true
                LoginField {
                    id: bridgeLocation
                    ContextMenu.menu: TextPasteMenu {
                        editor: bridgeLocation
                        policy: bridgeLocationPaste
                    }
                    text: service.bridgePath
                    placeholderText: qsTr("Mounted file path")
                    readOnly: true
                    selectByMouse: true
                }
                ToolbarButton {
                    onClicked: {
                        bridgeLocation.selectAll();
                        bridgeLocationPaste.copy();
                        bridgeLocation.deselect();
                    }
                    symbol: "content_copy"
                    text: qsTr("Copy path")
                    compact: true
                }
                ToolbarButton {
                    onClicked: service.transfer("releaseBridge", -1, "", "")
                    symbol: "close"
                    text: qsTr("Unmount")
                    compact: true
                    enabled: !service.busy
                }
            }
        }
        TextPasteStatus {
            objectName: "storageBridgePasteStatus"
            policy: bridgeLocationPaste
        }
        Label {
            objectName: "remoteMissingItems"
            Layout.fillWidth: true
            visible: dialog.missingRequested
            text: qsTranslate("DesktopRouter", "Some requested items could not be found.")
            wrapMode: Text.Wrap
            color: Theme.onSurface
        }
        Label {
            Layout.fillWidth: true
            visible: service.notice.length > 0 && !service.notice.startsWith("prepare-") &&
                     !service.failure && !dialog.confirming && dialog.editing !== "rename"
            wrapMode: Text.Wrap
            color: Theme.primary
            objectName: "remoteNotice"
            textFormat: Text.PlainText
            text: service.notice.startsWith("dated:") ?
                  //: %1 new files, %2 byte-identical copies, %3 conflicting names left intact.
                  qsTr("Imported: %1 · Identical: %2 · Conflicts kept: %3").arg(service.notice.split(":")[1]).arg(service.notice.split(":")[2]).arg(service.notice.split(":")[3]) :
                  service.notice.startsWith("days:") ?
                  //: %1 completed photos, %2 total photos.
                  qsTr("Processed: %1 of %2").arg(service.notice.split(":")[1]).arg(service.notice.split(":")[2]) :
                  //: %1 is a displayed file or folder name.
                  service.notice.startsWith("backup:") ? qsTr("Renamed. Previous file: %1").arg(
                                                             service.notice.slice(7)) :
                                                         service.notice.startsWith("sending:") ?
                                                             //: %1 is the transferred amount and %2 the total.
                                                             qsTr("Sent to device: %1 of %2").arg(
                                                                 service.notice.split(":")[1]).arg(
                                                                 service.notice.split(":")[2]) :
                                                             service.notice.startsWith("sent:") ?
                                                                 //: %Ln counts files sent, %1 is the target folder.
                                                                 qsTr("Files sent: %Ln · Folder: %1",
                                                                      "", Number(
                                                                          service.notice.split(
                                                                              ":")[1]) || 0).arg(
                                                                     service.notice.split(":")[2]) :
                                                                 service.notice.startsWith(
                                                                     "photos:") ?
                                                                     //: %1 is the current count or position, %Ln the total number of entries.
                                                                     qsTr("JPEG files saved: %1 of %Ln",
                                                                          "", Number(
                                                                              service.notice.split(
                                                                                  ":")[2]) || 0).arg(
                                                                         service.notice.split(
                                                                             ":")[1]) :
                                                                     service.notice.startsWith(
                                                                         "import:") ?
                                                                         //: %1 is the transferred amount and %2 the total.
                                                                         qsTr("Importing file 1 of 1 · %1 of %2").arg(
                                                                             Format.dataSizeText(
                                                                                 service.notice.split(
                                                                                     ":")[1])).arg(
                                                                             Format.dataSizeText(
                                                                                 service.notice.split(
                                                                                     ":")[2])) :
                                                                         service.notice.startsWith(
                                                                             "uploadRetry") ?
                                                                             //: %1 is a one-based step in the indicated range.
                                                                             qsTr("Connection interrupted. Retrying upload (%1 of 5)…").arg(
                                                                                 service.notice.slice(
                                                                                     -1)) : service.notice
                                                                             === "launched" ? qsTr(
                                                                                                  "Sent the address to the default application.") :
                                                                                              service.notice
                                                                                              === "renamed"
                                                                                              ? qsTr("Object renamed.") :
                                                                                                service.notice
                                                                                                === "deleted"
                                                                                                ? qsTr("File deleted from the server.") :
                                                                                                  service.notice
                                                                                                  === "replaced"
                                                                                                  ? qsTr("File replaced on the server.") :
                                                                                                    service.notice
                                                                                                    === "recovering"
                                                                                                    ? qsTr("Connection interrupted. Resuming download…") :
                                                                                                      service.notice
                                                                                                      === "forgotten"
                                                                                                      ? qsTr("Saved password removed.") :
                                                                                                        service.notice
                                                                                                        === "download"
                                                                                                        ? qsTr("Saved to the local folder.") :
                                                                                                          qsTr("Created on the server.")
        }
        ColumnLayout {
            visible: service.waiting
            Layout.fillWidth: true
            spacing: Theme.spaceXS
            Label {
                objectName: "transferWaiting"
                Layout.fillWidth: true
                text: qsTr(
                          "Waiting for a connection. Retry starts this transfer from the beginning.")
                textFormat: Text.PlainText
                wrapMode: Text.Wrap
                color: Theme.onSecondaryContainer
                padding: Theme.spaceM
                background: Rectangle {
                    radius: Theme.radiusMedium
                    color: Theme.secondaryContainer
                }
                Accessible.role: Accessible.AlertMessage
            }
            RowLayout {
                Layout.alignment: Qt.AlignRight
                ToolbarButton {
                    onClicked: {
                        service.cancel();
                        remoteList.forceActiveFocus();
                    }
                    objectName: "discardTransfer"
                    text: qsTr("Cancel")
                    symbol: "close"
                    compact: true
                }
                ToolbarButton {
                    id: retryTransfer
                    onClicked: service.retry()
                    objectName: "retryTransfer"
                    text: qsTr("Retry")
                    symbol: "refresh"
                    enabled: !service.busy
                }
            }
        }
        Label {
            readonly property bool stalled: service.transferRate === "slow"
            readonly property var parts: service.transferRate.split("|")
            objectName: "networkTransferRate"
            Layout.fillWidth: true
            visible: service.busy && service.transferRate.length > 0
            color: stalled ? Theme.onSecondaryContainer : Theme.onSurface
            background: Rectangle {
                color: parent.stalled ? Theme.secondaryContainer : Theme.surfaceContainerLow
                radius: Theme.radiusMedium
            }
            padding: Theme.spaceM
            wrapMode: Text.Wrap
            textFormat: Text.PlainText
            text: !visible ? "" : stalled ? qsTr("Slow connection · No progress for 10 seconds") :
                                            //: %1 is a formatted transfer value. Where present, %2 estimates remaining time.
                                            qsTr("%1/s · Time remaining: %2").arg(
                                                Format.dataSizeText(parts[0])).arg(parts[1] || "—")
            Accessible.name: text
        }
        Label {
            readonly property string message: {
                if (dialog.needsLogin)
                    return qsTr("Select anonymous access or enter a username.");
                if (dialog.sshOffer)
                    return qsTr(
                                "First SSH connection. Verify this SHA-256 fingerprint with the server owner before saving the key.");
                if (service.failure.startsWith("certificate:"))
                    return dialog.offeredHash ? qsTr(
                                                    "Verify this SHA-256 fingerprint with the server owner. Re-enter your password before trusting this certificate for this session.") :
                                                "";
                switch (service.failure) {
                    //: %1 is diagnostic detail supplied by the operation or system service.
                case "smbReferral":
                    return qsTr(
                                "Cannot reach the SMB folder or its DFS target. Check the path and server availability. %1").arg(
                                Format.displayPath(address.text.trim()));
                case "tlsProfile":
                    return qsTr("Check the WebDAV TLS profile and certificate file permissions.");
                case "profile":
                    return qsTr("Could not update saved places.");
                case "jumpProfile":
                    return qsTr(
                                "Check the SFTP jump route in sftp-jumps.toml and its file permissions.");
                case "cameraChanged":
                    return qsTr(
                                "The camera contents changed or the device disconnected. Reopen import to refresh the list.");
                case "mtpNative":
                    return qsTr("Camera import is unavailable. Use Open to connect through GVfs.");
                case "backendUnavailable":
                    return dialog.cameraListing ? qsTr(
                                                      "Device disconnected. Reconnect it and reopen import.") :
                                                  qsTr("Connection unavailable. Nothing was queued.");
                case "noSnapshot":
                    return qsTr("No saved listing. Connect to refresh it.");
                case "invalidName":
                    return qsTr("Choose a valid name. Check the characters, length and ending.");
                case "invalid":
                    return qsTr("Enter a server address without credentials or query parameters.");
                case "smbRestored":
                    return qsTr(
                                "The connection was interrupted. The original file is back in place. Retry the replacement.");
                case "smbWriterUnavailable":
                    return qsTr("SMB writes require the smbprotocol Python package.");
                case "smbRecovery":
                    return qsTr(
                                "Check the server folder before retrying. A backup named hics-backup-… may remain.");
                case "ftpTls":
                    return qsTr(
                                "FTPS requires a trusted certificate and encryption for both connections.");
                case "noHandler":
                    return qsTr(
                                "Could not open this file. Check the default application for this file type.");
                case "bridgeUnavailable":
                    return qsTr(
                                "FUSE is unavailable. Check hics-fm-fuse and fusermount3, or open the file directly here.");
                case "unsupported":
                    return dialog.cameraListing ? qsTr(
                                                      "Read-only MTP import. Moving and renaming objects on the device are unavailable.") :
                                                  address.text.trim().startsWith("smb://")
                                                  && dialog.useNative ? qsTr(
                                                                            "Could not negotiate a signed SMB2 or SMB3 connection. SMB1 is disabled.") :
                                                                        qsTr("The GVfs provider for this protocol is unavailable.");
                case "noBridge":
                    return qsTr("Connected, but the GVfs file bridge is unavailable.");
                case "connection":
                    return qsTr(
                                "Could not connect. Check the address and sign in through the system.");
                case "storageJournal":
                    return qsTr(
                                "Could not start the operation. Check the operation history and try again.");
                case "unavailable":
                    return qsTr("The system drive service is unavailable.");
                case "busy":
                    return qsTr("The drive is busy. Close files on it and try again.");
                case "offline":
                    return qsTr("Server unreachable. Check the server name and network.");
                case "refused":
                    return qsTr("The server refused the connection. Check the service and port.");
                case "missingFolder":
                    return qsTr("The remote folder was not found.");
                case "signIn":
                    return qsTr("Check your username and password.");
                case "hostKey":
                    return qsTr(
                                "SSH host key unknown or changed. Verify the server in known_hosts.");
                case "s3Version":
                    return qsTr("Rename requires a versioned object. The source was kept.");
                case "s3Large":
                    return qsTr("Only objects up to 8 MiB can be renamed.");
                case "s3Kept":
                    return qsTr(
                                "The copy could not be verified or the source changed. The source was not deleted. Check both names.");
                case "s3Older":
                    return qsTr(
                                "The copy was made. Another version is visible under the old name. Refresh the folder.");
                case "limit":
                    return qsTr("The server response is too large.");
                case "binary":
                    return qsTr("Only UTF-8 text can be previewed.");
                case "cancelled":
                    return qsTr("Connection cancelled.");
                case "denied":
                    return dialog.smbShare ? qsTr("Access to the shared file was denied.") : qsTr(
                                                 "Permission to manage the drive was denied.");
                case "agent":
                    return qsTr("The SSH agent has no usable key or is unavailable.");
                case "vault":
                    return qsTr("The system keyring is unavailable. No password was saved.");
                case "notSaved":
                    return qsTr("No saved password for this address and username.");
                case "local":
                    return qsTr("Cannot access the local file or safely create a copy here.");
                case "exists":
                    return qsTr("That name is taken. The existing file was kept.");
                case "cleanup":
                    return qsTr(
                                "Could not confirm cleanup. Temporary data may remain on the server.");
                case "ftpInterrupted":
                    return qsTr(
                                "FTP upload interrupted. It cannot be resumed safely. A partial file may remain on the server.");
                case "smbUnavailable":
                    return qsTr(
                                "The Samba client is unavailable. Install the Samba Python bindings or use GVfs.");
                case "locked":
                    return qsTr(
                                "The file is locked on the server. Close it in the other application and retry.");
                case "noSpace":
                    return qsTr("There is not enough space on the server.");
                case "transfer":
                    return qsTr("Transfer interrupted. A temporary file may remain on the server.");
                case "unconfirmed":
                    return dialog.listing ? qsTr(
                                                "Check the destination before retrying. The transfer could not be confirmed.") :
                                            qsTr("The drive state could not be verified. Refresh before retrying.");
                case "staleMount":
                    return qsTr(
                                "The server lost the file handle. Refresh the mount list and reopen the folder.");
                case "disconnectedMount":
                    return qsTr(
                                "The file system disconnected. Remount it outside the app, then refresh the list.");
                case "sftpRecovery":
                    return qsTr(
                                "Rename not confirmed. Refresh and check both names and the HICS-backup file.");
                case "mtpPartial":
                    return qsTr(
                                "Transfer not confirmed. Check the HICS folder on the device before retrying.");
                case "mtpProvider":
                    return qsTr(
                                "MTP support is missing. Install the GVfs MTP provider and reconnect.");
                case "mtpUnavailable":
                    return qsTr(
                                "The MTP device is unavailable. Unlock it, select file transfer and refresh.");
                case "changed":
                    return dialog.listing ? qsTr(
                                                "The file changed. Refresh the folder and try again.") :
                                            qsTr("The drive changed. Refresh the list before trying again.");
                case "timeout":
                    return qsTr("The request timed out. Refresh to check the result.");
                default:
                    return qsTr("The operation failed. Refresh and try again.");
                }
            }
            Layout.fillWidth: true
            objectName: "storageError"
            textFormat: Text.PlainText
            visible: !service.waiting && (service.failure.length > 0 || dialog.needsLogin)
                     && !(workPanel.ownFailure && service.failure === "changed" && !dialog.needsLogin)
            //: %1 is the leading label or value, %2 its accompanying detail. Localize the separator.
            text: service.protocolReason && !dialog.needsLogin ? Format.pair(qsTr("%1 · %2"),
                                                                             message, service.protocolReason) :
                                                                 message
            color: Theme.error
            wrapMode: Text.Wrap
            Accessible.role: Accessible.AlertMessage
        }
        Label {
            objectName: "driveHolders"
            Layout.fillWidth: true
            visible: service.failure === "busy" && !service.busy && !service.waiting
            textFormat: Text.PlainText
            wrapMode: Text.WrapAnywhere
            font.family: Theme.fontFamily
            color: Theme.onSurface
            Accessible.role: Accessible.StaticText
            text: {
                if (!visible)
                    return "";
                if (service.holderState === "checking")
                    return qsTr("Checking which applications are using the drive…");
                if (service.holders.length) {
                    //: %1 lists process names and numeric PIDs.
                    const names = qsTr("Using this drive: %1").arg(service.holders);
                    if (service.holderState === "limited")
                        //: %1 lists process names and numeric PIDs from a limited scan.
                        return qsTr("Using this drive (partial list): %1").arg(service.holders);
                    return names;
                }
                return service.holderState === "done" ? qsTr("No holder found among your accessible processes.")
                                                       : qsTr("Could not identify the application using this drive.");
            }
        }
        ColumnLayout {
            visible: (dialog.sshOffer || dialog.offeredHash.length === 64) && !dialog.listing
                     && dialog.useNative
            Layout.fillWidth: true
            spacing: Theme.spaceXS
            Label {
                objectName: "ftpsDigest"
                Layout.fillWidth: true
                text: dialog.sshOffer ? dialog.offeredHash : dialog.offeredHash.slice(0, 32) + "\n"
                                        + dialog.offeredHash.slice(32)
                wrapMode: Text.WrapAnywhere
                font.family: Theme.fontFamily
                color: Theme.onSurface
            }
            ToolbarButton {
                onClicked: dialog.connectServer(dialog.offeredHash)
                objectName: "ftpsAccept"
                text: dialog.sshOffer ? qsTr("Save SSH key and connect") : qsTr(
                                            "Trust for this session")
                symbol: "check"
                enabled: !service.busy && (!loginName.text || password.text.length > 0
                                           || remember.checked || agentMode.checked)
            }
        }
        ListView {
            id: places
            visible: !dialog.listing && !dialog.showNfs && count > 0
            model: dialog.savedPlaces
            Layout.fillWidth: true
            Layout.preferredHeight: Math.min(contentHeight, Theme.rowHeights[4] * 2)
            clip: true
            spacing: Theme.spaceXS
            ScrollBar.vertical: ScrollBar {}
            delegate: Rectangle {
                id: place
                required property int index
                required property var modelData
                readonly property string key: JSON.stringify([modelData.address, modelData.user])
                readonly property bool down: !!dialog.unavailablePlaces[key]
                width: ListView.view.width
                height: Theme.rowHeights[4]
                color: down ? Theme.surfaceContainerHighest : Theme.surfaceContainer
                radius: Theme.radiusMedium
                RowLayout {
                    anchors.fill: parent
                    anchors.margins: Theme.spaceXS
                    ToolbarButton {
                        onClicked: dialog.choosePlace(place.modelData)
                        objectName: "savedPlace-" + place.index
                        Layout.fillWidth: true
                        Layout.minimumWidth: Theme.scaled(40)
                        clip: true
                        ToolTip.visible: hovered || activeFocus
                        ToolTip.text: text
                        enabled: !service.busy
                        text: {
                            const endpoint = place.modelData.user ?
                                      //: %1 is the leading label or value, %2 its accompanying detail. Localize the separator.
                                      qsTr("%1 · %2").arg(place.modelData.user).arg(
                                          place.modelData.address) : place.modelData.address;
                            //: %1 describes the cached offline endpoint.
                            return place.down ? qsTr("Offline · %1").arg(endpoint) : endpoint;
                        }
                        symbol: place.down ? "error" : "folder"
                        contentColor: place.down ? Theme.error : Theme.onSurface
                    }
                    ToolbarButton {
                        onClicked: {
                            dialog.choosePlace(place.modelData);
                            service.request("snapshot", place.modelData.id);
                        }
                        objectName: "lastListing-" + place.index
                        enabled: !service.busy
                        text: qsTr("Last listing")
                        compact: true
                        symbol: "history"
                    }
                    ToolbarButton {
                        onClicked: service.request("removePlace", place.modelData.id)
                        objectName: "removePlace-" + place.index
                        text: qsTr("Remove place and snapshot")
                        enabled: !service.busy
                        compact: true
                        symbol: "delete"
                    }
                }
            }
        }
        Label {
            objectName: "driveServiceWarning"
            Layout.fillWidth: true
            visible: !dialog.listing && !dialog.showNfs && service.driveUnavailable
            text: qsTr("Drive discovery is unavailable. You can still enter a server address above.")
            color: Theme.error
            wrapMode: Text.Wrap
            Accessible.role: Accessible.AlertMessage
        }
        RowLayout {
            Layout.fillWidth: true
            visible: !dialog.listing && !dialog.showNfs
            BusyIndicator {
                objectName: "serverProgress"
                Layout.preferredWidth: Theme.space2XL
                Layout.preferredHeight: Theme.space2XL
                visible: service.busy && !dialog.mountChallenge && !Theme.reducedMotion
                running: visible
                Accessible.ignored: true
            }
            Label {
                id: connectionStatus
                readonly property HM.MotionValue arrival: HM.MotionValue {
                    profile: HM.MotionProfile.Compact
                    target: connectionStatus.visible && service.busy && !dialog.mountChallenge
                            && dialog.useNative ? 1 : 0
                }
                transform: Translate {
                    y: connectionStatus.arrival.target ? Theme.spaceXS * (1
                                                                          - connectionStatus.arrival.value) :
                                                         0
                }
                objectName: "serverStatus"
                Layout.fillWidth: true
                Layout.minimumWidth: 0
                wrapMode: Text.Wrap
                Accessible.role: Accessible.StaticText
                text: dialog.mountChallenge ? qsTr("Sign in to the server") : service.busy
                                              && dialog.useNative ? qsTr("Connecting…") :
                                                                    service.busy ? qsTr(
                                                                                       "Waiting for the system…") :
                                                                                   qsTr("Drives and mounted shares")
                color: Theme.onSurface
                font.pixelSize: Theme.fontLarge
            }
            ToolbarButton {
                onClicked: service.request("list", "")
                objectName: "refreshDrives"
                text: qsTr("Refresh")
                symbol: "refresh"
                compact: true
                enabled: !service.busy
            }
        }
        RowLayout {
            Layout.fillWidth: true
            visible: !!dialog.listing
            ToolbarButton {
                onClicked: dialog.visitRemote(-1)
                objectName: "remoteBack"
                symbol: "arrow_back"
                text: qsTr("Back")
                compact: true
                enabled: !service.busy && !service.waiting && !dialog.editing && (!!dialog.document
                                                                                  || !!dialog.listing
                                                                                  ?.back)
            }
            Label {
                Layout.fillWidth: true
                objectName: "remoteActivity"
                text: {
                    if (service.busy)
                        return qsTr("Waiting for the system…");
                    if (dialog.gvfsListing)
                        return dialog.listing.title;
                    if (dialog.offline)
                        return dialog.listing.path || qsTr("Saved listing");
                    if (dialog.document)
                        return dialog.document.title;
                    if (dialog.cameraListing)
                        return dialog.listing.title || qsTr("Import files");
                    return qsTr("Connected · Remote folder");
                }
                textFormat: Text.PlainText
                color: Theme.onSurface
                elide: Text.ElideMiddle
                FullTextHint {}
            }
            Label {
                visible: remoteList.count > 8 && !dialog.document && !dialog.editing
                color: Theme.onSurfaceVariant
                font.family: Theme.fontFamily
                //: Remote list position %1 and total rows %2.
                text: Format.pair(qsTr("%1 / %2"), Format.number(remoteList.settledFirst + 1),
                                  Format.number(remoteList.count))
            }
            ToolbarButton {
                id: filterButton
                onClicked: if (checked)
                               filterText.forceActiveFocus()
                onCheckedChanged: if (!checked) {
                                      filterText.clear();
                                      filterTimer.stop();
                                      remoteList.query = "";
                                  }
                objectName: "remoteFilterButton"
                compact: true
                checkable: true
                visible: !dialog.document && !dialog.editing
                enabled: !service.busy
                symbol: "filter_alt"
                text: qsTr("Filter by name…")
            }
            ToolbarButton {
                onClicked: {
                    dialog.editing = "";
                    service.leave();
                    service.request("list", "");
                    address.forceActiveFocus();
                }
                objectName: "remoteLeave"
                text: service.busy ? qsTr("Cancel") : dialog.gvfsListing ? qsTr("Close") : dialog.offline
                                                                           ? qsTr("Close snapshot") :
                                                                             qsTr("Disconnect")
            }
        }
        Label {
            objectName: "offlineBanner"
            Layout.fillWidth: true
            visible: dialog.offline
            padding: Theme.spaceM
            wrapMode: Text.Wrap
            color: Theme.onPrimaryContainer
            background: Rectangle {
                radius: Theme.radiusMedium
                color: Theme.primaryContainer
            }
            //: %1 describes the cached offline snapshot.
            text: dialog.offline ? qsTr("Offline · Saved on %1 · Read only").arg(Qt.formatDateTime(
                                                                                     new Date(dialog.listing.saved
                                                                                              * 1000), "dd.MM.yyyy HH:mm")) :
                                   ""
        }
        Label {
            objectName: "objectStorageBanner"
            Layout.fillWidth: true
            visible: dialog.s3Listing || (dialog.s3Address && !dialog.listing)
            wrapMode: Text.Wrap
            padding: Theme.spaceM
            color: Theme.onPrimaryContainer
            background: Rectangle {
                color: Theme.primaryContainer
                radius: Theme.radiusMedium
            }
            text: dialog.editing === "rename" ? qsTr(
                                                    "Non-atomic rename. The copy is verified before the source version is permanently deleted. Older versions may reappear. Tags and access rules are not copied.") :
                                                dialog.s3Listing && dialog.listing.caps.copyDelete
                                                ? qsTr("S3 · Folders are key prefixes. Rename by copying and deleting in versioned buckets only (up to 8 MiB).") :
                                                  dialog.s3Listing ? qsTr(
                                                                         "S3 object storage · Read only. Folders are key prefixes. Renaming requires a non-atomic copy and delete.") :
                                                                     qsTr("s3://server/bucket/ · HTTPS, us-east-1. Select anonymous access for public buckets.")
        }
        Label {
            readonly property bool unresolved: dialog.listing?.recovery === "pending"
            objectName: "smbRecoveryStatus"
            Layout.fillWidth: true
            visible: dialog.smbShare && !!dialog.listing?.recovery && !dialog.document &&
                     !dialog.editing
            text: unresolved ? qsTr(
                                   "Replacement unresolved. Check the files and backups before retrying.") :
                               qsTr("Interrupted replacement checked. The folder is up to date.")
            color: unresolved ? Theme.error : Theme.primary
            wrapMode: Text.Wrap
            Accessible.role: Accessible.AlertMessage
        }
        Label {
            objectName: "remoteQuota"
            Layout.fillWidth: true
            visible: !!dialog.listing && !dialog.document && !dialog.editing && text.length > 0
            text: {
                const parts = [];
                if (dialog.listing?.pending)
                    parts.push(qsTr("Checking free space…"));
                if (dialog.gvfsListing)
                    parts.push(qsTr("GVfs · Folder browsing only"));
                if (dialog.cameraListing) {
                    const files = dialog.listing.items.filter(item => !item.folder);
                    //: %Ln counts importable files, excluding folders on the camera.
                    parts.push(qsTr("MTP · Read-only import · %Ln files", "", files.length));
                }
                if (dialog.cameraListing && dialog.listing.caps?.deviceMove === false)
                    parts.push(qsTr("This device does not support moving files."));
                if (dialog.listing?.available != null)
                    //: %1 is a localized storage amount including the unit.
                    parts.push(qsTr("Available ≈ %1").arg(Format.dataSizeText(
                                                              dialog.listing.available)));
                if (dialog.listing?.used != null)
                    //: %1 is a localized storage amount including the unit.
                    parts.push(qsTr("Used ≈ %1").arg(Format.dataSizeText(dialog.listing.used)));
                if (dialog.listing?.skipped)
                    //: The numerus argument counts entries in this operation or view. Use the plural forms of the target language.
                    parts.push(qsTr("Unrecognized entries: %Ln", "", Number(dialog.listing.skipped)
                                    || 0));
                if (dialog.smbShare)
                    parts.push(qsTr("Signed SMB connection"));
                return parts.join("  ·  ");
            }
            color: Theme.onSurfaceVariant
            wrapMode: Text.Wrap
            textFormat: Text.PlainText
        }
        RowLayout {
            id: photoImport
            readonly property var days: dialog.cameraListing ?
                Array.from(new Set(dialog.listing.items.map(item => item.photoDay).filter(day => !!day))).sort() : []
            property int choice: 0
            onDaysChanged: choice = 0
            Layout.fillWidth: true
            visible: days.length > 0
            enabled: !service.busy
            ToolbarButton {
                onClicked: photoImport.choice--
                enabled: photoImport.choice > 0
                symbol: "chevron_left"
                compact: true
                text: qsTr("Previous date")
            }
            Label {
                Layout.fillWidth: true
                color: Theme.onSurface
                wrapMode: Text.Wrap
                objectName: "photoDayLabel"
                //: %1 is the chosen day or all dates.
                text: qsTr("Import photos by device modification date (UTC) %1").arg(
                      !photoImport.choice ? qsTr("All dates") :
                       photoImport.days[photoImport.choice - 1] === "Undated" ? qsTr("Undated") :
                       photoImport.days[photoImport.choice - 1])
            }
            ToolbarButton {
                onClicked: photoImport.choice++
                objectName: "nextPhotoDay"
                enabled: photoImport.choice < photoImport.days.length
                symbol: "chevron_right"
                compact: true
                text: qsTr("Next date")
            }
        }
        ToolbarButton {
            onClicked: service.transfer("importJpeg", -1, dialog.localFolder,
                                        photoImport.choice ? photoImport.days[photoImport.choice - 1] : "*")
            visible: photoImport.visible
            wrapText: true
            Layout.fillWidth: true
            objectName: "importPhotoDays"
            enabled: !service.busy && !!dialog.localFolder
            text: qsTr("Import into date folders")
            symbol: "download"
        }
        ToolbarButton {
            onClicked: service.transfer("importJpeg", -1, dialog.localFolder, "")
            objectName: "importJpeg"
            visible: dialog.cameraListing && !!dialog.listing?.items?.some(item => !item.folder &&
                                                                                   /\.jpe?g$/i.test(
                                                                                       item.label))
            enabled: !service.busy && !!dialog.localFolder
            text: qsTr("Import all JPEG files")
            symbol: "download"
        }
        Flow {
            visible: !service.waiting && !dialog.gvfsListing && !dialog.offline &&
                     !dialog.cameraListing && (!dialog.s3Listing || dialog.listing?.caps?.upload)
                     && !!dialog.listing && !dialog.document && !dialog.editing
            Layout.fillWidth: true
            spacing: Theme.spaceXS
            ToolbarButton {
                onClicked: dialog.edit("upload", -1, dialog.uploadName)
                objectName: "uploadLocal"
                text: qsTr("Upload selection")
                symbol: "upload"
                enabled: !service.busy && !!dialog.uploadName
            }
            ToolbarButton {
                id: chooseLocal
                onClicked: {
                    uploadPicker.startDirectory = uploadPicker.destination.pickerFolder("upload")
                            ? "" : dialog.localFolder;
                    uploadPicker.open();
                }
                objectName: "chooseUploadFile"
                text: qsTr("Choose file…")
                symbol: "folder_open"
                enabled: !service.busy
            }
            ToolbarButton {
                onClicked: dialog.edit("folder", -1, "")
                objectName: "createRemoteFolder"
                visible: !dialog.ftpFamily && !dialog.s3Listing
                text: qsTr("New folder")
                symbol: "create_new_folder"
                enabled: !service.busy
            }
        }
        ColumnLayout {
            Keys.onEscapePressed: if (!service.busy) {
                                      dialog.editing = "";
                                      remoteList.forceActiveFocus();
                                  }
            visible: dialog.confirming && !!dialog.listing
            Layout.fillWidth: true
            spacing: Theme.spaceXS
            Label {
                Layout.fillWidth: true
                color: Theme.onSurface
                textFormat: Text.PlainText
                wrapMode: Text.Wrap
                maximumLineCount: dialog.editing === "renameReplace" ? 6 : 3
                elide: Text.ElideMiddle
                FullTextHint {}
                text: dialog.editing === "renameReplace" ?
                          //: %1 names the existing target, %2 the proposed replacement.
                          qsTr("Replace “%1” with “%2”? Without atomic rename, the target may temporarily disappear. Its previous contents will stay in an HICS-backup file.").arg(
                              Format.displayName(dialog.confirmedName)).arg(Format.displayName(
                                                                                dialog.listing
                                                                                ?.items[dialog.editIndex]
                                                                                ?.label || "")) :
                          dialog.editing === "delete" ?
                              //: %1 is a displayed file or folder name.
                              qsTr("Delete “%1” from the server? This cannot be undone here.").arg(
                                  Format.displayName(dialog.confirmedName)) :
                              //: %1 names the existing target, %2 the proposed replacement.
                              qsTr("Replace “%1” on the server with “%2”?").arg(Format.displayName(
                                                                                    dialog.confirmedName)).arg(
                                  Format.displayName(dialog.uploadName))
            }
            RowLayout {
                Layout.alignment: Qt.AlignRight
                ToolbarButton {
                    id: safeCancel
                    onClicked: {
                        dialog.editing = "";
                        remoteList.forceActiveFocus();
                    }
                    objectName: "remoteCancelChange"
                    text: qsTr("Cancel")
                    enabled: !service.busy
                }
                ToolbarButton {
                    onClicked: service.transfer(dialog.editing, dialog.editIndex, dialog.editing
                                                === "replace" ? dialog.captured : "",
                                                dialog.confirmedName)
                    objectName: "remoteApplyChange"
                    destructive: true
                    text: dialog.editing === "delete" ? qsTr("Delete") : qsTr("Replace")
                    contentColor: Theme.error
                    symbol: dialog.editing === "delete" ? "delete" : "upload"
                    enabled: !service.busy
                }
            }
        }
        RowLayout {
            onVisibleChanged: if (!visible && targetNamePaste)
                                  targetNamePaste.invalidateScope()
            visible: !!dialog.editing && !dialog.confirming && !!dialog.listing
            Layout.fillWidth: true
            LoginField {
                id: targetName
                onAccepted: dialog.submitTransfer()
                Keys.onEscapePressed: event => {
                    dialog.editing = "";
                    event.accepted = true;
                }
                objectName: "remoteName"
                ContextMenu.menu: TextPasteMenu {
                    editor: targetName
                    policy: targetNamePaste
                }
                enabled: !service.busy
                placeholderText: qsTr("New name")
            }
            ToolbarButton {
                onClicked: dialog.submitTransfer()
                objectName: "remoteConfirm"
                text: dialog.editing === "rename" ? (dialog.sftpListing ? qsTr("Rename object") :
                                                                          qsTr("Copy and delete")) :
                                                    dialog.editing === "upload" ? qsTr("Upload") :
                                                                                  qsTr("Create")
                symbol: "check"
                enabled: !!targetName.text && !service.busy
            }
            ToolbarButton {
                onClicked: dialog.editing = ""
                text: qsTr("Cancel")
                symbol: "close"
                compact: true
                enabled: !service.busy
            }
        }
        TextPasteStatus {
            objectName: "storageNamePasteStatus"
            policy: targetNamePaste
        }
        Label {
            Layout.fillWidth: true
            id: downloadDestination
            objectName: "downloadDestination"
            visible: !dialog.gvfsListing && !dialog.offline && !!dialog.listing && !dialog.document
                     && !dialog.confirming && dialog.editing !== "rename"
            text: dialog.editing === "upload" && dialog.ftpFamily ? qsTr(
                                                                        "FTP adds a unique prefix to avoid overwriting a file.") :
                                                                    //: %1 is a folder or file location. Preserve its spelling.
                                                                    dialog.editing === "upload"
                                                                    ? qsTr("Source: %1").arg(
                                                                          Format.displayName(
                                                                              dialog.draftLabel)) :
                                                                      //: %1 is a folder or file location. Preserve its spelling.
                                                                      dialog.localFolder ? qsTr(
                                                                                               "Download to %1").arg(
                                                                                               Format.displayPath(
                                                                                                   dialog.localPath)) :
                                                                                           qsTranslate(
                                                                                               "ColumnsView",
                                                                                               "Choose an absolute local folder.")
            color: Theme.onSurfaceVariant
            textFormat: Text.PlainText
            wrapMode: dialog.ftpFamily && dialog.editing === "upload" ? Text.Wrap : Text.NoWrap
            elide: wrapMode === Text.Wrap ? Text.ElideNone : Text.ElideMiddle
        }
        ToolbarButton {
            id: downloadChoice
            onClicked: downloadPicker.choose(dialog.localFolder, downloadChoice)
            objectName: "chooseDownloadFolder"
            visible: downloadDestination.visible && !dialog.editing
            enabled: !service.busy
            text: qsTr("Choose download folder")
            symbol: "folder_open"
        }
        Shortcut {
            sequence: "Ctrl+F"
            enabled: dialog.activeFocus && filterButton.visible && filterButton.enabled &&
                     !!dialog.listing && !filterText.inputMethodComposing && !filterTextPaste.confirmationBlocked
            onActivated: {
                filterButton.checked = true;
                filterText.forceActiveFocus();
                filterText.selectAll();
            }
        }
        LoginField {
            id: filterText
            onVisibleChanged: if (!visible && filterTextPaste)
                                  filterTextPaste.invalidateScope()
            onTextChanged: if (visible)
                               filterTimer.restart()
            onAccepted: remoteList.forceActiveFocus()
            Keys.onEscapePressed: event => {
                event.accepted = true;
                filterButton.checked = false;
                remoteList.forceActiveFocus();
            }
            objectName: "remoteFilter"
            ContextMenu.menu: TextPasteMenu {
                editor: filterText
                policy: filterTextPaste
            }
            visible: filterButton.checked && !!dialog.listing && !dialog.document && !dialog.editing
            placeholderText: qsTr("Filter by name…")
        }
        TextPasteStatus {
            objectName: "storageFilterPasteStatus"
            policy: filterTextPaste
        }
        ListView {
            id: remoteList
            property string query: ""
            readonly property var source: dialog.listing?.items || []
            readonly property var matches: {
                if (!query)
                    return null;
                const found = [];
                for (let i = 0; i < source.length; ++i) {
                    if (source[i].label.toLocaleLowerCase().includes(query))
                        found.push(i);
                }
                return found;
            }
            property int settledFirst: 0
            readonly property int filterDelay: filterTimer.interval
            readonly property int scrollDelay: rangeTimer.interval
            function sourceRow(i) {
                return matches ? (matches[i] ?? -1) : i;
            }
            onContentYChanged: if (visible)
                                   rangeTimer.restart()
            onCountChanged: {
                settledFirst = 0;
                rangeTimer.restart();
            }
            Keys.onReturnPressed: if (currentIndex >= 0 && !service.busy) {
                                      if (dialog.cameraListing &&
                                              !remoteList.model[currentIndex].folder) {
                                          if (dialog.localFolder)
                                              service.transfer("download", sourceRow(currentIndex),
                                                               dialog.localFolder, "");
                                      } else
                                          dialog.visitRemote(sourceRow(currentIndex));
                                  }
            Keys.onPressed: event => {
                if (event.key === Qt.Key_Backspace && dialog.listing?.back && !service.busy) {
                    event.accepted = true;
                    dialog.visitRemote(-1);
                }
            }
            objectName: "remoteList"
            activeFocusOnTab: true
            keyNavigationEnabled: true
            enabled: !service.waiting && !dialog.listing?.pending && !dialog.editing &&
                     !filterTimer.running
            visible: !!dialog.listing && !dialog.document
            Layout.fillHeight: true
            Layout.fillWidth: true
            clip: true
            spacing: Theme.spaceXS
            model: matches ? matches.map(i => source[i]) : source
            ScrollBar.vertical: ScrollBar {}
            delegate: ItemDelegate {
                id: remoteRow
                required property var modelData
                required property int index
                readonly property int sourceIndex: remoteList.sourceRow(index)
                readonly property bool revealed: dialog.highlightedRows.includes(sourceIndex)
                function activateRemote() {
                    remoteList.currentIndex = index;
                    if (dialog.cameraListing && !modelData.folder) {
                        if (cameraDownload.visible)
                            cameraDownload.forceActiveFocus();
                    } else
                        dialog.visitRemote(sourceIndex);
                }
                Keys.onReturnPressed: activateRemote()
                Keys.onEnterPressed: activateRemote()
                onClicked: activateRemote()
                width: ListView.view.width
                height: Math.max(Theme.touchTargetSize, Theme.scaled(48))
                objectName: "remoteItem-" + sourceIndex
                Accessible.selected: revealed
                enabled: !service.busy && (!dialog.gvfsListing || !!modelData.folder) && (
                             !dialog.offline || !!modelData.cached)
                activeFocusOnTab: true
                focusPolicy: Qt.StrongFocus
                Accessible.name: modelData.label
                contentItem: RowLayout {
                    MaterialIcon {
                        symbol: remoteRow.modelData.folder ? "folder" : "draft"
                        color: Theme.primary
                    }
                    Label {
                        Layout.fillWidth: true
                        objectName: "remoteRowName"
                        text: remoteRow.modelData.label
                        textFormat: Text.PlainText
                        font.family: Theme.fontFamily
                        elide: Text.ElideMiddle
                        FullTextHint {}
                        color: Theme.onSurface
                    }
                    ToolbarButton {
                        onClicked: service.transfer("editDocument", remoteRow.sourceIndex, "", "")
                        objectName: "editDocument-" + remoteRow.sourceIndex
                        visible: !dialog.offline && dialog.listing?.scheme === "https" &&
                                 !!remoteRow.modelData.guarded && !service.workPath
                        enabled: !service.busy
                        compact: true
                        symbol: "edit"
                        text: qsTr("Edit a working copy")
                    }
                    ToolbarButton {
                        onClicked: service.transfer("external", remoteRow.sourceIndex, "", "")
                        objectName: "openExternal-" + remoteRow.sourceIndex
                        visible: !dialog.offline && dialog.listing?.scheme === "sftp" &&
                                 !remoteRow.modelData.folder && !service.bridgePath.length
                        enabled: !service.busy
                        symbol: "open_in_new"
                        compact: true
                        text: qsTr("Open in the default application")
                    }
                    ToolbarButton {
                        onClicked: service.transfer("bridge", remoteRow.sourceIndex, "", "")
                        objectName: "mountRemote-" + remoteRow.sourceIndex
                        visible: !dialog.offline && dialog.listing?.scheme === "sftp" &&
                                 !remoteRow.modelData.folder && !service.bridgePath.length
                        enabled: !service.busy
                        symbol: "folder_open"
                        compact: true
                        text: qsTr("Mount read-only")
                    }
                    ToolbarButton {
                        id: cameraDownload
                        onClicked: service.transfer("download", remoteRow.sourceIndex,
                                                    dialog.localFolder, "")
                        objectName: "downloadRemote-" + remoteRow.sourceIndex
                        visible: !!dialog.localFolder && !dialog.gvfsListing && !dialog.offline &&
                                 !remoteRow.modelData.folder
                        symbol: "download"
                        compact: true
                        text: qsTr("Download")
                    }
                    ToolbarButton {
                        onClicked: dialog.edit("rename", remoteRow.sourceIndex,
                                               remoteRow.modelData.label)
                        objectName: "renameObject-" + remoteRow.sourceIndex
                        visible: !dialog.offline && (dialog.sftpListing || (dialog.s3Listing
                                                                            && dialog.listing.caps.copyDelete))
                                 && !remoteRow.modelData.folder
                        symbol: "edit"
                        compact: true
                        text: qsTr("Rename object")
                    }
                    ToolbarButton {
                        onClicked: dialog.edit("copy", remoteRow.sourceIndex,
                                               remoteRow.modelData.label)
                        objectName: "copyRemote-" + remoteRow.sourceIndex
                        visible: !dialog.gvfsListing && !dialog.offline && !dialog.basicTransfer &&
                                 !remoteRow.modelData.folder
                        symbol: "content_copy"
                        compact: true
                        text: qsTr("Make a copy")
                    }
                    ToolbarButton {
                        onClicked: dialog.confirmChange("replace", remoteRow.sourceIndex,
                                                        remoteRow.modelData.label)
                        visible: !!remoteRow.modelData.guarded && !!dialog.uploadName
                        objectName: "replaceRemote-" + remoteRow.sourceIndex
                        symbol: "upload"
                        compact: true
                        text: qsTr("Replace with selection")
                    }
                    ToolbarButton {
                        onClicked: dialog.confirmChange("delete", remoteRow.sourceIndex,
                                                        remoteRow.modelData.label)
                        visible: !!remoteRow.modelData.guarded
                        objectName: "deleteRemote-" + remoteRow.sourceIndex
                        symbol: "delete"
                        compact: true
                        text: qsTr("Delete from server")
                    }
                    MaterialIcon {
                        visible: ((!dialog.cameraListing && !dialog.gvfsListing)
                                  || remoteRow.modelData.folder) && (!dialog.offline || !
                                                                     !remoteRow.modelData.cached)
                        symbol: "chevron_right"
                        color: Theme.onSurfaceVariant
                    }
                }
                background: Rectangle {
                    color: remoteRow.down || remoteRow.revealed ? Theme.primaryContainer :
                                                                  remoteRow.hovered
                                                                  ? Theme.surfaceContainerHighest :
                                                                    Theme.surfaceContainer
                    radius: remoteRow.down ? Theme.radiusSmall : Theme.radiusMedium
                    border.width: Theme.focusStrokeWidth
                    border.color: remoteRow.visualFocus || remoteRow.activeFocus || (
                                      remoteList.activeFocus && remoteRow.ListView.isCurrentItem)
                                  ? Theme.focusRingColor : "transparent"
                    Behavior on color {
                        enabled: Motion.effectsEnabled
                        ColorAnimation {
                            duration: Motion.hoverDuration
                            easing.type: Easing.BezierSpline
                            easing.bezierCurve: Motion.hoverCurve
                        }
                    }
                }
            }
            Timer {
                id: filterTimer
                onTriggered: {
                    remoteList.query = filterText.text.trim().toLocaleLowerCase();
                    remoteList.currentIndex = remoteList.count ? 0 : -1;
                    remoteList.positionViewAtBeginning();
                }
                interval: 120
            }
            Timer {
                id: rangeTimer
                onTriggered: remoteList.settledFirst = Math.max(0, remoteList.indexAt(1,
                                                                                      remoteList.contentY
                                                                                      + Theme.spaceXS))
                interval: 150
            }
            Label {
                visible: !remoteList.count
                anchors.centerIn: parent
                color: Theme.onSurfaceVariant
                text: remoteList.query ? qsTr("No matches") : qsTr("This folder is empty.")
            }
        }
        DocumentScroll {
            id: remoteTextScroll
            Layout.fillWidth: true
            Layout.fillHeight: true
            visible: !!dialog.document
            clip: true
            TextArea {
                id: remoteText
                objectName: "remoteText"
                persistentSelection: true
                ContextMenu.menu: ReadOnlyTextMenu { editor: remoteText }
                onTextChanged: {
                    cursorPosition = 0;
                    remoteTextScroll.rewind();
                }
                readOnly: true
                selectByMouse: true
                implicitHeight: Math.max(Theme.touchTargetSize, contentHeight + topPadding
                                         + bottomPadding)
                textFormat: TextEdit.PlainText
                wrapMode: TextEdit.Wrap
                color: Theme.onSurface
                text: dialog.document?.preview || ""
                font.family: Theme.fontFamily
                background: Rectangle {
                    color: Theme.surfaceContainer
                    radius: Theme.radiusMedium
                    border.width: remoteText.activeFocus ? Theme.focusStrokeWidth : 0
                    border.color: Theme.focusRingColor
                }
            }
        }
        ColumnLayout {
            visible: dialog.showNfs
            Layout.fillWidth: true
            Layout.fillHeight: true
            spacing: Theme.spaceM
            Label {
                Layout.fillWidth: true
                wrapMode: Text.Wrap
                color: Theme.onSurface
                text: qsTr(
                          "Mount the export in a terminal with administrator rights, then reconnect. The app does not run this command.")
            }
            ToolbarButton {
                id: nfsOptions
                objectName: "nfsOptions"
                text: qsTr("Recommended options")
                symbol: "check"
                checkable: true
            }
            DocumentScroll {
                id: mountCommandScroll
                Layout.fillWidth: true
                Layout.fillHeight: true
                clip: true
                TextArea {
                    id: mountCommand
                    objectName: "nfsCommand"
                    text: !dialog.showNfs ? "" : nfsOptions.checked ? dialog.nfsPlan.recommended :
                                                                      dialog.nfsPlan.plain
                    persistentSelection: true
                    ContextMenu.menu: ReadOnlyTextMenu { editor: mountCommand }
                    onTextChanged: {
                        cursorPosition = 0;
                        mountCommandScroll.rewind();
                    }
                    readOnly: true
                    selectByMouse: true
                    implicitHeight: Math.max(Theme.touchTargetSize, contentHeight + topPadding
                                             + bottomPadding)
                    textFormat: TextEdit.PlainText
                    wrapMode: TextEdit.Wrap
                    color: Theme.onSurface
                    font.family: Theme.fontFamily
                    padding: Theme.padXL
                    background: Rectangle {
                        color: Theme.surfaceContainer
                        radius: Theme.radiusMedium
                        border.width: mountCommand.activeFocus ? Theme.focusStrokeWidth : 1
                        border.color: mountCommand.activeFocus ? Theme.focusRingColor :
                                                                 Theme.outline
                    }
                }
            }
            ToolbarButton {
                onClicked: {
                    mountCommand.selectAll();
                    mountCommand.copy();
                    mountCommand.deselect();
                }
                objectName: "nfsCopy"
                symbol: "content_copy"
                text: qsTr("Copy command")
            }
        }
        Label {
            id: removal
            property string action: ""
            property var candidate: null
            property var retryRow: null
            property string retryKind: ""
            property string deviceId: ""
            property string drive: ""
            property string label: ""
            property bool refreshed: false
            property bool pending: false
            property bool confirmed: false
            readonly property HM.MotionValue arrival: HM.MotionValue {
                profile: HM.MotionProfile.Compact
                target: removal.visible ? 1 : 0
            }
            function begin(kind, row) {
                candidate = row;
                retryRow = null;
                deviceId = row.id;
                drive = row.safeRemoval?.drive || row.drive || "";
                label = row.label || row.device || row.id;
                action = kind;
                refreshed = false;
                confirmed = false;
                pending = true;
            }
            function finish() {
                if (!pending)
                    return;
                pending = false;
                if (service.failure) {
                    if (service.failure === "busy" && dialog.visible) {
                        retryKind = action;
                        retryRow = candidate;
                    }
                    action = "";
                    return;
                }
                if (!refreshed || !service.devices.length)
                    return;
                const rows = JSON.parse(service.devices);
                confirmed = action === "eject" ? !rows.some(row => row.id === deviceId || (drive
                                                                                           && row.drive
                                                                                           === drive)) :
                                                 rows.some(row => row.id === deviceId && !row.uri);
            }
            objectName: "driveRemovalStatus"
            Layout.fillWidth: true
            visible: !!action && !dialog.listing && !dialog.showNfs
            textFormat: Text.PlainText
            wrapMode: Text.Wrap
            color: Theme.onSurface
            font.pixelSize: Theme.fontLarge
            Accessible.role: Accessible.StaticText
            Accessible.name: text
            text: !action ? "" : pending ? (action === "eject" ? qsTr("Ejection requested") : qsTr(
                                                                     "Unmount requested")) + " · "
                                           + label : confirmed ? (action === "eject" ? qsTr(
                                                                                           "Drive ejected") :
                                                                                       qsTr("Volume unmounted"))
                                                                 + " · " + label : qsTr(
                                                                     "The drive state could not be verified. Refresh before retrying.")
            transform: Translate {
                y: Theme.spaceXS * (1 - removal.arrival.value)
            }
            Connections {
                function onDevicesChanged() {
                    if (removal.pending && service.busy)
                        removal.refreshed = true;
                }
                function onBusyChanged() {
                    if (!service.busy)
                        removal.finish();
                    else if (!removal.pending) {
                        removal.action = "";
                        removal.retryRow = null;
                    }
                }
                target: service
            }
        }
        ColumnLayout {
            Layout.fillWidth: true
            visible: !!removal.retryRow && service.failure === "busy" && !service.busy
                     && !dialog.listing && !dialog.showNfs
            spacing: Theme.spaceXS
            Label {
                objectName: "removalWork"
                Layout.fillWidth: true
                textFormat: Text.PlainText
                //: %1 identifies the device, %2 lists operations in this window. They may involve other drives.
                text: dialog.localWork.length ? qsTr("%1 · Active in this window (possible causes): %2")
                      .arg(removal.label).arg(dialog.localWork.join(" · "))
                      : qsTr("No active transfers in this window. Another application may be using the drive.")
                wrapMode: Text.Wrap
                maximumLineCount: 3
                elide: Text.ElideRight
                color: Theme.mOnSurface
                font.family: Theme.fontFamily
            }
            RowLayout {
                ToolbarButton {
                    onClicked: dialog.releasePreviews()
                    objectName: "releaseDrivePreviews"
                    visible: dialog.hasPreviews
                    compact: dialog.width < Theme.scaled(dialog.hasGallery ? 740 : 530)
                    symbol: "visibility_off"
                    text: dialog.hasGallery ? qsTr("Close previews and switch gallery to list") : qsTr("Close previews in this window")
                }
                ToolbarButton {
                    onClicked: {
                        // Never redirect a retry to a new device at the same index.
                        // Keep the original plan for backend revalidation and consent.
                        const row = removal.retryRow;
                        if (!row || service.busy || service.waiting)
                            return;
                        if (removal.retryKind === "eject" && row.safeRemoval) {
                            ejectReview.showFor(row);
                            return;
                        }
                        removal.begin(removal.retryKind, row);
                        service.request(removal.retryKind, JSON.stringify(row));
                    }
                    objectName: "retryDriveRemoval"
                    enabled: !service.busy && !service.waiting
                    symbol: "refresh"
                    text: qsTr("Retry")
                }
            }
        }
        ListView {
            id: volumes
            onActiveFocusChanged: if (activeFocus && currentIndex < 0 && count > 0)
                                      currentIndex = 0
            visible: !dialog.listing && !dialog.showNfs && (count > 0 || !service.driveUnavailable)
            objectName: "storageVolumes"
            activeFocusOnTab: true
            enabled: visible
            keyNavigationEnabled: true
            currentIndex: count > 0 ? 0 : -1
            Layout.fillWidth: true
            Layout.fillHeight: true
            clip: true
            spacing: Theme.spaceXS
            model: (service.devices.length ? JSON.parse(service.devices) : []).concat(
                       service.gvfsRows.length ? JSON.parse(service.gvfsRows) : [])
            ScrollBar.vertical: ScrollBar {}
            delegate: Rectangle {
                id: volume
                required property int index
                required property var modelData
                readonly property bool canRemove: !!modelData.safeRemoval && !modelData.drive
                function perform(action) {
                    if (service.busy || service.waiting)
                        return;
                    if (action === "eject" && modelData.safeRemoval?.members.length > 1) {
                        ejectReview.showFor(modelData);
                        return;
                    }
                    if (!modelData.gvfs && (action === "eject" || action === "unmount"))
                        removal.begin(action, modelData);
                    dialog.openingVolume = modelData.network ? modelData.id : "";
                    service.request(modelData.gvfs ? "gvfsOpen" : action, JSON.stringify(
                                        modelData));
                }
                function showActions(x = Theme.spaceM, y = height) {
                    if (!service.busy && !modelData.network)
                        volumeMenu.popup(volume, x, y);
                }
                Keys.onPressed: event => {
                    if (event.key === Qt.Key_Return || event.key === Qt.Key_Enter) {
                        event.accepted = true;
                        if (volume.modelData.uri)
                            volume.perform("open");
                        else if (volume.modelData.gvfs)
                            volume.perform("gvfsOpen");
                        else
                            volume.perform("mount");
                    } else if (event.key === Qt.Key_Menu || (event.key === Qt.Key_F10 && (event.modifiers
                                                                                          & Qt.ShiftModifier))) {
                        event.accepted = true;
                        showActions();
                    }
                }
                width: ListView.view.width
                height: actions.implicitHeight + Theme.spaceM * 2
                color: Theme.surfaceContainer
                radius: Theme.radiusMedium
                border.width: volumes.activeFocus && volumes.currentIndex === volume.index
                              ? Theme.focusStrokeWidth : 0
                border.color: Theme.focusRingColor
                TapHandler {
                    onTapped: point => volume.showActions(point.position.x, point.position.y)
                    acceptedButtons: Qt.RightButton
                }
                HicsMenu {
                    id: volumeMenu
                    width: Math.min(dialog.width, Math.max(implicitWidth, Theme.space2XL * 10))
                    HicsMenuItem {
                        onTriggered: volume.perform(volume.modelData.uri ? "open" : "mount")
                        text: volume.modelData.uri || volume.modelData.gvfs ? qsTr("Open", "verb") :
                                                                              qsTr("Mount")
                        symbol: "folder"
                    }
                    HicsMenuItem {
                        readonly property bool menuReady: volumeMenu.opened
                        readonly property bool selectedForAction: volumeMenu.currentIndex === 1
                                                                  && enabled
                        onTriggered: volume.perform(volume.modelData.uri ? "unmount" : "eject")
                        objectName: "volumeMenuRelease-" + volume.index
                        text: volume.modelData.uri ? qsTr("Unmount") : qsTr("Eject")
                        symbol: volume.modelData.uri ? "link_off" : "eject"
                        enabled: !volume.modelData.network && (!!volume.modelData.uri || !
                                                               !volume.modelData.drive)
                    }
                    HicsMenuItem {
                        onTriggered: ejectReview.showFor(volume.modelData)
                        visible: volume.canRemove
                        enabled: volume.canRemove && !service.busy
                        text: qsTr("Safely eject")
                        symbol: "eject"
                    }
                }
                RowLayout {
                    id: actions
                    anchors.fill: parent
                    anchors.margins: Theme.spaceM
                    MaterialIcon {
                        readonly property string issue: volume.modelData.issue
                                                        || dialog.mountIssues[volume.modelData.id]
                                                        || ""
                        visible: !!volume.modelData.network && !!issue
                        symbol: "warning"
                        color: Theme.error
                        Accessible.name: issue === "staleMount" ? qsTr(
                                                                      "The server lost the file handle. Refresh the mount list and reopen the folder.") :
                                                                  qsTr("The file system disconnected. Remount it outside the app, then refresh the list.")
                    }
                    MaterialIcon {
                        visible: !!volume.modelData.device
                        symbol: volume.modelData.removable ? "eject" : "storage"
                        color: Theme.onSurfaceVariant
                    }
                    ColumnLayout {
                        Layout.fillWidth: true
                        Layout.minimumWidth: 0
                        spacing: Theme.spaceXS
                        Label {
                            Layout.fillWidth: true
                            text: volume.modelData.label
                            textFormat: Text.PlainText
                            elide: Text.ElideMiddle
                            FullTextHint {}
                            color: Theme.onSurface
                        }
                        Label {
                            objectName: "volumeDetails-" + volume.index
                            Layout.fillWidth: true
                            visible: !!volume.modelData.device
                            color: Theme.onSurfaceVariant
                            textFormat: Text.PlainText
                            wrapMode: Text.Wrap
                            text: {
                                const row = volume.modelData;
                                if (!row.device)
                                    return "";
                                const parts = [row.removable === true ? qsTr("Removable drive") :
                                                                        row.removable === false
                                                                        ? qsTr("Fixed drive") : qsTr(
                                                                              "Drive type unknown")];
                                if (row.totalBytes)
                                    parts.push(Format.dataSizeText(row.totalBytes));
                                else
                                    parts.push(qsTr("Size unknown"));
                                if (row.freeBytes)
                                    parts.push(qsTr("Available ≈ %1").arg(Format.dataSizeText(
                                                                              row.freeBytes)));
                                else
                                    parts.push(row.uri ? qsTr("Free space unknown") : qsTr(
                                                             "Not mounted"));
                                if (row.readOnly)
                                    parts.push(qsTr("Read-only volume"));
                                return parts.join(" · ");
                            }
                        }
                    }
                    ToolbarButton {
                        onClicked: service.request("sendCamera", JSON.stringify([volume.modelData,
                                                                                 dialog.captured]))
                        objectName: "cameraSend-" + volume.index
                        visible: !!volume.modelData.mtp && dialog.exportCount > 0
                        enabled: !service.busy
                        //: The numerus argument counts entries in this operation or view. Use the plural forms of the target language.
                        text: qsTr("Send files (%Ln)", "", Number(dialog.exportCount) || 0)
                        symbol: "upload"
                        compact: dialog.width < 720
                    }
                    ToolbarButton {
                        onClicked: volume.perform("camera")
                        objectName: "cameraImport-" + volume.index
                        visible: !!volume.modelData.mtp
                        text: qsTr("Import files")
                        symbol: "download"
                        compact: dialog.width < 520
                        enabled: !service.busy
                    }
                    ToolbarButton {
                        onClicked: volume.perform(volume.modelData.uri ? "open" : "mount")
                        objectName: "openVolume-" + volume.index
                        text: volume.modelData.uri || volume.modelData.gvfs ? qsTr("Open", "verb") :
                                                                              qsTr("Mount")
                        symbol: "folder"
                        compact: dialog.width < 460
                        enabled: !service.busy
                    }
                    ToolbarButton {
                        onClicked: volume.perform(volume.modelData.uri ? "unmount" : "eject")
                        objectName: "unmountVolume-" + volume.index
                        text: volume.modelData.uri ? qsTr("Unmount") : qsTr("Eject")
                        symbol: volume.modelData.uri ? "link_off" : "eject"
                        compact: dialog.width < 460 || volume.canRemove
                        visible: !volume.modelData.network && (!!volume.modelData.uri || !
                                                               !volume.modelData.drive)
                        enabled: !service.busy
                    }
                    ToolbarButton {
                        onClicked: ejectReview.showFor(volume.modelData)
                        objectName: "safeEject-" + volume.index
                        text: qsTr("Safely eject")
                        symbol: "eject"
                        visible: volume.canRemove
                        compact: dialog.width < 580
                        enabled: !service.busy && !service.waiting
                    }
                }
            }
            Label {
                anchors.centerIn: parent
                visible: !volumes.count && !service.busy && !service.failure &&
                         !service.driveUnavailable
                text: qsTr("No drives or mounted shares found.")
                color: Theme.onSurfaceVariant
                width: parent.width
                horizontalAlignment: Text.AlignHCenter
                wrapMode: Text.Wrap
            }
        }
    }
    enter: Transition {
        NumberAnimation {
            property: "opacity"
            from: 0
            to: 1
            duration: Motion.popupEffectsDuration
            easing.type: Easing.BezierSpline
            easing.bezierCurve: Motion.popupEffectsCurve
        }
    }
    exit: Transition {
        NumberAnimation {
            property: "opacity"
            from: 1
            to: 0
            duration: Motion.popupEffectsDuration
            easing.type: Easing.BezierSpline
            easing.bezierCurve: Motion.popupEffectsCurve
        }
    }
    Connections {
        function onFailureChanged() {
            if (dialog.openingVolume && ["staleMount", "disconnectedMount"].includes(
                        service.failure))
                dialog.mountIssues = Object.assign({}, dialog.mountIssues, {
                                                       [dialog.openingVolume]: service.failure
                                                   });
            if (["connection", "offline", "timeout", "refused"].includes(service.failure))
                dialog.unavailablePlaces = Object.assign({}, dialog.unavailablePlaces, {
                                                             [dialog.activePlace]: true
                                                         });
        }
        function onRemoteChanged() {
            filterButton.checked = false;
            if (service.remote && !JSON.parse(service.remote).offline) {
                const updated = Object.assign({}, dialog.unavailablePlaces);
                delete updated[dialog.activePlace];
                dialog.unavailablePlaces = updated;
            }
        }
        target: service
    }
    Dialog {
        id: ejectReview
        property var selected: null
        function showFor(row) {
            if (service.busy || service.waiting || !row.safeRemoval)
                return;
            selected = row;
            open();
        }
        onOpened: keepDrive.forceActiveFocus()
        onClosed: selected = null
        parent: Overlay.overlay
        anchors.centerIn: parent
        modal: true
        closePolicy: Popup.CloseOnEscape
        width: Math.min(480, parent.width - Theme.space3XL)
        height: Math.min(360, parent.height - Theme.space3XL)
        padding: Theme.padXL
        background: Rectangle {
            color: Theme.surfaceContainerHigh
            radius: Theme.radiusLarge
            border.color: Theme.outline
        }
        contentItem: ColumnLayout {
            spacing: Theme.spaceM
            Label {
                Layout.fillWidth: true
                text: qsTr("Safely eject")
                font.pixelSize: Theme.fontExtraLarge
                color: Theme.onSurface
                wrapMode: Text.Wrap
            }
            Label {
                Layout.fillWidth: true
                text: qsTr("All mounted volumes listed below will be unmounted before ejection.")
                color: Theme.onSurfaceVariant
                wrapMode: Text.Wrap
            }
            ListView {
                objectName: "ejectMembers"
                Layout.fillWidth: true
                Layout.fillHeight: true
                clip: true
                activeFocusOnTab: true
                model: ejectReview.selected?.safeRemoval?.members || []
                ScrollBar.vertical: ScrollBar {}
                delegate: Label {
                    required property var modelData
                    width: ListView.view.width
                    text: modelData.label + " · " + (modelData.uri ? Format.displayPath(modelData.uri)
                                                                   : qsTr("Not mounted"))
                    textFormat: Text.PlainText
                    color: Theme.onSurface
                    wrapMode: Text.Wrap
                    padding: Theme.spaceS
                }
            }
            RowLayout {
                Layout.fillWidth: true
                ToolbarButton {
                    id: keepDrive
                    onClicked: ejectReview.close()
                    objectName: "cancelSafeEject"
                    text: qsTr("Cancel")
                    symbol: "close"
                    compact: ejectReview.width < 400
                }
                Item { Layout.fillWidth: true }
                ToolbarButton {
                    onClicked: {
                        const row = ejectReview.selected;
                        ejectReview.close();
                        removal.begin("eject", row);
                        dialog.openingVolume = "";
                        service.request("safeEject", JSON.stringify(row));
                    }
                    objectName: "confirmSafeEject"
                    enabled: !!ejectReview.selected && !service.busy && !service.waiting
                    text: qsTr("Safely eject")
                    symbol: "eject"
                }
            }
        }
    }
    component LoginField: TextField {
        Layout.fillWidth: true
        Layout.minimumWidth: Theme.spaceXL
        implicitHeight: Theme.rowHeights[4]
        leftPadding: Theme.padM
        rightPadding: Theme.padM
        color: Theme.onSurface
        placeholderTextColor: Theme.onSurfaceVariant
        Accessible.name: placeholderText
        font.family: Theme.fontFamily
        inputMethodHints: Qt.ImhNoPredictiveText | Qt.ImhSensitiveData
        background: Rectangle {
            radius: height / 2
            color: Theme.surfaceContainerLow
            border.width: parent.activeFocus ? Theme.focusStrokeWidth : 1
            border.color: parent.activeFocus ? Theme.focusRingColor : Theme.outline
        }
    }
    // REQ-UX-023: every editable text field in the dialog uses the product-owned
    // bounded async clipboard policy. Read-only previews keep no insertion policy.
    FilenamePastePolicy {
        id: addressPaste
        target: address
        plainText: true
    }
    FilenamePastePolicy {
        id: loginNamePaste
        target: loginName
        plainText: true
    }
    FilenamePastePolicy {
        id: passwordPaste
        target: password
        plainText: true
    }
    FilenamePastePolicy {
        id: bridgeLocationPaste
        target: bridgeLocation
        plainText: true
    }
    FilenamePastePolicy {
        id: targetNamePaste
        target: targetName
        plainText: true
    }
    FilenamePastePolicy {
        id: filterTextPaste
        target: filterText
        plainText: true
    }
    DestinationPicker {
        id: downloadPicker
        prefix: "downloadFolder"
        onChosen: (uri, location) => {
            if (!dialog.opened || service.busy || !downloadChoice.visible)
                return;
            dialog.localFolder = uri;
            dialog.localPath = location;
        }
    }
    FilePicker {
        id: uploadPicker
        onPicked: (uris, sources) => {
            if (!dialog.opened || service.busy || !dialog.listing || dialog.editing)
                return;
            const names = JSON.parse(destination.sourceNamesJson(sources) || "[]");
            if (names.length !== 1)
                return;
            dialog.edit("upload", -1, names[0], sources);
        }
        objectName: "uploadPicker"
        category: "upload"
        controlPrefix: "uploadPicker"
        localOnly: true
        returnFocusItem: dialog.editing === "upload" ? targetName : chooseLocal
    }
    StorageModel {
        id: service
        onMounted: uri => dialog.openUri(uri)
        onNoticeChanged: if (notice.startsWith("backup:") || ["created", "replaced", "deleted",
                                                              "renamed"].includes(notice))
                             dialog.editing = ""
        onBusyChanged: {
            if (!busy)
                dialog.tryAutoConnect();
            if (!busy && !failure && (notice === "prepare-delete" || notice
                                      === "prepare-replace")) {

                dialog.editing = notice.slice(8);
                safeCancel.forceActiveFocus();
            }
        }
        onWaitingChanged: {
            if (waiting) {
                dialog.editing = "";
                Qt.callLater(function () {
                    if (service.waiting)
                        retryTransfer.forceActiveFocus();
                });
            } else
                dialog.tryAutoConnect();
        }
        onFailureChanged: {
            if (failure && (dialog.confirming || (dialog.editing === "rename" && failure
                                                  === "s3Version")))
                dialog.editing = "";
            if (failure && dialog.remoteAttempted && !failure.startsWith("certificate:") && failure
                    !== "vault" && failure !== "profile" && dialog.visible && address.text.trim(
                        ).length && !dialog.remoteFailureSignaled) {
                dialog.remoteFailureSignaled = true;
                dialog.remoteFailed(address.text.trim());
            }
        }
        implicitTls: implicitMode.visible && implicitMode.checked
        objectName: "storageModel"
    }
}
