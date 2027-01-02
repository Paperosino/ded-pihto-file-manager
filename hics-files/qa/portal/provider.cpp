#ifdef CLIENT
// Independent Flatpak client. No access to provider internals or its Qt instance.
#include <gio/gio.h>
#include <cstring>

struct Reply {
    GMainLoop *loop;
    gchar *handle = nullptr;
    GVariant *response = nullptr;
};

static void receive(GDBusConnection *, const gchar *, const gchar *path,
                    const gchar *, const gchar *, GVariant *args, gpointer data) {
    auto *reply = static_cast<Reply *>(data);
    if (g_strcmp0(path, reply->handle) == 0) {
        reply->response = g_variant_ref(args);
        g_main_loop_quit(reply->loop);
    }
}

static void request(GDBusConnection *bus, const char *title) {
    const bool batch = !strcmp(title, "batch");
    const bool folders = !strcmp(title, "folders");
    const bool choices = !strcmp(title, "choices");
    const bool directory = folders || !strcmp(title, "directory");
    const bool cancel = !strcmp(title, "cancel");
    const bool multiple = folders || !strcmp(title, "multiple");
    const bool save = !strcmp(title, "save");
    const bool png = !strcmp(title, "png");
    const bool jpeg = !strcmp(title, "jpeg");
    const bool filtered = png || jpeg || save;
    GVariantBuilder opts;
    g_variant_builder_init(&opts, G_VARIANT_TYPE_VARDICT);
    g_variant_builder_add(&opts, "{sv}", "handle_token", g_variant_new_string(title));
    if (multiple) g_variant_builder_add(&opts, "{sv}", "multiple", g_variant_new_boolean(true));
    if (directory) g_variant_builder_add(&opts, "{sv}", "directory", g_variant_new_boolean(true));
    if (save) g_variant_builder_add(&opts, "{sv}", "current_name", g_variant_new_string("response.txt"));
    if (choices) {
        GVariantBuilder controls, list, empty;
        g_variant_builder_init(&controls, G_VARIANT_TYPE("a(ssa(ss)s)"));
        g_variant_builder_init(&list, G_VARIANT_TYPE("a(ss)"));
        g_variant_builder_add(&list, "(ss)", "u8", "Unicode");
        g_variant_builder_add(&list, "(ss)", "latin", "Latin");
        g_variant_builder_add(&controls, "(ssa(ss)s)", "encoding", "Encoding", &list, "latin");
        g_variant_builder_init(&empty, G_VARIANT_TYPE("a(ss)"));
        g_variant_builder_add(&controls, "(ssa(ss)s)", "flag", "Option", &empty, "false");
        g_variant_builder_add(&opts, "{sv}", "choices", g_variant_builder_end(&controls));
    }
    if (batch) {
        const char *names[] = {"z #1.txt", "a.txt", nullptr};
        g_variant_builder_add(&opts, "{sv}", "files", g_variant_new_bytestring_array(names, -1));
    }
    auto group = [](const char *name, guint32 kind, const char *pattern) {
        GVariantBuilder items;
        g_variant_builder_init(&items, G_VARIANT_TYPE("a(us)"));
        g_variant_builder_add(&items, "(us)", kind, pattern);
        if (kind == 0) g_variant_builder_add(&items, "(us)", 0u, "*.jpeg");
        return g_variant_ref_sink(g_variant_new("(sa(us))", name, &items));
    };
    auto *pictures = group("PNG", 1, "image/png");
    auto *photos = group("JPEG", 0, "*.[jJ][pP][gG]");
    auto *text = group("Text", 1, "text/plain");
    if (filtered) {
        GVariantBuilder filters;
        g_variant_builder_init(&filters, G_VARIANT_TYPE("a(sa(us))"));
        g_variant_builder_add_value(&filters, save ? text : pictures);
        g_variant_builder_add_value(&filters, photos);
        g_variant_builder_add(&opts, "{sv}", "filters", g_variant_builder_end(&filters));
        g_variant_builder_add(&opts, "{sv}", "current_filter", photos);
    }
    if (cancel) {
        GVariantBuilder mixed;
        g_variant_builder_init(&mixed, G_VARIANT_TYPE("a(us)"));
        g_variant_builder_add(&mixed, "(us)", 1u, "image/*");
        g_variant_builder_add(&mixed, "(us)", 0u, "other.txt");
        g_variant_builder_add(&opts, "{sv}", "current_filter",
                              g_variant_new("(sa(us))", "Mixed", &mixed));
    }
    Reply reply{g_main_loop_new(nullptr, false)};
    const auto service = "org.freedesktop.portal.Desktop";
    const auto subscription = g_dbus_connection_signal_subscribe(bus, service,
        "org.freedesktop.portal.Request", "Response", nullptr, nullptr, G_DBUS_SIGNAL_FLAGS_NONE,
        receive, &reply, nullptr);
    GError *error = nullptr;
    auto *result = g_dbus_connection_call_sync(bus, service, "/org/freedesktop/portal/desktop",
        "org.freedesktop.portal.FileChooser", batch ? "SaveFiles" : save ? "SaveFile" : "OpenFile",
        g_variant_new("(ssa{sv})", "", title, &opts), G_VARIANT_TYPE("(o)"),
        G_DBUS_CALL_FLAGS_NONE, 4000, nullptr, &error);
    if (!result) g_error("%s call failed: %s", title, error->message);
    g_variant_get(result, "(o)", &reply.handle);
    g_variant_unref(result);
    guint timer = g_timeout_add_seconds(9, [](gpointer p) -> gboolean {
        g_main_loop_quit(static_cast<GMainLoop *>(p));
        return G_SOURCE_REMOVE;
    }, reply.loop);
    g_main_loop_run(reply.loop);
    if (!reply.response) g_error("Missing %s reply", title);
    g_source_remove(timer);
    g_dbus_connection_signal_unsubscribe(bus, subscription);
    g_main_loop_unref(reply.loop);
    g_free(reply.handle);
    guint status = 0;
    GVariant *payload;
    g_variant_get(reply.response, "(u@a{sv})", &status, &payload);
    gchar **uris = nullptr;
    g_variant_lookup(payload, "uris", "^as", &uris);
    if (status != (cancel ? 1u : 0u)) g_error("%s status %u", title, status);
    const guint count = uris ? g_strv_length(uris) : 0;
    if (count != (cancel ? 0u : ((multiple || batch) ? 2u : 1u))) g_error("Wrong URI count for %s", title);
    if (choices) {
        auto *answers = g_variant_lookup_value(payload, "choices", G_VARIANT_TYPE("a(ss)"));
        if (!answers || g_variant_n_children(answers) != 2) g_error("missing answers");
        const char *key, *value;
        g_variant_get_child(answers, 0, "(&s&s)", &key, &value);
        if (strcmp(key, "encoding") || strcmp(value, "u8")) g_error("encoding mismatch");
        g_variant_get_child(answers, 1, "(&s&s)", &key, &value);
        if (strcmp(key, "flag") || strcmp(value, "true")) g_error("boolean mismatch");
        g_variant_unref(answers);
    }
    auto *chosen = g_variant_lookup_value(payload, "current_filter", nullptr);
    if ((cancel && chosen) || ((png || jpeg || save) &&
        (!chosen || !g_variant_equal(chosen, save ? text : png ? pictures : photos))))
        g_error("Incorrect current_filter for %s", title);
    if (chosen) g_variant_unref(chosen);
    g_variant_unref(pictures);
    g_variant_unref(photos);
    g_variant_unref(text);
    if (cancel) {
        auto *docs = g_build_filename(g_get_user_runtime_dir(), "doc", nullptr);
        auto *dir = g_dir_open(docs, 0, nullptr);
        if (!dir) g_error("Missing document mount");
        while (const auto *id = g_dir_read_name(dir)) {
            auto *test = g_build_filename(docs, id, "denied.png", nullptr);
            if (g_file_test(test, G_FILE_TEST_EXISTS)) g_error("Cancelled grant");
            g_free(test);
        }
        g_dir_close(dir);
        g_free(docs);
    }
    bool sawFile = false, sawOther = false;
    for (guint index = 0; index < count; ++index) {
        auto *path = g_filename_from_uri(uris[index], nullptr, nullptr);
        auto *prefix = g_strconcat(g_get_user_runtime_dir(), "/doc/", nullptr);
        if (!path || !g_str_has_prefix(path, prefix) || strstr(path, "/../")) g_error("%s grant outside Documents", title);
        if (batch) {
            if (!g_str_has_suffix(path, index ? "/a.txt" : "/z #1.txt") ||
                !g_file_set_contents(path, index ? "second" : "first", -1, &error))
                g_error("incorrect batch grant");
        } else if (save) {
            if (!g_str_has_suffix(path, "/response.txt") ||
                !g_file_set_contents(path, "sandbox proof", -1, &error))
                g_error("Could not save result: %s", error ? error->message : "wrong name");
        } else {
            auto *target = directory ? g_build_filename(path, "child.txt", nullptr) : g_strdup(path);
            gchar *body = nullptr;
            gsize length = 0;
            if (!g_file_get_contents(target, &body, &length, &error))
                g_error("Unreadable %s grant", title);
            if (png || jpeg) {
                if (!g_str_has_suffix(path, png ? "/photo.png" : "/photo.jpg") || length < 8 ||
                    memcmp(body, png ? "\x89PNG" : "\xff\xd8\xff", png ? 4 : 3))
                    g_error("Incorrect image grant");
            } else if (multiple && !strcmp(body, "another proof")) sawOther = true;
            else if (!strcmp(body, directory ? "directory proof" : "file proof")) sawFile = true;
            else g_error("Wrong %s payload", title);
            g_free(body);
            g_free(target);
        }
        g_free(prefix);
        g_free(path);
    }
    if (multiple && !(sawFile && sawOther)) g_error("Missing or repeated selection");
    g_strfreev(uris);
    g_variant_unref(payload);
    g_variant_unref(reply.response);
    g_print("PASS independent client %s\n", title);
}

