//! Message search over the lines WeeChat holds and the local history.

use super::*;

impl Core {
    /// Search the given buffers (G15): every line WeeChat holds, fetched once per connection
    /// (eight buffers at a time, colours stripped) and joined with the lines that arrived
    /// since. Free-content buffers are skipped (their lines are rows, not messages).
    ///
    /// With the local history on (G19), the lines it holds that are older than WeeChat's are
    /// searched too; offline, only the history and the lines shown.
    pub async fn search(&self, buffer_ids: Vec<BufferId>, q: SearchQuery) -> Result<SearchResults, String> {
        let history = self.history();
        let conn = match self.connection().await {
            Ok(c) => Some(c),
            Err(e) if history.is_none() => return Err(e),
            Err(_) => None,
        };
        let ids: Vec<BufferId> = {
            let model = self.model.lock().unwrap();
            buffer_ids.into_iter().filter(|id| model.meta(*id).is_some_and(|m| !m.free)).collect()
        };
        let missing: Vec<BufferId> = match &conn {
            Some(_) => {
                let cache = self.search_cache.lock().await;
                ids.iter().filter(|id| !cache.contains_key(id)).copied().collect()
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
        let cached: Vec<(BufferId, Arc<Vec<LineView>>)> = {
            let mut cache = self.search_cache.lock().await;
            for (id, lines) in fetched {
                let lines = lines.map_err(|e| e.to_string())?;
                cache.insert(id, Arc::new(lines.iter().map(LineView::from_line).collect()));
            }
            ids.iter().map(|id| (*id, cache.get(id).cloned().unwrap_or_default())).collect()
        };
        let limit = if ids.len() > 1 { SEARCH_LIMIT_ALL } else { SEARCH_LIMIT_ONE };
        let q = SearchQuery { limit: limit + 1, ..q };
        let mut hits = Vec::new();
        for (id, fetched) in cached {
            // Lines that arrived after the fetch are in the model (all of them, offline).
            let newest = fetched.last().map(|l| l.id);
            let newer: Vec<LineView> = self
                .model
                .lock()
                .unwrap()
                .lines(id)
                .into_iter()
                .filter(|l| newest.is_none_or(|n| l.id > n))
                .collect();
            // Older than all of those: from the local history.
            let mut lines = Vec::new();
            if let (Some((store, profile)), Some(name)) = (history.clone(), self.buffer_name(id)) {
                let first = fetched.first().or(newer.first()).map(|l| l.date);
                let before = first.and_then(DateTime::from_timestamp_millis);
                if let Ok(Ok(stored)) = tokio::task::spawn_blocking(move || store.all(&profile, &name, before)).await {
                    lines.extend(stored.iter().map(LineView::from_line));
                }
            }
            lines.extend(fetched.iter().cloned().chain(newer));
            hits.extend(search(&lines, &q).into_iter().map(|hit| BufferHit { buffer_id: id, hit }));
        }
        hits.sort_by_key(|h| std::cmp::Reverse(h.hit.date));
        let truncated = hits.len() > limit;
        hits.truncate(limit);
        Ok(SearchResults { hits, truncated })
    }
}

/// Most hits of a search in one buffer, and in several.
pub const SEARCH_LIMIT_ONE: usize = 2000;
pub const SEARCH_LIMIT_ALL: usize = 500;

/// A search hit and its buffer.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct BufferHit {
    pub buffer_id: BufferId,
    #[serde(flatten)]
    pub hit: Hit,
}

/// Hits, newest first; `truncated` when there were more than the limit.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SearchResults {
    pub hits: Vec<BufferHit>,
    pub truncated: bool,
}
