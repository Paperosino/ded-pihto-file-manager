const auto dir = qEnvironmentVariable("D");
const auto location = m->property("location").toString();
auto* notice = findItem(w->contentItem(), "tarNotice");
auto* foreign = w->findChild<QObject*>("patternDialog");
static QElapsedTimer quiet;
const bool silent = mode == "cancel" || mode == "replace" || mode == "conflict" ||
                    mode == "part" || mode == "nonempty";
const bool stay = mode == "expired" || mode == "blocked" || mode == "dismiss";
if (stage == 4) {
    if (findItem(w->contentItem(), "tarOptions")) {
        static bool captured = false;
        if (!captured) captured = w->grabWindow().save(dir+"/waiting.png");
        return;
    }
    if (mode == "cancel") {
        if (notice) std::exit(21);
    } else {
        if (!notice) return;
        const auto text = notice->property("text").toString();
        if (text.startsWith("Создаётся")) return;
        if (!text.contains(mode == "replace" || mode == "nonempty" ? "не подтверждено" :
                           mode == "conflict" || mode == "part" ? "уже существует" : "архив создан")) {
            fprintf(stderr, "unexpected TAR status %s\n", qPrintable(text));
            std::exit(22);
        }
    }
    if (silent) {
        quiet.start();
        stage = 8;
        return;
    }
    if (!QFile::exists(dir+"/received") || !click("upButton")) return;
    ++stage;
    return;
}
if (stage == 5) {
    if (location != dir) return;
    if (mode == "blocked" && (!foreign || !QMetaObject::invokeMethod(foreign, "open"))) std::exit(23);
    if (mode == "dismiss" && !click("tarNoticeClose")) return;
    ++stage;
    return;
}
if (stage == 6) {
    if (mode == "blocked" && !foreign->property("opened").toBool()) return;
    if (mode == "dismiss" && notice) return;
    QFile ready(dir+"/ready");
    if (!ready.open(QIODevice::NewOnly | QIODevice::WriteOnly)) std::exit(24);
    ++stage;
    return;
}
if (stage == 7) {
    if (!QFile::exists(dir+"/sent")) return;
    quiet.start();
    ++stage;
    return;
}
if (quiet.elapsed() < 500) return;
if (stay && location != dir) std::exit(25);
if (mode == "blocked" && !foreign->property("opened").toBool()) std::exit(26);
if (!stay && location != QDir::homePath()) return;
if (!w->grabWindow().save(dir+"/result.png")) std::exit(27);
qApp->quit();