int main(int argc, char **argv) {
    if (argc != 3 || !g_file_test("/.flatpak-info", G_FILE_TEST_EXISTS)) return 3;
    auto *bus = g_bus_get_sync(G_BUS_TYPE_SESSION, nullptr, nullptr);
    if (!bus) return 4;
    request(bus, "png");
    request(bus, "jpeg");
    request(bus, "choices");
    request(bus, "folders");
    request(bus, "file");
    request(bus, "directory");
    request(bus, "cancel");
    request(bus, "multiple");
    request(bus, "save");
    request(bus, "batch");
    g_object_unref(bus);
    return g_file_test(argv[1], G_FILE_TEST_EXISTS) || g_file_test(argv[2], G_FILE_TEST_EXISTS);
}
#else
#include <QDir>
#include <QFile>
#include <QGuiApplication>
#include <QQuickWindow>
#include <QQuickItem>
#include <QTest>
#include <QTimer>

static QQuickItem *findItem(QQuickItem *root, const QString &name) {
    if (!root || !root->isVisible()) return nullptr;
    if (root->objectName() == name) return root;
    for (auto *child : root->childItems())
        if (auto *hit = findItem(child, name)) return hit;
    return nullptr;
}

static bool hasName(QQuickItem *item, const QString &name) {
    // The model isolates display names with bidi controls.
    auto text = item->property("text").toString();
    for (ushort c = 0x2066; c <= 0x2069; ++c) text.remove(QChar(c));
    if (text == name) return true;
    for (auto *child : item->childItems())
        if (hasName(child, name)) return true;
    return false;
}

