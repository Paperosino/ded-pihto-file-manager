#include "application.h"
#include <QFileInfo>
#include <memory>
#include <QFile>
#include <QTemporaryDir>
#include <QSocketNotifier>
#include <limits.h>
#include <cerrno>
#include <QUrl>
#include <fcntl.h>
#include <sys/stat.h>
#include <unistd.h>

namespace hics {
namespace {
// ZLE watches a separate descriptor only at an interactive prompt. No terminal
// input injection, process inspection, polling or evaluation of file names.
constexpr char startup[] = R"ZSH(
typeset -gr _hics_dir=$ZDOTDIR
unset ZDOTDIR
zmodload zsh/system || return 1
sysopen -rw -o cloexec,nonblock -u _hics_in "$_hics_dir/in" || return 1
sysopen -rw -o cloexec,nonblock -u _hics_out "$_hics_dir/out" || return 1
typeset -g _hics_epoch=0
_hics_send() {
    print -rn -u $_hics_out -- "$_hics_epoch:""$1"$'\0'
}
_hics_follow() {
    local wake
    sysread -i $_hics_in -s 4096 wake || return 0
    _hics_epoch=${wake%%:*}
    _hics_pending=${wake#*:}
    _hics_pending=${_hics_pending%$'\0'}
    [[ -z $BUFFER && $CONTEXT == start ]] && _hics_apply
    return 0
}
_hics_apply() {
    [[ -n $_hics_pending ]] || return 0
    local dest=$_hics_pending
    _hics_pending=''
    if builtin cd -q -- "$dest"; then
        _hics_send "cwd:$PWD"
        zle reset-prompt
    else
        _hics_send ''
    fi
}
_hics_prompt() {
    [[ $CONTEXT == start ]] || return 0
    _hics_follow
    _hics_apply
    _hics_send "$PWD"
}
zle -N _hics_follow
zle -Fw $_hics_in _hics_follow
zle -N zle-line-init _hics_prompt
_hics_send ready
)ZSH";

struct Link final : QObject {
    QTemporaryDir dir{QStringLiteral("/tmp/dpfm-link-XXXXXX")};
    QFile input, output;
    QByteArray buffer;
    quint64 epoch = 0;
    bool enabled = false;
    bool pipeFile(QFile& file, const QString& name) {
        const auto path = dir.filePath(name).toUtf8();
        if (::mkfifo(path.constData(), 0600) != 0)
            return false;
        int fd = ::open(path.constData(), O_RDWR | O_NONBLOCK | O_CLOEXEC | O_NOFOLLOW);
        if (fd < 0)
            return false;
        if (file.open(fd, QIODevice::ReadWrite | QIODevice::Unbuffered, QFileDevice::AutoCloseHandle))
            return true;
        ::close(fd);
        return false;
    }
};
}

void ShellBridge::stopTerminalLink() {
    delete m_link.data();
}

QString ShellBridge::startTerminalLink() {
    stopTerminalLink();
    auto link = std::make_unique<Link>();
    QFile rc(link->dir.filePath(QStringLiteral(".zshrc")));
    if (!QFileInfo(QStringLiteral("/usr/bin/zsh")).isExecutable() || !link->dir.isValid() ||
        !link->pipeFile(link->input, QStringLiteral("in")) ||
        !link->pipeFile(link->output, QStringLiteral("out")) ||
        !rc.open(QIODevice::NewOnly | QIODevice::WriteOnly) ||
        rc.write(startup) != sizeof(startup) - 1 || !rc.flush())
        return {};
    auto *state = link.release();
    state->setParent(this);
    m_link = state;
    auto *watch = new QSocketNotifier(state->output.handle(), QSocketNotifier::Read, state);
    connect(watch, &QSocketNotifier::activated, state, [this, state] {
        char bytes[8192];
        const auto count = ::read(state->output.handle(), bytes, sizeof(bytes));
        if (count <= 0)
            return;
        state->buffer.append(bytes, count);
        while (true) {
            const auto end = state->buffer.indexOf('\0');
            if (end < 0)
                break;
            auto msg = state->buffer.left(end);
            state->buffer.remove(0, end + 1);
            if (msg == "0:ready") {
                emit terminalLinkReady();
                continue;
            }
            const auto prefix = QByteArray::number(state->epoch) + ':';
            if (!msg.startsWith(prefix))
                continue;
            const auto payload = msg.mid(prefix.size());
            const bool acknowledgement = payload.startsWith("cwd:");
            const auto path = acknowledgement ? payload.mid(4) : payload;
            const auto directory = QString::fromUtf8(path);
            if (!path.startsWith('/') || directory.toUtf8() != path) {
                if (state->enabled)
                    emit terminalLinkFailed();
            } else {
                // A paused prompt may update the display, never the active pane.
                emit terminalPromptPath(directory);
                if (m_link != state)
                    return;
                if (!acknowledgement && state->enabled && msg.startsWith(QByteArray::number(state->epoch) + ':'))
                    emit terminalLocation(QUrl::fromLocalFile(directory).toString(QUrl::FullyEncoded));
            }
            if (m_link != state)
                return;
        }
        if (state->buffer.size() > 8192) {
            state->buffer.clear();
            emit terminalLinkFailed();
        }
    });
    return state->dir.path();
}

bool ShellBridge::followFolder(const QString& path) {
    auto *link = static_cast<Link*>(m_link.data());
    if (!link)
        return false;
    link->enabled = false;
    const auto data = QByteArray::number(++link->epoch) + ':' + path.toUtf8() + '\0';
    // This UI thread is the sole writer. Withdraw an unread request while
    // ZLE is busy (also on pause). Both readers consume a complete atomic
    // PIPE_BUF frame or nothing, so there is never a backlog of old paths.
    char discarded[PIPE_BUF];
    if (::read(link->input.handle(), discarded, sizeof(discarded)) < 0 && errno != EAGAIN)
        return false;
    if ((!path.isEmpty() && !path.startsWith('/')) || path.contains(QChar::Null) ||
        data.size() > PIPE_BUF || ::write(link->input.handle(), data.constData(), data.size()) != data.size())
        return false;
    link->enabled = !path.isEmpty();
    return true;
}
}
