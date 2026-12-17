// REQ-META-026: a file without an extension must show its content type, and the type
// shown must be the one the row delegate actually receives — not a role nobody reads.
// The fixture is a private real directory created by gui-smoke.py; nothing here writes
// files, opens the source or assigns row data.
if (qEnvironmentVariableIntValue("HICS_FM_SMOKE_MIME") == 1 && !m_mimeDone) {
    struct MimeSmokeState {
        int stage = 0;
        QElapsedTimer deadline;
        QSharedPointer<QQuickItemGrabResult> frame;
        QPointer<QQuickItem> card;
        QString typeText;
        bool sawExpectedType = false;
    };
    static MimeSmokeState mime;
    if (!mime.deadline.isValid()) mime.deadline.start();
    auto fail = [&](int code, const char* reason) {
        std::fprintf(stderr, "mime smoke stage=%d: %s\n", mime.stage, reason);
        finishSmoke(code);
    };
    if (mime.deadline.elapsed() > 20000) { fail(870, "20 second readiness bound"); return; }
    auto tick = [&] { QTimer::singleShot(25, this, &SmokeProbe::check); };
    auto* view = root->findChild<QQuickItem*>("folderView");
    auto* viewport = root->findChild<QQuickItem*>("listViewport");
    auto* cards = qobject_cast<QAbstractItemModel*>(model);
    if (!view || !viewport || !cards) { fail(871, "list view or projection unavailable"); return; }
    if (mime.stage == 0) {
        const QString expected = qEnvironmentVariable("HICS_FM_TEST_MIME_EXPECT");
        const QString fixtureName = qEnvironmentVariable("HICS_FM_TEST_MIME_NAME");
        if (expected.isEmpty() || fixtureName.isEmpty()) { fail(872, "probe expects configured name/type"); return; }
        const QString rareName = qEnvironmentVariable("HICS_FM_TEST_MIME_RARE_NAME");
        const QString rareType = qEnvironmentVariable("HICS_FM_TEST_MIME_RARE_TYPE");
        const QString rareIcon = qEnvironmentVariable("HICS_FM_TEST_MIME_RARE_ICON");
        if (rareName.isEmpty() || rareType.isEmpty() || rareIcon.isEmpty()) { fail(882, "rare MIME fixture expectations are not configured"); return; }
        int fixtureRow = -1;
        int typedRow = -1;
        int rareRow = -1;
        for (int row = 0; row < cards->rowCount(); ++row) {
            QString name = cards->data(cards->index(row, 0), FolderModelShim::NameRole).toString()
                .remove(QChar(0x2068)).remove(QChar(0x2069));
            const auto mime = cards->data(cards->index(row, 0), FolderModelShim::MimeRole).toString();
            if (name == fixtureName) { fixtureRow = row; }
            if (name == rareName) rareRow = row;
            // A second, name-identifiable image proves the column is not simply always
            // reporting one type.
            if (name.endsWith(QStringLiteral(".png")) && mime == expected) typedRow = row;
            if (name.endsWith(QStringLiteral(".txt")) && mime == expected) { fail(873, "text row carries the image type"); return; }
        }
        if (fixtureRow < 0 || typedRow < 0 || rareRow < 0) {
            qWarning() << "mime smoke: fixture rows" << fixtureRow << typedRow << rareRow << "expected" << expected;
            fail(874, "extensionless, named image or rare MIME row missing"); return;
        }
        const auto rareMime = cards->data(cards->index(rareRow, 0), FolderModelShim::MimeRole).toString();
        const auto rareIconActual = cards->data(cards->index(rareRow, 0), FolderModelShim::IconRole).toString();
        if (rareMime != rareType || rareIconActual != rareIcon) {
            qWarning() << "mime smoke: rare row type" << rareMime << "icon" << rareIconActual << "expected" << rareType << rareIcon;
            fail(883, "rare MIME subtype did not use its sub-class-of parent icon"); return;
        }
        // The extensionless row's type is the content type, and the localized description
        // came from the same answer on the worker.
        const auto actual = cards->data(cards->index(fixtureRow, 0), FolderModelShim::MimeRole).toString();
        const auto description = cards->data(cards->index(fixtureRow, 0), FolderModelShim::TypeDescriptionRole).toString();
        if (actual != expected || description.isEmpty() || description == expected) {
            qWarning() << "mime smoke: extensionless row type" << actual << "description" << description << "expected" << expected;
            fail(875, "extensionless file did not receive its content MIME (REQ-META-026)"); return;
        }
        QMetaObject::invokeMethod(model, "selectRow", Q_ARG(int, fixtureRow), Q_ARG(int, 0));
        view->setProperty("currentIndex", fixtureRow);
        view->forceActiveFocus();
        mime.stage = 1;
        tick();
        return;
    }
    if (mime.stage == 1) {
        if (viewport->property("moving").toBool()) { tick(); return; }
        QQuickItem* card = nullptr;
        QMetaObject::invokeMethod(
            viewport, "itemAtIndex", Q_RETURN_ARG(QQuickItem*, card), Q_ARG(int, view->property("currentIndex").toInt()));
        if (!card) { tick(); return; }
        // The type cell is the delegate's own `fileType` label: what a user reads in the
        // Type column, reached through the visual item tree.
        QQuickItem* label = card->findChild<QQuickItem*>("fileType");
        if (!label) { mime.card = card; mime.stage = 2; tick(); return; }
        mime.card = label;
        const QString text = label->property("text").toString();
        if (text.isEmpty() || text == QStringLiteral("File")) {
            qWarning() << "mime smoke: type cell text" << text;
            fail(876, "type column shows no description for the extensionless file"); return;
        }
        const auto rect = label->mapRectToScene(label->boundingRect());
        if (!label->isVisible() || rect.width() < 8 || rect.height() < 4) { fail(877, "type cell not laid out"); return; }
        mime.typeText = text;
        // Wait for a settled frame before reading pixels and saving the evidence.
        static int frames = 0;
        if (++frames < 3) { tick(); return; }
        mime.frame = window->contentItem()->grabToImage();
        mime.stage = 3;
        tick();
        return;
    }
    if (mime.stage == 2) {
        // No `fileType` item yet: the delegate may still be in its first polish. Give the
        // reuse cache one more frame, then fail rather than pass on a role alone.
        static int attempts = 0;
        if (++attempts > 40) { fail(878, "delegate type cell never appeared"); return; }
        tick();
        return;
    }
    if (mime.stage == 3) {
        if (!mime.frame || mime.frame->image().isNull()) { tick(); return; }
        const auto image = mime.frame->image();
        if (image.isNull() || image.width() < 200 || image.height() < 100) { fail(879, "frame too small"); return; }
        const auto path = m_output + ".mime.png";
        if (!mime.frame->saveToFile(path)) { fail(880, "cannot save MIME frame"); return; }
        // The type text was rendered: a frame whose pixels are all one colour means the
        // label was not painted, whatever its `text` property says.
        QSet<QRgb> colours;
        for (int y = 0; y < image.height(); y += 3)
            for (int x = 0; x < image.width(); x += 3) colours.insert(image.pixel(x, y));
        if (colours.size() < 12) { fail(881, "frame is effectively blank"); return; }
        std::fprintf(stderr, "PASS mime: extensionless row typed %s, rare subtype icon %s through parent, Type column shows \"%s\", frame %s\n",
            qPrintable(qEnvironmentVariable("HICS_FM_TEST_MIME_EXPECT")), qPrintable(qEnvironmentVariable("HICS_FM_TEST_MIME_RARE_ICON")), qPrintable(mime.typeText),
            qPrintable(path));
        mime.frame.clear();
        m_mimeDone = true;
        tick();
        return;
    }
}