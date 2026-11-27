#pragma once
#include "rust/cxx.h"
namespace hics {
struct PreparedSearchKey;
PreparedSearchKey prepare_search_key(::rust::Str text);
PreparedSearchKey prepare_report_search_key(::rust::Str text);
}
