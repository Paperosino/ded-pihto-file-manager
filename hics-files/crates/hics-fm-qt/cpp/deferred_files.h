#pragma once
#include <QMimeData>
#include <QUrl>
#include <QVariant>
#include <QVector>

namespace hics {
// One validated codec page. No combined payload exists until the consumer
// requests a format. Data are immutable and outlive the originating view.
struct ClipboardPage {
    QByteArray uris, gnomeBody;
    QString text;
};

class DeferredFiles final : public QMimeData {
public:
    DeferredFiles(QVector<ClipboardPage> pages, bool cut)
        : m_pages(std::move(pages)), m_cut(cut) {}
    QStringList formats() const override {
        return {"text/uri-list", "x-special/gnome-copied-files",
                "application/x-kde-cutselection", "text/plain"};
    }
    qsizetype requests() const { return m_requests; }

protected:
    QVariant retrieveData(const QString& format, QMetaType type) const override {
        ++m_requests;
        if (format == "application/x-kde-cutselection") return QByteArray(m_cut ? "1" : "0");
        if (format == "text/plain") {
            QString text;
            for (const auto& page : m_pages) {
                if (!text.isEmpty()) text += QChar('\n');
                text += page.text;
            }
            if (type.id() == QMetaType::QByteArray) return text.toUtf8();
            return text;
        }
        if (format == "text/uri-list") {
            if (type.id() == QMetaType::QVariantList) {
                QVariantList urls;
                for (const auto& page : m_pages)
                    for (const auto& line : page.uris.split('\n'))
                        if (!line.isEmpty()) urls.append(QUrl::fromEncoded(line.trimmed()));
                return urls;
            }
            QByteArray bytes;
            for (const auto& page : m_pages) bytes += page.uris;
            return bytes;
        }
        if (format == "x-special/gnome-copied-files") {
            QByteArray bytes(m_cut ? "cut" : "copy");
            for (const auto& page : m_pages) bytes += page.gnomeBody;
            return bytes;
        }
        return {};
    }

private:
    const QVector<ClipboardPage> m_pages;
    const bool m_cut;
    mutable qsizetype m_requests = 0;
};
}
