//! Message search over the lines WeeChat holds and the local history.

use super::*;
use chrono::Utc;
use weechat_api::LineId;
use weechat_model::search::SearchLine;

impl Core {
    /// Search the given buffers (G15): every line WeeChat holds, fetched once per connection
    /// (eight buffers at a time, colours stripped) and joined with the lines that arrived
    /// since. Free-content buffers are skipped (their lines are rows, not messages).
    ///
    /// With the local history on (G19), the lines it holds that are older than WeeChat's are
    /// searched too, a page at a time until enough are found; offline, only the history and
    /// the lines shown.
    ///
    /// A buffer whose lines WeeChat did not give is searched in what is held of it, and
    /// counted in [`SearchResults::skipped`]; only when none could be searched is it an error.
    pub async fn search(&self, buffer_ids: Vec<BufferId>, q: SearchQuery) -> Result<SearchResults, String> {
        let history = self.history();
        let conn = match self.connection().await {
            Ok(c) => Some(c),
            Err(e) if history.is_none() => return Err(e),
            Err(_) => None,
        };
        let ids: Vec<BufferId> = {
            let model = &self.state().model;
            buffer_ids.into_iter().filter(|id| model.meta(*id).is_some_and(|m| !m.free)).collect()
        };
        let missing: Vec<BufferId> = match &conn {
            Some(_) => {
                let cache = &mut self.state().search_cache;
                ids.iter().filter(|id| cache.get(**id).is_none()).copied().collect()
            }
            None => vec![],
        };
        let fetched: Vec<(BufferId, weechat_api::Result<Vec<weechat_api::Line>>)> = futures_util::stream::iter(missing)
            .map(|id| {
                let conn = conn.clone().expect("fetched only when connected");
                async move { (id, conn.all_lines(id, Colors::Strip).await) }
            })
            .buffered(8)
            .collect()
            .await;
        let mut cached: Vec<(BufferId, Arc<Vec<SearchLine>>)> = Vec::new();
        let (mut skipped, mut failure) = (0, None);
        for (id, lines) in fetched {
            match lines {
                Ok(lines) => {
                    let lines: Arc<Vec<SearchLine>> = Arc::new(lines.iter().map(SearchLine::from_line).collect());
                    self.state().search_cache.insert(id, lines.clone());
                    cached.push((id, lines));
                }
                Err(e) => {
                    tracing::warn!("search: the lines of buffer {id} could not be fetched: {e}");
                    skipped += 1;
                    failure.get_or_insert(e.to_string());
                }
            }
        }
        let cached: Vec<(BufferId, Arc<Vec<SearchLine>>)> = {
            let cache = &mut self.state().search_cache;
            ids.iter()
                .map(|id| {
                    let found = cached.iter().find(|(c, _)| c == id).map(|(_, l)| l.clone());
                    (*id, found.or_else(|| cache.get(*id)).unwrap_or_default())
                })
                .collect()
        };
        let limit = if ids.len() > 1 { SEARCH_LIMIT_ALL } else { SEARCH_LIMIT_ONE };
        let q = SearchQuery { limit: limit + 1, ..q };
        let mut hits = Vec::new();
        for (id, fetched) in cached {
            // Newest first: the lines that arrived after the fetch, in the model (all of them,
            // offline), searched there under its lock…
            let newest = fetched.last().map(|l| l.id);
            let mut found = self.state().model.search(id, &q, newest);
            // …the lines fetched…
            found.extend(search(fetched.iter(), &q));
            // …and, older than all of those, the lines of the local history.
            if found.len() < q.limit
                && let (Some((store, profile)), Some(name)) = (history.clone(), self.buffer_name(id))
            {
                let first = fetched.first().map(|l| l.date).or_else(|| self.state().model.oldest(id).map(|(_, date)| date));
                let mut before = (first.and_then(DateTime::from_timestamp_millis).unwrap_or(DateTime::<Utc>::MAX_UTC), LineId::MIN);
                // Newest first, a page at a time: a buffer of years is read only as far back
                // as its hits go.
                while found.len() < q.limit {
                    let (store, profile, name) = (store.clone(), profile.clone(), name.clone());
                    let Ok(Ok((page, more))) = tokio::task::spawn_blocking(move || store.page(&profile, &name, before, HISTORY_PAGE)).await else { break };
                    let Some(oldest) = page.first() else { break };
                    before = (oldest.date, oldest.id);
                    let page: Vec<SearchLine> = page.iter().map(SearchLine::from_line).collect();
                    found.extend(search(page.iter(), &SearchQuery { limit: q.limit - found.len(), ..q.clone() }));
                    if !more {
                        break;
                    }
                }
            }
            found.truncate(q.limit);
            hits.extend(found.into_iter().map(|hit| BufferHit { buffer_id: id, hit }));
        }
        hits.sort_by_key(|h| std::cmp::Reverse(h.hit.date));
        let truncated = hits.len() > limit;
        hits.truncate(limit);
        if let Some(e) = failure
            && skipped == ids.len()
            && hits.is_empty()
        {
            return Err(e);
        }
        Ok(SearchResults { hits, truncated, skipped })
    }
}

