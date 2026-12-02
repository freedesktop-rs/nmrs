//! Macros generating setters that delegate to an inner [`ConnectionBuilder`].
//!
//! [`ConnectionBuilder`]: super::ConnectionBuilder

/// Generates `options`, `autoconnect`, `autoconnect_priority`, and
/// `autoconnect_retries` setters that forward to `self.inner`.
///
/// A leading `uuid` also generates a `uuid` setter forwarding to
/// `self.inner`. Doc comments (after `uuid;` when present) are appended to
/// the `autoconnect` doc comment.
///
/// Must be invoked inside an `impl` block whose type has an
/// `inner: ConnectionBuilder` field.
macro_rules! delegate_connection_settings {
    (uuid) => {
        delegate_connection_settings!(uuid;);
    };
    (uuid;$(#[doc = $autoconnect_doc:literal])*) => {
        /// Sets a specific UUID for the connection. Random by default.
        #[must_use]
        pub fn uuid(mut self, uuid: ::uuid::Uuid) -> Self {
            self.inner = self.inner.uuid(uuid);
            self
        }

        delegate_connection_settings!($(#[doc = $autoconnect_doc])*);
    };
    ($(#[doc = $autoconnect_doc:literal])*) => {
        /// Applies connection options.
        #[must_use]
        pub fn options(mut self, opts: &$crate::api::models::ConnectionOptions) -> Self {
            self.inner = self.inner.options(opts);
            self
        }

        /// Enables or disables automatic connection.
        $(#[doc = $autoconnect_doc])*
        #[must_use]
        pub fn autoconnect(mut self, enabled: bool) -> Self {
            self.inner = self.inner.autoconnect(enabled);
            self
        }

        /// Sets autoconnect priority (higher values preferred).
        #[must_use]
        pub fn autoconnect_priority(mut self, priority: i32) -> Self {
            self.inner = self.inner.autoconnect_priority(priority);
            self
        }

        /// Sets autoconnect retry limit.
        #[must_use]
        pub fn autoconnect_retries(mut self, retries: i32) -> Self {
            self.inner = self.inner.autoconnect_retries(retries);
            self
        }
    };
}
