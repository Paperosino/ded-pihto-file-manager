#include "unicode_key.h"
#include "unicode_key.cxx.h"
#include <unicode/unorm2.h>
#include <unicode/casemap.h>
#include <unicode/stringoptions.h>
#include <unicode/ubrk.h>
#include <unicode/translit.h>
#include <unicode/unistr.h>
#include <memory>
#include <unicode/ustring.h>
#include <stdexcept>
#include <string>
#include <vector>
namespace {
constexpr size_t maxInputBytes = 16 * 1024;
constexpr int32_t maxOutputUnits = 64 * 1024;
constexpr size_t maxReportInputBytes = 64 * 1024 * 1024;
constexpr int32_t maxReportOutputUnits = 256 * 1024 * 1024;
void check(UErrorCode error) {
    if (error != U_BUFFER_OVERFLOW_ERROR && U_FAILURE(error)) throw std::runtime_error(u_errorName(error));
}
template<class Operation> std::vector<UChar> transform(int32_t limit, Operation operation) {
    UErrorCode error=U_ZERO_ERROR;
    const int32_t required=operation(nullptr,0,&error);
    check(error);
    if(required<0 || required>limit) throw std::length_error("search key expansion exceeds limit");
    std::vector<UChar> result(static_cast<size_t>(required)+1);
    error=U_ZERO_ERROR;
    const int32_t written=operation(result.data(),required+1,&error);
    if(U_FAILURE(error)) throw std::runtime_error(u_errorName(error));
    result.resize(static_cast<size_t>(written));
    return result;
}
std::vector<UChar> normalize(const std::vector<UChar>& input,int32_t limit) {
    UErrorCode error=U_ZERO_ERROR;
    const auto* nfc=unorm2_getNFCInstance(&error);
    if(U_FAILURE(error)) throw std::runtime_error(u_errorName(error));
    return transform(limit,[&](UChar* out,int32_t cap,UErrorCode* status){
        return unorm2_normalize(nfc,input.data(),static_cast<int32_t>(input.size()),out,cap,status);
    });
}
::rust::String utf8(const std::vector<UChar>& input) {
    UErrorCode error=U_ZERO_ERROR;
    int32_t length=0;
    u_strToUTF8(nullptr,0,&length,input.data(),static_cast<int32_t>(input.size()),&error);
    check(error);
    std::string result(static_cast<size_t>(length),'\0');
    error=U_ZERO_ERROR;
    u_strToUTF8(result.data(),length,&length,input.data(),static_cast<int32_t>(input.size()),&error);
    if(U_FAILURE(error)) throw std::runtime_error(u_errorName(error));
    return ::rust::String(result.data(),result.size());
}
hics_unicode::PreparedSearchKey prepare(::rust::Str text,int32_t limit) {
    auto original=transform(limit,[&](UChar* out,int32_t cap,UErrorCode* status){
        int32_t length=0;
        u_strFromUTF8(out,cap,&length,text.data(),static_cast<int32_t>(text.size()),status);
        return length;
    });
    original=normalize(original,limit);
    auto folded=transform(limit,[&](UChar* out,int32_t cap,UErrorCode* status){
        return u_strFoldCase(out,cap,original.data(),static_cast<int32_t>(original.size()),U_FOLD_CASE_DEFAULT,status);
    });
    folded=normalize(folded,limit);
    return {utf8(original),utf8(folded)};
}
}
namespace hics_unicode {
PreparedSearchKey prepare_search_key(::rust::Str text) {
    if(text.size()>maxInputBytes) throw std::length_error("search text exceeds 16 KiB limit");
    return prepare(text,maxOutputUnits);
}
PreparedSearchKey prepare_report_search_key(::rust::Str text) {
    if(text.size()>maxReportInputBytes) throw std::length_error("report search field exceeds 64 MiB limit");
    return prepare(text,maxReportOutputUnits);
}
}

namespace hics_unicode {
::rust::String rename_transform(::rust::Str text, ::rust::Str locale, uint8_t mode, bool translit) {
    if (text.size() > maxInputBytes || locale.size() > 128 || mode > 4)
        throw std::length_error("invalid filename transform input");
    const std::string loc(locale.data(), locale.size());
    if (loc.find('\0') != std::string::npos) throw std::invalid_argument("invalid locale");
    auto input = transform(maxOutputUnits,[&](UChar* out,int32_t cap,UErrorCode* status) {
        int32_t length=0; u_strFromUTF8(out,cap,&length,text.data(),static_cast<int32_t>(text.size()),status); return length;
    });
    if (mode) {
        input = transform(maxOutputUnits,[&](UChar* out,int32_t cap,UErrorCode* status) {
            const auto length=static_cast<int32_t>(input.size());
            if (mode==1) return u_strToUpper(out,cap,input.data(),length,loc.c_str(),status);
            if (mode==2) return u_strToLower(out,cap,input.data(),length,loc.c_str(),status);
            if (mode==3) return icu::CaseMap::toTitle(loc.c_str(),0,nullptr,input.data(),length,out,cap,nullptr,*status);
            return icu::CaseMap::toTitle(loc.c_str(),U_TITLECASE_SENTENCES,nullptr,input.data(),length,out,cap,nullptr,*status);
        });
    }
    if (translit) {
        // ICU instances are mutable. Reuse only within the current worker thread.
        static thread_local const auto tr = [] {
            UErrorCode error = U_ZERO_ERROR;
            std::unique_ptr<icu::Transliterator> instance(
                icu::Transliterator::createInstance("Any-Latin; Latin-ASCII", UTRANS_FORWARD, error));
            if (U_FAILURE(error) || !instance) throw std::runtime_error("ICU transliteration unavailable");
            return instance;
        }();
        icu::UnicodeString value(input.data(),static_cast<int32_t>(input.size()));
        tr->transliterate(value);
        if (value.length()>maxOutputUnits) throw std::length_error("transliteration expansion exceeds limit");
        input.assign(value.getBuffer(),value.getBuffer()+value.length());
    }
    return utf8(input);
}
}
