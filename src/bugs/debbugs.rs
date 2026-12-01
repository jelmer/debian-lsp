use ::udd::sqlx;

use super::{BugCache, BugRow, CachedDebbugsBugDetails};

/// Debian bug data returned to completion providers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DebbugsBugSummary {
    /// Numeric Debian bug ID.
    pub id: u32,
    /// Bug title, when available.
    pub title: Option<String>,
    /// Bug severity (e.g. "serious", "normal", "wishlist").
    pub severity: Option<String>,
    /// Whether the bug has been marked as done/resolved.
    pub done: bool,
    /// Tags associated with the bug (e.g. "patch", "confirmed").
    pub tags: Option<String>,
    /// Where the bug has been forwarded to, if anywhere.
    pub forwarded: Option<String>,
    /// Email address of the person who reported the bug.
    pub originator: Option<String>,
}

impl BugCache {
    /// Fetch bug IDs and details for a source package from UDD in a single query.
    async fn fetch_bugs_for_source_package(&mut self, source_package: &str) {
        let key = format!("src:{}", source_package);
        if self.bug_ids_by_package.contains(&key) {
            return;
        }

        let rows: Vec<BugRow> = match sqlx::query_as(
            "SELECT b.id, b.title, b.severity::text, b.done, b.forwarded, b.submitter, \
                    (SELECT string_agg(t.tag, ', ') FROM bugs_tags t WHERE t.id = b.id) AS tags \
             FROM bugs b WHERE b.source = $1 \
             UNION ALL \
             SELECT b.id, b.title, b.severity::text, b.done, b.forwarded, b.submitter, \
                    (SELECT string_agg(t.tag, ', ') FROM archived_bugs_tags t WHERE t.id = b.id) AS tags \
             FROM archived_bugs b WHERE b.source = $1 \
             ORDER BY id",
        )
        .bind(source_package)
        .fetch_all(&self.pool)
        .await
        {
            Ok(rows) => rows,
            Err(e) => {
                tracing::warn!(source_package, error = %e, "UDD bug query failed");
                self.last_udd_error = Some(e.to_string());
                return;
            }
        };

        let mut ids = Vec::new();
        for row in rows {
            let Some(id) = u32::try_from(row.id).ok() else {
                continue;
            };
            ids.push(id);
            self.bug_details_by_id.put(
                id,
                CachedDebbugsBugDetails {
                    title: row.title,
                    severity: row.severity,
                    done: row.done.as_ref().is_some_and(|d| !d.is_empty()),
                    tags: row.tags,
                    forwarded: row.forwarded,
                    originator: row.submitter,
                },
            );
        }

        self.bug_ids_by_package.put(key, ids);
    }

    /// Return Debian bug summaries for a source `package` that match a decimal prefix.
    pub async fn get_bug_summaries_with_prefix(
        &mut self,
        package: &str,
        prefix: &str,
    ) -> Vec<DebbugsBugSummary> {
        self.fetch_bugs_for_source_package(package).await;

        let normalized_prefix = prefix.trim();
        let key = format!("src:{}", package);
        // Snapshot the matching IDs to release the borrow on
        // `bug_ids_by_package` before walking `bug_details_by_id`
        // (each `.get()` on the LRU is `&mut self`, so the two
        // can't be borrowed simultaneously).
        let matching_ids: Vec<u32> = match self.bug_ids_by_package.get(&key) {
            Some(ids) => ids
                .iter()
                .copied()
                .filter(|id| id.to_string().starts_with(normalized_prefix))
                .collect(),
            None => return Vec::new(),
        };

        matching_ids
            .into_iter()
            .map(|id| self.make_summary(id))
            .collect()
    }

    fn make_summary(&mut self, id: u32) -> DebbugsBugSummary {
        match self.bug_details_by_id.get(&id) {
            Some(details) => DebbugsBugSummary {
                id,
                title: details.title.clone(),
                severity: details.severity.clone(),
                done: details.done,
                tags: details.tags.clone(),
                forwarded: details.forwarded.clone(),
                originator: details.originator.clone(),
            },
            None => DebbugsBugSummary {
                id,
                title: None,
                severity: None,
                done: false,
                tags: None,
                forwarded: None,
                originator: None,
            },
        }
    }

    /// Return a single Debian bug summary by ID, fetching from UDD if not
    /// already cached.
    /// Return a cached summary if present, without hitting the network.
    pub fn get_cached_debian_bug_summary(&mut self, id: u32) -> Option<DebbugsBugSummary> {
        if self.bug_details_by_id.contains(&id) {
            Some(self.make_summary(id))
        } else {
            None
        }
    }

