"""Exercise the actual Qt dispatcher and compiled translations without a display."""
import subprocess
import tempfile
from pathlib import Path

KEYS = """backend_unavailable protocol not_found immutable append_only permission_denied
unsupported io published source_changed destination_changed destination_inside_source
cancelled timeout worker unsupported_release invalid_input ENOSPC EDQUOT EROFS EBUSY
ELOOP ENAMETOOLONG ENOTDIR EISDIR EFBIG EEXIST no_space quota ESTALE ENODEV ENOTCONN ETIMEDOUT EXDEV ENOTEMPTY EMFILE ENFILE ENOMEM EOPNOTSUPP""".split()

CPP = r"""
#include "messages.h"
#include <QCoreApplication>
#include <QTranslator>
#include <QTextStream>

int main(int argc, char **argv) {
    QCoreApplication app(argc, argv);
    QTranslator translator;
    if (!translator.load(QString::fromLocal8Bit(argv[1])) ||
        !app.installTranslator(&translator)) return 1;
    QTextStream out(stdout);
    for (int i = 2; i < argc; ++i) {
        const QString key = QString::fromLatin1(argv[i]);
        const auto text = hics::hics_message(key);
        const auto code = key.at(4).isUpper() ? QStringLiteral("vfs.io") : key;
        out << hics::hics_message("vfs_diagnostic", text + QChar(31) + code) << Qt::endl;
    }
}
"""

with tempfile.TemporaryDirectory() as work:
    cpp = Path(work) / "probe.cpp"
    cpp.write_text(CPP)
    exe = cpp.with_suffix("")
    flags = subprocess.check_output(["pkg-config", "--cflags", "--libs", "Qt6Core"], text=True)
    subprocess.run(["c++", "-std=c++20", "-fPIC", "-Icrates/hics-fm-qt/cpp", cpp,
                    "crates/hics-fm-qt/cpp/messages.cpp", "-o", exe, *flags.split()], check=True)
    for lang, words in [
        ("ru", "Хранилище протокола найден запрещены дописывание прав недоступна ввода опубликован Источник Назначение внутри Отменено Время Фоновая Версия имя места Квота чтения занят ссылок длинное папкой файл размера занято места Квота устарели Устройство отключено ожидания томами пуста приложения системный памяти поддерживается"),
        ("en", "Storage Protocol found blocked appending permissions unavailable Input published Source Destination inside Cancelled Time Background version input space quota Read-only busy links long folder file size taken space quota stale Device disconnected server volumes empty Application System memory compatible"),
    ]:
        lines = subprocess.check_output([exe, f"i18n/hics-files_{lang}.qm",
                                         *["vfs." + k for k in KEYS]], text=True).splitlines()
        for key, word, line in zip(KEYS, words.split(), lines, strict=True):
            code = "io" if key.isupper() else key
            if word not in line or ". " not in line or not line.endswith(f". [vfs.{code}]"):
                raise SystemExit(f"bad {lang} {key}: {line}")
        print(f"PASS {lang} 19 VFS codes and 20 errno messages")
