//! Authentication scoped to one validated endpoint and one login.
use super::*;
use gio::prelude::CancellableExt;
use libsecret::{Schema, SchemaAttributeType, SchemaFlags};
use std::collections::HashMap;

pub(super) async fn agent(handle: &mut client::Handle<KnownHost>, user: &str) -> Result<()> {
    use keys::agent::{AgentIdentity, client::AgentClient};
    let mut agent = AgentClient::connect_env().await.map_err(|_| "agent")?;
    let identities = agent.request_identities().await.map_err(|_| "agent")?;
    for identity in identities {
        let AgentIdentity::PublicKey { key, .. } = identity else { continue };
        let hash = if matches!(key.algorithm(), keys::Algorithm::Rsa { .. }) {
            Some(keys::HashAlg::Sha512)
        } else {
            None
        };
        if handle
            .authenticate_publickey_with(user, key, hash, &mut agent)
            .await
            .map_err(|_| "agent")?
            .success()
        {
            return Ok(());
        }
    }
    Err("agent")
}

struct Cancel(gio::Cancellable);
impl Drop for Cancel {
    fn drop(&mut self) {
        self.0.cancel();
    }
}

pub(super) enum Operation {
    Load,
    Save(Zeroizing<String>),
    Forget,
}

pub(super) async fn vault(
    url: &Url,
    user: &str,
    op: Operation,
) -> Result<Option<Zeroizing<String>>> {
    if user.is_empty()
        || user.len() > 512
        || user.contains(':')
        || user.chars().any(char::is_control)
    {
        return Err("signIn");
    }
    let endpoint = url.as_str().to_string();
    let user = user.to_owned();
    let guard = Cancel(gio::Cancellable::new());
    let cancel = guard.0.clone();
    tokio::task::spawn_blocking(move || {
        let schema = Schema::new(
            "org.hics.Files.Remote",
            SchemaFlags::NONE,
            HashMap::from([
                ("endpoint", SchemaAttributeType::String),
                ("login", SchemaAttributeType::String),
            ]),
        );
        let attrs = HashMap::from([("endpoint", endpoint.as_str()), ("login", user.as_str())]);
        let stored = match op {
            Operation::Load => libsecret::password_lookup_sync(Some(&schema), attrs, Some(&cancel))
                .map_err(|_| "vault")?
                .map(|s| Zeroizing::new(s.to_string())),
            Operation::Save(secret) => {
                libsecret::password_store_sync(
                    Some(&schema),
                    attrs,
                    None,
                    "HICS Files",
                    secret.as_str(),
                    Some(&cancel),
                )
                .map_err(|_| "vault")?;
                None
            },
            Operation::Forget => {
                libsecret::password_clear_sync(Some(&schema), attrs, Some(&cancel))
                    .map_err(|_| "vault")?;
                None
            },
        };
        Ok(stored)
    })
    .await
    .map_err(|_| "vault")?
}

/// Remove only the explicitly selected account's password for this endpoint.
pub async fn forget(address: &str, user: &str) -> Result<()> {
    vault(&endpoint(address)?, user, Operation::Forget).await.map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn session_debug_is_redacted() {
        let secret = SessionSecret(Zeroizing::new("test-only".into()));
        assert_eq!(format!("{secret:?}"), "[REDACTED]");
    }
}
