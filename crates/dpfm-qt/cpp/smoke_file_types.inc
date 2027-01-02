// Included at namespace scope after QThread/QMimeDatabase/QMimeType headers.
bool localized_file_types_contract() {
    // This call deliberately precedes the first worker lookup: no lazy database
    // initialization is permitted on the UI thread, even for a known MIME.
    if (!hics_mime_description(QStringLiteral("text/plain")).isEmpty()) return false;
    QString text, image;
    bool workerValid = false;
    auto* worker = QThread::create([&] {
        text = hics_mime_description(QStringLiteral("text/plain"));
        image = hics_mime_description(QStringLiteral("image/png"));
        const QMimeDatabase provider;
        bool knownTypes = true;
        for (const auto& id : {QStringLiteral("application/pdf"), QStringLiteral("application/zip"),
                               QStringLiteral("image/jpeg"), QStringLiteral("audio/mpeg")}) {
            const auto label = hics_mime_description(id);
            knownTypes &= !label.isEmpty() && label!=id && label==provider.mimeTypeForName(id).comment();
        }
        const bool russian = QLocale().language()==QLocale::Russian;
        const auto difference = compare_local_names(::rust::Str("Я"), ::rust::Str("Z"));
        qInfo()<<"collation" << QLocale().name() << difference;
        const auto icon=mime_theme_key(QStringLiteral("image/png"));
        workerValid = !icon.isEmpty() && icon==provider.mimeTypeForName("image/png").genericIconName()
            && (russian ? difference<0 : difference>0)
            && compare_local_names(::rust::Str("text2"),::rust::Str("text10")) < 0 && knownTypes && !text.isEmpty() && !image.isEmpty()
            && text != QStringLiteral("text/plain") && image != QStringLiteral("image/png")
            && text == provider.mimeTypeForName(QStringLiteral("text/plain")).comment()
            && image == provider.mimeTypeForName(QStringLiteral("image/png")).comment()
            && hics_mime_description(QStringLiteral("application/x-hics-unknown-fixture")).isEmpty();
    });
    worker->start();
    worker->wait();
    delete worker;
    if (!workerValid) return false;
    std::fprintf(stderr, "PASS: MIME descriptions locale=%s text=%s image=%s\n",
        qPrintable(QLocale::system().name()), qPrintable(text), qPrintable(image));

    FolderModelShim cache;
    UiRow row = smokeRow("fixture", "file:///fixture", 72);
    row.mime = ::rust::String("text/plain");
    row.type_description = ::rust::String(text.toStdString());
    cache.append_rows({&row, 1});
    const SelectionChange selected{0, true};
    cache.update_selection({&selected, 1});
    const QPersistentModelIndex retained(cache.index(0, 0));
    int resets = 0, updates = 0;
    QObject::connect(&cache, &QAbstractItemModel::modelReset, &cache, [&] { ++resets; });
    QObject::connect(&cache, &QAbstractItemModel::dataChanged, &cache,
        [&](const QModelIndex&, const QModelIndex&, const QList<int>& roles) {
            if (roles.contains(FolderModelShim::MimeRole)
                && roles.contains(FolderModelShim::TypeDescriptionRole)) ++updates;
        });
    row.mime = ::rust::String("image/png");
    row.type_description = ::rust::String(image.toStdString());
    const RowInsertion changed{0, std::move(row)};
    return cache.update_rows({&changed, 1}) && updates == 1 && resets == 0
        && retained.isValid() && retained.row() == 0
        && cache.data(retained, FolderModelShim::SelectedRole).toBool()
        && cache.data(retained, FolderModelShim::IdentityRole).toULongLong() == 72
        && cache.data(retained, FolderModelShim::UriRole) == QStringLiteral("file:///fixture")
        && cache.data(retained, FolderModelShim::MimeRole) == QStringLiteral("image/png")
        && cache.data(retained, FolderModelShim::TypeDescriptionRole) == image;
}
