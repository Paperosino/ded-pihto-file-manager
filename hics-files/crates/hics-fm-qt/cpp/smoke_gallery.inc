// Included inside SmokeProbe::check(), after the ordinary ready gate.
if (qEnvironmentVariableIntValue("HICS_FM_SMOKE_GALLERY") == 1 && !m_galleryDone) {
    static bool checking = false;
    if (checking) return;
    QScopedValueRollback<bool> dispatch(checking, true);
    static int stage = 0;
    static QElapsedTimer deadline;
    static QSharedPointer<QQuickItemGrabResult> frame;
    static QString selected, cursorUri, oldThumbnail;
    static QPointer<QObject> galleryGuard;
    if (!deadline.isValid()) deadline.start();
    auto fail = [&](const char* reason) {
        qWarning() << "gallery smoke stage" << stage << reason;
        finishSmoke(590);
    };
    if (deadline.elapsed() > 15000) { fail("15s deadline"); return; }
    auto tick = [&] { QTimer::singleShot(25, this, &SmokeProbe::check); };
    auto key = [&](int code, Qt::KeyboardModifiers modifiers = Qt::NoModifier) {
        QKeyEvent press(QEvent::KeyPress, code, modifiers);
        QCoreApplication::sendEvent(window, &press);
        QKeyEvent release(QEvent::KeyRelease, code, modifiers);
        QCoreApplication::sendEvent(window, &release);
    };
    auto click = [&](QQuickItem* item) {
        if (!item || !item->isVisible() || !item->isEnabled()) return false;
        // Gallery intentionally scrolls its secondary controls at short heights.
        if (auto* owner=root->findChild<QQuickItem*>("galleryView"))
            QMetaObject::invokeMethod(owner,"ensureItemVisible",Q_ARG(QVariant,QVariant::fromValue(item)));
        const QPointF scene = item->mapToScene(QPointF(item->width()/2, item->height()/2));
        QMouseEvent move(QEvent::MouseMove, scene, scene, Qt::NoButton, Qt::NoButton, Qt::NoModifier);
        QCoreApplication::sendEvent(window, &move);
        QMouseEvent press(QEvent::MouseButtonPress, scene, scene, Qt::LeftButton, Qt::LeftButton, Qt::NoModifier);
        QCoreApplication::sendEvent(window, &press);
        QMouseEvent release(QEvent::MouseButtonRelease, scene, scene, Qt::LeftButton, Qt::NoButton, Qt::NoModifier);
        QCoreApplication::sendEvent(window, &release);
        return true;
    };
    auto selection = [&] {
        QString result; QMetaObject::invokeMethod(model, "selectedSourcesJson", Q_RETURN_ARG(QString,result));
        QStringList sources;
        for (const auto& source: QJsonDocument::fromJson(result.toUtf8()).array())
            sources.push_back(QString::fromUtf8(QJsonDocument(source.toObject()).toJson(QJsonDocument::Compact)));
        sources.sort(); return sources.join(QLatin1Char('\n'));
    };
    auto rowForName = [&](const QString& name) {
        for (int row=0; row<model->property("count").toInt(); ++row) {
            QString actual; QMetaObject::invokeMethod(model,"rowName",Q_RETURN_ARG(QString,actual),Q_ARG(int,row));
            if (actual==name) return row;
        }
        return -1;
    };
    auto decoded = [](QObject* object) {
        if (!object) return QImage();
        const auto uri=object->property("imageSource").toString();
        if (!uri.startsWith("image://hics/")) return QImage();
        return preview_pixels(uri.mid(13));
    };
    auto colorIs = [](const QImage& image, const QColor& expected) {
        if (image.isNull()) return false;
        const QColor actual=image.pixelColor(image.width()/2,image.height()/2);
        return qAbs(actual.red()-expected.red())<3 && qAbs(actual.green()-expected.green())<3 && qAbs(actual.blue()-expected.blue())<3;
    };
    auto* view=root->findChild<QQuickItem*>("folderView");
    auto* gallery=root->findChild<QQuickItem*>("galleryView");
    auto* preview=gallery ? gallery->findChild<QObject*>("galleryPreviewModel") : nullptr;
    auto* image=gallery ? gallery->findChild<QQuickItem*>("galleryImage") : nullptr;
    auto mainReady = [&](const QColor& color) {
        return gallery && gallery->property("imageReady").toBool() && image && image->property("status").toInt()==1 && colorIs(decoded(preview), color);
    };
    // ListView delegates have visual ownership under contentItem; their QObject
    // ownership need not be beneath the ListView. Walk both graphs, deduplicated.
    auto visualObjects = [&] {
        QList<QObject*> objects;
        QList<QQuickItem*> pending;
        if (gallery) pending.push_back(gallery);
        while (!pending.isEmpty()) {
            auto* item=pending.takeLast();
            if (!objects.contains(item)) objects.push_back(item);
            for (auto* object: item->findChildren<QObject*>())
                if (!objects.contains(object)) objects.push_back(object);
            for (auto* child: item->childItems()) pending.push_back(child);
        }
        return objects;
    };
    auto thumbnailReady = [&](const QString& uri, const QColor& color) -> QString {
        if (!gallery) return {};
        for (auto* object: visualObjects()) {
            if (object==preview || object->property("requestedUri").toString()!=uri) continue;
            const auto source=object->property("imageSource").toString();
            const auto pixels=decoded(object);
            if (!colorIs(pixels,color) || pixels.width()>256 || pixels.height()>256) continue;
            // Assert the actual Qt Quick Image consumer has decoded, too.
            for (auto* child: visualObjects()) {
                auto* tile = qobject_cast<QQuickItem*>(child);
                if (!tile || child==image || child->property("source").toUrl().toString()!=source
                    || child->property("status").toInt()!=1) continue;
                auto* loader = tile->parentItem();
                while (loader && loader->objectName() != "galleryRibbonThumbnail")
                    loader = loader->parentItem();
                if (!loader || !loader->parentItem()) continue;
                auto* label = loader->parentItem()->findChild<QQuickItem*>("cutVisualName");
                if (!label || tile->height() <= 0 || tile->width() <= 0) continue;
                // The old full-card image was ready but painted over the filename.
                if (tile->mapToItem(label, QPointF(0, tile->height())).y() <= 0)
                    return source;
            }
        }
        return {};
    };
    if (stage==0) {
        if (!view || model->property("count").toInt()!=5) { fail("fixture/view"); return; }
        view->forceActiveFocus(); stage=1; key(Qt::Key_5,Qt::ControlModifier); tick(); return;
    }
    if (!gallery && stage<13) { tick(); return; }
    if (stage==1) {
        galleryGuard=gallery;
        const int row=rowForName(QStringLiteral("image-a.bmp"));
        if(row<0) { fail("image-a missing"); return; }
        QMetaObject::invokeMethod(model,"selectRow",Q_ARG(int,row),Q_ARG(int,0));
        gallery->setProperty("currentIndex",row); gallery->forceActiveFocus(); stage=2; tick(); return;
    }
    if (stage==2) {
        static bool diagnosed = false;
        if (!diagnosed && deadline.elapsed()>2500) {
            diagnosed=true;
            qWarning()<<"gallery stage2 main"<<gallery->property("entryName")<<gallery->property("currentIndex")<<gallery->property("publishing")<<gallery->property("imageReady")
                <<"preview"<<(preview ? preview->property("kind") : QVariant())<<(preview ? preview->property("errorCode") : QVariant())<<(preview ? preview->property("busy") : QVariant())
                <<"sourcebytes"<<(preview ? preview->property("imageSource").toString().size() : -1)<<"decoded"<<decoded(preview).size()<<"pixel"<<(decoded(preview).isNull()?QColor():decoded(preview).pixelColor(0,0))
                <<"image"<<(image ? image->property("status") : QVariant());
            auto* ribbon=gallery->findChild<QQuickItem*>("galleryRibbon");
            qWarning()<<"gallery ribbon"<<(ribbon ? ribbon->property("count") : QVariant())<<(ribbon ? ribbon->property("contentX") : QVariant())<<(ribbon ? ribbon->property("width") : QVariant())<<"visualobjects"<<visualObjects().size();
            int count=0;
            for(auto* candidate: visualObjects()) {
                if(candidate->metaObject()->indexOfProperty("requestedUri")>=0 && count++<12)
                    qWarning()<<"gallery decoder"<<candidate->objectName()<<candidate->property("requestedUri")<<candidate->property("kind")<<candidate->property("errorCode")<<candidate->property("busy")<<candidate->property("imageSource").toString().size();
            }
            count=0;
            for(auto* candidate: visualObjects()) {
                if(candidate->metaObject()->indexOfProperty("sourceSize")>=0 && count++<12)
                    qWarning()<<"gallery image"<<candidate->objectName()<<candidate->property("status")<<candidate->property("sourceSize")<<candidate->property("source").toString().size();
            }
        }
        if (!mainReady(Qt::red)) { tick(); return; }
        auto* dims=gallery->findChild<QQuickItem*>("galleryDimensions");
        if(!dims || !dims->isVisible() || dims->property("value").toString()!=QStringLiteral("640 × 480")){
            if(deadline.elapsed()>5000){fail("selected image dimensions");return;}
            tick();return;
        }
        auto* surface=gallery->findChild<QQuickItem*>("galleryPreviewSurface");
        if(!surface || surface->height()<180 || surface->width()<240 || image->property("paintedHeight").toDouble()<135 || image->property("paintedWidth").toDouble()<180) { fail("main preview collapsed geometry"); return; }
        auto* composition=gallery->findChild<QQuickItem*>("galleryPreviewComposition");
        auto* pane=gallery->findChild<QQuickItem*>("galleryMetadataPane");
        auto* size=gallery->findChild<QObject*>("galleryMetadataSize");
        auto* name=pane ? pane->findChild<QObject*>("cutVisualName") : nullptr;
        if (!composition || !pane || !size || !name || !pane->isVisible()
                || name->property("text").toString()!=gallery->property("entryName").toString()
                || size->property("value").toString().isEmpty()) { fail("metadata pane absent or stale"); return; }
        auto* tip = size->findChild<QObject*>("gallerySizeTip");
        const auto bytes = QFileInfo(QDir::homePath() + "/" + gallery->property("entryName").toString()).size();
        const auto exact = QLocale().toString(bytes);
        if (bytes <= 0 || size->property("exactSize").toString() != exact || !tip
            || !tip->property("text").toString().contains(exact)) { fail("gallery exact byte tooltip"); return; }
        const auto previewRect=surface->mapRectToScene(surface->boundingRect());
        const auto paneRect=pane->mapRectToScene(pane->boundingRect());
        const auto compositionRect=composition->mapRectToScene(composition->boundingRect());
        const bool beside=gallery->property("metadataBesidePreview").toBool();
        if (paneRect.width()<=0 || paneRect.height()<=0 || paneRect.right()>compositionRect.right()+1
                || (beside ? paneRect.left()<previewRect.right()+1 : paneRect.top()<previewRect.bottom()+1)) {
            fail("metadata pane does not adapt beside/below preview"); return;
        }
        qInfo()<<"PASS gallery metadata supporting pane"<<(beside ? "beside" : "below")<<previewRect<<paneRect;
        cursorUri=gallery->property("currentUri").toString();
        oldThumbnail=thumbnailReady(cursorUri,Qt::red);
        if(oldThumbnail.isEmpty()) { tick(); return; }
        stage=3;
        if(!click(gallery->findChild<QQuickItem*>("galleryNext"))) { fail("pointer Next"); return; }
        // A new name may never keep the previous source while preparing its payload.
        if (gallery->property("entryName").toString()=="image-b.bmp" && preview->property("imageSource").toString().size()>0) { fail("old payload under new name"); return; }
        tick(); return;
    }
    if (stage==3) {
        if(gallery->property("entryName").toString()!="image-b.bmp" || !mainReady(Qt::blue)) { tick(); return; }
        selected=selection(); stage=4; key(Qt::Key_Left,Qt::ControlModifier); tick(); return;
    }
    if(stage==4) {
        if(selection()!=selected || gallery->property("entryName").toString()!="image-a.bmp") { fail("Ctrl arrow changed selection/cursor"); return; }
        // Clear through the normal keyboard route so the next Shift move seeds
        // its anchor from cursor A, independently of the earlier selection B.
        stage=40; key(Qt::Key_Space,Qt::ControlModifier|Qt::ShiftModifier); tick(); return;
    }
    if(stage==40) {
        if(model->property("selectedCount").toInt()!=0) {
            qWarning()<<"gallery deselect focus"<<(window->activeFocusItem() ? window->activeFocusItem()->objectName() : QString())
                <<"class"<<(window->activeFocusItem() ? window->activeFocusItem()->metaObject()->className() : "null")
                <<"selected"<<model->property("selectedCount")<<"name"<<gallery->property("entryName");
            fail("keyboard deselect setup"); return;
        }
        stage=5; key(Qt::Key_Right,Qt::ShiftModifier); tick(); return;
    }
    if(stage==5) {
        if(model->property("selectedCount").toInt()!=2) { fail("Shift range"); return; }
        auto *summary=gallery->findChild<QQuickItem*>("gallerySummary");
        const auto facts=QJsonDocument::fromJson(model->property("selectionFacts").toString().toUtf8()).object();
        if(!summary || !summary->isVisible() || summary->property("value").toString().isEmpty()
            || facts["Count"].toString()!="2" || facts["Types"].toString().isEmpty()
            || facts["Size"].toString()!=model->property("selectedSizeBytes").toString()
            || !facts.contains("Earliest") || !facts.contains("Latest")){qWarning()<<"summary fields"<<facts.keys()<<model->property("selectedSizeBytes")<<summary;fail("selection summary");return;}
        if(!window->grabWindow().save(m_output+".summary.png")){fail("summary screenshot");return;}
        cursorUri=gallery->property("currentUri").toString(); selected=selection(); stage=6;
        QMetaObject::invokeMethod(model,"sortBy",Q_ARG(int,0),Q_ARG(bool,true)); tick(); return;
    }
    if(stage==6) {
        static bool sortDiagnosed=false;
        if(!sortDiagnosed && deadline.elapsed()>7000) {
            sortDiagnosed=true;
            const QString pending=gallery->property("pendingCursorSnapshot").toString();
            int lookup=-99;
            QMetaObject::invokeMethod(model,"rowForSourceSnapshot",Q_RETURN_ARG(int,lookup),Q_ARG(QString,pending));
            qWarning()<<"gallery sort wait"<<gallery->property("publishing")<<model->property("sorting")<<model->property("refreshing")<<model->property("busy")
                <<"epochs"<<gallery->property("publicationEpoch")<<gallery->property("pendingEpoch")<<"snapshotbytes"<<pending.size()<<"lookup"<<lookup;
        }
        if(model->property("sorting").toBool() || gallery->property("publishing").toBool()) { tick(); return; }
        if(gallery->property("currentUri").toString()!=cursorUri || selection()!=selected) { fail("sort cursor/selection identity"); return; }
        const int row=rowForName(QStringLiteral("image-a.bmp"));
        QMetaObject::invokeMethod(model,"selectRow",Q_ARG(int,row),Q_ARG(int,0));
        gallery->setProperty("currentIndex",row); stage=7; tick(); return;
    }
    if(stage==7) {
        if(!mainReady(Qt::red)) { tick(); return; }
        cursorUri=gallery->property("currentUri").toString(); oldThumbnail=thumbnailReady(cursorUri,Qt::red);
        if(oldThumbnail.isEmpty()) { tick(); return; }
        const QString path=QUrl(cursorUri).toLocalFile();
        if(QFileInfo(path).isSymLink() || QFileInfo(path).canonicalPath()!=QFileInfo(QDir::homePath()).canonicalFilePath() || QFileInfo(path).fileName()!="image-a.bmp") { fail("unsafe fixture path"); return; }
        QImage replacement(640,480,QImage::Format_RGB32); replacement.fill(Qt::green);
        if(!replacement.save(path,"BMP")) { fail("fixture rewrite"); return; }
        stage=8; QMetaObject::invokeMethod(model,"refresh"); tick(); return;
    }
    if(stage==8) {
        const QString updated=thumbnailReady(cursorUri,Qt::green);
        if(!mainReady(Qt::green) || updated.isEmpty() || updated==oldThumbnail) { tick(); return; }
        auto* zoom = gallery->findChild<QQuickItem*>("galleryZoomIn");
        stage=9; if(!click(zoom)) { fail("zoom button"); return; } tick(); return;
    }
    if(stage==9) {
        if(!gallery->property("panMode").toBool() || gallery->property("zoom").toDouble()<=1) { fail("explicit zoom"); return; }
        static int beforeRefresh = -1;
        if (beforeRefresh < 0) {
            beforeRefresh = gallery->property("publicationEpoch").toInt();
            QMetaObject::invokeMethod(model,"refresh");
            tick(); return;
        }
        if (gallery->property("publicationEpoch").toInt() <= beforeRefresh
            || gallery->property("publishing").toBool() || !mainReady(Qt::green)) { tick(); return; }
        qInfo() << "PASS: gallery zoom survives refresh of the same identity";
        auto* canvas=gallery->findChild<QQuickItem*>("galleryCanvas");
        if (!canvas) { fail("zoom canvas missing"); return; }
        const qreal maxX=qMax<qreal>(0.0,canvas->property("contentWidth").toReal()-canvas->property("width").toReal());
        const qreal maxY=qMax<qreal>(0.0,canvas->property("contentHeight").toReal()-canvas->property("height").toReal());
        if (maxX<=0 || maxY<=0) { fail("zoom canvas has no pan range"); return; }
        auto* focusLeaf=gallery->findChild<QQuickItem*>("galleryKeyboardTarget");
        if (!focusLeaf) { fail("gallery keyboard target missing"); return; }
        focusLeaf->forceActiveFocus();
        key(Qt::Key_Right); stage=90; tick(); return;
    }
    if (stage==90) {
        auto* canvas=gallery->findChild<QQuickItem*>("galleryCanvas");
        if (!canvas) { fail("zoom canvas missing"); return; }
        const qreal maxX=qMax<qreal>(0.0,canvas->property("contentWidth").toReal()-canvas->property("width").toReal());
        const qreal x=canvas->property("contentX").toReal();
        const qreal y=canvas->property("contentY").toReal();
        if (!gallery->property("panMode").toBool() || gallery->property("zoom").toDouble()<=1
                || x<=0 || x>maxX+0.5 || qAbs(y)>0.5) {
            qWarning()<<"gallery keyboard pan Right"<<x<<y<<maxX<<gallery->property("panMode")<<gallery->property("zoom");
            fail("keyboard pan Right"); return;
        }
        key(Qt::Key_Down); stage=91; tick(); return;
    }
    if (stage==91) {
        auto* canvas=gallery->findChild<QQuickItem*>("galleryCanvas");
        if (!canvas) { fail("zoom canvas missing"); return; }
        const qreal maxY=qMax<qreal>(0.0,canvas->property("contentHeight").toReal()-canvas->property("height").toReal());
        const qreal y=canvas->property("contentY").toReal();
        if (y<=0 || y>maxY+0.5) {
            qWarning()<<"gallery keyboard pan Down"<<y<<maxY;
            fail("keyboard pan Down"); return;
        }
        for (int i=0; i<200; ++i) key(Qt::Key_Right);
        for (int i=0; i<200; ++i) key(Qt::Key_Down);
        stage=92; tick(); return;
    }
    if (stage==92) {
        auto* canvas=gallery->findChild<QQuickItem*>("galleryCanvas");
        if (!canvas) { fail("zoom canvas missing"); return; }
        const qreal maxX=qMax<qreal>(0.0,canvas->property("contentWidth").toReal()-canvas->property("width").toReal());
        const qreal maxY=qMax<qreal>(0.0,canvas->property("contentHeight").toReal()-canvas->property("height").toReal());
        const qreal x=canvas->property("contentX").toReal();
        const qreal y=canvas->property("contentY").toReal();
        if (qAbs(x-maxX)>1.0 || qAbs(y-maxY)>1.0) {
            qWarning()<<"gallery keyboard pan clamp"<<x<<maxX<<y<<maxY;
            fail("keyboard pan not clamped to Flickable bounds"); return;
        }
        key(Qt::Key_Left); key(Qt::Key_Up); stage=93; tick(); return;
    }
    if (stage==93) {
        auto* canvas=gallery->findChild<QQuickItem*>("galleryCanvas");
        if (!canvas) { fail("zoom canvas missing"); return; }
        const qreal maxX=qMax<qreal>(0.0,canvas->property("contentWidth").toReal()-canvas->property("width").toReal());
        const qreal maxY=qMax<qreal>(0.0,canvas->property("contentHeight").toReal()-canvas->property("height").toReal());
        const qreal x=canvas->property("contentX").toReal();
        const qreal y=canvas->property("contentY").toReal();
        if (!(x<maxX-0.5 && x>=0 && y<maxY-0.5 && y>=0)) {
            qWarning()<<"gallery keyboard pan Left/Up"<<x<<maxX<<y<<maxY;
            fail("keyboard pan Left/Up"); return;
        }
        key(Qt::Key_Escape); stage=94; tick(); return;
    }
    if (stage==94) {
        auto* canvas=gallery->findChild<QQuickItem*>("galleryCanvas");
        if (!canvas) { fail("zoom canvas missing"); return; }
        if (gallery->property("zoom").toDouble()!=1 || gallery->property("panMode").toBool()
                || qAbs(canvas->property("contentX").toReal())>0.01
                || qAbs(canvas->property("contentY").toReal())>0.01) {
            qWarning()<<"gallery Escape reset"<<gallery->property("zoom")<<gallery->property("panMode")
                <<canvas->property("contentX")<<canvas->property("contentY");
            fail("Escape resets zoom/pan"); return;
        }
        qInfo()<<"PASS gallery keyboard pan clamp and Escape reset";
        auto* focusLeaf=gallery->findChild<QQuickItem*>("galleryKeyboardTarget");
        if (!focusLeaf) { fail("gallery keyboard target missing before zoom"); return; }
        // Restore the dedicated focus leaf before exercising keyboard zoom after
        // Escape; Equal is the unshifted '+' key on the same QML route.
        focusLeaf->forceActiveFocus();
        key(Qt::Key_Equal); stage=95; tick(); return;
    }
    if (stage==95) {
        if (gallery->property("zoom").toDouble()<=1 || !gallery->property("panMode").toBool()) {
            fail("keyboard zoom before fit reset"); return;
        }
        key(Qt::Key_0); stage=10; tick(); return;
    }
    if(stage==10) {
        if(gallery->property("zoom").toDouble()!=1) { fail("fit reset"); return; }
        stage=11; if(!click(gallery->findChild<QQuickItem*>("galleryProperties"))) { fail("pointer properties"); return; } tick(); return;
    }
    if(stage==11) {
        auto* properties=root->findChild<QObject*>("propertiesDialog");
        if(!properties || !properties->property("opened").toBool()) { tick(); return; }
        stage=12; key(Qt::Key_Escape); tick(); return;
    }
    if(stage==12) {
        auto* properties=root->findChild<QObject*>("propertiesDialog");
        if(properties && properties->property("visible").toBool()) { tick(); return; }
        if(!galleryGuard || !view->hasActiveFocus()) { fail("properties focus return"); return; }
        selected=selection();
        auto* surface=gallery->findChild<QQuickItem*>("galleryPreviewSurface");
        QMetaObject::invokeMethod(gallery,"ensureItemVisible",Q_ARG(QVariant,QVariant::fromValue(surface)));
        stage=13; frame=window->contentItem()->grabToImage();
        if(!frame) { fail("grab"); return; }
        connect(frame.data(),&QQuickItemGrabResult::ready,this,[this] {
            if(!frame->saveToFile(m_output+".gallery.png")) { finishSmoke(591); return; }
            frame.clear(); stage=14; check();
        }); return;
    }
    if(stage==13) { tick(); return; }
    if(stage==14) { stage=15; key(Qt::Key_2,Qt::ControlModifier); tick(); return; }
    if(stage==15) {
        if(view && view->property("galleryActive").toBool()) { tick(); return; }
        if(selection()!=selected) { fail("view switch lost selection"); return; }
        qInfo()<<"PASS gallery actual main/thumbnail pixels, pointer next/properties, modifiers, identity refresh/sort, zoom, focus and view switch";
        m_galleryDone = true; tick(); return;
    }
    tick(); return;
}
