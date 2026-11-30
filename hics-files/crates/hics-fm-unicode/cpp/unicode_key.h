#pragma once
#include "rust/cxx.h"
namespace hics_unicode {
struct PreparedSearchKey;
::rust::String rename_transform(::rust::Str text, ::rust::Str locale, uint8_t mode, bool translit);
PreparedSearchKey prepare_search_key(::rust::Str text);
PreparedSearchKey prepare_report_search_key(::rust::Str text);
}
