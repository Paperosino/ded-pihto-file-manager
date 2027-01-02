use std::error::Error;

#[derive(Debug)]
pub(crate) struct Usage(pub(crate) &'static str);
impl std::fmt::Display for Usage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.0)
    }
}
impl Error for Usage {}
