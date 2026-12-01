//! Shared connection pool for the Ultimate Debian Database (UDD).

use ::udd::{public_mirror_options, PgPool, PgPoolOptions};

/// A shared UDD connection pool that can be cloned cheaply.
pub type SharedPool = PgPool;

/// Create a shared lazy connection pool to UDD.
pub fn shared_pool() -> SharedPool {
    PgPoolOptions::new()
        .max_connections(2)
        .connect_lazy_with(public_mirror_options())
}
