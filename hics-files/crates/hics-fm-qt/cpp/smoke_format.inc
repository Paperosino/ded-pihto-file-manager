// Synthetic numeric/UI fixture: no large filesystem object is claimed or created.
// Include inside SmokeProbe::check() after the initial directory is ready.
if (qEnvironmentVariableIntValue("HICS_FM_SMOKE_FORMAT") == 1) {
    struct FormatSmokeState {
        bool done = false;
        int stage = 0;
        int sample = 0;
        int scrollAttempts = 0;
        int visibleFrames = 0;
        QLocale previousLocale;
        QElapsedTimer deadline;
        QSharedPointer<QQuickItemGrabResult> grab;
    };
    static FormatSmokeState formatSmoke;
    if (!formatSmoke.done) {
        if (!formatSmoke.deadline.isValid()) formatSmoke.deadline.start();
        auto fail = [&](int code, const char* reason) {
            std::fprintf(stderr, "synthetic format stage=%d sample=%d: %s\n", formatSmoke.stage, formatSmoke.sample, reason);
            QLocale::setDefault(formatSmoke.previousLocale);
            QCoreApplication::exit(code);
        };
        if (formatSmoke.deadline.elapsed() > 10000) { fail(830, "10 second readiness bound"); return; }
        auto tick = [&] { QTimer::singleShot(25, this, &SmokeProbe::check); };
        FormatHelper format;
        auto* properties = root->findChild<QObject*>("propertiesDialog");
        auto* metadata = root->findChild<QObject*>("propertiesModel");
        auto* sizeField = root->findChild<QObject*>("propertiesSizeField");
        if (!properties || !metadata || !sizeField) { fail(831, "Properties fixture objects unavailable"); return; }
        const QString samples[]{QStringLiteral("9007199254740993"), QStringLiteral("18446744073709551615")};
        const QLocale locales[]{QLocale(QStringLiteral("ru_RU")), QLocale(QStringLiteral("en_US"))};
        if (formatSmoke.stage == 0) {
            const bool unitsPresent = qEnvironmentVariableIsSet("HICS_FM_SIZE_UNITS");
            const auto oldUnits = qgetenv("HICS_FM_SIZE_UNITS");
            bool helpersCorrect = true;
            for (const auto& locale : locales) {
                QLocale::setDefault(locale);
                // Exercise the production QML detail formatter without claiming
                // that this synthetic numeric fixture is a visible report scenario.
                auto* report = root->findChild<QObject*>("copyReportDialog");
                const QVariant row = QVariantMap{{QStringLiteral("uri"), QStringLiteral("file:///synthetic")},
                    {QStringLiteral("completedSteps"), QVariantList{}},
                    {QStringLiteral("completedStepCount"), 12345}};
                QVariant details;
                helpersCorrect = helpersCorrect && report
                    && QMetaObject::invokeMethod(report, "fullText", Q_RETURN_ARG(QVariant, details), Q_ARG(QVariant, row))
                    && details.toString().contains(locale.toString(12345));
                for (const int count : {0, 999, 1000, 12345, 2147483647})
                    helpersCorrect = helpersCorrect && format.number(count) == locale.toString(count);
                for (const auto& sample : samples) {
                    bool ok = false;
                    const auto value = sample.toULongLong(&ok);
                    helpersCorrect = helpersCorrect && ok && format.exactBytesText(sample) == locale.toString(value);
                }
                helpersCorrect = helpersCorrect && format.exactBytesText(QStringLiteral("0")) == locale.toString(qulonglong(0));
                for (const auto& invalid : {QString(), QStringLiteral("-1"), QStringLiteral("+1"), QStringLiteral(" 1"),
                    QStringLiteral("1 "), QStringLiteral("1.0"), QStringLiteral("１２"), QStringLiteral("340282366920938463463374607431768211456"), QString(100, QLatin1Char('9'))})
                    helpersCorrect = helpersCorrect && format.exactBytesText(invalid).isEmpty() && format.dataSizeText(invalid).isEmpty();
                qunsetenv("HICS_FM_SIZE_UNITS");
                for (const qint64 value : {qint64(1034), qint64(1048576), qint64(1000000000)}) {
                    const auto expected = locale.formattedDataSize(value, 2, QLocale::DataSizeSIFormat);
                    helpersCorrect = helpersCorrect && format.dataSizeText(QString::number(value)) == expected;
                }
                const auto pair = format.spacePair("1500000000", "500000000");
                const auto gb = locale.formattedDataSize(1000000000, 2, QLocale::DataSizeSIFormat).section(' ', -1);
                helpersCorrect &= pair.size() == 2 && pair.first() == locale.toString(1.5, 'f', 2) + " " + gb
                    && pair.last() == locale.toString(0.5, 'f', 2) + " " + gb;
                const auto close = format.spacePair("1000000001", "1000000000");
                helpersCorrect &= close.size() == 2 && close.first() != close.last()
                    && format.spacePair("invalid", "0").isEmpty();
                const QString unsignedMax = QStringLiteral("18446744073709551615");
                const QString u128Max = QStringLiteral("340282366920938463463374607431768211455");
                const auto maximumHuman = format.dataSizeText(unsignedMax);
                const auto totalHuman = format.dataSizeText(u128Max);
                QString expectedExact = QStringLiteral("340 282 366 920 938 463 463 374 607 431 768 211 455");
                expectedExact.replace(QLatin1Char(' '), locale.groupSeparator());
                helpersCorrect = helpersCorrect && !maximumHuman.isEmpty() && !totalHuman.isEmpty()
                    && !maximumHuman.contains(unsignedMax) && totalHuman.size() < 30
                    && format.exactBytesText(u128Max) == expectedExact
                    && !format.dataSizeText(QStringLiteral("18446744073709551616")).isEmpty()
                    && format.dataRate(1000000) == QCoreApplication::translate("FormatHelper", "%1/s").arg(locale.formattedDataSize(1000000, 2, QLocale::DataSizeSIFormat))
                    && format.dataRate(-1).isEmpty();
                if (locale.language() == QLocale::Russian) {
                    helpersCorrect = helpersCorrect && format.dataSize(1000).endsWith(QStringLiteral(" кБ"))
                        && format.dataSize(1000000).endsWith(QStringLiteral(" МБ"));
                }
                qputenv("HICS_FM_SIZE_UNITS", "iec");
                if (locale.language() == QLocale::Russian) {
                    helpersCorrect = helpersCorrect && format.dataRate(1024).contains(QStringLiteral("КиБ"))
                        && format.spacePair("2097152", "1048576").value(0).endsWith(QStringLiteral(" МиБ"))
                        && format.dataSizeText(u128Max).endsWith(QStringLiteral(" ЭиБ"));
                }
                for (const qint64 value : {qint64(1024), qint64(1048576)}) {
                    const auto expected = locale.language() == QLocale::Russian
                        ? locale.toString(1.0, 'f', 2) + (value == 1024 ? QStringLiteral(" КиБ") : QStringLiteral(" МиБ"))
                        : locale.formattedDataSize(value, 2, QLocale::DataSizeIecFormat);
                    helpersCorrect = helpersCorrect && format.dataSize(value) == expected && format.dataSizeText(QString::number(value)) == expected
                        && expected != locale.formattedDataSize(value, 2, QLocale::DataSizeTraditionalFormat);
                }
                qputenv("HICS_FM_SIZE_UNITS", "bytes");
                const auto suffix = format.dataSize(0).mid(1);
                const auto exactSmall = locale.toString(1536) + suffix;
                const auto exactLarge = expectedExact + suffix;
                if (suffix.isEmpty() || format.dataSize(1536) != exactSmall
                    || format.dataSizeText(u128Max) != exactLarge
                    || format.spacePair(u128Max, QStringLiteral("1536")) != QStringList{exactLarge, exactSmall}
                    || !format.dataRate(1536).contains(exactSmall)
                    || !format.dataSize(-1).isEmpty()) {
                    fail(832, "bytes mode must preserve localized 1536, u128 maximum, free space and rate"); return;
                }
            }
            if (unitsPresent) qputenv("HICS_FM_SIZE_UNITS", oldUnits); else qunsetenv("HICS_FM_SIZE_UNITS");
            QLocale::setDefault(formatSmoke.previousLocale);
            if (!helpersCorrect) { fail(832, "exact u64/invalid input/ru-en SI-IEC and QML report count contract"); return; }
            // Deterministic timestamps: epoch/negative instants, exact fractions,
            // locale month/day order, independently offset DST instants and invalid input.
            const bool hadTz = qEnvironmentVariableIsSet("TZ");
            const auto previousTz = qgetenv("TZ");
            bool timesCorrect = true;
            auto instant = [](const char* iso) { return QDateTime::fromString(QString::fromLatin1(iso), Qt::ISODate).toSecsSinceEpoch(); };
            for (const auto* zone : {"UTC", "Europe/Moscow", "Asia/Tokyo"}) {
                qputenv("TZ", zone); tzset();
                for (const auto& locale : locales) {
                    QLocale::setDefault(locale);
                    for (const qint64 stamp : {qint64(1), qint64(4133980799), instant("2026-11-12T12:00:00Z")}) {
                        const auto local = QDateTime::fromSecsSinceEpoch(stamp).toLocalTime();
                        const auto exactTime = format.exactTimeText(QString::number(stamp), 123456789);
                        timesCorrect = timesCorrect && exactTime.contains(locale.toString(local.date(), QLocale::LongFormat))
                            && exactTime.contains(QStringLiteral("123456789")) && exactTime.contains(QStringLiteral("UTC"))
                            && !format.relativeTimeText(QString::number(stamp)).isEmpty();
                    }
                    const auto reference = instant("2026-11-28T12:00:00Z");
                    for (const auto* invalid : {"-1","0","4133980800","9223372036854775807"})
                        timesCorrect &= format.exactTimeText(invalid) == "—" && format.relativeTimeText(invalid) == "—";
                    for (int delta : {-604800, -518400, -60, -59, 1, 59, 60, 86400}) {
                        const auto t = reference + delta;
                        const auto expected = delta > 0 || delta <= -604800
                            ? locale.toString(QDateTime::fromSecsSinceEpoch(t).toLocalTime().date(), QLocale::ShortFormat)
                            : format.relativeTime(t, reference);
                        timesCorrect &= format.relativeTimeText(QString::number(t), reference) == expected;
                    }
                    const auto monthDay = format.relativeTime(instant("2026-11-12T12:00:00Z"), reference);
                    timesCorrect = timesCorrect && !monthDay.contains(QStringLiteral("2026"))
                        && monthDay.contains(locale.monthName(11, QLocale::LongFormat), Qt::CaseInsensitive);
                    // Forty threshold-adjacent values per timezone (spec test matrix).
                    for (qint64 delta : {qint64(-31536001), qint64(-31536000), qint64(-31535999), qint64(-604801), qint64(-604800),
                        qint64(-604799), qint64(-172801), qint64(-172800), qint64(-172799), qint64(-86401), qint64(-86400),
                        qint64(-86399), qint64(-7201), qint64(-7200), qint64(-7199), qint64(-3601), qint64(-3600),
                        qint64(-3599), qint64(-61), qint64(-60), qint64(-59), qint64(-1), qint64(0), qint64(1), qint64(59),
                        qint64(60), qint64(61), qint64(3599), qint64(3600), qint64(3601), qint64(86399), qint64(86400),
                        qint64(86401), qint64(172799), qint64(172800), qint64(604799), qint64(604800), qint64(31535999),
                        qint64(31536000), qint64(31536001)})
                        timesCorrect = timesCorrect && !format.relativeTime(reference + delta, reference).isEmpty();
                }
            }
            qputenv("TZ", "Europe/Berlin"); tzset();
            const auto dstNow = instant("2026-03-29T22:15:00Z"); // 00:15 CEST, March 30
            timesCorrect &= format.exactTime(instant("2026-01-15T12:00:00Z")).contains("UTC+01:00")
                         && format.exactTime(instant("2026-07-15T12:00:00Z")).contains("UTC+02:00");
            const auto dstThen = instant("2026-03-29T00:30:00Z"); // 01:30 CET, March 29
            const auto expectedYesterday = QCoreApplication::translate("hics", "yesterday, %1")
                .arg(QLocale().toString(QDateTime::fromSecsSinceEpoch(dstThen).toLocalTime().time(), QLocale::ShortFormat));
            timesCorrect = timesCorrect && format.relativeTime(dstThen, dstNow) == expectedYesterday;
            for (const auto& invalid : {QString(), QStringLiteral("-"), QStringLiteral("+1"), QStringLiteral(" 0"),
                QStringLiteral("1.0"), QStringLiteral("9223372036854775808")})
                timesCorrect = timesCorrect && format.exactTimeText(invalid).isEmpty() && format.relativeTimeText(invalid).isEmpty();
            timesCorrect = timesCorrect && format.exactTime(0, 1000000000).isEmpty()
                && format.exactTime(std::numeric_limits<qint64>::max()).isEmpty();
            if (hadTz) qputenv("TZ", previousTz); else qunsetenv("TZ");
            tzset();
            QLocale::setDefault(formatSmoke.previousLocale);
            if (!timesCorrect) { fail(852, "epoch/signed/nanoseconds/local date/DST/time threshold contract"); return; }
            // Native cache role fixture: selected stable identity must survive a real
            // metadata patch, and a no-op surviving row must not emit dataChanged.
            FolderModelShim shim;
            UiRow row{};
            row.name = ::rust::String("synthetic-format-row"); row.uri = ::rust::String("file:///synthetic-format-row");
            row.modified = 0; row.modified_available = true; row.modified_nsec = 123456789;
            row.id = 1; row.size = 9007199254740993LL; row.allocated = 9007199254740992LL;
            row.kind_id = ::rust::String("file"); row.mime = ::rust::String("image/png"); row.icon = ::rust::String("image");
            shim.append_rows({&row, 1});
            const SelectionChange selected{0, true}; shim.update_selection({&selected, 1});
            const auto index = shim.index(0, 0);
            if (shim.data(index, FolderModelShim::SizeBytesRole).toString() != samples[0]
                || shim.data(index, FolderModelShim::AllocatedBytesRole).toString() != QStringLiteral("9007199254740992")) {
                fail(833, "decimal cache roles rounded before QML"); return;
            }
            if (!shim.data(index, FolderModelShim::ModifiedAvailableRole).toBool()
                || shim.data(index, FolderModelShim::ModifiedTextRole).toString() != QStringLiteral("0")
                || shim.data(index, FolderModelShim::ModifiedNsecRole).toUInt() != 123456789) {
                fail(853, "epoch zero or nanoseconds lost in projection"); return;
            }
            FolderModelShim inserted;
            const RowInsertion insertion{0, row};
            if (!inserted.patch_rows({}, {&insertion, 1})
                || inserted.data(inserted.index(0, 0), FolderModelShim::SizeBytesRole).toString() != samples[0]
                || inserted.data(inserted.index(0, 0), FolderModelShim::MimeRole).toString() != QStringLiteral("image/png")) {
                fail(842, "new refresh row dropped metadata during insertion"); return;
            }
            int emissions = 0;
            QList<int> changedRoles;
            const auto connection = QObject::connect(&shim, &QAbstractItemModel::dataChanged, &shim,
                [&](const QModelIndex&, const QModelIndex&, const QList<int>& roles) { ++emissions; changedRoles = roles; });
            RowInsertion update{0, row};
            if (!shim.update_rows({&update, 1}) || emissions != 0) { fail(834, "no-op metadata patch emitted"); return; }
            update.entry.size = 9007199254740995LL; update.entry.allocated = 9007199254740994LL;
            update.entry.modified = 123; update.entry.mime = ::rust::String("image/jpeg");
            update.entry.modified_nsec = 987654321;
            update.entry.icon = ::rust::String("photo"); update.entry.kind_id = ::rust::String("special");
            update.entry.name_hex = ::rust::String("FF"); update.entry.link_badge = ::rust::String("2");
            if (!shim.update_rows({&update, 1}) || emissions != 1
                || !shim.data(index, FolderModelShim::SelectedRole).toBool()
                || shim.data(index, FolderModelShim::SizeBytesRole).toString() != QStringLiteral("9007199254740995")
                || shim.data(index, FolderModelShim::AllocatedBytesRole).toString() != QStringLiteral("9007199254740994")
                || shim.data(index, FolderModelShim::MimeRole).toString() != QStringLiteral("image/jpeg")
                || shim.data(index, FolderModelShim::IconRole).toString() != QStringLiteral("photo")
                || shim.data(index, FolderModelShim::ModifiedRole).toLongLong() != 123
                || shim.data(index, FolderModelShim::ModifiedTextRole).toString() != QStringLiteral("123")
                || shim.data(index, FolderModelShim::ModifiedNsecRole).toUInt() != 987654321
                || !shim.data(index, FolderModelShim::ModifiedAvailableRole).toBool()
                || shim.data(index, FolderModelShim::ClassRole).toString() != QStringLiteral("special")
                || shim.data(index, FolderModelShim::NameHexRole).toString() != QStringLiteral("FF")
                || shim.data(index, FolderModelShim::LinkBadgeRole).toString() != QStringLiteral("2")
                || changedRoles.size() != 12
                || changedRoles.contains(FolderModelShim::SelectedRole) || changedRoles.contains(FolderModelShim::NameRole)) {
                fail(835, "metadata refresh lost precision, fields or selection"); return;
            }
            for (int role : {FolderModelShim::SizeRole, FolderModelShim::SizeBytesRole, FolderModelShim::AllocatedRole,
                FolderModelShim::AllocatedBytesRole, FolderModelShim::ModifiedRole, FolderModelShim::ModifiedTextRole,
                FolderModelShim::ModifiedNsecRole, FolderModelShim::MimeRole,
                FolderModelShim::IconRole, FolderModelShim::ClassRole, FolderModelShim::NameHexRole, FolderModelShim::LinkBadgeRole})
                if (!changedRoles.contains(role)) { fail(836, "metadata refresh omitted changed role"); return; }
            if (!shim.update_rows({&update, 1}) || emissions != 1) { fail(837, "second no-op patch emitted"); return; }
            update.entry.size = -1; update.entry.allocated = -1;
            update.entry.modified_available = false;
            if (!shim.update_rows({&update, 1}) || !shim.data(index, FolderModelShim::SizeBytesRole).toString().isEmpty()
                || !shim.data(index, FolderModelShim::AllocatedBytesRole).toString().isEmpty()
                || shim.data(index, FolderModelShim::ModifiedAvailableRole).toBool()
                || !shim.data(index, FolderModelShim::ModifiedTextRole).toString().isEmpty()) {
                fail(838, "unknown metadata became a false zero"); return;
            }
            QObject::disconnect(connection);
            metadata->setProperty("displayName", QStringLiteral("Synthetic byte-count formatting fixture — not filesystem metadata"));
            metadata->setProperty("requestedUri", QString());
            metadata->setProperty("kind", 2);
            metadata->setProperty("error", QString());
            metadata->setProperty("busy", false);
            QMetaObject::invokeMethod(properties, "open");
            formatSmoke.stage = 1; tick(); return;
        }
        if (formatSmoke.stage == 1) {
            if (!properties->property("opened").toBool()) { tick(); return; }
            QLocale::setDefault(locales[formatSmoke.sample / 2]);
            metadata->setProperty("size", QString());
            metadata->setProperty("size", samples[formatSmoke.sample % 2]);
            formatSmoke.stage = 2; tick(); return;
        }
        if (formatSmoke.stage == 2) {
            const auto locale = locales[formatSmoke.sample / 2];
            const auto expected = locale.toString(samples[formatSmoke.sample % 2].toULongLong());
            const auto actual = sizeField->property("value").toString();
            const auto human = format.dataSizeText(samples[formatSmoke.sample % 2]);
            if (!actual.contains(expected) || human.isEmpty() || !actual.contains(human)
                || (format.usesExactSizes() && actual != human)) {
                qWarning() << "synthetic Properties exact count" << "expected" << expected << "actual" << actual;
                fail(839, "actual QML Properties value rounded decimal source"); return;
            }
            std::fprintf(stderr, "PASS synthetic Properties %s bytes=%s\n", qPrintable(locale.name()), qPrintable(actual));
            if (++formatSmoke.sample < 4) { formatSmoke.stage = 1; tick(); return; }
            formatSmoke.stage = 20; tick(); return;
        }
        if (formatSmoke.stage == 20) {
            auto* scroll = root->findChild<QObject*>("propertiesScroll");
            auto* viewport = scroll ? qobject_cast<QQuickItem*>(scroll->property("contentItem").value<QObject*>()) : nullptr;
            auto* field = qobject_cast<QQuickItem*>(sizeField);
            if (!viewport || !field || !field->isVisible()) { fail(843, "size field or scroll viewport unavailable"); return; }
            const auto viewportRect = viewport->mapRectToScene(viewport->boundingRect());
            const auto fieldRect = field->mapRectToScene(field->boundingRect());
            const QRectF windowRect(0, 0, window->width(), window->height());
            if (fieldRect.height() > viewportRect.height() || fieldRect.width() > viewportRect.width() + 1) {
                fail(844, "entire size field cannot fit viewport"); return;
            }
            if (!viewportRect.adjusted(-1, -1, 1, 1).contains(fieldRect) || !windowRect.contains(fieldRect)) {
                formatSmoke.visibleFrames = 0;
                if (viewport->property("moving").toBool()) { tick(); return; }
                if (++formatSmoke.scrollAttempts > 20) {
                    qWarning() << "synthetic size scroll failed" << "field" << fieldRect << "viewport" << viewportRect;
                    fail(845, "real wheel input cannot reveal size field"); return;
                }
                const int direction = fieldRect.bottom() > viewportRect.bottom() ? -1 : 1;
                // Reduce the wheel step near the target so a short viewport cannot
                // oscillate past both edges of a nearly viewport-sized field.
                const int distance = std::max(1, std::min(80, int(std::abs(fieldRect.center().y() - viewportRect.center().y()))));
                // Move the real pointer first, as the production wheel probes do:
                // Qt's popup/window input delivery also tracks pointer hover state.
                // Stay in the scroll gutter rather than a selectable TextArea value.
                const auto position = QPointF(viewportRect.right() - 2, viewportRect.center().y());
                const ulong stamp = 200000 + static_cast<ulong>(formatSmoke.scrollAttempts) * 1000;
                QMouseEvent move(QEvent::MouseMove, position, position, Qt::NoButton, Qt::NoButton, Qt::NoModifier);
                move.setTimestamp(stamp);
                QCoreApplication::sendEvent(window, &move);
                const auto beforeY = viewport->property("contentY").toDouble();
                QWheelEvent wheel(position, position, QPoint(0, direction * distance), QPoint(0, direction * std::max(1, distance * 120 / 80)),
                    Qt::NoButton, Qt::NoModifier, Qt::NoScrollPhase, false);
                wheel.setTimestamp(stamp + 10);
                QCoreApplication::sendEvent(window, &wheel);
                qWarning() << "synthetic real wheel" << formatSmoke.scrollAttempts << "position" << position << "accepted" << wheel.isAccepted()
                    << "yBefore" << beforeY << "yAfter" << viewport->property("contentY")
                    << "contentHeight" << viewport->property("contentHeight") << "field" << fieldRect;
                tick(); return;
            }
            if (viewport->property("moving").toBool() || ++formatSmoke.visibleFrames < 2) { tick(); return; }
            // TextArea's plain text getter returns U+0020 for U+00A0. Keep
            // all digits, separator positions, punctuation and units exact.
            const auto expectedText = sizeField->property("value").toString();
            auto plainText = expectedText;
            plainText.replace(QChar(0x00a0), QLatin1Char(' '));
            std::function<QQuickItem*(QQuickItem*)> findValue = [&](QQuickItem* item) -> QQuickItem* {
                if (item->property("readOnly").toBool()) {
                    const auto text = item->property("text").toString();
                    if (text == expectedText || text == plainText) return item;
                }
                for (auto* child : item->childItems()) if (auto* value = findValue(child)) return value;
                return nullptr;
            };
            auto* value = findValue(field);
            if (!value) { fail(846, "actual readable size text item unavailable"); return; }
            const auto valueRect = value->mapRectToScene(value->boundingRect());
            const qreal usableHeight = value->height() - value->property("topPadding").toDouble() - value->property("bottomPadding").toDouble();
            const qreal usableWidth = value->width() - value->property("leftPadding").toDouble() - value->property("rightPadding").toDouble();
            if (!viewportRect.adjusted(-1, -1, 1, 1).contains(valueRect) || !windowRect.contains(valueRect)
                || value->property("contentHeight").toDouble() > usableHeight + 1
                || value->property("contentWidth").toDouble() > usableWidth + 1) {
                qWarning() << "synthetic size text clipped" << "value" << valueRect << "viewport" << viewportRect
                    << "content" << value->property("contentWidth") << value->property("contentHeight")
                    << "usable" << usableWidth << usableHeight;
                fail(847, "exact size text is clipped"); return;
            }
            qWarning() << "PASS synthetic size visible" << "field" << fieldRect << "value" << valueRect << "viewport" << viewportRect
                << "contentY" << viewport->property("contentY") << "wheelAttempts" << formatSmoke.scrollAttempts;
            formatSmoke.grab = window->contentItem()->grabToImage();
            if (!formatSmoke.grab) { fail(840, "cannot capture synthetic Properties"); return; }
            formatSmoke.stage = 3; tick(); return;
        }
        if (formatSmoke.stage == 3) {
            if (!formatSmoke.grab || formatSmoke.grab->image().isNull()) { tick(); return; }
            if (!formatSmoke.grab->saveToFile(m_output + ".synthetic-format.png")) { fail(841, "cannot save synthetic screenshot"); return; }
            formatSmoke.grab.clear();
            QLocale::setDefault(formatSmoke.previousLocale);
            const auto uri = qEnvironmentVariable("HICS_FM_CLOUD_FIXTURE");
            if (!uri.isEmpty()) {
                if (!QMetaObject::invokeMethod(metadata, "inspect", Q_ARG(QString, uri), Q_ARG(QString, QStringLiteral("Cloud")))) {
                    fail(849, "cannot inspect cloud path"); return;
                }
                formatSmoke.stage = 5; tick(); return;
            }
            QMetaObject::invokeMethod(properties, "close");
            formatSmoke.stage = 4; tick(); return;
        }
        if (formatSmoke.stage == 5) {
            if (metadata->property("busy").toBool()) { tick(); return; }
            if (!metadata->property("cloudFolder").toBool() || !metadata->property("itemCount").toString().isEmpty()
                || sizeField->property("value").toString() != QStringLiteral("—")) {
                fail(850, "cloud folder must not report bytes or count"); return;
            }
            formatSmoke.grab = window->contentItem()->grabToImage();
            if (!formatSmoke.grab) { fail(851, "cannot capture cloud properties"); return; }
            formatSmoke.stage = 6; tick(); return;
        }
        if (formatSmoke.stage == 6) {
            if (formatSmoke.grab->image().isNull()) { tick(); return; }
            if (!formatSmoke.grab->saveToFile(m_output + ".cloud.png")) { fail(852, "cloud snapshot unavailable"); return; }
            formatSmoke.grab.clear();
            QMetaObject::invokeMethod(properties, "close");
            formatSmoke.stage = 4; tick(); return;
        }
        if (properties->property("visible").toBool()) { tick(); return; }
        formatSmoke.done = true;
        std::fprintf(stderr, "PASS: synthetic human KB/MB/GB/u64/u128 plus exact C++/QML, ru/en grouping, SI/IEC and native cache metadata refresh\n");
        tick(); return;
    }
}
