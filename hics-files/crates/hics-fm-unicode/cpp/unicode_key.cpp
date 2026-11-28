#include "unicode_key.h"
#include "unicode_key.cxx.h"
#include <unicode/unorm2.h>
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