    /// Query UDD for a single bug without touching the cache. Returns the raw
    /// row so the caller can insert it after re-acquiring the lock.
    pub async fn query_bug_by_id(pool: &crate::udd::SharedPool, id: u32) -> Option<BugRow> {
        match sqlx::query_as(
            "SELECT b.id, b.title, b.severity::text, b.done, b.forwarded, b.submitter, \
                    (SELECT string_agg(t.tag, ', ') FROM bugs_tags t WHERE t.id = b.id) AS tags \
             FROM bugs b WHERE b.id = $1 \
             UNION ALL \
             SELECT b.id, b.title, b.severity::text, b.done, b.forwarded, b.submitter, \
                    (SELECT string_agg(t.tag, ', ') FROM archived_bugs_tags t WHERE t.id = b.id) AS tags \
             FROM archived_bugs b WHERE b.id = $1 \
             LIMIT 1",
        )
        .bind(id as i32)
        .fetch_optional(pool)
        .await
        {
            Ok(row) => row,
            Err(e) => {
                tracing::warn!(id, error = %e, "UDD single bug query failed");
                None
            }
        }
    }

    /// Insert a raw `BugRow` into the cache.
    pub fn insert_bug_row(&mut self, id: u32, row: BugRow) {
        self.bug_details_by_id.put(
            id,
            CachedDebbugsBugDetails {
                title: row.title,
                severity: row.severity,
                done: row.done.as_ref().is_some_and(|d| !d.is_empty()),
                tags: row.tags,
                forwarded: row.forwarded,
                originator: row.submitter,
            },
        );
    }

    /// Count open bugs for a source package from cache only, without fetching.
    /// Read-only: uses `peek` so the cache LRU order is unchanged.
    ///
    /// Returns `None` if the source package has not been fetched yet.
    pub fn get_cached_open_bug_count(&self, source_package: &str) -> Option<usize> {
        let key = format!("src:{}", source_package);
        let ids = self.bug_ids_by_package.peek(&key)?;
        Some(
            ids.iter()
                .filter(|id| self.bug_details_by_id.peek(id).is_some_and(|d| !d.done))
                .count(),
        )
    }

    /// Count open bugs filed against a binary package from cache only.
    /// Read-only: uses `peek` so the cache LRU order is unchanged.
    ///
    /// Returns `None` if the binary package has not been fetched yet.
    pub fn get_cached_open_binary_bug_count(&self, binary_package: &str) -> Option<usize> {
        let ids = self.bug_ids_by_package.peek(binary_package)?;
        Some(
            ids.iter()
                .filter(|id| self.bug_details_by_id.peek(id).is_some_and(|d| !d.done))
                .count(),
        )
    }

    /// Return whether bug data for a source package is already in the cache.
    pub fn is_source_package_cached(&self, source_package: &str) -> bool {
        let key = format!("src:{}", source_package);
        self.bug_ids_by_package.contains(&key)
    }

    /// Pre-fetch open bug IDs and their details for a source package.
    ///
    /// Call this in the background so the data is cached before the user
    /// triggers completion.
    pub async fn prefetch_bugs_for_package(&mut self, package: &str) {
        self.fetch_bugs_for_source_package(package).await;
    }

    /// Fetch bugs filed against a binary package name from UDD and cache them.
    async fn fetch_bugs_for_binary_package(&mut self, binary_package: &str) {
        if self.bug_ids_by_package.contains(binary_package) {
            return;
        }

        let rows: Vec<BugRow> = match sqlx::query_as(
            "SELECT b.id, b.title, b.severity::text, b.done, b.forwarded, b.submitter, \
                    (SELECT string_agg(t.tag, ', ') FROM bugs_tags t WHERE t.id = b.id) AS tags \
             FROM bugs b WHERE b.package = $1 \
             UNION ALL \
             SELECT b.id, b.title, b.severity::text, b.done, b.forwarded, b.submitter, \
                    (SELECT string_agg(t.tag, ', ') FROM archived_bugs_tags t WHERE t.id = b.id) AS tags \
             FROM archived_bugs b WHERE b.package = $1 \
             ORDER BY id",
        )
        .bind(binary_package)
        .fetch_all(&self.pool)
        .await
        {
            Ok(rows) => rows,
            Err(e) => {
                tracing::warn!(binary_package, error = %e, "UDD binary bug query failed");
                self.last_udd_error = Some(e.to_string());
                return;
            }
        };

        let mut ids = Vec::new();
        for row in rows {
            let Some(id) = u32::try_from(row.id).ok() else {
                continue;
            };
            ids.push(id);
            // Don't overwrite a previously-cached entry — bugs filed
            // against a binary may already have been seen via the
            // source package and shouldn't lose their (richer) record.
            if !self.bug_details_by_id.contains(&id) {
                self.bug_details_by_id.put(
                    id,
                    CachedDebbugsBugDetails {
                        title: row.title,
                        severity: row.severity,
                        done: row.done.as_ref().is_some_and(|d| !d.is_empty()),
                        tags: row.tags,
                        forwarded: row.forwarded,
                        originator: row.submitter,
                    },
                );
            }
        }

        self.bug_ids_by_package.put(binary_package.to_string(), ids);
    }

