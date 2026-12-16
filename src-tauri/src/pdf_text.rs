use prometheia_library::{Error, Result};
use std::panic::{UnwindSafe, catch_unwind};

pub(crate) fn decode(
    extract: impl FnOnce() -> std::result::Result<Vec<String>, pdf_extract::OutputError> + UnwindSafe,
) -> Result<Vec<String>> {
    // The decoder can panic on a malformed font instead of returning an error.
    // Keep recovery at the individual PDF boundary so the batch can continue.
    match catch_unwind(extract) {
        Ok(Ok(pages)) => Ok(pages),
        _ => Err(Error::Invalid(
            "This PDF could not be decoded. It may be encrypted or damaged.".into(),
        )),
    }
}
