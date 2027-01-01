//! Freeze the preview without retaining descriptors for every descendant.
use super::*;
use std::fs::Metadata;

struct Node {
    path: PathBuf,
    name: String,
    initial: Metadata,
}

/// Reviewed local tree for one AE-2 transaction.
pub struct AesPlan {
    roots: Vec<PathBuf>,
    nodes: Vec<Node>,
    bytes: u64,
    memory: usize,
}

impl Node {
    fn pin(&self) -> Result<File> {
        let file = open(&self.path, OFlags::PATH | OFlags::NOFOLLOW)?;
        let current = file.metadata()?;
        if (current.dev(), current.ino(), stamp(&current))
            != (self.initial.dev(), self.initial.ino(), stamp(&self.initial))
        {
            return Err("ZIP source changed after review".into());
        }
        Ok(file)
    }
}

impl AesPlan {
    /// Count all descendants without reading file payloads or following links.
    pub fn scan(roots: &[PathBuf], ids: &[LocalIdentity], ctx: &OpContext) -> Result<Self> {
        if roots.is_empty() || roots.len() != ids.len() {
            return Err("invalid ZIP roots".into());
        }
        let mut tree = Self { roots: roots.to_vec(), nodes: Vec::new(), bytes: 0, memory: 0 };
        let mut names = BTreeSet::new();
        for (root, id) in roots.iter().zip(ids) {
            ctx.check()?;
            let name = add_name(root)?;
            reserve(&mut names, name)?;
            let pin = open(root, OFlags::PATH | OFlags::NOFOLLOW)?;
            verify_identity(&pin, &pin.metadata()?, id)?;
            tree.visit(root, name, &pin, ctx)?;
        }
        if tree.nodes.iter().all(|node| node.initial.is_dir()) {
            return Err("no payload to encrypt".into());
        }
        tree.verify(ctx)?;
        Ok(tree)
    }

    fn visit(&mut self, path: &Path, name: &str, pin: &File, ctx: &OpContext) -> Result<()> {
        ctx.check()?;
        self.memory = self.memory.saturating_add(name.len() + path.as_os_str().len());
        if u64::try_from(self.memory)? > crate::MAX_ARCHIVE_INDEX_BYTES
            || name.len() > 4096
            || name.split('/').count() > 64
            || u64::try_from(self.count())? >= crate::MAX_ARCHIVE_CONFIGURED_ENTRIES
        {
            return Err("encrypted ZIP tree exceeds limits".into());
        }
        let m = pin.metadata()?;
        let dir = m.is_dir();
        if !dir {
            if !m.is_file() && !m.is_symlink() {
                return Err("unsupported encrypted ZIP source".into());
            }
            self.bytes = self
                .bytes
                .checked_add(m.len())
                .filter(|n| *n <= crate::MAX_STREAM_MEMBER_BYTES)
                .ok_or("encrypted ZIP snapshot exceeds budget")?;
        }
        self.nodes.push(Node { path: path.to_owned(), name: name.to_owned(), initial: m });
        if dir {
            let parent =
                beneath(pin, OsStr::new("."), OFlags::DIRECTORY | OFlags::RDONLY, Mode::empty())?;
            for item in fs::Dir::read_from(&parent)? {
                let item = item?;
                let leaf = item.file_name();
                if matches!(leaf.to_bytes(), b"." | b"..") {
                    continue;
                }
                let component = leaf.to_str()?;
                valid(component)?;
                let child = crate::namespace::confined(
                    &parent,
                    leaf,
                    OFlags::PATH | OFlags::NOFOLLOW,
                    Mode::empty(),
                    ResolveFlags::NO_XDEV,
                )?;
                self.visit(&path.join(component), &format!("{name}/{component}"), &child, ctx)?;
            }
        }
        Ok(())
    }
    /// Logical bytes, before compression.
    #[must_use]
    pub fn bytes(&self) -> u64 {
        self.bytes
    }
    /// Includes explicit directory entries.
    #[must_use]
    pub fn count(&self) -> usize {
        self.nodes.len()
    }

