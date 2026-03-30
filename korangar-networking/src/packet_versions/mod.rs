pub mod version_20220406;

/// All supported packet versions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SupportedPacketVersion {
    _20220406,
}
