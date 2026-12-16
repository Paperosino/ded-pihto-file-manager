#pragma once

#include <QCoreApplication>
#include <QProcessEnvironment>
#include <QStringList>
#include <algorithm>
#include <cstdio>
#include <string_view>

// Preserve the original Qt status, including codes larger than a POSIX exit byte.
// Do not emit env values, absolute build paths, UI strings or clipboard contents.
inline int smokeResult(int code, const char* source = __builtin_FILE(), int line = __builtin_LINE()) {
    if (code == 0) return 0;
    const std::string_view path(source);
    const auto file = path.substr(path.find_last_of("/\\") + 1);
    QStringList flags;
    for (const auto& key : QProcessEnvironment::systemEnvironment().keys()) {
        if (!key.startsWith("HICS_FM_SMOKE_") || key.size() > 80 || key == "HICS_FM_SMOKE_OUTPUT") continue;
        const auto suffix = key.mid(14);
        if (!suffix.isEmpty() && std::all_of(suffix.begin(), suffix.end(), [](QChar c) {
            return (c >= 'A' && c <= 'Z') || (c >= '0' && c <= '9') || c == '_';
        })) flags.append(suffix);
    }
    flags.sort();
    const auto scenario = flags.isEmpty() ? QByteArray("default") : flags.mid(0, 16).join(',').toLatin1();
    std::fprintf(stderr,
        "FAIL gui invariant=probe-completion input=%s fixtureRows=%d expected=0 actual=%d at=%.*s:%d\n",
        scenario.constData(), qEnvironmentVariableIntValue("HICS_FM_EXPECTED_ROWS"), code,
        int(file.size()), file.data(), line);
    return code;
}

inline void finishSmoke(int code, const char* source = __builtin_FILE(), int line = __builtin_LINE()) {
    QCoreApplication::exit(smokeResult(code, source, line));
}