    pub(super) fn verify(&self, ctx: &OpContext) -> Result<()> {
        for node in &self.nodes {
            ctx.check()?;
            node.pin()?;
        }
        Ok(())
    }
    /// Publish this exact reviewed tree without replacing an existing target.
    pub fn create(&self, target: &Path, password: &str, level: u8, ctx: &OpContext) -> Result<()> {
        if target.extension() != Some(OsStr::new("zip"))
            || level > 9
            || password.is_empty()
            || password.len() > 65536
        {
            return Err("invalid encrypted ZIP settings".into());
        }
        self.verify(ctx)?;
        guarded(
            target,
            Edit::Create(&self.roots),
            ctx,
            None,
            Some((password, self, level)),
            protection,
        )
    }
    pub(super) fn write_entries(
        &self,
        out: &mut ZipWriter<io::BufWriter<Checked<'_>>>,
        password: &str,
        level: u8,
        store: &BTreeSet<usize>,
        ctx: &OpContext,
    ) -> Result<()> {
        for (index, node) in self.nodes.iter().enumerate() {
            ctx.check()?;
            let pin = node.pin()?;
            let m = &node.initial;
            let options = SimpleFileOptions::default()
                .unix_permissions(m.mode() & 0o777)
                .compression_method(zip::CompressionMethod::Stored);
            if m.is_dir() {
                out.add_directory(&node.name, options)?;
                continue;
            }
            let mut options = options
                .large_file(m.len() >= u64::from(u32::MAX) - (8 << 20))
                .with_aes_encryption(zip::AesMode::Aes256, password);
            if m.is_symlink() {
                let link = fs::readlinkat(&pin, c"", Vec::new())?;
                out.add_symlink(&node.name, link.to_str()?, options)?;
                continue;
            }
            let extension = node
                .path
                .extension()
                .and_then(OsStr::to_str)
                .unwrap_or_default()
                .to_ascii_lowercase();
            if level != 0
                && !store.contains(&index)
                && !matches!(
                    extension.as_str(),
                    "jpg" | "jpeg" | "png" | "mp4" | "zip" | "7z" | "gz" | "webp"
                )
            {
                options = options
                    .compression_method(zip::CompressionMethod::Deflated)
                    .compression_level(Some(i64::from(level)));
            }
            let mut src = Source {
                file: crate::namespace::read_pin(&pin)?.take(m.len()),
                ctx,
                initial: m.clone(),
            };
            out.start_file(&node.name, options)?;
            io::copy(&mut src, out)?;
            src.verify()?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hics_fm_core::DirGeneration;
    use std::fs as disk;

    #[test]
    fn encrypted_tree_checks_preview_replacement_and_links() -> Result<()> {
        let d = tempfile::tempdir()?;
        let root = d.path().join("tree");
        let ctx = OpContext::new(DirGeneration(1));
        disk::create_dir_all(root.join("empty"))?;
        let path = root.join("text.txt");
        let payload = b"archive compression example".repeat(12);
        disk::write(&path, &payload)?;
        std::os::unix::fs::symlink("text.txt", root.join("link"))?;
        let ids = [super::super::tests::identity(&root)?];
        let tree = AesPlan::scan(&[root], &ids, &ctx)?;
        assert_eq!(tree.count(), 4);
        assert_eq!(tree.bytes(), u64::try_from(payload.len() + 8)?);
        let target = d.path().join("test.zip");
        tree.create(&target, "fixture", 6, &ctx)?;
        let mut reader = zip::ZipArchive::new(File::open(&target)?)?;
        assert!(reader.by_name("tree/empty/")?.is_dir(), "missing empty directory");
        let mut link = String::new();
        reader.by_name_decrypt("tree/link", b"fixture")?.read_to_string(&mut link)?;
        assert_eq!(link, "text.txt");
        let mut file = reader.by_name_decrypt("tree/text.txt", b"fixture")?;
        assert_eq!(file.compression(), zip::CompressionMethod::Deflated);
        let mut data = Vec::new();
        file.read_to_end(&mut data)?;
        assert_eq!(data, payload);
        let other = d.path().join("other.zip");
        disk::write(path, b"changed")?;
        assert!(tree.create(&other, "fixture", 6, &ctx).is_err(), "stale review accepted");
        assert_eq!(
            disk::symlink_metadata(&other).err().map(|e| e.kind()),
            Some(io::ErrorKind::NotFound)
        );
        Ok(())
    }
}