static QQuickItem *byText(QQuickItem *item, const QString &text) {
    if (!item || !item->isVisible()) return nullptr;
    if (item->property("text").toString() == text && item->property("symbol").isValid()) return item;
    for (auto *child : item->childItems())
        if (auto *found = byText(child, text)) return found;
    return nullptr;
}

#ifdef KEYBOARD_ONLY
static bool activate(QQuickWindow *window, QQuickItem *item) {
    if (!item || !item->isEnabled() || !item->isVisible()) return false;
    const bool row = item->objectName().startsWith("portalPickerRow");
    auto *target = row ? findItem(window->contentItem(), "portalPickerFolderList") : item;
    if (!target || !target->isEnabled()) return false;
    for (int step = 0; step < 32 && !target->hasActiveFocus(); ++step)
        QTest::keyClick(window, Qt::Key_Tab);
    if (!target->hasActiveFocus()) {
        fprintf(stderr, "FAIL Tab target %s\n", qPrintable(target->objectName()));
        QCoreApplication::exit(81);
        return false;
    }
    if (row) {
        const int index = item->property("index").toInt();
        for (int step = 0; step < 8; ++step) {
            const int pos = target->property("currentIndex").toInt();
            if (pos == index) break;
            QTest::keyClick(window, pos < index ? Qt::Key_Down : Qt::Key_Up);
        }
        if (!target->hasActiveFocus() || target->property("currentItem").value<QQuickItem *>() != item) {
            fprintf(stderr, "FAIL cursor at row %d\n", index);
            QCoreApplication::exit(82);
            return false;
        }
    }
    QTest::keyClick(window, Qt::Key_Space);
    return true;
}
#else
static bool activate(QQuickWindow *window, QQuickItem *item) {
    if (!item || !item->isEnabled()) return false;
    auto point = item->mapToScene(item->boundingRect().center()).toPoint();
    QTest::mouseMove(window, point);
    QTest::mouseClick(window, Qt::LeftButton, Qt::NoModifier, point);
    return true;
}