    /// Pre-fetch bugs filed against a binary package name.
    pub async fn prefetch_bugs_for_binary_package(&mut self, binary_package: &str) {
        self.fetch_bugs_for_binary_package(binary_package).await;
    }

    #[cfg(test)]
    pub(crate) fn insert_cached_open_bugs_for_package(
        &mut self,
        source_package: &str,
        bugs: Vec<(u32, Option<&str>)>,
    ) {
        let mut sorted_unique_ids = std::collections::BTreeSet::new();

        for (id, title) in bugs {
            sorted_unique_ids.insert(id);
            self.bug_details_by_id.put(
                id,
                CachedDebbugsBugDetails {
                    title: title.map(ToString::to_string),
                    severity: None,
                    done: false,
                    tags: None,
                    forwarded: None,
                    originator: None,
                },
            );
        }

        self.bug_ids_by_package.put(
            format!("src:{}", source_package),
            sorted_unique_ids.into_iter().collect(),
        );
    }

    #[cfg(test)]
    pub(crate) fn insert_cached_open_bugs_for_binary_package(
        &mut self,
        binary_package: &str,
        bugs: Vec<(u32, Option<&str>)>,
    ) {
        let mut sorted_unique_ids = std::collections::BTreeSet::new();

        for (id, title) in bugs {
            sorted_unique_ids.insert(id);
            self.bug_details_by_id.put(
                id,
                CachedDebbugsBugDetails {
                    title: title.map(ToString::to_string),
                    severity: None,
                    done: false,
                    tags: None,
                    forwarded: None,
                    originator: None,
                },
            );
        }

        self.bug_ids_by_package.put(
            binary_package.to_string(),
            sorted_unique_ids.into_iter().collect(),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn test_get_bug_summaries_with_prefix_from_cache() {
        let mut cache = BugCache::new(crate::udd::shared_pool());
        cache.insert_cached_open_bugs_for_package(
            "foo",
            vec![
                (123456, Some("Fix crash on startup")),
                (123499, None),
                (888888, Some("Unrelated issue")),
            ],
        );

        let summaries = cache.get_bug_summaries_with_prefix("foo", "1234").await;
        assert_eq!(summaries.len(), 2);
        assert_eq!(summaries[0].id, 123456);
        assert_eq!(summaries[0].title.as_deref(), Some("Fix crash on startup"));
        assert_eq!(summaries[1].id, 123499);
        assert_eq!(summaries[1].title, None);
    }

    #[tokio::test]
    #[ignore] // requires network access to UDD
    async fn test_fetch_bugs_from_udd() {
        let mut cache = BugCache::new(crate::udd::shared_pool());
        let summaries = cache.get_bug_summaries_with_prefix("lintian", "").await;
        assert!(!summaries.is_empty(), "lintian should have bugs in UDD");
        // Every summary should have a title
        assert!(
            summaries.iter().any(|s| s.title.is_some()),
            "at least some bugs should have titles"
        );
    }

    #[tokio::test]
    #[ignore] // requires network access to UDD
    async fn test_query_bug_by_id_from_udd() {
        let pool = crate::udd::shared_pool();
        // Pick a known open lintian bug; if it gets closed pick a different one.
        let summaries = {
            let mut cache = BugCache::new(pool.clone());
            cache.get_bug_summaries_with_prefix("lintian", "").await
        };
        let open = summaries
            .iter()
            .find(|s| !s.done)
            .expect("lintian should have an open bug");
        let id = open.id;
        let row = BugCache::query_bug_by_id(&pool, id)
            .await
            .unwrap_or_else(|| panic!("query_bug_by_id returned None for open bug #{id}"));
        assert_eq!(row.id as u32, id);
        assert!(row.title.is_some(), "open bug #{id} should have a title");
    }
}
