const auto scenario = mode.mid(7);
const auto dir = qEnvironmentVariable("D");
auto* extraction = findItem(w->contentItem(), "extractionPanel");
auto* label = extraction ? findItem(extraction, "extractStatus") : nullptr;
const auto text = label ? label->property("text").toString() : QString();
static QString previous;
if (text != previous) {
    previous = text;
    fprintf(stderr, "extraction state %s\n", qPrintable(text));
}
auto* foreign = w->findChild<QObject*>("patternDialog");
static QElapsedTimer quiet;
auto mark = [&](const QString& name, const QString& value = {}) {
    QFile f(dir+"/"+name);
    if (!f.open(QIODevice::NewOnly | QIODevice::WriteOnly) || f.write(value.toUtf8()) < 0)
        std::exit(61);
};
if (stage == 3) {
    if (scenario == "invalid") {
        if (!text.startsWith("Не удалось распаковать")) return;
        quiet.start();
        stage = 6;
        return;
    }
    if (!QFile::exists(dir+"/received")) {
        if (scenario == "stop" && text.startsWith("Распаковка ") && text.contains(" из "))
            click("extractStop");
        return;
    }
    if (scenario == "blocked" && (!foreign || !QMetaObject::invokeMethod(foreign, "open")))
        std::exit(62);
    if (scenario == "discard" && !click("extractDismiss")) return;
    if (scenario == "manual" && !click("extractUndo")) return;
    ++stage;
    return;
}
if (stage == 4) {
    if (scenario == "blocked" && !foreign->property("opened").toBool()) return;
    if (scenario == "discard" && extraction) return;
    if (scenario == "manual" && !text.contains("перемещён в корзину")) return;
    mark("ready");
    ++stage;
    return;
}
if (stage == 5) {
    if (!QFile::exists(dir+"/sent")) return;
    quiet.start();
    ++stage;
    return;
}
if (quiet.elapsed() < 500) return;
const auto path = m->property("location").toString();
if (scenario == "open" || scenario == "escaped" || scenario == "temporary") {
    if (scenario == "temporary") {
        if (path == QDir::homePath()) return;
        mark("opened", path);
    } else if (path != qEnvironmentVariable("EXPECTED")) return;
} else {
    if (path != QDir::homePath()) std::exit(63);
    if (scenario == "blocked" && !foreign->property("opened").toBool()) std::exit(64);
    if ((scenario == "damaged" || scenario == "stop" || scenario == "manual") &&
        !text.contains("перемещён в корзину")) return;
}
if (!w->grabWindow().save(dir+"/result.png")) std::exit(65);
qApp->quit();
