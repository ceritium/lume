//! What a browser does not have, in the place of the modules that use it.
const NONE: &str = "this is not possible in a browser";

pub(crate) mod process {
    pub(crate) struct Done {
        pub status: i64,
        pub output: String,
        pub errors: String,
    }
    pub(crate) fn run(_: &[&str], _: &str, _: &str, _: f64) -> Result<Done, String> {
        Err(super::NONE.into())
    }
}
pub(crate) mod multipart {
    pub(crate) fn copy(from: &str, to: &str) -> std::io::Result<()> {
        std::fs::copy(from, to).map(|_| ())
    }
}
