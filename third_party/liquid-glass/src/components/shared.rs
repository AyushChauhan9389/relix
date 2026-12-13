//! Helpers the components share.

use freya::prelude::*;


pub(crate) fn key_of<T: KeyExt + Component>(key: &DiffKey, this: &T) -> DiffKey {
    key.clone().or(this.default_key())
}
