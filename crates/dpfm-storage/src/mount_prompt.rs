//! One reply per provider challenge. Secret data does not enter JSON, settings or errors.
use gio::{
    AskPasswordFlags as Flags, MountOperation, MountOperationResult as Reply, glib, prelude::*,
};
use tokio::sync::oneshot;
use zeroize::Zeroizing;

/// Response transiently owned by the requesting mount.
pub struct Answer {
    /// An optional domain may be included as DOMAIN\user.
    pub user: String,
    /// Never persist the password; the native provider owns its own copy after submission.
    pub password: Zeroizing<String>,
}

/// A challenge is delivered only to the dialog that initiated this operation.
pub struct Challenge {
    /// Provider requires a username.
    pub username: bool,
    /// Provider requires a password.
    pub password: bool,
    /// Provider requested a domain as well.
    pub domain: bool,
    /// Drop without sending to abort.
    pub reply: oneshot::Sender<Answer>,
}

pub(crate) fn operation(
    submit: impl Fn(Challenge) -> bool + 'static,
    cancel: gio::Cancellable,
) -> MountOperation {
    let op = MountOperation::new();
    op.connect_ask_password(move |op, _, default_user, default_domain, flags| {
        op.stop_signal_emission_by_name("ask-password");
        if cancel.is_cancelled() || flags.contains(Flags::TCRYPT) {
            op.reply(Reply::Aborted);
            return;
        }
        let (reply, answer) = oneshot::channel();
        let username = flags.contains(Flags::NEED_USERNAME);
        let password = flags.contains(Flags::NEED_PASSWORD);
        let domain = flags.contains(Flags::NEED_DOMAIN);
        if (!username && !password && !domain)
            || !submit(Challenge { username, password, domain, reply })
        {
            op.reply(Reply::Aborted);
            return;
        }
        let op = op.downgrade();
        let cancel = cancel.clone();
        let user = default_user.to_owned();
        let realm = default_domain.to_owned();
        glib::MainContext::ref_thread_default().spawn_local(async move {
            let response = tokio::select! {
                biased;
                _=cancel.future()=>None,
                value=answer=>value.ok(),
            };
            let Some(op) = op.upgrade() else { return };
            let Some(answer) = response.filter(|_| !cancel.is_cancelled()) else {
                op.reply(Reply::Aborted);
                return;
            };
            let (realm, name) = if domain {
                answer.user.split_once('\\').unwrap_or((&realm, &answer.user))
            } else {
                (realm.as_str(), answer.user.as_str())
            };
            let name = if name.is_empty() { &user } else { name };
            if name.contains('\0') || realm.contains('\0') || answer.password.contains('\0') {
                op.reply(Reply::Aborted);
                return;
            }
            op.set_anonymous(false);
            op.set_password_save(gio::PasswordSave::Never);
            if username {
                op.set_username(Some(name));
            }
            if domain {
                op.set_domain(Some(realm));
            }
            if password {
                op.set_password(Some(answer.password.as_str()));
            }
            op.reply(Reply::Handled);
        });
    });
    op
}