/// Lines of the local history read at once by a search.
const HISTORY_PAGE: usize = 2000;

/// Most hits of a search in one buffer, and in several.
pub const SEARCH_LIMIT_ONE: usize = 2000;
pub const SEARCH_LIMIT_ALL: usize = 500;

/// A search hit and its buffer.
#[derive(Debug, Clone, PartialEq, Serialize, schemars::JsonSchema)]
pub struct BufferHit {
    pub buffer_id: BufferId,
    #[serde(flatten)]
    pub hit: Hit,
}

/// Hits, newest first; `truncated` when there were more than the limit.
#[derive(Debug, Clone, PartialEq, Serialize, schemars::JsonSchema)]
pub struct SearchResults {
    pub hits: Vec<BufferHit>,
    pub truncated: bool,
    /// Buffers that could not be searched in full (WeeChat did not give their lines, or the
    /// connection could not be searched at all): only what was held of them was searched.
    pub skipped: usize,
}

/// Memory the search cache keeps at most, about (the text of the lines and what each costs).
pub const SEARCH_CACHE_BYTES: usize = 32 * 1024 * 1024;

/// The lines of the buffers searched, fetched once per connection (G15), within
/// [`SEARCH_CACHE_BYTES`]: past it, the buffers searched longest ago go.
#[derive(Default)]
pub(super) struct SearchCache {
    buffers: HashMap<BufferId, Cached>,
    bytes: usize,
    /// Bumped at each use, to know which buffer was searched longest ago.
    clock: u64,
    limit: Option<usize>,
}

struct Cached {
    lines: Arc<Vec<SearchLine>>,
    bytes: usize,
    used: u64,
}

impl SearchCache {
    #[cfg(test)]
    fn with_limit(limit: usize) -> SearchCache {
        SearchCache { limit: Some(limit), ..SearchCache::default() }
    }

    fn limit(&self) -> usize {
        self.limit.unwrap_or(SEARCH_CACHE_BYTES)
    }

    /// A buffer's lines, if kept (and now the most recently used).
    pub(super) fn get(&mut self, id: BufferId) -> Option<Arc<Vec<SearchLine>>> {
        self.clock += 1;
        let c = self.buffers.get_mut(&id)?;
        c.used = self.clock;
        Some(c.lines.clone())
    }

    /// Keep a buffer's lines, making room for them.
    pub(super) fn insert(&mut self, id: BufferId, lines: Arc<Vec<SearchLine>>) {
        self.remove(id);
        self.clock += 1;
        let bytes = lines.iter().map(SearchLine::bytes).sum();
        while self.bytes + bytes > self.limit() {
            let Some(oldest) = self.buffers.iter().min_by_key(|(_, c)| c.used).map(|(id, _)| *id) else { break };
            self.remove(oldest);
        }
        self.bytes += bytes;
        self.buffers.insert(id, Cached { lines, bytes, used: self.clock });
    }

    pub(super) fn remove(&mut self, id: BufferId) {
        if let Some(c) = self.buffers.remove(&id) {
            self.bytes -= c.bytes;
        }
    }

    pub(super) fn clear(&mut self) {
        self.buffers.clear();
        self.bytes = 0;
    }

    pub(super) fn is_empty(&self) -> bool {
        self.buffers.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(n: usize, len: usize) -> Arc<Vec<SearchLine>> {
        Arc::new((0..n).map(|i| SearchLine { id: i as i64, date: 0, nick: None, displayed: true, highlight: false, text: "x".repeat(len) }).collect())
    }

    #[test]
    fn the_buffer_searched_longest_ago_goes_past_the_bound() {
        let one = lines(10, 100);
        let size: usize = one.iter().map(SearchLine::bytes).sum();
        let mut cache = SearchCache::with_limit(size * 3);
        cache.insert(1, one.clone());
        cache.insert(2, one.clone());
        cache.insert(3, one.clone());
        // Searched again: 1 is now the most recent, and 2 the least.
        assert!(cache.get(1).is_some());
        cache.insert(4, one.clone());
        assert!(cache.get(2).is_none(), "the buffer searched longest ago went");
        for id in [1, 3, 4] {
            assert!(cache.get(id).is_some(), "buffer {id} kept");
        }
        assert_eq!(cache.bytes, size * 3);
        // One bigger than the bound alone is still kept, alone.
        cache.insert(5, lines(40, 100));
        assert!(cache.get(5).is_some());
        assert_eq!(cache.buffers.len(), 1);
        cache.remove(5);
        assert_eq!(cache.bytes, 0);
    }
}
