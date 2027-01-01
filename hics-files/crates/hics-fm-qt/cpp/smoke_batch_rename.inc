// Actual selection, F2 and button input; independent disk/journal oracle lives in Python.
if (qEnvironmentVariableIntValue("HICS_FM_SMOKE_BATCH_RENAME") == 1) {
    struct BatchProbe {
        int stage = 0, barrierStage = -1;
        quint64 frame = 0, barrier = 0;
        ulong timestamp = 6200000;
        bool connected = false, dispatching = false, wakePending = false;
        QElapsedTimer deadline, folderOpen;
        quint64 folderFrame = 0;
    };
    static BatchProbe p;
    if (!p.deadline.isValid()) p.deadline.start();
    if (!p.connected) {
        p.connected = true;
        connect(window, &QQuickWindow::frameSwapped, this, [] { ++p.frame; }, Qt::QueuedConnection);
    }
    if (!p.wakePending && p.stage >= 0) {
        p.wakePending = true;
        QTimer::singleShot(20, this, [this] { p.wakePending = false; check(); });
    }
    if (p.dispatching || p.stage < 0) return;
    QScopedValueRollback<bool> dispatchGuard(p.dispatching, true);
    auto* view = root->findChild<QQuickItem*>("folderView");
    auto* batch = root->findChild<QObject*>("batchRenameModel");
    auto* dialog = root->findChild<QObject*>("batchRenameDialog");
    auto* field = root->findChild<QQuickItem*>("batchRenamePattern");
    auto* applyButton = root->findChild<QQuickItem*>("batchRenameApply");
    auto fail = [&](const char* reason) {
        qWarning() << "batch stage" << p.stage << reason << window->activeFocusItem()
                   << (batch ? batch->property("error") : QVariant())
                   << (batch ? batch->property("previewJson") : QVariant());
        p.stage = -1;
        finishSmoke(915);
    };
    if (p.deadline.elapsed() > 30000) { fail("deadline"); return; }
    const auto scenario = qEnvironmentVariable("HICS_FM_TEST_FLOW");
    const bool batchFlow = scenario.isEmpty() || scenario == "restartUndo" || scenario == "selection"
        || scenario == "validation" || scenario == "order" || scenario == "presets"
        || scenario == "failure" || scenario == "bar" || scenario == "hover"
        || scenario == "folders" || scenario == "empty";
    // Single-selection validation and restart Undo never request the editor.
    const bool editorRequested = batchFlow && p.stage >= 3 && scenario != "validation";
    if (!view || (batchFlow && !batch) || (editorRequested && (!dialog || !field || !applyButton))) {
        fail("missing controls"); return;
    }
    const auto home = QDir::cleanPath(qEnvironmentVariable("HOME"));
    if (!home.startsWith("/var/tmp/dpfm/") || !QFileInfo::exists(home + "/../batch-fixture")
        || QFileInfo(m_output).absolutePath() != QFileInfo(home).absolutePath()) {
        fail("private batch fixture required"); return;
    }
    auto ready = [&] {
        if (p.barrierStage != p.stage) { p.barrierStage = p.stage; p.barrier = p.frame; window->update(); return false; }
        if (p.frame <= p.barrier) { window->update(); return false; }
        return true;
    };
    auto key = [&](int code, Qt::KeyboardModifiers modifiers = Qt::NoModifier, QString text = {}) {
        QKeyEvent press(QEvent::KeyPress, code, modifiers, text), release(QEvent::KeyRelease, code, modifiers, text);
        QCoreApplication::sendEvent(window, &press); QCoreApplication::sendEvent(window, &release);
    };
    auto pointer = [&](QQuickItem* item, Qt::MouseButton button, bool background = false, Qt::KeyboardModifiers mods = Qt::NoModifier) {
        if (!item || !item->isVisible() || !item->isEnabled() || !item->window()) return false;
        auto rect = item->mapRectToScene(item->boundingRect()).intersected(QRectF(0, 0, window->width(), window->height()));
        for (auto* parent = item->parentItem(); parent; parent = parent->parentItem())
            if (parent->clip()) rect = rect.intersected(parent->mapRectToScene(parent->boundingRect()));
        if (rect.width() < 4 || rect.height() < 4) return false;
        const auto point = background ? rect.bottomRight() - QPointF(12, 12) : rect.center();
        QMouseEvent move(QEvent::MouseMove, point, point, Qt::NoButton, Qt::NoButton, mods);
        QMouseEvent press(QEvent::MouseButtonPress, point, point, button, button, mods);
        QMouseEvent release(QEvent::MouseButtonRelease, point, point, button, Qt::NoButton, mods);
        move.setTimestamp(p.timestamp++); press.setTimestamp(p.timestamp++); release.setTimestamp(p.timestamp++);
        QCoreApplication::sendEvent(window, &move); QCoreApplication::sendEvent(window, &press); QCoreApplication::sendEvent(window, &release);
        return true;
    };
    auto checkpoint = [&](const QString& suffix) {
        QFile marker(m_output + suffix);
        if (!marker.exists() && !marker.open(QIODevice::NewOnly | QIODevice::WriteOnly)) {
            fail("cannot create checkpoint"); return false;
        }
        return QFileInfo::exists(marker.fileName() + "-ok");
    };
    auto edit = [&](const QString& pattern) {
        key(Qt::Key_A, Qt::ControlModifier);
        QInputMethodEvent input;
        input.setCommitString(pattern);
        QCoreApplication::sendEvent(window, &input);
        if (field->property("text").toString() != pattern || applyButton->isEnabled())
            fail("draft did not invalidate the previous plan");
        else ++p.stage;
    };
    auto* bar = root->findChild<QQuickItem*>("batchUndoBar");
    static QElapsedTimer observation;
    if (scenario == "mtp" || scenario == "s3" || scenario == "nfs" || scenario == "sftp" || scenario == "storage" || scenario == "dav" || scenario == "ftp" || scenario == "smb") {
        if (!window->isActive() || !root->property("fontsReady").toBool() || !ready() || model->property("busy").toBool()) return;
        auto* service = root->findChild<QObject*>("storageModel");
        auto* popup = root->findChild<QObject*>("storageDialog");
        auto* address = root->findChild<QQuickItem*>("serverAddress");
        auto* sidebar = root->findChild<QQuickItem*>("widePlacesSidebar");
        if (!sidebar) { fail("missing Places sidebar"); return; }
        // Verify construction through the real request, including the first Ctrl+L.
        if (p.stage == 0 || (scenario == "s3" && p.stage == 1)) {
            if (service || popup || address) { fail("storage controls before request"); return; }
            if (scenario == "s3") {
                const int port=qEnvironmentVariableIntValue("HICS_S3_PORT");
                if (port<1024 || port>65535) {fail("isolated S3 port");return;}
                if (p.stage == 0) {
                    view->forceActiveFocus();
                    key(Qt::Key_Home);
                    key(Qt::Key_L, Qt::ControlModifier);
                } else {
                    QInputMethodEvent input;
                    input.setCommitString(QString("s3://127.0.0.1:%1/fixture/").arg(port));
                    QCoreApplication::sendEvent(window, &input);
                    key(Qt::Key_Return);
                }
            } else {
                if (scenario == "ftp" || scenario == "smb" || scenario == "dav") {
                    view->forceActiveFocus();
                    key(Qt::Key_Home);
                }
                if (!pointer(sidebar->findChild<QQuickItem*>("storageButton"), Qt::LeftButton)) {
                    fail("storage action"); return;
                }
            }
            ++p.stage;
            return;
        }
        if (!service || !popup || !address) { fail("storage controls after request"); return; }
        if (scenario=="sftp" && p.stage==99) {
            // Stay alive past the delayed quota response to catch stale callbacks.
            if (observation.elapsed()<1100) return;
            if (popup->property("visible").toBool() || service->property("busy").toBool() ||
                !service->property("remote").toString().isEmpty() ||
                !service->property("preliminary").toString().isEmpty() ||
                !service->property("failure").toString().isEmpty()) {fail("SFTP stale result");return;}
            p.stage=-1;
            std::fprintf(stderr,"PASS: SFTP leave\n");
            finishSmoke(0);
            return;
        }
        if (scenario=="sftp" && p.folderOpen.isValid() && p.frame > p.folderFrame &&
            service->property("busy").toBool() && popup->property("visible").toBool()) {
            std::fprintf(stderr,"SFTP_FIRST_FRAME_US=%lld\n",static_cast<long long>(p.folderOpen.nsecsElapsed()/1000));
            p.folderOpen.invalidate();
        }
        static bool sawRecovery = false, sawUploadRetry = false;
        static bool sawRate = false, sawStall = false, sawEarlyRows = false;
        auto button = [&](const QString& name) -> QQuickItem* {
            std::function<QQuickItem*(QQuickItem*)> find = [&](QQuickItem* parent) -> QQuickItem* {
                if (!parent->isVisible()) return nullptr;
                if (parent->objectName()==name) return parent;
                for (auto* child : parent->childItems()) if (auto* found=find(child)) return found;
                return nullptr;
            };
            return find(window->contentItem());
        };
        const auto error = service->property("failure").toString();
        const auto devices = QJsonDocument::fromJson(service->property("devices").toString().toUtf8()).array();
        auto click = [&](QQuickItem* button) {
            if (!pointer(button, Qt::LeftButton)) { qWarning() << "storage" << error << button; fail("storage action"); }
            else ++p.stage;
        };
        // Keep the expected URI independent of the browser and the displayed label.
        static QPointer<QObject> remotePicker;
        static QString expectedChoice;
        static int resumeStage = 0;
        static bool pickerVerified = false;
        auto probePicker = [&](const QString& expected, int resume, bool descend = false) {
            QQmlComponent consumer(&m_engine);
            consumer.setData(R"(import QtQuick
import Hics.Files 1.0
Item {
    FilePicker {
            objectName: "networkPicker"
            controlPrefix: "networkPicker"
            property string choice
            function importPicked() {
                const index = remoteModel.cameraPickerIndex(choice)
                if (index >= 0)
                    remoteModel.transfer("download", index, "file:///var/tmp/dpfm/mtp-gui/home", "")
            }
            function checkExpired() {
                remoteModel.leave()
                return remoteModel.cameraPickerIndex(choice)
            }
            onPicked: (uris, sources) => {
                if (uris.length === 1 && sources === "[]") choice = uris[0]
            }
    }
})", QUrl("qrc:/hics/files/RemoteConsumer.qml"));
            auto* host = qobject_cast<QQuickItem*>(consumer.create());
            if (!host) {qWarning()<<consumer.errors(); fail("remote consumer");return;}
            host->setParent(root);
            host->setParentItem(window->contentItem());
            remotePicker = host->findChild<QObject*>("networkPicker");
            if (remotePicker && !descend)
                remotePicker->setProperty("startDirectory", expected.left(expected.lastIndexOf('/') + 1));
            if (!remotePicker || !remotePicker->setProperty("remoteModel", QVariant::fromValue(service))
                || !QMetaObject::invokeMethod(remotePicker, "open")) {fail("remote picker");return;}
            expectedChoice = expected;
            resumeStage = resume;
            p.stage = descend ? 115 : 116;
        };
        if (scenario == "mtp") {
            if (home != "/var/tmp/dpfm/mtp-gui/home" || !QFileInfo::exists("/picker-guest")) {
                fail("isolated USB guest required"); return;
            }
            if (service->property("busy").toBool()) return;
            auto enter = [&](const QString& name) {
                if (!remotePicker || !remotePicker->property("opened").toBool()) return;
                for (int i = 0; i < 4; ++i) {
                    auto* row = button("networkPickerRow" + QString::number(i));
                    auto* accessible = row ? QAccessible::queryAccessibleInterface(row) : nullptr;
                    if (accessible && row->isEnabled() && accessible->text(QAccessible::Name) == name) {
                        click(row); return;
                    }
                }
            };
            switch (p.stage) {
            case 1:
                if (!popup->property("opened").toBool()) return;
                for (int i = 0; i < devices.size(); ++i) {
                    if (!devices[i].toObject()["mtp"].toBool()) continue;
                    auto* item = button("cameraImport-" + QString::number(i));
                    if (item && item->isEnabled()) click(item);
                    return;
                }
                break;
            case 2:
                if (!error.isEmpty()) break;
                probePicker({}, 0, true);
                if (p.stage == 115) p.stage = 3;
                return;
            case 3: enter("DCIM");return;
            case 4: enter("Album");return;
            case 5: {
                auto* path = button("networkPickerDestinationPath");
                if (!path || path->property("text").toString() != FormatHelper().displayPath("MTP/DCIM/Album")) break;
                enter("camera.txt");return;
            }
            case 6:
                if (!button("networkPickerConfirm") || !button("networkPickerConfirm")->isEnabled()) return;
                if (!window->grabWindow().save(m_output+".network.png")) break;
                click(button("networkPickerConfirm"));return;
            case 7:
                if (remotePicker->property("visible").toBool()) return;
                if (!remotePicker->property("choice").toString().startsWith("mtp://usb-") ||
                    !QMetaObject::invokeMethod(remotePicker, "importPicked")) break;
                ++p.stage;return;
            case 8: {
                QFile downloaded(home+"/camera.txt");
                QVariant stale;
                if (!error.isEmpty() || !downloaded.open(QIODevice::ReadOnly) || downloaded.readAll()!="nested" ||
                    !QMetaObject::invokeMethod(remotePicker, "checkExpired", Q_RETURN_ARG(QVariant, stale)) ||
                    stale.toInt()!=-1) break;
                std::fprintf(stderr,"PASS: QML MTP nested picker and expired URI\n");
                p.stage=-1; finishSmoke(0);return;
            }
            default: break;
            }
            qWarning()<<"MTP stage"<<p.stage<<error<<"device count"<<devices.size();
            fail("MTP picker");return;
        }
        if (p.stage == 115 || p.stage == 116) {
            auto* item = button("networkPickerRow0");
            if (!remotePicker || !remotePicker->property("opened").toBool() ||
                !item || !item->isEnabled() || item->width() < 4) return;
            if (item->property("isDirectory").toBool() != (p.stage == 115)) return;
            click(item);
            return;
        }
        if (p.stage == 117) {
            auto* confirm = button("networkPickerConfirm");
            if (!confirm || !confirm->isEnabled()) return;
            if (!window->grabWindow().save(m_output+".network.png")) {fail("network picker frame");return;}
            click(confirm);
            return;
        }
        if (p.stage == 118) {
            if (!remotePicker || remotePicker->property("visible").toBool()) return;
            if (remotePicker->property("choice").toString() != expectedChoice) {
                fail("wrong remote picker URI");return;
            }
            pickerVerified = true;
            std::fprintf(stderr,"PASS: exact network picker URI\n");
            p.stage = resumeStage;
            return;
        }
        if (scenario=="sftp" && qEnvironmentVariableIsSet("HICS_GVFS_GUI_CASE")) {
            const bool ftpMount = qEnvironmentVariableIsSet("HICS_GVFS_FTP_PORT");
            const bool secureFtpMount = ftpMount && qEnvironmentVariableIsSet("HICS_GVFS_FTPS");
            auto* submit=root->findChild<QQuickItem*>("mountSubmit");
            auto* secret=root->findChild<QQuickItem*>("remoteSecret");
            auto* user=root->findChild<QQuickItem*>("remoteUser");
            auto* connectButton=root->findChild<QQuickItem*>("serverConnect");
            const bool challenge=service->property("mountPrompt").toInt()!=0;
            const bool busy=service->property("busy").toBool();
            const auto problem=service->property("failure").toString();
            auto press=[&](QQuickItem* item) {
                ++p.stage;
                if(!pointer(item,Qt::LeftButton)) fail("GVfs button unreachable");
            };
            // Local volumes precede GVfs rows. A fixed index can click a
            // different device, especially while the initial scan completes.
            auto openFixture = [&] {
                const auto mounts = QJsonDocument::fromJson(service->property("gvfsRows").toString().toUtf8()).array();
                const QString kind = secureFtpMount ? "FTPS" : ftpMount ? "FTP" : "SFTP";
                for (qsizetype i = 0; i < mounts.size(); ++i) {
                    const auto mount = mounts.at(i).toObject();
                    if (!mount["label"].toString().startsWith(kind + " · ")) continue;
                    auto *item = button(QString("openVolume-%1").arg(devices.size() + i));
                    static QPointer<QQuickItem> pending;
                    static quint64 frame = 0;
                    if (!item || !item->isEnabled() || item->window() != window) {
                        pending.clear();
                        return;
                    }
                    if (pending != item) {
                        pending = item;
                        frame = p.frame;
                        window->update();
                        return;
                    }
                    if (p.frame <= frame) { window->update(); return; }
                    pending.clear();
                    p.stage = 7;
                    press(item);
                    return;
                }
            };
            switch (p.stage) {
            case 1:
                if (!popup->property("opened").toBool() || busy) return;
                if (ftpMount) { openFixture(); return; }
                address->setProperty("text",QString("sftp://127.0.0.1:%1/docs/").arg(qEnvironmentVariableIntValue("HICS_SFTP_PORT")));
                ++p.stage;return;
            case 2: press(root->findChild<QQuickItem*>("systemMode"));return;
            case 3:
                if(!root->findChild<QQuickItem*>("systemMode")->property("checked").toBool()){fail("GVfs provider");return;}
                press(connectButton);return;
            case 4:
            case 6:
                if (!challenge) {
                    if (!busy) {qWarning()<<"GVfs result"<<problem;fail("missing GVfs prompt");}
                    return;
                }
                if (!secret || !secret->isVisible() || !secret->isEnabled() || !submit || !submit->isVisible()
                    || secret->property("echoMode").toInt()!=2 || !secret->property("text").toString().isEmpty()) {
                    fail("GVfs password field");return;
                }
                if (p.stage==4){
                    if(!window->grabWindow().save(m_output+".challenge.png")){fail("GVfs capture");return;}
                    secret->setProperty("text","cancel-me");
                    press(connectButton);return;
                }
                if (user && user->isVisible()) user->setProperty("text","fixture");
                secret->setProperty("text",qEnvironmentVariable("HICS_SFTP_PASSWORD"));
                if(qEnvironmentVariable("HICS_FM_UI_LANGUAGE")=="ru"){
                    ++p.stage;secret->forceActiveFocus();key(Qt::Key_Return);
                }else press(submit);
                return;
            case 5:
                if (busy || challenge || !secret->property("text").toString().isEmpty()){fail("GVfs cancel");return;}
                press(connectButton);return;
            case 7:
                if (busy&&!challenge) return;
                if (challenge || !secret->property("text").toString().isEmpty() || problem!="noBridge") {
                    qWarning()<<"GVfs final"<<problem;fail("GVfs response");return;
                }
                if(!service->property("gvfsRows").toString().contains("SFTP"))return;
                if(!window->grabWindow().save(m_output+".mounted.png")){fail("GVfs mount capture");return;}
                openFixture();return;
            case 8: case 9: case 10: {
                if (busy) return;
                const auto page=QJsonDocument::fromJson(service->property("remote").toString().toUtf8()).object();
                const auto items=page["items"].toArray();
                if (page.isEmpty() && problem.isEmpty()) return;
                const bool child=p.stage==9;
                if(!problem.isEmpty() || page["scheme"]!="gvfs" || items.size()!=1 ||
                    items[0].toObject()["label"].toString()!=(child?"read me.txt":"docs") ||
                    button("uploadLocal") || button("createRemoteFolder") || button("downloadDestination") || button("downloadRemote-0")) {
                    qWarning()<<"GVfs read-only page"<<problem<<items.size();fail("GVfs browse");return;
                }
                auto* row = button("remoteItem-0");
                if (!row) return;
                if (p.stage == 8) {
                    // The stage barrier can precede the asynchronous listing.
                    // Wait for this enabled delegate to survive a rendered frame.
                    static QPointer<QQuickItem> pendingRow;
                    static quint64 rowFrame = 0;
                    if (!row->isEnabled() || row->window() != window ||
                        row->width() < 4 || row->height() < 4) {
                        pendingRow.clear();
                        return;
                    }
                    if (pendingRow != row) {
                        pendingRow = row;
                        rowFrame = p.frame;
                        window->update();
                        return;
                    }
                    if (p.frame <= rowFrame) { window->update(); return; }
                    if (!pointer(row, Qt::LeftButton)) { fail("GVfs folder unreachable"); return; }
                    ++p.stage;
                    return;
                }
                if (child){
                    if(!window->grabWindow().save(m_output+".browse.png")){fail("GVfs listing capture");return;}
                    press(button("remoteBack"));return;
                }
                probePicker(QString("%1://127.0.0.1:%2/docs/read%20me.txt")
                    .arg(secureFtpMount ? "ftps" : ftpMount ? "ftp" : "sftp")
                    .arg(qEnvironmentVariableIntValue(ftpMount ? "HICS_GVFS_FTP_PORT" : "HICS_SFTP_PORT")), 13, !secureFtpMount);
                return;
            }
            case 13:
                remotePicker->setProperty("choice", QString());
                QMetaObject::invokeMethod(remotePicker, "open");
                ++p.stage; return;
            case 14:
                if (!remotePicker->property("opened").toBool() || !button("networkPickerRow0")) return;
                press(button("networkPickerRow0"));return;
            case 15:
                if (!button("networkPickerConfirm") || !button("networkPickerConfirm")->isEnabled()) return;
                ++p.stage;
                std::fprintf(stderr,"GVFS_TRACKER_DROP\n");std::fflush(stderr);
                return;
            case 16:
                if (!service->property("remote").toString().isEmpty()) return;
                if (!button("networkPickerConfirm") || button("networkPickerConfirm")->isEnabled() ||
                    !remotePicker->property("currentUri").toString().isEmpty() ||
                    remotePicker->property("selectionCount").toInt() != 0) { fail("stale GVfs selection"); return; }
                p.stage=11;key(Qt::Key_Escape);return;
            case 11:
                if (remotePicker->property("visible").toBool()) return;
                if (!remotePicker->property("choice").toString().isEmpty()) { fail("lost mount returned a choice"); return; }
                if (problem!="backendUnavailable" || busy || !popup->property("visible").toBool()) {
                    fail("GVfs failed to invalidate listing");return;
                }
                ++p.stage;key(Qt::Key_Escape);return;
            case 12:
                if (popup->property("visible").toBool()) return;
                if (!service->property("gvfsRows").toString().isEmpty()) {fail("GVfs stale rows");return;}
                fprintf(stderr, "%s\n", secureFtpMount ? "PASS: GVfs FTPS picker" : ftpMount ? "PASS: GVfs FTP picker" : "PASS: GVfs challenge and mount");p.stage=-1;finishSmoke(0);return;
            }
            return;
        }
        if (service->property("busy").toBool()) {
            if (scenario=="storage" && p.stage==84 &&
                qEnvironmentVariableIntValue("HICS_FM_TEST_NETWORK_PRESSURE")==1) {
                // Both connection permits are held. Cancel the waiting request
                // through the actual toolbar before operating the local device.
                click(button("serverConnect"));
                return;
            }
            if (scenario=="sftp" && p.stage==5 && !sawEarlyRows) {
                auto rows=QJsonDocument::fromJson(service->property("preliminary").toString().toUtf8()).object();
                auto* list=root->findChild<QQuickItem*>("remoteList");
                auto items=rows["items"].toArray();
                if (list && list->isVisible() && !list->isEnabled() && list->property("count").toInt()>0 &&
                    !items.isEmpty() && items[0].toObject()["label"]=="read me.txt" &&
                    items[0].toObject()["folder"].isBool() && !items[0].toObject()["folder"].toBool())
                    sawEarlyRows=window->grabWindow().save(m_output+".early.png");
                if (sawEarlyRows && qEnvironmentVariableIsSet("HICS_SFTP_LEAVE")) {
                    observation.start();
                    p.stage=99;
                    key(Qt::Key_Escape);
                    return;
                }
            }
            if (scenario=="dav" && p.stage==29 && !sawUploadRetry && service->property("notice").toString()=="uploadRetry1") {
                auto* notice=root->findChild<QQuickItem*>("remoteNotice");
                if (notice && notice->isVisible() && notice->width()>0 && notice->property("text").toString().contains("1"))
                    sawUploadRetry=window->grabWindow().save(m_output+".upload-retry.png");
            }
            if (scenario=="dav" && p.stage==21) {
                auto *rate=root->findChild<QQuickItem*>("networkTransferRate");
                if (rate && rate->isVisible() && !rate->property("text").toString().isEmpty()) {
                    if (rate->property("stalled").toBool()) {
                        if (!sawStall) sawStall=window->grabWindow().save(m_output+".slow.png");
                    } else if (!sawRate && rate->property("text").toString().contains("00:")) {
                        sawRate=window->grabWindow().save(m_output+".speed.png");
                    }
                }
            }
            if (scenario=="dav" && p.stage==21 && !sawRecovery && service->property("notice").toString()=="recovering") {
                auto* notice=root->findChild<QQuickItem*>("remoteNotice");
                if (notice && notice->isVisible() && notice->width()>0 && !notice->property("text").toString().isEmpty())
                    sawRecovery=window->grabWindow().save(m_output+".recovery.png");
            }
            return;
        }
        if (scenario=="s3") {
            const int port=qEnvironmentVariableIntValue("HICS_S3_PORT");
            if (port<1024 || port>65535) {fail("isolated S3 port");return;}
            const auto listing=QJsonDocument::fromJson(service->property("remote").toString().toUtf8()).object();
            const auto rows=listing["items"].toArray();
            if (p.stage>=3 && p.stage<=7 && (!error.isEmpty() || !button("objectStorageBanner") ||
                (p.stage!=5 && !button("uploadLocal")) || button("createRemoteFolder") || button("copyRemote-0"))) {
                qWarning()<<error;fail("S3 capabilities");return;
            }
            switch (p.stage) {
            case 2:
                if (!popup->property("opened").toBool()) return;
                if (!button("remoteUser") || !button("remoteSecret")) {fail("S3 credentials");return;}
                button("remoteUser")->setProperty("text","fixture");
                button("remoteSecret")->setProperty("text",qEnvironmentVariable("HICS_S3_FIXTURE"));
                p.stage=19;click(button("rememberPassword"));return;
            case 20:
                if (!button("rememberPassword")->property("checked").toBool()) {fail("S3 keyring opt-in");return;}
                p.stage=2;click(button("serverConnect"));return;
            case 3: {
                const auto caps=listing["caps"].toObject();
                if (rows.size()!=10000 || rows.last().toObject()["label"]!="key-09998" ||
                    caps["watch"]!=false || caps["rename"]!=false || caps["xattr"]!=false ||
                    !window->grabWindow().save(m_output+".objects.png")) {fail("S3 paging or caps");return;}
                probePicker(QString("s3://127.0.0.1:%1/fixture/docs/test.txt").arg(port), 4);
                return;
            }
            case 4:
                if (rows.size()!=1 || rows.first().toObject()["label"]!="test.txt") {fail("S3 prefix");return;}
                click(button("remoteItem-0"));return;
            case 5:
                if (!service->property("preview").toString().contains("hello")) {fail("S3 preview");return;}
                click(button("remoteBack"));return;
            case 6: click(button("downloadRemote-0"));return;
            case 7:
                if (service->property("notice").toString()!="download") {fail("S3 download");return;}
                p.stage=29;click(button("renameObject-0"));return;
            case 30:
                if (!button("remoteName") || !button("objectStorageBanner") || button("remoteNotice") ||
                    !window->grabWindow().save(m_output+".s3-rename.png")) {fail("S3 warning");return;}
                button("remoteName")->setProperty("text",QStringLiteral("new name.txt"));
                click(button("remoteConfirm"));return;
            case 31:
                if (qEnvironmentVariableIsSet("HICS_S3_VERSIONED")) {
                    if (!error.isEmpty() || rows.size()!=1 || rows.first().toObject()["label"]!="new name.txt" ||
                        service->property("notice").toString()!="renamed") {qWarning()<<error;fail("S3 rename");return;}
                } else if (error!="s3Version") {qWarning()<<error;fail("unversioned object");return;}
                ++p.stage;return;
            case 32: click(button("uploadLocal"));return;
            case 33:
                if (!button("remoteName") || button("remoteName")->property("text").toString()!="a.txt" ||
                    !window->grabWindow().save(m_output+".s3-upload.png")) {fail("S3 upload source");return;}
                click(button("remoteConfirm"));return;
            case 34:
                if (!error.isEmpty() || rows.size()!=2 || rows.first().toObject()["label"]!="a.txt" ||
                    service->property("notice").toString()!="created") {qWarning()<<error;fail("S3 multipart");return;}
                p.stage=7;click(button("remoteLeave"));return;
            case 8:
                if (!button("remoteSecret") || !button("remoteSecret")->property("text").toString().isEmpty()) {fail("S3 password retained");return;}
                click(button("serverConnect"));return;
            case 9:
                if (!error.isEmpty() || rows.size()!=10000) {fail("S3 saved credentials");return;}
                click(button("remoteLeave"));return;
            case 10: click(button("forgetPassword"));return;
            case 11:
                if (service->property("notice").toString()!="forgotten") {fail("S3 forget");return;}
                click(button("serverConnect"));return;
            case 12:
                if (error!="notSaved") {fail("S3 stale keyring entry");return;}
                p.stage=-1;std::fprintf(stderr,"PASS: S3 browse and read\n");finishSmoke(0);return;
            }
            return;
        }
        if (scenario=="nfs") {
            auto* command=button("nfsCommand");
            const auto text=command ? command->property("text").toString() : QString();
            switch (p.stage) {
            case 1:
                if (!popup->property("opened").toBool()) return;
                address->setProperty("text","nfs://nas.example/Work%20Files");
                ++p.stage;return;
            case 2: click(button("serverConnect"));return;
            case 3:
                if (!error.isEmpty() || !text.contains("nas.example:/Work Files") || text.contains(" -o ") || text.contains("sudo")) {fail("NFS default");return;}
                click(button("nfsOptions"));return;
            case 4:
                if (!text.contains("vers=4.2") || !text.contains("nconnect=4") || !text.contains("actimeo=30") ||
                    !window->grabWindow().save(m_output+".nfs.png")) {fail("NFS options");return;}
                click(button("nfsCopy"));return;
            case 5:
                if (text.isEmpty() || QGuiApplication::clipboard()->text()!=text) {fail("NFS clipboard");return;}
                click(button("nfsOptions"));return;
            case 6:
                if (!text.contains("nas.example:/Work Files") || text.contains(" -o ")) {fail("NFS reset");return;}
                address->setProperty("text","nfs://nas.example/other");
                ++p.stage;return;
            case 7:
                if (command) {fail("stale NFS command");return;}
                fprintf(stderr,"PASS: NFS mount plan\n");p.stage=-1;finishSmoke(0);return;
            }
            return;
        }
        if (scenario=="sftp") {
            const int port=qEnvironmentVariableIntValue("HICS_SFTP_PORT");
            if (port<1024 || port>65535) {fail("isolated SFTP port");return;}
            switch (p.stage) {
            case 1:
                if (!popup->property("opened").toBool()) return;
                address->setProperty("text",QString("sftp://127.0.0.1:%1/docs/").arg(port));
                ++p.stage;return;
            case 2:
                if (!button("sshAgent") || !button("sshAgent")->property("checked").toBool() ||
                    button("remoteSecret") || !window->grabWindow().save(m_output+".agent.png")) {fail("agent default");return;}
                click(button("sshAgent"));return;
            case 3:
                if (!button("remoteUser") || !button("remoteSecret")) {fail("manual password mode");return;}
                button("remoteUser")->setProperty("text","fixture");
                button("remoteSecret")->setProperty("text",qEnvironmentVariable("HICS_SFTP_PASSWORD"));
                click(button("serverConnect"));return;
            case 4:
                if (!button("ftpsDigest") || button("ftpsDigest")->property("text")!=qEnvironmentVariable("HICS_SFTP_DIGEST") ||
                    !button("ftpsAccept") || !button("remoteSecret") || !button("remoteSecret")->property("text").toString().isEmpty() ||
                    !window->grabWindow().save(m_output+".first.png")) {qWarning()<<error;fail("SSH trust challenge");return;}
                button("remoteSecret")->setProperty("text",qEnvironmentVariable("HICS_SFTP_PASSWORD"));
                p.folderFrame=p.frame;
                p.folderOpen.start();
                click(button("ftpsAccept"));return;
            case 5: {
                auto listing=QJsonDocument::fromJson(service->property("remote").toString().toUtf8()).object();
                if (!sawEarlyRows || !service->property("preliminary").toString().isEmpty() || !error.isEmpty() || listing["items"].toArray().isEmpty() || !button("remoteQuota") ||
                    listing["available"]!="81920" || listing["used"]!="286720" || button("ftpsAccept") ||
                    !window->grabWindow().save(m_output+".quota.png")) {qWarning()<<error;fail("SFTP listing and space");return;}
                if (!pickerVerified) {
                    probePicker(QString("sftp://127.0.0.1:%1/docs/read%20me.txt").arg(port), 5);
                    return;
                }
                if (!button("mountRemote-0") || !service->property("bridgePath").toString().isEmpty()) {fail("SFTP explicit mount");return;}
                click(button("mountRemote-0"));return;
            }
            case 6: {
                const auto path=service->property("bridgePath").toString();
                if (path.isEmpty()) {
                    if (error!="bridgeUnavailable" || !button("remoteItem-0")) {fail("SFTP bridge fallback");return;}
                } else if (!error.isEmpty() || !QFileInfo(path).isAbsolute()) {fail("SFTP bridge path");return;}
                if (!window->grabWindow().save(m_output+".bridge.png")) {fail("SFTP bridge snapshot");return;}
                p.stage=-1;std::fprintf(stderr,"PASS: SFTP trust and quota\n");finishSmoke(0);return;
            }
            }
            return;
        }
        if (scenario=="ftp" || scenario=="smb") {
            const bool ftp=scenario=="ftp";
            static bool trusted=false;
            const bool tls=qEnvironmentVariableIsSet("HICS_TEST_FTPS");
            const int port=qEnvironmentVariableIntValue("HICS_PROTOCOL_PORT");
            if (port<1024 || port>65535) {fail("private protocol fixture");return;}
            const auto listing=QJsonDocument::fromJson(service->property("remote").toString().toUtf8()).object();
            const auto rows=listing["items"].toArray();
            switch (p.stage) {
            case 1:
                if (!popup->property("opened").toBool()) return;
                address->setProperty("text",QString(tls?"ftps://127.0.0.1:%1/":ftp?"ftp://127.0.0.1:%1/":"smb://127.0.0.1:%1/files/").arg(port));
                ++p.stage;return;
            case 2:
                if (tls && qEnvironmentVariableIsSet("HICS_TEST_IMPLICIT")) {
                    if (!button("implicitMode")) {fail("implicit FTPS control");return;}
                    if (!button("implicitMode")->property("checked").toBool()) {
                        p.stage=1;click(button("implicitMode"));return;
                    }
                }
                if (!button("remoteUser") || !button("remoteSecret")) {fail("protocol login");return;}
                button("remoteUser")->setProperty("text",ftp?"anonymous":"nobody");
                button("remoteSecret")->setProperty("text",qEnvironmentVariable("HICS_PROTOCOL_FIXTURE"));
                if (tls && button("ftpWarning")) {fail("spurious FTP warning");return;}
                if (ftp && !tls && (!button("ftpWarning") || !window->grabWindow().save(m_output+".ftp-warning.png"))) {
                    fail("plaintext warning");return;
                }
                click(button("serverConnect"));return;
            case 3:
                if (tls && error.startsWith("certificate:")) {
                    if (trusted || !button("ftpsDigest") || !button("ftpsAccept") ||
                        button("ftpsDigest")->property("text").toString().remove('\n')!=qEnvironmentVariable("HICS_TEST_DIGEST") ||
                        !window->grabWindow().save(m_output+".certificate.png")) {fail("certificate fingerprint");return;}
                    trusted=true;
                    button("remoteSecret")->setProperty("text",qEnvironmentVariable("HICS_PROTOCOL_FIXTURE"));
                    p.stage=2;click(button("ftpsAccept"));return;
                }
                if (qEnvironmentVariableIsSet("HICS_TEST_REFUSAL")) {
                    if (error!=(tls?"ftpTls":"unsupported") || !rows.isEmpty() || !button("storageError") ||
                        !window->grabWindow().save(m_output+".refusal.png")) {qWarning()<<error;fail("protocol rejection");return;}
                    p.stage=-1;std::fprintf(stderr,"PASS: protocol transfer rejected\n");finishSmoke(0);return;
                }
                if (qEnvironmentVariableIsSet("HICS_SMB_RESTART")) {
                    if (!error.isEmpty() || listing["recovery"]!="reconciled" || rows.size()!=1 ||
                        rows.first().toObject()["label"]!="test.txt" || !button("smbRecoveryStatus") ||
                        !window->grabWindow().save(m_output+".restart.png")) {qWarning()<<error<<listing["recovery"];fail("SMB restart");return;}
                    p.stage=16;return;
                }
                if (!error.isEmpty() || rows.size()!=1 || rows.first().toObject()["label"]!="test.txt") {
                    qWarning()<<"protocol list"<<error<<rows.size();fail("protocol listing");return;
                }
                if (!button("remoteItem-0") || button("remoteItem-0")->width()<4 ||
                    !button("downloadRemote-0") || button("downloadRemote-0")->width()<4) return;
                if (!pickerVerified) {
                    probePicker(QString(tls ? "ftps://127.0.0.1:%1/test.txt" :
                        ftp ? "ftp://127.0.0.1:%1/test.txt" : "smb://127.0.0.1:%1/files/test.txt").arg(port), 3);
                    return;
                }
                if (ftp) {
                    if (listing["skipped"].toInt()!=1 || !button("remoteQuota")) {fail("listing skip count");return;}
                    click(button("uploadLocal"));return;
                }
                if (!button("uploadLocal")) {fail("SMB upload missing");return;}
                click(button("downloadRemote-0"));return;
            case 4:
                if (ftp) {click(button("remoteConfirm"));return;}
                if (error!="locked" || !button("storageError")) {qWarning()<<error;fail("SMB lock");return;}
                if (!window->grabWindow().save(m_output+".locked.png")) {fail("lock frame");return;}
                p.stage=10;return;
            case 5:
                if (error!="ftpInterrupted" || !button("storageError") || !window->grabWindow().save(m_output+".interrupted.png")) {
                    qWarning()<<error;fail("STOR refusal");return;
                }
                if (!button("remoteConfirm")) {fail("manual restart missing");return;}
                click(button("remoteConfirm"));return;
            case 6:
                if (!error.isEmpty() || rows.size()!=2 || service->property("notice").toString()!="created") {qWarning()<<error;fail("fresh FTP upload");return;}
                if (!button("remoteItem-1") || button("remoteItem-1")->width()<4 ||
                    !button("downloadRemote-1") || button("downloadRemote-1")->width()<4) return;
                p.stage=10;click(button("downloadRemote-1"));return;
            case 10:
                if (!QFileInfo::exists(m_output+".released")) return;
                click(button("downloadRemote-0"));return;
            case 11:
                if (!error.isEmpty() || service->property("notice").toString()!="download") {qWarning()<<error;fail("protocol download");return;}
                if (!window->grabWindow().save(m_output+".received.png")) {fail("download frame");return;}
                if (!ftp) {click(button("uploadLocal"));return;}
                p.stage=16;return;
            case 12:
                click(button("remoteConfirm"));return;
            case 13:
                if (!error.isEmpty() || rows.size()!=2) {qWarning()<<error;fail("SMB upload");return;}
                click(button("createRemoteFolder"));return;
            case 14:
                if (!button("remoteName")) {fail("SMB folder input");return;}
                button("remoteName")->setProperty("text","bad:name");
                p.stage=80;click(button("remoteConfirm"));return;
            case 81:
                if (error!="invalidName" || !button("storageError") || !button("remoteName") ||
                    button("remoteName")->property("text").toString()!="bad:name" ||
                    !window->grabWindow().save(m_output+".invalid-name.png")) {fail("SMB invalid name");return;}
                p.stage=14;
                button("remoteName")->setProperty("text","folder");
                click(button("remoteConfirm"));return;
            case 15:
                if (!error.isEmpty() || rows.size()!=3 || !window->grabWindow().save(m_output+".written.png")) {
                    qWarning()<<error;fail("SMB folder");return;
                }
                if (listing["caps"].toObject()["caseSensitive"]!=false || button("deleteRemote-0") ||
                    rows.at(2).toObject()["label"]!="test.txt") {fail("SMB capabilities");return;}
                p.stage=16;click(button("replaceRemote-2"));return;
            case 17:
                if (!button("remoteCancelChange") || !button("remoteCancelChange")->hasActiveFocus()) {qWarning()<<error;fail("SMB safe focus");return;}
                click(button("remoteCancelChange"));return;
            case 18:
                click(button("replaceRemote-2"));return;
            case 19:
                if (!window->grabWindow().save(m_output+".replace.png")) {fail("SMB replace frame");return;}
                click(button("remoteApplyChange"));return;
            case 20:
                if (qEnvironmentVariableIsSet("HICS_SMB_INTERRUPT") && !QFileInfo::exists(m_output+".restored.png")) {
                    if (error!="smbRestored" || !button("storageError") ||
                        !window->grabWindow().save(m_output+".restored.png")) {qWarning()<<error;fail("SMB recovery");return;}
                    p.stage=18;return;
                }
                if (!error.isEmpty() || rows.size()!=3 || service->property("notice").toString()!="replaced") {qWarning()<<error;fail("SMB replace");return;}
                click(button("deleteRemote-2"));return;
            case 21:
                if (!button("remoteApplyChange") || !window->grabWindow().save(m_output+".delete.png")) {qWarning()<<error;fail("SMB delete prompt");return;}
                ++p.stage;return;
            case 22:
                if (!QFileInfo::exists(m_output+".swapped")) return;
                click(button("remoteApplyChange"));return;
            case 23:
                if (error!="changed" || !button("storageError") || !window->grabWindow().save(m_output+".stale.png")) {qWarning()<<error;fail("SMB stale confirmation");return;}
                click(button("deleteRemote-2"));return;
            case 24:
                if (!button("remoteCancelChange") || !button("remoteCancelChange")->hasActiveFocus()) {qWarning()<<error;fail("SMB delete focus");return;}
                click(button("remoteApplyChange"));return;
            case 25:
                if (!error.isEmpty() || rows.size()!=2 || service->property("notice").toString()!="deleted") {qWarning()<<error;fail("SMB delete");return;}
                p.stage=16;return;
            case 16:
                p.stage=-1;std::fprintf(stderr,"PASS: protocol transfer\n");finishSmoke(0);return;
            }
            return;
        }
        if (scenario=="dav") {
            const int port=qEnvironmentVariableIntValue("HICS_DAV_TEST_PORT");
            if (port<1024 || port>65535) { fail("loopback fixture"); return; }
            auto *user = root->findChild<QQuickItem*>("remoteUser");
            auto *secret = root->findChild<QQuickItem*>("remoteSecret");
            const auto listing=QJsonDocument::fromJson(service->property("remote").toString().toUtf8()).object();
            auto rows=listing["items"].toArray();
            auto *first=button("remoteItem-0");
            if (!user || !secret) { fail("login controls"); return; }
            if (p.stage>=4 && p.stage!=37 && p.stage!=22 && p.stage!=23 && p.stage!=60 && p.stage!=14 && p.stage!=71 && p.stage!=76 && p.stage!=85 && p.stage!=93 && p.stage!=95 && !error.isEmpty()) { qWarning()<<"remote error"<<error; fail("DAV error"); return; }
            const bool chooseFile = qEnvironmentVariableIntValue("HICS_DAV_PICKER") == 1;
            const auto uploadLabel = chooseFile ? QStringLiteral("b.txt") : QStringLiteral("a.txt");
            switch(p.stage) {
            case 1:
                if (!popup->property("opened").toBool()) return;
                address->setProperty("text",QString("davs://127.0.0.1:%1/docs/").arg(port));
                ++p.stage;return;
            case 2:
                if (!user->isVisible() || !secret->isVisible()) { fail("login fields hidden");return; }
                p.stage=64;click(button("serverConnect"));return;
            case 65:
                if (!button("storageError") || !button("anonymousAccess")) {fail("implicit anonymous connection");return;}
                user->setProperty("text","fixture");
                p.stage=2;click(button("serverConnect"));return;
            case 3:
                if (!button("storageError") || !button("storageError")->property("text").toString().contains("HTTP 401") ||
                    !window->grabWindow().save(m_output+".protocol.png")) {fail("DAV protocol cause");return;}
                if (error!="signIn") {qWarning()<<"auth outcome"<<error;fail("DAV denied");return;}
                p.stage=59; click(button("rememberPassword"));return;
            case 60:
                p.stage=66;click(button("savePlace"));return;
            case 67:
                if (!button("savedPlace-0")) {fail("missing saved place");return;}
                secret->setProperty("text","sample-only-42");
                p.stage=3;
                click(button("serverConnect"));return;
            case 4:
                if (rows.size()!=1 || rows.first().toObject()["label"]!="Notes" || !secret->property("text").toString().isEmpty()) {
                    fail("DAV root");return;
                }
                if (!first || first->width()<4 || first->height()<4) return;
                if (!chooseFile) { click(first);return; }
                probePicker(QString("davs://127.0.0.1:%1/docs/Notes/read%20me.txt").arg(port), 5, true);
                return;
            case 5:
                if (rows.size()!=1 || rows.first().toObject()["label"]!="read me.txt") {fail("DAV child");return;}
                if (!first || first->width()<4 || first->height()<4) return;
                if (!button("remoteQuota") || button("remoteQuota")->property("text").toString().count(QChar(0x2248))!=2) {fail("DAV quota");return;}
                if (!window->grabWindow().save(m_output+".dav.png")) {fail("DAV capture");return;}
                click(first);return;
            case 6:
                if (QJsonDocument::fromJson(service->property("preview").toString().toUtf8()).object()["preview"]!="Hello from WebDAV") {
                    fail("DAV preview");return;
                }
                if (!window->grabWindow().save(m_output+".preview.png")) {fail("preview capture");return;}
                click(button("remoteBack"));return;
            case 7: p.stage=92;click(button("downloadRemote-0"));return;
            case 93:
                if (!service->property("waiting").toBool() || !button("discardTransfer")) {fail("missing pending transfer");return;}
                click(button("discardTransfer"));return;
            case 94:
                if (service->property("waiting").toBool() || button("retryTransfer")) {fail("waiting after cancellation");return;}
                click(button("downloadRemote-0"));return;
            case 95:
                if (!service->property("waiting").toBool() || !button("transferWaiting") || !button("retryTransfer") ||
                    !window->grabWindow().save(m_output+".waiting.png")) {fail("missing retry");return;}
                if (qEnvironmentVariableIntValue("HICS_FM_DAV_RESTART_FIRST")) {
                    button("retryTransfer")->forceActiveFocus();
                    p.stage=21;key(Qt::Key_Space);return;
                }
                p.stage=20;click(button("retryTransfer"));return;
            case 21:
                if (!sawRate || !sawStall || !sawRecovery || !service->property("transferRate").toString().isEmpty() || service->property("notice").toString()!="download"){fail("download failed");return;}
                click(button("downloadRemote-0"));return;
            case 22:
                if (error!="exists"){fail("download overwrote existing file");return;}
                click(button("copyRemote-0"));return;
            case 23:
                if (!button("remoteName")) {fail("copy name editor");return;}
                button("remoteName")->setProperty("text","remote-copy.txt");
                click(button("remoteConfirm"));return;
            case 24:
                if (rows.size()!=2 || rows.at(1).toObject()["label"]!="remote-copy.txt"){fail("server copy");return;}
                click(button("createRemoteFolder"));return;
            case 25:
                if (!button("remoteName")) {fail("folder name editor");return;}
                button("remoteName")->setProperty("text","folder");
                ++p.stage;return;
            case 26:click(button("remoteConfirm"));return;
            case 27:
                if (rows.size()!=3 || !rows.first().toObject()["folder"].toBool()){fail("server mkdir");return;}
                if (!window->grabWindow().save(m_output+".writes.png")) {fail("write frame");return;}
                if (!chooseFile) { click(button("uploadLocal")); return; }
                click(button("chooseUploadFile"));
                if (p.stage == 28) p.stage = 110;
                return;
            case 110: {
                auto* picker = popup->findChild<QObject*>("uploadPicker");
                if (!picker || !picker->property("opened").toBool() || !picker->property("settled").toBool()) return;
                auto* row = button("uploadPickerRow1");
                if (!row || !row->isEnabled() || row->width() <= 0) { window->update(); return; }
                click(row); return;
            }
            case 111:
                if (!window->grabWindow().save(m_output+".picker.png")) {fail("picker frame");return;}
                click(button("uploadPickerConfirm"));return;
            case 112:
                if (button("uploadPickerConfirm") || !button("remoteName") || !button("remoteName")->hasActiveFocus()) return;
                if (model->property("selectedCount").toInt()!=1) {fail("DAV panel selection");return;}
                p.stage=28;
                return;
            case 28:
                if (!button("remoteName") || button("remoteName")->property("text").toString()!=uploadLabel) {fail("upload selection");return;}
                click(button("remoteConfirm"));return;
            case 29:
                if (!sawUploadRetry || rows.size()!=4 || rows.at(1).toObject()["label"]!=uploadLabel){fail("published upload");return;}
                if (!button("replaceRemote-3") || button("deleteRemote-0")) {fail("guarded file actions");return;}
                click(button("replaceRemote-3"));return;
            case 30:
                if (!button("remoteCancelChange") || !button("remoteCancelChange")->hasActiveFocus()) {fail("safe focus");return;}
                click(button("remoteCancelChange"));return;
            case 31: click(button("replaceRemote-3"));return;
            case 32:
                if (!window->grabWindow().save(m_output+".replace.png")) {fail("replace frame");return;}
                click(button("remoteApplyChange"));return;
            case 33:
                if (service->property("notice").toString()!="replaced") {fail("replace file");return;}
                click(button("deleteRemote-3"));return;
            case 34:
                if (!window->grabWindow().save(m_output+".delete.png")) {fail("delete frame");return;}
                click(button("remoteApplyChange"));return;
            case 35:
                if (service->property("notice").toString()!="deleted" || rows.size()!=3) {fail("delete file");return;}
                click(button("deleteRemote-2"));return;
            case 36:click(button("remoteApplyChange"));return;
            case 37:
                if (error!=(qEnvironmentVariableIntValue("HICS_FM_DAV_RESTART_FIRST") ? "locked" : "changed") || rows.size()!=3) {fail("refused deletion");return;}
                if (!window->grabWindow().save(m_output+".refused.png")) {fail("failure capture");return;}
                p.stage=7;click(button("remoteBack"));return;
            case 8:
                if (listing["back"].toBool() || rows.size()!=1 || rows.first().toObject()["label"]!="Notes"){fail("DAV parent");return;}
                click(button("remoteLeave"));return;
            case 9:
                if (!service->property("remote").toString().isEmpty() || !service->property("preview").toString().isEmpty()) {fail("session not closed");return;}
                click(button("serverConnect"));return;
            case 10:
                if (rows.size()!=1){fail("keyring sign-in");return;}
                click(button("remoteLeave"));return;
            case 11:click(button("forgetPassword"));return;
            case 12:
                if (service->property("notice").toString()!="forgotten"){fail("forget");return;}
                p.stage=13;click(button("serverConnect"));return;
            case 14:
                if (error!="notSaved"){fail("password still stored");return;}
                p.stage=70;click(button("savedPlace-0"));return;
            case 71:
                secret->setProperty("text","sample-only-42");
                p.stage=75;click(button("serverConnect"));return;
            case 76:
                if (error!="connection" || !button("savedPlace-0") || !button("lastListing-0") ||
                    !window->grabWindow().save(m_output+".down.png")) {fail("offline place");return;}
                click(button("lastListing-0"));return;
            case 77:
                if (!listing["offline"].toBool() || rows.size()!=1 || !button("offlineBanner") ||
                    button("uploadLocal") || button("createRemoteFolder") || button("downloadRemote-0") ||
                    !window->grabWindow().save(m_output+".offline.png")) {fail("offline listing");return;}
                if (!first || !first->isEnabled()) {fail("offline cached folder missing");return;}
                p.stage=81;click(first);return;
            case 82:
                if (!listing["offline"].toBool() || !listing["back"].toBool() || rows.isEmpty() ||
                    button("downloadRemote-0") || button("copyRemote-0") || button("uploadLocal") ||
                    !window->grabWindow().save(m_output+".cached-child.png")) {fail("offline child");return;}
                click(button("remoteBack"));return;
            case 83:
                if (listing["back"].toBool() || !button("offlineBanner")) {fail("offline parent");return;}
                if (!QMetaObject::invokeMethod(service,"transfer",Qt::DirectConnection,
                    Q_ARG(QString,QString("folder")), Q_ARG(qint32,-1), Q_ARG(QString,QString()), Q_ARG(QString,QString("no-write")))) {
                    fail("offline guard invocation");return;
                }
                p.stage=85;return;
            case 85:
                if (error!="backendUnavailable" || service->property("busy").toBool()) {fail("offline write accepted");return;}
                p.stage=77;click(button("remoteLeave"));return;
            case 78: click(button("removePlace-0"));return;
            case 79:
                if (button("savedPlace-0") || !service->property("places").toString().contains("[]")) {fail("remove saved place");return;}
                p.stage=-1; std::fprintf(stderr,"PASS: local DAV\n"); finishSmoke(0);return;
            }
            return;
        }
        if (!qEnvironmentVariable("DBUS_SYSTEM_BUS_ADDRESS").startsWith("unix:path=" + QFileInfo(home).absolutePath() + "/mock-bus")) {
            fail("private device bus required"); return;
        }
        // A private UDisks bus does not hide the host mount namespace.
        // Keep every block device in scope, excluding mountinfo and the later MTP fixture.
        QJsonArray volumes;
        for (const auto &device : devices) {
            if (!device.toObject().contains("fuse") && !device.toObject()["mtp"].toBool()) volumes.append(device);
        }
        // The probe clicks indexed controls. Never target a host mount.
        const bool clicksVolume = p.stage==85 || p.stage==20 || p.stage==21 || p.stage==22
            || p.stage==5 || p.stage==6 || p.stage==7;
        if (clicksVolume && volumes.size()!=1) { fail("missing test volume"); return; }
        if (!volumes.isEmpty() && (devices.first() != volumes.first()
            || volumes.first().toObject()["id"].toString() != "/org/freedesktop/UDisks2/block_devices/test")) {
            fail("unexpected device at volume control"); return;
        }
        switch (p.stage) {
        case 1: {
            if (!popup->property("opened").toBool()) return;
            if (volumes.size()!=1 || !volumes.at(0).toObject()["removable"].toBool()
                || volumes.at(0).toObject()["totalBytes"].toString()!="4000000000"
                || volumes.at(0).toObject()["label"].toString()!="Test volume") {
                qWarning() << error << volumes.size(); fail("volume list"); return;
            }
            if (!address->isVisible() || !address->isEnabled()) return;
            address->forceActiveFocus();
            if (!address->hasActiveFocus()) { fail("storage address focus"); return; }
            QInputMethodEvent input;
            input.setCommitString("file:///invalid");
            QCoreApplication::sendEvent(window, &input);
            key(Qt::Key_Return); ++p.stage; return;
        }
        case 2:
            if (error!="invalid") { fail("invalid protocol"); return; }
            if (qEnvironmentVariable("GIO_USE_VFS")!="local") { fail("isolated GIO required"); return; }
            address->setProperty("text","smb://guest:fixture-secret-check@example.invalid/share");
            p.stage=15; click(button("serverConnect")); return;
        case 16:
            if (error!="invalid") { fail("embedded credentials"); return; }
            address->setProperty("text","sftp://example.invalid/share/");
            p.stage=83; return;
        case 83: {
            const bool forced=qEnvironmentVariableIsSet("HICS_TEST_NO_SFTP");
            auto *system=button("systemMode");
            if (!system || !system->property("checked").toBool() || system->isEnabled()==forced ||
                button("remoteSecret") || !window->grabWindow().save(m_output+".route.png")) {
                fail("SFTP provider routing");return;
            }
            click(button("serverConnect"));return;
        }
        case 85:
            if (qEnvironmentVariableIntValue("HICS_FM_TEST_NETWORK_PRESSURE")!=1 ||
                !error.isEmpty() || !popup->property("opened").toBool()) {
                fail("cancel under network pressure"); return;
            }
            std::fprintf(stderr,"PASS cancelled queued server connection\n");
            p.stage=20; click(button("openVolume-0")); return;
        case 84:
            if (error!="unsupported") {fail("SFTP missing system provider");return;}
            key(Qt::Key_Escape); p.stage=17; return;
        case 17:
            if (popup->property("visible").toBool()) return;
            key(Qt::Key_L, Qt::ControlModifier); ++p.stage; return;
        case 18: {
            QInputMethodEvent input;
            input.setCommitString("smb://example.invalid/share");
            QCoreApplication::sendEvent(window, &input);
            key(Qt::Key_Return); ++p.stage; return;
        }
        case 19: {
            if (!popup->property("opened").toBool()) return;
            if (address->property("text").toString()!="smb://example.invalid/share") {
                fail("address handoff"); return;
            }
            if (!address->isVisible() || !address->isEnabled()) return;
            static int handoffTabs = 0;
            if (!address->hasActiveFocus()) {
                if (++handoffTabs > 16) { fail("address handoff"); return; }
                key(Qt::Key_Tab); return;
            }
            handoffTabs = 0;
            p.stage=81; click(button("systemMode")); return;
        }
        case 82:
            if (!button("systemMode") || !button("systemMode")->property("checked").toBool()) {fail("GVfs selection");return;}
            address->forceActiveFocus();
            key(Qt::Key_Return); p.stage=20; return;
        case 20:
            if (error!="unsupported") { fail("missing provider"); return; }
            click(button("openVolume-0")); return;
        case 21: // UDisks2.Error.NotAuthorized
        case 22: // DBus.Error.AccessDenied
            if (error!="denied" || model->property("location").toString()!=home ||
                !volumes.first().toObject()["uri"].toString().isEmpty() ||
                !popup->property("opened").toBool()) { fail("denied mount"); return; }
            if (p.stage==22) p.stage=2;
            click(button("openVolume-0")); return;
        case 3:
            if (popup->property("visible").toBool() || model->property("location").toString()!=home+"/Volume") return;
            if (model->property("count").toInt()!=1) { fail("mount target"); return; }
            click(root->findChild<QQuickItem*>("homeButton")); return;
        case 4:
            if (model->property("location").toString()!=home) return;
            click(sidebar->findChild<QQuickItem*>("storageButton")); return;
        case 5:
            if (!popup->property("opened").toBool()) return;
            if (volumes.size()!=1 || volumes.first().toObject()["freeBytes"].toString().isEmpty()
                || volumes.first().toObject()["freeBytes"].toString().toULongLong()
                    > volumes.first().toObject()["totalBytes"].toString().toULongLong()
                || !button("volumeDetails-0") || !button("volumeDetails-0")->isVisible()
                || button("volumeDetails-0")->property("truncated").toBool()) {
                fail("volume details missing"); return;
            }
            click(button("unmountVolume-0")); return;
        case 6:
            if (!service->property("holders").toString().split(", ").contains(qEnvironmentVariable("HICS_FM_TEST_HOLDER_PID"))) {
                fail("missing volume holder"); return;
            }
            if (error!="busy" || !window->grabWindow().save(m_output+".busy.png")) { fail("busy drive"); return; }
            click(button("unmountVolume-0")); return;
        case 7:
            if (!error.isEmpty() || volumes.size()!=1 || !volumes.first().toObject()["uri"].toString().isEmpty()) { fail("unmount"); return; }
            if (!pointer(button("openVolume-0"), Qt::RightButton)) { fail("volume context"); return; }
            ++p.stage; return;
        case 8: {
            auto *release = button("volumeMenuRelease-0");
            if (!release || !release->property("menuReady").toBool()) return;
            if (!release->property("selectedForAction").toBool()) key(Qt::Key_Down);
            ++p.stage; return;
        }
        case 9: {
            auto *release = button("volumeMenuRelease-0");
            if (!release) { fail("volume menu closed"); return; }
            if (!release->property("selectedForAction").toBool()) key(Qt::Key_Down);
            ++p.stage; return;
        }
        case 10: {
            auto *release = button("volumeMenuRelease-0");
            if (!release || !release->property("selectedForAction").toBool()) { fail("eject selection"); return; }
            if (!window->grabWindow().save(m_output+".eject.png")) { fail("eject screenshot"); return; }
            key(Qt::Key_Return); ++p.stage; return;
        }
        case 11:
            if (!error.isEmpty() || !volumes.isEmpty()) { fail("drive eject"); return; }
            popup->setProperty("captured",QStringLiteral("[{},{},{}]"));
            // Layout probe only. USB transport and cancellation run in the isolated guest.
            service->setProperty("devices",QStringLiteral(R"([{"label":"MTP · Camera","network":true,"mtp":true,"uri":"mtp://[usb:001,002]/","id":"0"}])"));
            ++p.stage;return;
        case 12:
            if (!button("cameraSend-0")) { fail("MTP export button");return; }
            service->setProperty("notice",QStringLiteral("sending:2:3"));
            p.stage=195;return;
        case 195:
            if (!button("remoteNotice") || !button("remoteNotice")->property("text").toString().contains("3") ||
                !window->grabWindow().save(m_output+".sending.png")) {fail("MTP send progress");return;}
            service->setProperty("notice",QString());
            popup->setProperty("captured",QStringLiteral("[]"));
            p.stage=196;return;
        case 196:
            p.stage=12;
            if (!button("cameraImport-0") || !window->grabWindow().save(m_output+".camera.png")) {fail("MTP import button");return;}
            service->setProperty("remote",QStringLiteral(R"({"scheme":"mtp","caps":{"deviceMove":false,"readOnly":true},"items":[{"label":"DCIM","folder":true},{"label":"IMG_0123.jpg","folder":false,"guarded":false}],"back":false})"));
            service->setProperty("notice",QStringLiteral("import:524288:1048576"));
            ++p.stage;return;
        case 13:
            if (button("downloadRemote-0") || !button("downloadRemote-1") || button("copyRemote-1") || !button("remoteQuota") ||
                !window->grabWindow().save(m_output+".import.png")) {fail("MTP import layout");return;}
            service->setProperty("notice",QString());
            service->setProperty("remote",QStringLiteral(R"({"scheme":"mtp","items":[{"label":"one.txt","folder":false},{"label":"Camera.jpg","folder":false,"photoDay":"2026-01-05"}],"back":false})"));
            service->setProperty("notice",QStringLiteral("photos:1:2"));
            p.stage=96;return;
        case 96:
            if (!button("importJpeg") || !button("remoteNotice") ||
                !button("remoteNotice")->property("text").toString().contains("2") ||
                !window->grabWindow().save(m_output+".photos.png")) {fail("MTP object progress");return;}
            if (!button("importPhotoDays") || !button("nextPhotoDay")) {fail("MTP date controls");return;}
            p.stage=210;
            click(button("nextPhotoDay"));return;
        case 211:
            if (!button("photoDayLabel") || !button("photoDayLabel")->property("text").toString().contains("2026-01-05")) {fail("MTP date choice");return;}
            service->setProperty("notice",QStringLiteral("dated:11:22:33"));
            ++p.stage;return;
        case 212: {
            auto *notice=button("remoteNotice");
            const auto report=notice ? notice->property("text").toString() : QString();
            if (!report.contains("11") || !report.contains("22") || !report.contains("33") ||
                !window->grabWindow().save(m_output+".photo-days.png")) {fail("MTP date report");return;}
            service->setProperty("notice",QString());
            service->setProperty("failure",QStringLiteral("unsupported"));
            p.stage=97;return;
        }
        case 97:
            if (!button("storageError") || !button("storageError")->property("text").toString().contains("MTP") ||
                !window->grabWindow().save(m_output+".mtp-unsupported.png")) {fail("MTP unsupported");return;}
            service->setProperty("failure",QString());
            p.stage=89;return;
        case 89:
            click(button("remoteFilterButton"));return;
        case 90:{
            auto *input=button("remoteFilter");auto *list=button("remoteList");
            if (!input || !list || list->property("filterDelay").toInt()!=120 || list->property("scrollDelay").toInt()!=150) {fail("network debounce");return;}
            input->setProperty("text","one");
            input->setProperty("text","CAMERA");
            ++p.stage;return;
        }
        case 91:
            if (!button("remoteList") || button("remoteList")->property("count").toInt()!=1) return;
            if (!button("downloadRemote-1") || button("downloadRemote-0") || !window->grabWindow().save(m_output+".filter.png")) {fail("filtered source identity");return;}
            click(button("remoteFilterButton"));return;
        case 92:
            if (!button("downloadRemote-0") || !button("downloadRemote-1")) {fail("clear remote filter");return;}
            service->setProperty("remote",QStringLiteral(R"({"scheme":"sftp","items":[{"label":"one.txt","folder":false},{"label":"target.txt","folder":false}],"back":false})"));
            p.stage=191;return;
        case 191:
            click(button("renameObject-0"));return;
        case 192:
            if (!button("remoteName") || button("objectStorageBanner")) {fail("SFTP rename input");return;}
            button("remoteName")->setProperty("text","target.txt");
            click(button("remoteConfirm"));return;
        case 193:
            if (!button("remoteApplyChange") || !button("remoteCancelChange") ||
                !window->grabWindow().save(m_output+".rename-over.png")) {fail("SFTP replace warning");return;}
            click(button("remoteCancelChange"));return;
        case 194:
            if (button("remoteApplyChange") || !button("renameObject-0") || !error.isEmpty()) {fail("SFTP replace cancelled");return;}
            p.stage=-1; std::fprintf(stderr,"PASS: private storage lifecycle\n"); finishSmoke(0); return;
        }
        return;
    }
    if (scenario == "selection") {
        const int mode = qEnvironmentVariableIntValue("HICS_SELECTION_MODE");
        const QStringList modes{"icons","list","columns","tree","gallery"};
        if (qEnvironmentVariableIntValue("HICS_SELECTION_SECONDARY")==1) {
            if (!root->property("splitOpen").toBool()) { root->setProperty("splitOpen",true);return; }
            view=root->findChild<QQuickItem*>("folderViewSecondary");
            auto* other=root->findChild<QObject*>("folderModelSecondary");
            if (!view || !other || other->property("busy").toBool() || other->property("count").toInt()!=3) return;
            if (p.stage==0) {root->setProperty("secondaryActive",true);view->forceActiveFocus();}
        }
        if (mode<1 || mode>5) {fail("selection mode");return;}
        if (!window->isActive() || !root->property("fontsReady").toBool() ||
            !ready() || model->property("busy").toBool() || view->property("switching").toBool()) return;
        if (p.stage==0) {
            if (model->property("count").toInt()!=3) return;
            key(Qt::Key_1+mode-1, Qt::ControlModifier);
            ++p.stage;return;
        }
        if (view->property("mode").toString()!=modes.at(mode-1)) return;
        auto* viewport=view->property("renameViewport").value<QQuickItem*>();
        if (!viewport) return;
        QQuickItem* rows[3]{};
        QStringList uris;
        for (int i=0;i<3;++i) {
            if (!QMetaObject::invokeMethod(viewport,"itemAtIndex",Q_RETURN_ARG(QQuickItem*,rows[i]),Q_ARG(int,i)) || !rows[i]) return;
            uris << rows[i]->property("renameAnchorUri").toString();
            if (uris.last().isEmpty()) return;
        }
        if (!uris[0].endsWith("/file2.txt") || !uris[1].endsWith("/file3.txt") || !uris[2].endsWith("/file10.txt")) {
            qWarning()<<uris;fail("natural display order");return;
        }
        auto* projection=mode==3 ? view->findChild<QQuickItem*>("columnsView") :
            mode==4 ? viewport : mode==5 ? view->findChild<QQuickItem*>("galleryView") : view;
        if (!projection) {fail("missing projection");return;}
        const auto ctrl=Qt::ControlModifier, shift=Qt::ShiftModifier, plain=Qt::NoModifier;
        struct Step { int row; Qt::KeyboardModifiers modifiers; int expected; int cursor; };
        // Bit masks refer to actual visible order, never click or storage order.
        const Step steps[]={
            {-2,shift,3,1}, {0,plain,1,0}, {0,ctrl,0,0},
            {0,shift,1,0}, {1,shift,3,1}, {2,plain,4,2}, {0,ctrl,5,0},
            {1,shift,6,1}, {0,plain,1,0}, {2,ctrl,5,2}, {1,ctrl|shift,7,1},
            {1,plain,2,1}, {1,ctrl,0,1}, {0,Qt::AltModifier,0,1}, {2,Qt::MetaModifier,0,1},
            {0,plain,1,0}, {-1,ctrl,7,-1}
        };
        if (p.stage>1) {
            QVariant value;
            QMetaObject::invokeMethod(view,"selectionSourcesJson",Q_RETURN_ARG(QVariant,value));
            const auto selection=QJsonDocument::fromJson(value.toString().toUtf8()).array();
            int mask=0;
            for (const auto entry:selection) {
                const auto index=uris.indexOf(entry.toObject()["uri"].toString());
                if (index<0) {fail("off projection selection");return;}
                mask|=1<<index;
            }
            const auto& previous=steps[p.stage-2];
            const int cursor=projection->property("currentIndex").toInt();
            if (previous.expected!=mask || (previous.cursor>=0 && cursor!=previous.cursor) ||
                selection.size()!=view->property("selectionCount").toInt()) {
                qWarning()<<"selection mismatch"<<mode<<p.stage-2<<mask<<cursor<<uris;
                fail("selection or cursor");return;
            }
        }
        if (p.stage>int(std::size(steps))) {
            auto* status=root->findChild<QQuickItem*>("statusLabel");
            const auto expectedStatus = qEnvironmentVariable("HICS_FM_UI_LANGUAGE") == "ru"
                ? QStringLiteral("Выделено: 3 из 3") : QStringLiteral("Selected: 3 of 3");
            if (!status || !status->isVisible() || !status->property("text").toString().startsWith(expectedStatus)) {
                qWarning()<<"selection status"<<(status?status->property("text"):QVariant());
                fail("visible selection total");return;
            }
            static int menuStage=0;
            auto* menu=view->findChild<QObject*>(mode==4?"treeContextMenu":"fileContextMenu");
            if (!menu) {fail("context menu missing");return;}
            if (!menuStage) {menuStage=1;key(Qt::Key_F10,Qt::ShiftModifier);return;}
            if (menuStage==1) {
                if (!menu->property("opened").toBool()) return;
                if (view->property("selectionCount").toInt()!=3) {fail("context lost selection");return;}
                if(!window->grabWindow().save(m_output+".menu"+QString::number(mode)+".png")) {fail("context frame");return;}
                menuStage=2; key(Qt::Key_Escape);return;
            }
            if (menu->property("visible").toBool()) return;
            std::fprintf(stderr,"PASS: selection mode %d order %s\n",mode,qPrintable(uris.join(",")));
            p.stage=-1;finishSmoke(0);return;
        }
        const auto& step=steps[p.stage-1];
        // A narrow ribbon can show only two of the three cards. Bring the
        // actual delegate into the viewport before dispatching its pointer input.
        if (mode==5 && step.row>=0) {
            static int revealed=0;
            if (revealed!=p.stage) {
                revealed=p.stage;
                if(!QMetaObject::invokeMethod(projection,"positionViewAtIndex",
                    Q_ARG(QVariant,step.row),Q_ARG(QVariant,4))) {fail("reveal gallery item");return;}
                p.barrierStage=-1;
                return;
            }
        }
        p.timestamp+=1000;
        if (step.row==-2) {
            if (view->property("selectionCount").toInt()!=0) {fail("initial selection must be empty");return;}
            view->forceActiveFocus();
            key(Qt::Key_Down,shift);
        } else if (step.row<0) key(Qt::Key_A,ctrl);
        else if (!pointer(rows[step.row],Qt::LeftButton,false,step.modifiers)) {window->grabWindow().save(m_output+".row-failure.png");fail("row click");return;}
        ++p.stage;return;
    }
    if (scenario == "recent") {
        if (!window->isActive() || !root->property("fontsReady").toBool() || !ready() || model->property("busy").toBool()) return;
        auto* search = root->findChild<QObject*>("indexedSearch");
        auto* popup = root->findChild<QObject*>("searchDialog");
        if (!search || !popup) { fail("missing recent controls"); return; }
        auto* activity = root->findChild<QQuickItem*>("searchActivity");
        auto* delay = root->findChild<QObject*>("searchDelay");
        static QElapsedTimer wait;
        if (p.stage == 10) {
            if (!activity || !delay || !search->property("busy").toBool()) {
                fail("lost recent progress state"); return;
            }
            if (!activity->isVisible()) {
                if (wait.elapsed() > 2000) fail("missing recent progress");
                return;
            }
            // Replace synthetic busy with a real request and close before Qt
            // can dispatch its queued result, even on a fast local filesystem.
            if (!QMetaObject::invokeMethod(search, "recent") || !search->property("busy").toBool()
                || activity->isVisible() || !delay->property("running").toBool()
                || !QMetaObject::invokeMethod(popup, "close")) {
                fail("recent progress restart"); return;
            }
            p.stage = 11;
            return;
        }
        if (p.stage == 11) {
            if (popup->property("visible").toBool()) return;
            if (!activity || !delay || search->property("busy").toBool()
                || delay->property("running").toBool() || !search->property("snapshot").toString().isEmpty()) {
                fail("recent cancellation left pending state"); return;
            }
            p.stage = 12;
            return;
        }
        if (search->property("busy").toBool()) return;
        switch (p.stage) {
        case 12:
        case 0: {
            auto* sidebar = root->findChild<QQuickItem*>("widePlacesSidebar");
            QQuickItem *recent=nullptr;
            QList<QQuickItem*> pending;
            if (sidebar) pending.append(sidebar);
            while (!pending.isEmpty()) {
                auto *item=pending.takeLast();
                if (item->objectName()=="recentButton") { recent=item; break; }
                pending.append(item->childItems());
            }
            if (!recent || !pointer(recent, Qt::LeftButton)) {
                fail("recent button"); return;
            }
            p.stage = p.stage == 0 ? 9 : 1; return;
        }
        case 9:
        case 1: {
            if (!popup->property("opened").toBool()) return;
            const auto result = QJsonDocument::fromJson(search->property("snapshot").toString().toUtf8()).object();
            if (!result["corrupt"].toBool() || result["rows"].toArray().size()!=2) { fail("partial XBEL"); return; }
            if (p.stage == 9) {
                // Hold only the UI state long enough for the actual QML timer.
                wait.start();
                if (!activity || !delay || delay->property("interval").toInt() != 200
                    || !search->setProperty("busy", true) || activity->isVisible()
                    || !delay->property("running").toBool()) {
                    fail("recent progress delay"); return;
                }
                p.stage = 10;
                return;
            }
            if (!activity || activity->isVisible()) { fail("stale recent progress"); return; }
            if (!window->grabWindow().save(m_output + ".recent.png")) { fail("recent frame"); return; }
            key(Qt::Key_Down); key(Qt::Key_Return); ++p.stage; return;
        }
        case 2:
            if (!popup->property("unavailable").toBool()) return;
            if (popup->property("unavailableCount").toInt()!=1) {fail("recent missing marker");return;}
            if (auto* list = root->findChild<QQuickItem*>("searchResults");
                !list || list->property("count").toInt() != 2 || list->property("currentIndex").toInt() != 1) {
                fail("recent row disappeared or moved"); return;
            }
            key(Qt::Key_Up); key(Qt::Key_Return); ++p.stage; return;
        case 3:
            if (popup->property("visible").toBool()) return;
            if (model->property("selectionLeadUri").toString()!=QUrl::fromLocalFile(home + "/b.txt").toString(QUrl::FullyEncoded)) {
                fail("wrong recent selection"); return;
            }
            p.stage=-1; std::fprintf(stderr,"PASS: recent reveal\n"); finishSmoke(0); return;
        }
        return;
    }
    if (scenario == "branch" || scenario == "search" || scenario == "denied" || scenario == "limit") {
        if (!window->isActive() || !root->property("fontsReady").toBool() || !ready() || model->property("busy").toBool()) return;
        auto* search = root->findChild<QObject*>("indexedSearch");
        auto* query = root->findChild<QQuickItem*>("searchQuery");
        auto* popup = root->findChild<QObject*>("searchDialog");
        if (!search || !query || !popup) { fail("missing search controls"); return; }
        const auto result = QJsonDocument::fromJson(search->property("snapshot").toString().toUtf8()).object();
        auto input = [&](const QString& text) {
            key(Qt::Key_A, Qt::ControlModifier);
            QInputMethodEvent ev;
            ev.setCommitString(text);
            QCoreApplication::sendEvent(window, &ev);
        };
        const auto target = QUrl::fromLocalFile(home + "/Docs/Квартальный.txt").toString(QUrl::FullyEncoded);
        if (result["failed"].toBool()) { fail("search error"); return; }
        if (scenario == "branch") {
            if (p.stage == 0) {
                key(Qt::Key_F, Qt::ControlModifier | Qt::ShiftModifier);
                ++p.stage; return;
            }
            if (p.stage == 1) {
                if (!popup->property("opened").toBool()) return;
                if (!pointer(root->findChild<QQuickItem*>("branchView"), Qt::LeftButton)) {
                    fail("branch action"); return;
                }
                ++p.stage; return;
            }
            if (p.stage == 2) {
                if (!result["branch"].toBool() || search->property("busy").toBool()) return;
                const auto rows = result["rows"].toArray();
                const QStringList paths = {"/Docs", "/Docs/Nested", "/Docs/Nested/note.txt", "/note.txt"};
                if (rows.size()!=paths.size() || result["scanIncomplete"].toBool()) {
                    qWarning()<<result; fail("incomplete branch"); return;
                }
                int deep=-1;
                QSet<QString> seen;
                auto *list=root->findChild<QQuickItem*>("searchResults");
                if (!list || !list->hasActiveFocus()) { fail("missing branch focus"); return; }
                for (int i=0; i<rows.size(); ++i) {
                    const auto row=rows.at(i).toObject();
                    const auto path=row["path"].toString();
                    auto suffix=path.mid(home.size());
                    if (!path.startsWith(home) || !paths.contains(suffix) || seen.contains(path)
                        || row["depth"].toInt()!=suffix.count('/')) { fail("wrong branch path/depth"); return; }
                    seen.insert(path);
                    QQuickItem *item=nullptr;
                    QMetaObject::invokeMethod(list,"itemAtIndex",Q_RETURN_ARG(QQuickItem*,item),Q_ARG(int,i));
                    auto *label=item ? item->findChild<QQuickItem*>("branchPath") : nullptr;
                    if (!label || !label->isVisible()) { window->update(); return; }
                    const auto text=label->property("text").toString();
                    if (!text.endsWith(path) || !text.left(text.size()-path.size()).contains(QString::number(suffix.count('/')))
                        || label->property("truncated").toBool()) { fail("incorrect branch label"); return; }
                    if (suffix==paths.at(2)) deep=i;
                }
                if (!window->grabWindow().save(m_output+".branch.png")) { fail("branch frame"); return; }
                key(Qt::Key_Home);
                for (int i=0;i<deep;++i) key(Qt::Key_Down);
                if (list->property("currentIndex").toInt()!=deep) { fail("branch keyboard"); return; }
                ++p.stage; key(Qt::Key_Return); return;
            }
            if (popup->property("visible").toBool() || model->property("selectedCount").toInt()!=1) return;
            const auto leaf=home+"/Docs/Nested/note.txt";
            if (model->property("selectionLeadUri").toString()!=QUrl::fromLocalFile(leaf).toString(QUrl::FullyEncoded)) {
                fail("wrong duplicate name"); return;
            }
            p.stage=-1; qInfo("PASS: branch listing"); finishSmoke(0); return;
        }
        if (scenario == "denied" || scenario == "limit") {
            if (p.stage == 0) {
                key(Qt::Key_F, Qt::ControlModifier | Qt::ShiftModifier);
                ++p.stage; return;
            }
            if (p.stage == 1) {
                if (!popup->property("opened").toBool() || !query->hasActiveFocus()) return;
                input("keep.txt"); key(Qt::Key_Return); ++p.stage; return;
            }
            if (!result.contains("rows") || search->property("busy").toBool()) return;
            if (qEnvironmentVariableIntValue("HICS_SEARCH_BROKEN_CACHE") == 1) {
                auto* fallback = root->findChild<QQuickItem*>("searchFallback");
                if (!result["indexUnavailable"].toBool() || result["indexed"].toBool()
                    || result["rows"].toArray().size()!=10 || !fallback || !fallback->isVisible()) {
                    fail("missing scan fallback"); return;
                }
                if (!window->grabWindow().save(m_output + ".fallback.png")) {fail("fallback frame");return;}
                p.stage=-1; std::fprintf(stderr,"PASS: visible search fallback\n");
                finishSmoke(0); return;
            }
            auto* notice = root->findChild<QQuickItem*>("searchIncomplete");
            if (scenario == "limit") {
                auto* empty = root->findChild<QQuickItem*>("searchEmptyState");
                if (p.stage == 3) {
                    if (!result["needsIndex"].toBool()) return;
                    if (!empty || !empty->isVisible() || empty->property("reason").toString().isEmpty()) {
                        fail("content search must explain disabled index"); return;
                    }
                    if (!window->grabWindow().save(m_output + ".disabled.png")) {fail("disabled frame");return;}
                    p.stage=-1; std::fprintf(stderr,"PASS: search limit and disabled content prompt\n");
                    finishSmoke(0); return;
                }
                auto* walkWarning = root->findChild<QQuickItem*>("searchFallback");
                if (!result["partial"].toBool() || result["indexed"].toBool() || !walkWarning
                    || !walkWarning->isVisible() || walkWarning->property("text").toString().isEmpty()) {
                    fail("disabled index must disclose limited coverage"); return;
                }
                auto feedback = notice ? notice->property("text").toString() : QString();
                feedback.remove(QChar(0x00a0)).remove(QChar(0x202f)).remove(' ').remove(',');
                if (!result["limited"].toBool() || result["rows"].toArray().size()!=1000 ||
                    result["pages"].toInt()!=10 || result["totalRows"].toInt()!=10000 ||
                    !notice || !notice->isVisible() || !feedback.contains("10000") ||
                    !empty || empty->isVisible()) { fail("limit feedback"); return; }
                if(p.stage==2){
                    if(!pointer(root->findChild<QQuickItem*>("searchNextPage"),Qt::LeftButton)){fail("next results page");return;}
                    p.stage=4;return;
                }
                if(p.stage==4){
                    if(result["page"].toInt()!=1 || !result["rows"].toArray().first().toObject()["name"].toString().startsWith("01000")){
                        fail("wrong result page");return;
                    }
                    if(!pointer(root->findChild<QQuickItem*>("searchPrevPage"),Qt::LeftButton)){fail("previous results page");return;}
                    p.stage=5;return;
                }
                if(result["page"].toInt()!=0){fail("first page not restored");return;}
                query->forceActiveFocus();
                if (!window->grabWindow().save(m_output + ".limit.png")) { fail("limit frame"); return; }
                p.stage=3;
                input("content:keep"); key(Qt::Key_Return); return;
            }
            if (!result["indexed"].toBool() || result["rows"].toArray().size()!=9 ||
                result["skipped"].toInt()!=1 || result["denied"].toInt()!=1 ||
                !notice || !notice->isVisible() || !notice->property("text").toString().contains("1")) {
                fail("missing partial results or access notice"); return;
            }
            if (!window->grabWindow().save(m_output + ".denied.png")) { fail("denied frame"); return; }
            p.stage=-1; std::fprintf(stderr,"PASS: partial search with access notice\n");
            finishSmoke(0); return;
        }
        switch (p.stage) {
        case 0:
            // Only a reopened profile has an enrolled index to reconcile before the first query.
            if (qEnvironmentVariableIntValue("HICS_SEARCH_REOPEN") == 1 &&
                search->property("revision").toUInt() == 0) return;
            if (!pointer(root->findChild<QQuickItem*>("globalSearchButton"), Qt::LeftButton)) { fail("search button"); return; }
            ++p.stage; return;
        case 1:
            if (!popup->property("opened").toBool() || !query->hasActiveFocus()) return;
            if (qEnvironmentVariableIntValue("HICS_SEARCH_REOPEN")==1) window->setWidth(660);
            if(!QMetaObject::invokeMethod(search,"run",Q_ARG(QString,QUrl::fromLocalFile(home).toString()),
                Q_ARG(QString,QString(1024*1024,'x')),Q_ARG(bool,false))) {fail("large request");return;}
            p.stage=80;return;
        case 80:
            if(!result.contains("rows"))return;
            if(!result["invalidQuery"].toBool()){fail("large request accepted");return;}
            if(!QMetaObject::invokeMethod(search,"run",Q_ARG(QString,QUrl::fromLocalFile(home+"/missing-root").toString()),
                Q_ARG(QString,QStringLiteral("txt")),Q_ARG(bool,false))) {fail("missing folder probe");return;}
            p.stage=81;return;
        case 81:
            if(!result.contains("rows"))return;
            if(!result["rootUnavailable"].toBool() || !result["rows"].toArray().isEmpty() ||
               !root->findChild<QQuickItem*>("searchIncomplete") || !root->findChild<QQuickItem*>("searchIncomplete")->isVisible()){
                fail("missing root warning");return;
            }
            p.stage=1;
            input("never-present");
            {
                auto* debounce = root->findChild<QObject*>("searchDebounce");
                auto* delay = root->findChild<QObject*>("searchDelay");
                auto* indicator = root->findChild<QQuickItem*>("searchActivity");
                if (!debounce || !debounce->property("running").toBool()
                    || debounce->property("interval").toInt()!=300 || !delay
                    || delay->property("interval").toInt()!=200 || !indicator || indicator->isVisible()) {
                    fail("invalid live search timers"); return;
                }
            }
            ++p.stage; return;
        case 2:
            if (!result.contains("rows")) return;
            if (!result["rows"].toArray().isEmpty() || !result["indexed"].toBool()) { fail("empty index"); return; }
            if (!result["reused"].isBool() ||
                result["reused"].toBool() != (qEnvironmentVariableIntValue("HICS_SEARCH_REOPEN") == 1)) {
                fail("expected fresh catalog on first query and reuse on reopen"); return;
            }
            if (result["providerIncomplete"].toBool()!=(qEnvironmentVariableIntValue("HICS_SEARCH_REOPEN")==1) ||
                !root->findChild<QQuickItem*>("searchCoverage") || !root->findChild<QQuickItem*>("searchCoverage")->isVisible()){
                fail("empty result coverage or optional provider status");return;
            }
            input("\\xff"); p.stage=20; return;
        case 20:
            if (!result.contains("rows")) return;
            if (result["rows"].toArray().size()!=1 ||
                !result["rows"].toArray().first().toObject()["uri"].toString().endsWith("/%FF.txt")) {
                fail("raw byte search"); return;
            }
            input("ёж-strasse"); p.stage=21; return;
        case 21:
            if (!result.contains("rows")) return;
            if (result["rows"].toArray().size()!=1 ||
                !result["rows"].toArray().first().toObject()["name"].toString().contains("Straße")) {
                fail("Unicode normalization and case folding"); return;
            }
            input("-txt -Docs -private"); p.stage=22; return;
        case 22:
            if (!result.contains("rows")) return;
            for (const auto& value : result["rows"].toArray()) {
                const auto name=value.toObject()["name"].toString();
                if (name.endsWith(".txt") || name=="Docs" || name=="private") {
                    fail("negative-only query leaked an excluded name"); return;
                }
            }
            input("АРТАЛ"); p.stage=3; return;
        case 3:
            if (!result.contains("rows")) return;
            if (!result["reused"].toBool() || result["rows"].toArray().size()!=1 ||
                result["rows"].toArray().first().toObject()["uri"].toString()!=target) {
                fail("indexed substring"); return;
            }
            {
                auto* results = root->findChild<QQuickItem*>("searchResults");
                auto* row = results ? results->property("currentItem").value<QQuickItem*>() : nullptr;
                if (!row) return;
                auto* score=row->findChild<QQuickItem*>("scoreBreakdown");
                auto* coverage=root->findChild<QQuickItem*>("searchCoverage");
                auto* nameLabel=row->findChild<QQuickItem*>("searchMatch");
                const auto hit=result["rows"].toArray().first().toObject();
                bool marked=false;
                if(nameLabel) for(auto* item:nameLabel->childItems())
                    if(item->objectName()=="searchHighlight" && item->width()>0 && item->height()>0) marked=true;
                if(!marked || !score || !score->isVisible() || !coverage || !coverage->isVisible()
                    || hit["ranges"].toArray()!=QJsonArray{QJsonArray{2,7}}
                    || hit["scoreParts"].toObject()["total"].toDouble()!=1.0){
                    qWarning()<<"score probe"<<marked<<score<<coverage<<hit["ranges"]<<hit["scoreParts"];
                    fail("missing score, coverage or match bounds");return;
                }
                auto* origin = row->findChild<QQuickItem*>("searchOrigin");
                if (!origin || !origin->isVisible() || origin->property("text").toString().isEmpty()
                    || origin->property("text") != row->property("origin")) {fail("result origin");return;}
                const bool wide = popup->property("width").toDouble() >= 700;
                if (wide == (qEnvironmentVariableIntValue("HICS_SEARCH_REOPEN")==1)) {fail("responsive search width");return;}
                auto* path = row->findChild<QQuickItem*>(wide ? "parentColumn" : "stackedParent");
                if (!path || !path->isVisible() || path->width() <= 0 ||
                    path->property("text").toString()!=home+"/Docs") {fail("parent path missing");return;}
            }
            if (!window->grabWindow().save(m_output + ".search.png")) { fail("search frame"); return; }
            if (!pointer(root->findChild<QQuickItem*>("searchContent"),Qt::LeftButton)) { fail("contents button"); return; }
            input("preserve"); p.stage=10; return;
        case 10:
            if (!result.contains("rows")) return;
            if (!result["content"].toBool() || result["rows"].toArray().size()!=1 ||
                result["rows"].toArray().first().toObject()["snippet"].toString()!="preserve" ||
                result["rows"].toArray().first().toObject()["uri"].toString()!=target ||
                result["reused"].toBool() != (qEnvironmentVariableIntValue("HICS_SEARCH_REOPEN")==1)) {
                fail("contents result"); return;
            }
            if (!window->grabWindow().save(m_output + ".content.png")) { fail("contents frame"); return; }
            {
                p.folderOpen.start();
                QFile added(home+"/Docs/auto.txt");
                if (!added.open(QIODevice::WriteOnly|QIODevice::NewOnly) || added.write("preserve")!=8 || !added.flush()) {
                    fail("background fixture"); return;
                }
            }
            p.stage=13; return;
        case 13:
            if (result["rows"].toArray().size()!=2) return;
            std::fprintf(stderr, "SEARCH_VISIBLE_MS=%lld\n", static_cast<long long>(p.folderOpen.elapsed()));
            if (p.folderOpen.elapsed()>1000) {fail("search visibility over 1s");return;}
            if (result["refreshed"].toInt()!=1 || !QFile::remove(home+"/Docs/auto.txt")) {
                fail("incremental addition"); return;
            }
            ++p.stage; return;
        case 14:
            if (result["rows"].toArray().size()!=1) return;
            if (result["refreshed"].toInt()!=1 || result["rows"].toArray().first().toObject()["uri"].toString()!=target) {
                fail("incremental removal"); return;
            }
            root->setProperty("lastIndexRevision",search->property("revision"));
            key(Qt::Key_Escape); p.stage=15; return;
        case 15: {
            if (popup->property("visible").toBool() || search->property("revision")==root->property("lastIndexRevision")) return;
            root->setProperty("lastIndexRevision",search->property("revision"));
            QFile file(home+"/Docs/idle.txt");
            if (!file.open(QIODevice::WriteOnly|QIODevice::NewOnly) || file.write("preserve")!=8 || !file.flush()) {fail("idle fixture");return;}
            ++p.stage;return;
        }
        case 16:
            if (search->property("revision")==root->property("lastIndexRevision")) return;
            root->setProperty("lastIndexRevision",search->property("revision"));
            if (!QFile::remove(home+"/Docs/idle.txt")) {fail("idle cleanup");return;}
            p.stage=4;return;
        case 4:
            if (popup->property("visible").toBool() || search->property("revision")==root->property("lastIndexRevision")) return;
            key(Qt::Key_F, Qt::ControlModifier | Qt::ShiftModifier); ++p.stage; return;
        case 5:
            if (!popup->property("opened").toBool() || !query->hasActiveFocus()) return;
            input("кварт"); key(Qt::Key_Return); ++p.stage; return;
        case 6: {
            if (result["rows"].toArray().size()!=1) return;
            if (!result["reused"].toBool() || result["refreshed"].toInt()!=0) {fail("missed background commit");return;}
            auto* results = root->findChild<QQuickItem*>("searchResults");
            if (!results) { fail("missing search results"); return; }
            auto* focus = qobject_cast<QQuickItem*>(window->activeFocusItem());
            const bool onResults = results->hasActiveFocus() || (focus && results->isAncestorOf(focus));
            static int focusTabs = 0, homeTries = 0;
            if (!onResults) {
                if (++focusTabs > 12) { fail("Tab did not reach search results"); return; }
                key(Qt::Key_Tab); return;
            }
            focusTabs = 0;
            if (results->property("currentIndex").toInt()!=0) {
                if (++homeTries > 4) { fail("search result focus"); return; }
                key(Qt::Key_Home); return;
            }
            homeTries = 0;
            key(Qt::Key_Return); ++p.stage; return;
        }
        case 7:
            if (popup->property("visible").toBool() || model->property("selectedCount").toInt()!=1) return;
            if (model->property("location").toString()!=home+"/Docs" || model->property("selectionLeadUri").toString()!=target) { fail("wrong search selection"); return; }
            if (qEnvironmentVariableIntValue("HICS_SEARCH_REOPEN")==1) {
                key(Qt::Key_F, Qt::ControlModifier | Qt::ShiftModifier); ++p.stage; return;
            }
            p.stage=12; return;
        case 8:
            if (!popup->property("opened").toBool()) return;
            if (root->findChild<QQuickItem*>("clearCatalog")->isVisible()
                || !pointer(root->findChild<QQuickItem*>("closeSearchDialog"),Qt::LeftButton)) {
                fail("unsafe narrow search header"); return;
            }
            p.stage=43; return;
        case 43:
            if (popup->property("visible").toBool()) return;
            key(Qt::Key_F, Qt::ControlModifier | Qt::ShiftModifier);
            p.stage=44; return;
        case 44:
            if (!popup->property("opened").toBool() || !query->hasActiveFocus()) return;
            input("preserve");
            root->setProperty("probeScope",popup->property("queryRoot"));
            if (!pointer(root->findChild<QQuickItem*>("inspectIndex"),Qt::LeftButton)) { fail("inspect index"); return; }
            p.stage=41; return;
        case 41: {
            auto* usage=root->findChild<QQuickItem*>("indexUsage");
            auto data=QJsonDocument::fromJson(search->property("usage").toString().toUtf8()).array();
            if (!usage || !usage->isVisible() || data.isEmpty() || usage->height()<=0) return;
            if (data.first().toObject()["bytes"].toString().toLongLong()<=0 ||
                !usage->property("text").toString().contains(home)) { fail("index usage root"); return; }
            if (!window->grabWindow().save(m_output+".usage.png")) {fail("index usage capture");return;}
            qInfo("PASS index usage by root");
            p.stage=42;return;
        }
        case 42:
            if (!pointer(root->findChild<QQuickItem*>("clearCatalog"),Qt::LeftButton)) { fail("clear catalog"); return; }
            p.stage=45; return;
        case 45:
            if (!root->findChild<QQuickItem*>("cancelIndexDeletion")->hasActiveFocus()) return;
            if (!pointer(root->findChild<QQuickItem*>("cancelIndexDeletion"),Qt::LeftButton)) { fail("cancel deletion"); return; }
            p.stage=46; return;
        case 46:
            if (root->findChild<QQuickItem*>("cancelIndexDeletion")->isVisible()) return;
            if (result["cleared"].toBool() || query->property("text").toString()!="preserve"
                || popup->property("queryRoot")!=root->property("probeScope")) { fail("query lost on cancel"); return; }
            if (!pointer(root->findChild<QQuickItem*>("inspectIndex"),Qt::LeftButton)) { fail("hide settings"); return; }
            p.stage=47; return;
        case 47:
            if (!pointer(root->findChild<QQuickItem*>("inspectIndex"),Qt::LeftButton)) { fail("remeasure"); return; }
            p.stage=48; return;
        case 48:
            if (!root->findChild<QQuickItem*>("clearCatalog")->isEnabled()) return;
            if (!pointer(root->findChild<QQuickItem*>("clearCatalog"),Qt::LeftButton)) { fail("second delete"); return; }
            p.stage=49; return;
        case 49:
            if (!root->findChild<QQuickItem*>("cancelIndexDeletion")->hasActiveFocus()) return;
            if (!window->grabWindow().save(m_output+".confirm.png")
                || !pointer(root->findChild<QQuickItem*>("confirmIndexDeletion"),Qt::LeftButton)) { fail("approve deletion"); return; }
            p.stage=9; return;
        case 9:
            if (!result["cleared"].toBool()) return;
            if (query->property("text").toString()!="preserve" || popup->property("queryRoot")!=root->property("probeScope")) {
                fail("query lost on delete"); return;
            }
            qInfo("PASS narrow close, cancel and confirm with query and scope");
            p.stage=12; return;
        case 12:
            p.stage=-1; std::fprintf(stderr,"PASS: search and reveal\n"); finishSmoke(0); return;
        }
        return;
    }
    if (scenario == "empty") {
        if (!window->isActive() || !root->property("fontsReady").toBool() || !ready()
            || model->property("busy").toBool() || model->property("refreshing").toBool()) return;
        auto* empty = view->findChild<QQuickItem*>("emptyState");
        auto* primary = empty ? empty->findChild<QQuickItem*>("emptyStatePrimary") : nullptr;
        auto* secondary = empty ? empty->findChild<QQuickItem*>("emptyStateSecondary") : nullptr;
        const auto loc = model->property("location").toString();
        const auto action = empty ? empty->property("action").toString() : QString();
        auto enter = [&](const QString& value) {
            key(Qt::Key_A, Qt::ControlModifier);
            QInputMethodEvent event;
            event.setCommitString(value);
            QCoreApplication::sendEvent(window, &event);
        };
        auto navigate = [&](const QString& path) {
            key(Qt::Key_L, Qt::ControlModifier);
            enter(path);
            key(Qt::Key_Return);
        };
        auto activate = [&](const QString& kind) {
            auto* label = empty ? empty->findChild<QQuickItem*>("emptyStateReason") : nullptr;
            if (!label || !label->isVisible() || label->property("text").toString().trimmed().isEmpty()
                || !primary || !primary->isVisible() || !primary->isEnabled()
                || primary->property("text").toString().trimmed().isEmpty() || action != kind
                || !window->grabWindow().save(m_output + "." + kind + ".png")
                || !pointer(primary, Qt::LeftButton)) fail("empty primary");
            else ++p.stage;
        };
        switch (p.stage) {
        case 0:
            if (model->property("count").toInt() != 3) return;
            key(Qt::Key_F, Qt::ControlModifier); ++p.stage; return;
        case 1:
            if (!window->activeFocusItem() || window->activeFocusItem()->objectName() != "filterNeedle") return;
            enter("never-match-987"); ++p.stage; return;
        case 2:
            if (model->property("count").toInt() || !empty->isVisible()) return;
            if (!empty->property("reason").toString().contains("never-match-987")) { fail("missing query"); return; }
            activate("clear"); return;
        case 3:
            if (model->property("count").toInt() != 3 || empty->isVisible()) return;
            navigate(home + "/.absent"); ++p.stage; return;
        case 4:
            if (!loc.endsWith("/.absent")) return;
            activate("up"); return;
        case 5:
            if (loc != home || model->property("count").toInt() != 3) return;
            navigate(home + "/.only-hidden"); ++p.stage; return;
        case 6:
            if (!loc.endsWith("/.only-hidden")) return;
            activate("hidden"); return;
        case 7:
            if (model->property("count").toInt() != 1 || empty->isVisible()) return;
            navigate(home + "/.vacant"); ++p.stage; return;
        case 8: {
            if (!loc.endsWith("/.vacant") || !empty->isVisible()) return;
            if (action != "create" || !secondary || secondary->isVisible()) { fail("empty clipboard"); return; }
            auto* mime = new QMimeData;
            mime->setUrls({QUrl::fromLocalFile(home + "/a.txt")});
            QGuiApplication::clipboard()->setMimeData(mime);
            ++p.stage; return;
        }
        case 9:
            if (!secondary->isVisible()) return;
            if (!window->grabWindow().save(m_output + ".paste.png")) { fail("paste frame"); return; }
            QGuiApplication::clipboard()->setText("plain");
            ++p.stage; return;
        case 10:
            if (secondary->isVisible()) { fail("stale clipboard action"); return; }
            if (!pointer(root->findChild<QQuickItem*>("trashButton"), Qt::LeftButton)) { fail("trash click"); return; }
            ++p.stage; return;
        case 11: {
            auto* reload = root->findChild<QQuickItem*>("trashReload");
            if (!reload || !reload->isVisible()) return;
            if (!window->grabWindow().save(m_output + ".trash.png") || !pointer(reload, Qt::LeftButton)) {
                fail("trash refresh"); return;
            }
            ++p.stage; return;
        }
        case 12:
            if (!root->findChild<QQuickItem*>("trashReload")->isVisible()) return;
            key(Qt::Key_Escape); ++p.stage; return;
        case 13:
            if (root->findChild<QObject*>("trashPanel")->property("visible").toBool()) return;
            navigate(home + "/.denied"); ++p.stage; return;
        case 14:
            if (!loc.endsWith("/.denied")) return;
            activate("properties"); return;
        case 15:
            if (!root->findChild<QObject*>("propertiesDialog")->property("opened").toBool()) return;
            key(Qt::Key_Escape); ++p.stage; return;
        case 16:
            if (root->findChild<QObject*>("propertiesDialog")->property("visible").toBool()) return;
            navigate(home + "/.vacant"); ++p.stage; return;
        case 17: {
            if (!loc.endsWith("/.vacant") || !empty->isVisible()) return;
            auto* mime = new QMimeData;
            mime->setUrls({QUrl::fromLocalFile(home + "/missing.txt"), QUrl::fromLocalFile(home + "/a.txt")});
            auto& tracker = hics::ClipboardIntentTracker::instance();
            tracker.publish(tracker.begin(), mime);
            ++p.stage; return;
        }
        case 18:
            if (!secondary->isVisible()) return;
            if (!pointer(secondary, Qt::LeftButton)) { fail("paste click"); return; }
            ++p.stage; return;
        case 19:
            if (model->property("count").toInt() != 1 || empty->isVisible()
                || root->findChild<QObject*>("copyJob")->property("busy").toBool()) return;
            {
                auto* copy = root->findChild<QObject*>("copyJob");
                const auto summary = QJsonDocument::fromJson(copy->property("snapshot").toString().toUtf8()).object();
                const auto rows = summary["rows"].toArray();
                if (summary["copied"].toInt() != 1 || summary["failed"].toInt() != 1 || rows.size()!=2
                    || rows.at(0).toObject()["status"].toString() != "error"
                    || rows.at(0).toObject()["detail"].toString().isEmpty()
                    || rows.at(1).toObject()["status"].toString() != "ok") {
                    qWarning() << "unexpected paste outcomes" << summary;
                    fail("missing source prevented partial paste"); return;
                }
            }
            p.stage = -1; std::fprintf(stderr, "PASS: empty actions\n"); finishSmoke(0); return;
        }
        return;
    }
    if (scenario == "folders" || scenario == "restart") {
        if (!window->isActive() || !root->property("fontsReady").toBool() || !ready()
            || model->property("busy").toBool() || model->property("refreshing").toBool()
            || model->property("creatingDirectory").toBool() || view->property("zoomFolder").toString().isEmpty()) return;
        auto* empty = view->findChild<QQuickItem*>("emptyState");
        auto* editor = view->findChild<QQuickItem*>("newFolderName");
        const int size = view->property("iconSize").toInt();
        const int count = model->property("count").toInt();
        const auto loc = view->property("zoomFolder").toString();
        auto done = [&] { p.stage = -1; std::fprintf(stderr, "PASS: folder state\n"); finishSmoke(0); };
        auto checkSize = [&](int expected) {
            if (size == expected) return true;
            qWarning() << loc << "expected" << expected << "actual" << size;
            fail("folder zoom"); return false;
        };
        switch (p.stage) {
        case 0:
            if (scenario == "restart") {
                if (count != 1 || !checkSize(48)) return;
                key(Qt::Key_Home); key(Qt::Key_Return); p.stage = 9; return;
            }
            if (!empty || !empty->isVisible() || !checkSize(32)) return;
            if (!window->grabWindow().save(m_output + ".empty.png")
                || !pointer(empty->findChild<QQuickItem*>("emptyStatePrimary"), Qt::LeftButton)) fail("empty action");
            else ++p.stage;
            return;
        case 1: {
            if (!editor || !editor->hasActiveFocus()) return;
            if (editor->property("text").toString().isEmpty()
                || editor->property("selectedText").toString() != editor->property("text").toString()) {
                fail("new folder default name not selected"); return;
            }
            QInputMethodEvent input;
            input.setCommitString("Child");
            QCoreApplication::sendEvent(window, &input);
            key(Qt::Key_Return); ++p.stage; return;
        }
        case 2:
            if (count != 1 || view->property("newFolderEditing").toBool() || !view->hasActiveFocus()) return;
            if (empty->isVisible()) { fail("empty overlay survived creation"); return; }
            key(Qt::Key_E, Qt::ControlModifier | Qt::AltModifier); ++p.stage; return;
        case 3: {
            auto* second = root->findChild<QQuickItem*>("folderViewSecondary");
            if (!second || !second->isVisible() || second->property("zoomFolder").toString() != loc) return;
            key(Qt::Key_Equal, Qt::ControlModifier); ++p.stage; return;
        }
        case 4: {
            auto* second = root->findChild<QQuickItem*>("folderViewSecondary");
            if (!checkSize(48)) return;
            if (!second || second->property("iconSize").toInt() != size) { fail("split sync"); return; }
            if (second->hasActiveFocus()) key(Qt::Key_F6, Qt::ShiftModifier);
            if (!view->hasActiveFocus()) { fail("primary focus"); return; }
            key(Qt::Key_E, Qt::ControlModifier | Qt::AltModifier); ++p.stage; return;
        }
        case 5:
            if (!view->hasActiveFocus()) return;
            key(Qt::Key_Home); key(Qt::Key_Return); ++p.stage; return;
        case 6:
        case 9:
            if (!loc.endsWith("/Child") || count != 0 || !empty->isVisible()) return;
            if (p.stage == 9) { if (checkSize(24)) done(); return; }
            if (!checkSize(48)) return;
            key(Qt::Key_Minus, Qt::ControlModifier); key(Qt::Key_Minus, Qt::ControlModifier);
            ++p.stage; return;
        case 7:
            if (!checkSize(24)) return;
            key(Qt::Key_Left, Qt::AltModifier); ++p.stage; return;
        case 8:
            if (count == 1 && !loc.endsWith("/Child") && checkSize(48)) done();
            return;
        }
        return;
    }
    if (p.stage == 0) {
        if (!window->isActive() || !root->property("fontsReady").toBool()
            || model->property("busy").toBool() || model->property("count").toInt() != 3) return;
        key(Qt::Key_2, Qt::ControlModifier);
        ++p.stage; return;
    }
    if (!ready() || view->property("switching").toBool() || batch->property("busy").toBool()) return;
    const auto report = QJsonDocument::fromJson(batch->property("previewJson").toString().toUtf8()).object();
    if (scenario == "resumeUndo" && p.stage == 1) {
        if (!batch->property("canUndo").toBool()) return;
        view->forceActiveFocus();
        p.stage = 7;
        key(Qt::Key_Z, Qt::ControlModifier);
        return;
    }
    auto selectRow = [&](int index, Qt::KeyboardModifiers mods) {
        auto* viewport = view->findChild<QObject*>("listViewport");
        QQuickItem* item = nullptr;
        return viewport && QMetaObject::invokeMethod(viewport, "itemAtIndex",
            Q_RETURN_ARG(QQuickItem*, item), Q_ARG(int, index)) &&
            pointer(item, Qt::LeftButton, false, mods);
    };
    if (scenario == "validation") {
        auto* editor = view->findChild<QQuickItem*>("newFolderName");
        auto* error = view->findChild<QQuickItem*>("renameInlineError");
        switch (p.stage) {
        case 1:
            if (!selectRow(0, Qt::NoModifier)) {fail("validation selection");return;}
            ++p.stage;return;
        case 2:
            key(Qt::Key_F2); ++p.stage;return;
        case 3: {
            if (!editor || !editor->hasActiveFocus()) return;
            QInputMethodEvent composition(QStringLiteral("仮"), {});
            QCoreApplication::sendEvent(window, &composition);
            if (!editor->property("inputMethodComposing").toBool()) {fail("no preedit");return;}
            key(Qt::Key_Return); ++p.stage;return;
        }
        case 4: {
            if (!editor || !editor->hasActiveFocus() || !view->property("newFolderEditing").toBool()
                || model->property("creatingDirectory").toBool()) {fail("preedit submitted");return;}
            QInputMethodEvent end;
            QCoreApplication::sendEvent(window, &end);
            key(Qt::Key_A, Qt::ControlModifier);
            QInputMethodEvent draft;
            draft.setCommitString(QString(128, QChar(0x044f)));
            QCoreApplication::sendEvent(window, &draft);
            key(Qt::Key_Return); ++p.stage;return;
        }
        case 5: {
            if (!editor || !editor->hasActiveFocus() || !error || !error->isVisible()
                || error->height()<=0 || !error->property("text").toString().contains("256")
                || !error->property("text").toString().contains("128")
                || editor->property("text").toString()!=QString(128, QChar(0x044f))) {
                fail("inline UTF-8 length report");return;
            }
            if (!window->grabWindow().save(m_output+".invalid.png")) {fail("validation frame");return;}
            key(Qt::Key_Escape); ++p.stage;return;
        }
        case 6:
            if (view->property("newFolderEditing").toBool()) return;
            p.stage=-1;std::fprintf(stderr,"PASS: validation and cancellation\n");
            finishSmoke(0);return;
        }
        return;
    }
    if (scenario == "order" && p.stage == 1) {
        const int selected = view->property("selectionCount").toInt();
        if (selected == 3) {++p.stage; return;}
        const int indices[] = {2,0,1};
        if (selected<0 || selected>2 || !selectRow(indices[selected], selected ? Qt::ControlModifier : Qt::NoModifier))
            fail("out-of-order selection");
        return;
    }
    if (scenario == "presets" && p.stage >= 3) {
        const bool reload = qEnvironmentVariableIsSet("HICS_BATCH_IMPORT");
        auto* picker = root->findChild<QQuickItem*>("batchRenamePresets");
        auto* name = root->findChild<QQuickItem*>("batchRenamePresetName");
        auto* save = root->findChild<QQuickItem*>("batchRenameSavePreset");
        if (!picker || !name || !save) {fail("preset controls");return;}
        auto focusPreset = [&](QQuickItem* item) {
            for (int i=0; i<32 && !item->hasActiveFocus(); ++i) key(Qt::Key_Tab);
            if (!item->hasActiveFocus()) {
                qWarning() << "Unreachable preset control" << item << window->activeFocusItem();
                return false;
            }
            return true;
        };
        switch (p.stage) {
        case 3:
            if (!dialog->property("opened").toBool() || !field->hasActiveFocus()) return;
            if (!reload) {edit("portable-{nn}");return;}
            if (picker->property("count").toInt()!=1) return;
            if (!focusPreset(picker)) {fail("open presets");return;}
            key(Qt::Key_Space); p.stage=6;return;
        case 4: {
            if (!focusPreset(name)) {fail("preset name");return;}
            QInputMethodEvent label;
            label.setCommitString("Portable");
            QCoreApplication::sendEvent(window,&label);
            ++p.stage;return;
        }
        case 5:
            if (!save->isEnabled()) return;
            if (!focusPreset(save)) {fail("save preset");return;}
            key(Qt::Key_Space); p.stage=7;return;
        case 6:
            key(Qt::Key_Home); key(Qt::Key_Return); ++p.stage;return;
        case 7: {
            if (picker->property("count").toInt()!=1 || !applyButton->isEnabled()) return;
            const auto rows=report["rows"].toArray();
            if (rows.size()!=3 || rows.first().toObject()["new"].toString()!="portable-01.txt"
                || rows.last().toObject()["new"].toString()!="portable-03.txt"
                || dialog->property("transformLocale").toString()!=qEnvironmentVariable("HICS_BATCH_LOCALE")) {
                qWarning() << "preset locale" << dialog->property("transformLocale") << qEnvironmentVariable("HICS_BATCH_LOCALE");
                fail("portable preset settings");return;
            }
            p.stage=-1;std::fprintf(stderr,"PASS: portable preset\n");finishSmoke(0);return;
        }
        }
        return;
    }
    switch (p.stage) {
    case 1: key(Qt::Key_A, Qt::ControlModifier); ++p.stage; return;
    case 2:
        if (view->property("selectionCount").toInt() != 3) { fail("selection"); return; }
        key(Qt::Key_F2); ++p.stage; return;
    case 3:
        if (!dialog->property("opened").toBool() || !field->hasActiveFocus()) return;
        if (!applyButton->isEnabled()) { fail("initial plan"); return; }
        edit("constant"); return;
    case 4:
        if (applyButton->isEnabled() || report["conflicts"].toInt() == 0) { fail("collision"); return; }
        edit(qEnvironmentVariableIsSet("HICS_FM_TEST_RANGE") ? "{name:1-1}-{n:03}" : "doc-{nn}"); return;
    case 5: {
        const auto rows = report["rows"].toArray();
        if (rows.size() != 3 || !applyButton->isEnabled()) { fail("preview"); return; }
        for (int i = 0; i < 3; ++i) {
            const auto row = rows[i].toObject();
            if (row["old"].toString() != QString("abc").mid(i, 1) + ".txt"
                || row["new"].toString() != (qEnvironmentVariableIsSet("HICS_FM_TEST_RANGE")
                    ? QString("abc").mid(i, 1) + QString("-00%1.txt").arg(i + 1)
                    : QString("doc-0%1.txt").arg(i + 1))) {
                fail("display order"); return;
            }
        }
        if (!checkpoint(".preview")) return;
        if (!window->grabWindow().save(m_output + ".png")) { fail("frame"); return; }
        if (!pointer(applyButton, Qt::LeftButton)) { fail("apply"); return; }
        ++p.stage; return;
    }
    case 6:
        if (report["outcome"].toString() != "applied") { fail("apply outcome"); return; }
        if (!checkpoint(".applied")) return;
        if (scenario == "restartUndo") { p.stage=-1; finishSmoke(0); return; }
        if (!scenario.isEmpty() || qEnvironmentVariableIntValue("HICS_FM_TEST_BATCH_KEY_UNDO") == 1) {
            if (!pointer(root->findChild<QQuickItem*>("batchRenameClose"), Qt::LeftButton)) {
                fail("close"); return;
            }
            p.stage = 8; return;
        }
        if (!pointer(root->findChild<QQuickItem*>("batchRenameUndo"), Qt::LeftButton)) {
            fail("undo"); return;
        }
        ++p.stage; return;
    case 8:
        if (dialog->property("visible").toBool() || !view->hasActiveFocus()) return;
        if (!bar || !bar->isVisible()) { fail("missing undo offer"); return; }
        if (!window->grabWindow().save(m_output + ".bar.png")) { fail("bar frame"); return; }
        if (scenario == "hover") {
            const auto point = bar->mapToScene(bar->boundingRect().center());
            QMouseEvent move(QEvent::MouseMove, point, point, Qt::NoButton, Qt::NoButton, Qt::NoModifier);
            QCoreApplication::sendEvent(window, &move);
            observation.start(); p.stage = 10; return;
        }
        if (scenario == "bar" || scenario == "failure") {
            if (!pointer(bar->findChild<QQuickItem*>("batchUndoAction"), Qt::LeftButton)) { fail("undo action"); return; }
            p.stage = scenario == "failure" ? 12 : 7; return;
        }
        key(Qt::Key_Z, Qt::ControlModifier);
        p.stage = 7; return;
    case 10: {
        if (!bar->isVisible() || !bar->property("hovered").toBool()) { fail("hover pause"); return; }
        if (observation.elapsed() < 10500) return;
        const QPointF point(1, 1);
        QMouseEvent move(QEvent::MouseMove, point, point, Qt::NoButton, Qt::NoButton, Qt::NoModifier);
        QCoreApplication::sendEvent(window, &move);
        observation.restart(); p.stage = 11; return;
    }
    case 11:
        if (bar->isVisible()) return;
        if (observation.elapsed() < 8500) { fail("offer expired while hovered"); return; }
        key(Qt::Key_Z, Qt::ControlModifier); p.stage = 7; return;
    case 12:
        if (!bar->isVisible() || bar->property("failure").toString().isEmpty()) { fail("missing error"); return; }
        if (qEnvironmentVariable("HICS_FM_UI_LANGUAGE") == "ru"
            && !bar->property("failure").toString().contains(QStringLiteral("Объект изменился"))) {
            fail("untranslated failure"); return;
        }
        if (!observation.isValid()) observation.start();
        if (observation.elapsed() < 10500) return;
        if (!window->grabWindow().save(m_output + ".error.png")) { fail("error frame"); return; }
        p.stage = -1; std::fprintf(stderr, "PASS: preserved failed undo\n"); finishSmoke(0); return;
    case 7:
        if (report["outcome"].toString() != "undone" || batch->property("canUndo").toBool()) {
            fail("undo outcome"); return;
        }
        p.stage = -1;
        std::fprintf(stderr, "PASS: batch rename and undo\n");
        finishSmoke(0); return;
    }
    return;
}
