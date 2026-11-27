#include "search_text.h"
#include "hics-fm-qt/src/search_text.cxx.h"
#include <QString>
#include <QVector>
#include <unicode/unorm2.h>
#include <unicode/ustring.h>
#include <stdexcept>
namespace {
constexpr size_t maxInputBytes = 16 * 1024;
constexpr int32_t maxOutputUnits = 64 * 1024;
constexpr size_t maxReportInputBytes = 64 * 1024 * 1024;
constexpr int32_t maxReportOutputUnits = 256 * 1024 * 1024;
template<class Operation> QString transform(const QString& input, int32_t outputLimit, Operation operation) {
    UErrorCode error = U_ZERO_ERROR;
    const auto* source = reinterpret_cast<const UChar*>(input.utf16());
    const auto length = static_cast<int32_t>(input.size());
    const auto required = operation(source,length,nullptr,0,&error);
    if (error != U_BUFFER_OVERFLOW_ERROR && U_FAILURE(error)) throw std::runtime_error(u_errorName(error));
    if (required < 0 || required > outputLimit) throw std::length_error("search key expansion exceeds limit");
    QVector<UChar> buffer(required + 1);
    error = U_ZERO_ERROR;
    const auto written = operation(source,length,buffer.data(),buffer.size(),&error);
    if (U_FAILURE(error)) throw std::runtime_error(u_errorName(error));
    return QString::fromUtf16(reinterpret_cast<const char16_t*>(buffer.constData()),written);
}
QString normalize(const QString& input, int32_t outputLimit) {
    UErrorCode error = U_ZERO_ERROR;
    const auto* nfc = unorm2_getNFCInstance(&error);
    if (U_FAILURE(error)) throw std::runtime_error(u_errorName(error));
    return transform(input,outputLimit,[nfc](const UChar* src,int32_t length,UChar* dest,int32_t capacity,UErrorCode* status) {
        return unorm2_normalize(nfc,src,length,dest,capacity,status);
    });
}
}
namespace hics {
namespace {
PreparedSearchKey prepare_key(::rust::Str text, int32_t outputLimit) {
    const auto original = normalize(QString::fromUtf8(text.data(),static_cast<qsizetype>(text.size())),outputLimit);
    const auto folded = normalize(transform(original,outputLimit,[](const UChar* src,int32_t length,UChar* dest,int32_t capacity,UErrorCode* status) {
        return u_strFoldCase(dest,capacity,src,length,U_FOLD_CASE_DEFAULT,status);
    }),outputLimit);
    const auto a = original.toUtf8(), b = folded.toUtf8();
    return {::rust::String(a.constData(),a.size()),::rust::String(b.constData(),b.size())};
}
}
PreparedSearchKey prepare_search_key(::rust::Str text) {
    if (text.size() > maxInputBytes) throw std::length_error("search text exceeds 16 KiB limit");
    return prepare_key(text,maxOutputUnits);
}
PreparedSearchKey prepare_report_search_key(::rust::Str text) {
    if (text.size() > maxReportInputBytes) throw std::length_error("report search field exceeds 64 MiB limit");
    return prepare_key(text,maxReportOutputUnits);
}
}
