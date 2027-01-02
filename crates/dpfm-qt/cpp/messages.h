#pragma once

#include <QString>

/// Translate a message produced by the Rust layer.
///
/// `code` is a stable identifier such as `invalid_byte_name`; `arguments` is a
/// `\x1f`-separated list of positional parameters. The text comes from the Qt catalog
/// under the context `Hics::Files::Errors`, so the Rust side never carries translatable
/// strings (REQ-I18N-002).
namespace hics {
QString hics_message(const QString& code, const QString& arguments = QString());
} // namespace hics