#endif

static void drive() {
    auto *timer = new QTimer(qApp);
    QObject::connect(timer, &QTimer::timeout, timer, [] {
        static QString previous;
        static QString finished;
        static int activated = 0;
        static int frames = 0;
        static bool checkedStem = false;
        for (auto *window : QGuiApplication::allWindows()) {
            auto *w = qobject_cast<QQuickWindow *>(window);
            if (!w || !w->isVisible()) continue;
            auto *root = w->contentItem();
            auto *label = findItem(root, "portalPickerTitle");
            if (!label) continue;
            const auto title = label->property("text").toString();
            if (title.isEmpty() || title == finished) continue;
            if (title != "batch" && title != "folders" && title != "choices" && title != "png" && title != "jpeg" && title != "file" && title != "directory" && title != "cancel" && title != "save" && title != "multiple")
                qFatal("Unexpected portal request");
            if (previous != title) {
                previous = title;
                checkedStem = false;
                activated = 0;
                frames = 0;
            }
            auto output = qEnvironmentVariable("PROVIDER_OUT") + "/" + title + ".png";
            if (++frames == 20) w->grabWindow().save(output + ".failure.png");
            auto *confirm = findItem(root, "portalPickerConfirm");
            if (!confirm || label->opacity() < 1 || frames < 3) continue;
            auto chooseFirst = [&](QQuickItem *button, const QString &wanted) {
                auto *first = findItem(root, "portalFormat0");
                if (!first) {
                    activate(w, button);
                    return false;
                }
                auto *second = findItem(root, "portalFormat1");
                if (!second || first->property("text").toString() != wanted ||
                    second->property("text").toString() != "JPEG" ||
                    !second->property("checked").toBool())
                    qFatal("Format list lost a label or the current selection");
                if (!w->grabWindow().save(output + ".formats.png")) qFatal("Missing format frame");
#ifdef KEYBOARD_ONLY
                QTest::keyClick(w, Qt::Key_Home);
                QTest::keyClick(w, Qt::Key_Return);
                return true;
#else
                return activate(w, first);
#endif
            };
            if (title == "png" || title == "jpeg" || title == "cancel") {
                auto *filter = findItem(root, "portalCurrentFilter");
                const auto group = filter ? filter->property("text").toString() : QString();
                if (title == "png" && !activated) {
                    if (group != "JPEG") qFatal("default filter");
                    if (chooseFirst(filter, "PNG")) ++activated;
                    return;
                }
                if (group != (title == "jpeg" ? "JPEG" : title == "cancel" ? "Mixed" : "PNG")) qFatal("group");
                if (activated < (title == "png" ? 2 : 1)) {
                    const QString name = title == "cancel" ? "denied.png" :
                        title == "png" ? "photo.png" : "photo.jpg";
                    QQuickItem *hit = nullptr;
                    bool jpg = false, png = false, other = false;
                    for (int i = 0; i < 10; ++i) {
                        auto *row = findItem(root, "portalPickerRow" + QString::number(i));
                        if (!row) continue;
                        if (hasName(row, "request #1.txt") ||
                            (title != "cancel" && hasName(row, title == "jpeg" ? "photo.png" : "photo.jpg")))
                            qFatal("Unfiltered row");
                        jpg |= hasName(row, "photo.jpg");
                        png |= hasName(row, "photo.png");
                        other |= hasName(row, "other.txt");
                        if (hasName(row, name)) hit = row;
                    }
                    if (title == "cancel" && !(jpg && png && other)) return;
                    if (hit && activate(w, hit)) ++activated;
                    return;
                }
                if (!confirm->isEnabled()) continue;
            }
            if (title == "choices" && activated < 2) {
                auto *choice = byText(root, activated ? "Option" : "Encoding · Latin");
                if (choice && activate(w, choice)) ++activated;
                return;
            }
            if (title == "batch" && activated < 4) {
                auto *files = findItem(root, "portalFiles");
                auto *consent = findItem(root, "portalPickerReplaceConsent");
                if (!files) continue;
                if (!activated) {
                    if (consent || !hasName(files, "z #1.txt") || !hasName(files, "a.txt"))
                        qFatal("Unexpected initial batch state");
                    if (activate(w, confirm)) ++activated;
                } else if (activated == 2) {
                    if (!confirm->isEnabled()) continue;
                    // Replace the object after consent. The second review must revoke it.
                    for (const auto &suffix : {"/z #1.txt", "/Shared/z #1.txt"}) {
                        QFile changed(QDir::homePath() + suffix);
                        if (!changed.rename(changed.fileName() + ".old")) qFatal("rename");
                        QFile replacement(QDir::homePath() + suffix);
                        if (!replacement.open(QIODevice::NewOnly | QIODevice::WriteOnly)
                            || replacement.write("different") != 9) qFatal("replace");
                    }
                    if (activate(w, confirm)) ++activated;
                } else {
                    if (!consent || !consent->isEnabled()) continue;
                    if (confirm->isEnabled() || consent->property("checked").toBool() ||
                        !hasName(files, "Уже существует · z #1.txt") || !hasName(files, "a.txt"))
                        qFatal("Missing conflict or stale consent");
                    if (activate(w, consent)) ++activated;
                }
                return;
            }
            if ((title == "choices" && activated == 2) || (title == "folders" && activated < 2) ||
                ((title == "file" || title == "directory") && !activated)
                || (title == "multiple" && activated < 2)) {
                for (int i = 0; i < 16; ++i) {
                    auto *row = findItem(root, "portalPickerRow" + QString::number(i));
                    if (!row) continue;
                    const QString name = title == "folders" ? (activated ? "Second" : "Shared") :
                        title == "choices" ? "request #1.txt" : title == "directory" ? "Shared" :
                        (activated ? "other.txt" : "request #1.txt");
                    if (hasName(row, name) && activate(w, row)) {
                        ++activated;
                        break;
                    }
                }
                return;
            }
            if (title == "directory") {
                auto *path = findItem(root, "portalPickerDestinationInput");
                if (!path || !path->property("text").toString().endsWith("/Shared")) return;
            }
            auto *caller = findItem(root, "portalPickerCaller");
            if (!caller || !caller->property("text").toString().contains("org.example.PortalClient"))
                qFatal("Dialog did not identify external application");
            if (title == "save") {
                auto *group = findItem(root, "portalCurrentFilter");
                if (!group) qFatal("Missing save filter");
                if (group->property("text").toString() == "JPEG") {
                    // Opening the format menu deliberately moves focus on subsequent frames.
                    if (!checkedStem) {
                        auto *initial = findItem(root, "portalPickerSaveName");
                        if (!initial || !initial->hasActiveFocus() ||
                            initial->property("selectedText").toString() != "response") {
                            w->grabWindow().save(output + ".stem.png");
                            fprintf(stderr, "FAIL initial stem focus=%d selected=%s\n",
                                    initial && initial->hasActiveFocus(),
                                    initial ? qPrintable(initial->property("selectedText").toString()) : "-");
                            qFatal("Expected suggested stem selected before editing");
                        }
                        checkedStem = true;
                    }
                    if (activated) qFatal("Consent before filter selection");
                    chooseFirst(group, "Text");
                    return;
                }
                if (group->property("text").toString() != "Text") qFatal("Wrong save filter");
                auto *name = findItem(root, "portalPickerSaveName");
                auto *consent = findItem(root, "portalPickerReplaceConsent");
                if (!name || consent) qFatal("Consent requested for an absent file");
                if (name->property("text").toString() != "response.txt")
                    qFatal("Save request lost its suggested filename");
            }
            if (title != "cancel" && !confirm->isEnabled()) continue;
            const auto callerBox = caller->mapRectToScene(caller->boundingRect());
            const auto confirmBox = confirm->mapRectToScene(confirm->boundingRect());
            if (callerBox.bottom() > confirmBox.top() || confirmBox.top() - callerBox.bottom() > confirmBox.height())
                qFatal("Caller is not adjacent to confirmation");
            if ((title == "multiple" || title == "folders") &&
                !confirm->property("text").toString().contains("(2)"))
                qFatal("Missing selection count");
            if (!w->grabWindow().save(output)) qFatal("Cannot save picker frame");
            finished = title;
            if (title == "cancel") QTest::keyClick(w, Qt::Key_Escape);
#ifdef KEYBOARD_ONLY
            else if (title == "save") {
                auto *name = findItem(root, "portalPickerSaveName");
                for (int step = 0; step < 32 && !name->hasActiveFocus(); ++step)
                    QTest::keyClick(w, Qt::Key_Tab);
                if (!name->hasActiveFocus()) qFatal("Save name unreachable");
                QTest::keyClick(w, Qt::Key_Return);
            }
#endif
            else activate(w, confirm);
            return;
        }
    });
    timer->start(110);
}
Q_COREAPP_STARTUP_FUNCTION(drive)
#endif
