//! Selection-wide action planning. The UI can narrow a verified action but
//! cannot supply a program, grant, argument template or signature verdict.
use super::{ActionHost, ActionSelection, Catalog, CommandSpec, DEADLINE, Uri, valid_mime};
use std::{ffi::OsString, io};

/// Additional conditions for a saved reference to a catalog action.
/// Omitted fields never broaden the action's own filters.
#[derive(Clone, Debug, Default, serde::Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
pub struct ActionFilter {
    /// Optional exact MIME type or family, e.g. image/*.
    pub mime: Option<String>,
    /// Optional location scheme (file or archive).
    pub scheme: Option<String>,
    /// Inclusive minimum, default one.
    pub minimum: Option<usize>,
    /// Inclusive maximum, default 256.
    pub maximum: Option<usize>,
}

impl ActionFilter {
    /// Check bounds and patterns before saving a preset.
    #[must_use]
    pub fn valid(&self) -> bool {
        let min = self.minimum.unwrap_or(1);
        let max = self.maximum.unwrap_or(256);
        (1..=256).contains(&max)
            && (1..=max).contains(&min)
            && self.mime.as_ref().is_none_or(|m| m.len() <= 255 && valid_mime(m, true))
            && self.scheme.as_deref().is_none_or(|s| matches!(s, "file" | "archive"))
    }

    fn matches(&self, uri: &Uri, mime: &str) -> bool {
        self.scheme.as_deref().is_none_or(|s| s == uri.scheme().as_str())
            && self.mime.as_deref().is_none_or(|m| {
                m == mime || m.strip_suffix('*').is_some_and(|prefix| mime.starts_with(prefix))
            })
    }
}

/// A non-serializable preview bound to one exact invocation. No execution
/// authority is granted by creating, viewing or storing a preset.
pub struct PreparedAction {
    host: ActionHost,
    plugin: String,
    required: Vec<String>,
    command: CommandSpec,
}

impl PreparedAction {
    /// Absolute, host-selected executable.
    #[must_use]
    pub fn program(&self) -> &'static str {
        self.command.program
    }

    /// The exact argument vector, including option delimiters, without argv[0].
    #[must_use]
    pub fn arguments(&self) -> &[OsString] {
        &self.command.args
    }

    /// Permissions to display for this action only.
    #[must_use]
    pub fn permissions(&self) -> &[String] {
        &self.required
    }

    /// Consume the preview after explicit confirmation. No grant survives.
    ///
    /// # Errors
    /// Rejects missing or extra grants, a disabled provider or helper failure.
    pub async fn invoke_once(self, grants: &[String]) -> io::Result<Vec<u8>> {
        if grants.len() != self.required.len()
            || !self.required.iter().all(|key| grants.contains(key))
        {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        self.host.guarded(&self.plugin, self.command.run(DEADLINE)).await
    }
}

impl Catalog {
    /// Display the reviewed helper identifier without exposing a command template.
    #[must_use]
    pub fn action_program(&self, plugin: &str, action: &str) -> Option<&str> {
        self.plugins
            .get(plugin)?
            .action
            .iter()
            .find(|row| row.id == action && row.consent.is_some())
            .map(|row| row.program.as_str())
    }

    /// Expand the action template once per selected object in selection order.
    /// The fixed helper prefix is emitted once. A single mismatch rejects the
    /// entire selection before any process starts.
    ///
    /// # Errors
    /// Rejects invalid filters, absent or disabled actions, undeclared access,
    /// mismatched resources, and excessive selection or argument sizes.
    pub fn prepare_action(
        &self,
        plugin: &str,
        action: &str,
        selection: &[(&Uri, &str)],
        filter: &ActionFilter,
    ) -> io::Result<PreparedAction> {
        if self.host.disabled(plugin) {
            return Err(io::Error::other("action disabled"));
        }
        let m = self.plugins.get(plugin).ok_or(io::ErrorKind::NotFound)?;
        let a = m.action.iter().find(|a| a.id == action).ok_or(io::ErrorKind::NotFound)?;
        if !filter.valid()
            || !(filter.minimum.unwrap_or(1)..=filter.maximum.unwrap_or(256))
                .contains(&selection.len())
            || !selection
                .iter()
                .all(|(uri, mime)| a.applies(uri, mime) && filter.matches(uri, mime))
        {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let required = a.consent.as_ref().ok_or(io::ErrorKind::PermissionDenied)?;
        let command = if let [(uri, _)] = selection {
            a.command(*uri, &m.plugin.permissions, required)?
        } else {
            let objects: Vec<&dyn ActionSelection> =
                selection.iter().map(|(uri, _)| *uri as &dyn ActionSelection).collect();
            a.selection_command(&objects, &m.plugin.permissions, required)?
        };
        Ok(PreparedAction {
            host: self.host.clone(),
            plugin: plugin.to_owned(),
            required: required.clone(),
            command,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::actions::{BUILTIN, Manifest};

    #[tokio::test]
    async fn review_and_execution_share_exact_vector() -> Result<(), Box<dyn std::error::Error>> {
        let mut catalog = Catalog::default();
        let m = Manifest::parse(BUILTIN)?;
        catalog.plugins.insert(m.plugin.id.clone(), m);
        let a = Uri::parse("file:///tmp/one%20%22two%22")?;
        let b = Uri::parse("file:///tmp/--%27three%27")?;
        let pair = [(&a, "text/plain"), (&b, "text/plain")];
        let filter = ActionFilter {
            minimum: Some(2),
            maximum: Some(2),
            mime: Some("text/*".into()),
            scheme: Some("file".into()),
        };
        let prepare = |items: &[(&Uri, &str)], f: &ActionFilter| {
            catalog.prepare_action("org.hics.filename", "basename", items, f)
        };
        let plan = prepare(&pair, &filter)?;
        assert_eq!(plan.program(), "/usr/bin/basename", "host-selected helper");
        assert_eq!(
            plan.arguments(),
            ["-a", "--", "/tmp/one \"two\"", "/tmp/--'three'"],
            "quoted values must stay whole"
        );
        let grants = plan.permissions().to_vec();
        assert_eq!(
            plan.invoke_once(&grants).await?,
            b"one \"two\"\n--'three'\n",
            "real helper arguments"
        );
        assert!(prepare(&pair, &filter)?.invoke_once(&[]).await.is_err(), "grant must not persist");
        assert!(prepare(&pair[..1], &filter).is_err(), "minimum count");
        assert!(prepare(&[pair[0]; 3], &filter).is_err(), "maximum count");
        assert!(prepare(&[pair[0], (&b, "image/png")], &filter).is_err(), "second MIME must match");
        assert!(
            prepare(&pair, &ActionFilter { scheme: Some("archive".into()), ..filter }).is_err(),
            "wrong place"
        );
        assert!(prepare(&[], &ActionFilter::default()).is_err(), "empty selection");
        assert!(
            catalog.prepare_action("unknown", "basename", &pair, &ActionFilter::default()).is_err(),
            "unknown import"
        );
        assert!(
            serde_json::from_str::<ActionFilter>(r#"{"program":"sh","enabled":true}"#).is_err(),
            "no executable or grants in filters"
        );
        Ok(())
    }
}
