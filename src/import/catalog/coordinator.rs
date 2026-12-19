//! Explicit, sequential provider jobs with incremental events for desktop clients.
use std::{
    collections::{HashMap, HashSet, VecDeque},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use super::{
    Cursor, Error, Page, Provider, Query, ResultItem, guitar_pro_tabs::GuitarProTabs,
    songsterr::Songsterr,
};
use crate::import::{
    online,
    sources::{SOURCES, SourceId},
    workflow::{Candidate, Worker},
};

const CACHE_PAGES: usize = 8;
const CACHE_AGE: Duration = Duration::from_secs(10);
const MAX_SEEN_PER_PROVIDER: usize = 9999;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Generation(u64);

#[derive(Debug)]
pub struct ProviderResult {
    pub provider: SourceId,
    pub result: Result<Page, Error>,
}

#[derive(Debug)]
pub struct Batch {
    pub generation: Generation,
    pub providers: Vec<ProviderResult>,
}

#[derive(Debug)]
pub enum Event {
    Searching(Generation, SourceId),
    Completed(Generation, ProviderResult),
    Finished(Generation),
}

#[derive(Clone)]
struct Request {
    provider: SourceId,
    cursor: Option<Cursor>,
}

#[derive(Default)]
struct ProviderPages {
    seen: HashSet<(String, Option<String>)>,
}

struct Session {
    generation: Generation,
    query: Query,
    pages: HashMap<SourceId, ProviderPages>,
    next: Vec<Request>,
    retry: Vec<Request>,
}

struct Cached {
    provider: SourceId,
    query: Query,
    cursor: Option<Cursor>,
    page: Page,
    time: Instant,
}

/// A selected result bound to the installed, capability-checked retrieval adapter.
pub struct ScoreRequest {
    adapter: Arc<dyn Provider>,
    result: ResultItem,
}

impl ScoreRequest {
    pub fn provider(&self) -> SourceId {
        self.result.provider
    }

    pub fn retrieve(
        self,
        cancelled: &AtomicBool,
        mut progress: impl FnMut(online::Progress),
    ) -> Result<Candidate, Error> {
        if cancelled.load(Ordering::Relaxed) {
            return Err(Error::Cancelled);
        }
        let candidate = self
            .adapter
            .retrieve(&self.result, cancelled, &mut progress);
        if cancelled.load(Ordering::Relaxed) {
            return Err(Error::Cancelled);
        }
        candidate
    }
}

/// One worker and one latest pending request list. Providers report independently
/// as their pages finish, with at most one active network request per coordinator.
pub struct Coordinator {
    providers: Vec<Arc<dyn Provider>>,
    worker: Worker<ProviderResult>,
    cache: Arc<Mutex<VecDeque<Cached>>>,
    session: Option<Session>,
    pending: VecDeque<Request>,
    active: Option<(Generation, Request)>,
    finish_pending: bool,
    collected: Vec<ProviderResult>,
    generation: u64,
}

impl Default for Coordinator {
    fn default() -> Self {
        Self::with_providers([
            Arc::new(Songsterr) as Arc<dyn Provider>,
            Arc::new(GuitarProTabs),
        ])
    }
}

impl Coordinator {
    pub fn with_providers(providers: impl IntoIterator<Item = Arc<dyn Provider>>) -> Self {
        let mut ids = HashSet::new();
        let providers = providers
            .into_iter()
            .take(SOURCES.len())
            .filter(|provider| ids.insert(provider.id()))
            .collect();
        Self {
            providers,
            worker: Worker::default(),
            cache: Arc::default(),
            session: None,
            pending: VecDeque::new(),
            active: None,
            finish_pending: false,
            collected: Vec::new(),
            generation: 0,
        }
    }

    pub fn available(&self) -> impl Iterator<Item = SourceId> + '_ {
        self.providers.iter().map(|provider| provider.id())
    }

    pub fn can_retrieve(&self, result: &ResultItem) -> bool {
        self.retriever(result).is_some()
    }

    pub fn score_request(&self, result: &ResultItem) -> Option<ScoreRequest> {
        Some(ScoreRequest {
            adapter: Arc::clone(self.retriever(result)?),
            result: result.clone(),
        })
    }

    fn retriever(&self, result: &ResultItem) -> Option<&Arc<dyn Provider>> {
        let required = result.supported_retrieval()?;
        self.providers.iter().find(|adapter| {
            adapter.id() == result.provider && adapter.retrieval() == Some(required)
        })
    }

    /// Begin a fresh result set. A new generation cancels the old search.
    pub fn start(&mut self, query: Query, sources: &[SourceId]) -> Result<Generation, Error> {
        query.validate()?;
        let mut ids = HashSet::new();
        let requests: VecDeque<_> = sources
            .iter()
            .copied()
            .filter(|&id| ids.insert(id))
            .map(|provider| Request {
                provider,
                cursor: None,
            })
            .collect();
        if requests.is_empty() {
            return Err(Error::Query("Select a catalog provider."));
        }
        self.cancel();
        self.generation = self.generation.wrapping_add(1);
        let generation = Generation(self.generation);
        self.session = Some(Session {
            generation,
            query,
            pages: HashMap::new(),
            next: Vec::new(),
            retry: Vec::new(),
        });
        self.pending = requests;
        Ok(generation)
    }

    pub fn next_page(&mut self, generation: Generation) -> bool {
        self.schedule(generation, None, |session| &mut session.next)
    }

    pub fn next_for(&mut self, generation: Generation, provider: SourceId) -> bool {
        self.schedule(generation, Some(provider), |session| &mut session.next)
    }

    pub fn retry_failed(&mut self, generation: Generation) -> bool {
        self.schedule(generation, None, |session| &mut session.retry)
    }

    pub fn retry_for(&mut self, generation: Generation, provider: SourceId) -> bool {
        self.schedule(generation, Some(provider), |session| &mut session.retry)
    }

    fn schedule(
        &mut self,
        generation: Generation,
        provider: Option<SourceId>,
        select: impl FnOnce(&mut Session) -> &mut Vec<Request>,
    ) -> bool {
        if self.busy() {
            return false;
        }
        let Some(session) = self
            .session
            .as_mut()
            .filter(|session| session.generation == generation)
        else {
            return false;
        };
        let requests = select(session);
        if let Some(provider) = provider {
            if let Some(index) = requests
                .iter()
                .position(|request| request.provider == provider)
            {
                self.pending.push_back(requests.remove(index));
            }
        } else {
            self.pending = std::mem::take(requests).into();
        }
        !self.pending.is_empty()
    }

    pub fn busy(&self) -> bool {
        !self.pending.is_empty() || self.worker.busy() || self.finish_pending
    }

    pub fn cancel(&mut self) {
        self.pending.clear();
        self.session = None;
        self.finish_pending = false;
        self.collected.clear();
        self.worker.cancel();
    }

    /// Drive the job without waiting. A finished provider's page is available while
    /// the rest of the batch is pending. Use this or batch polling for a request.
    pub fn poll_event(&mut self) -> Option<Event> {
        if let Some(result) = self.worker.poll()
            && let Some((generation, request)) = self.active.take()
        {
            let outcome = result.unwrap_or(ProviderResult {
                provider: request.provider,
                result: Err(Error::Worker),
            });
            return self.publish(generation, request, outcome);
        }
        if self.worker.busy() {
            return None;
        }
        self.active = None;
        let session = self.session.as_ref()?;
        let generation = session.generation;
        if std::mem::take(&mut self.finish_pending) {
            return Some(Event::Finished(generation));
        }
        let request = self.pending.pop_front()?;
        let provider = request.provider;
        let query = session.query.clone();
        let adapter = self
            .providers
            .iter()
            .find(|adapter| adapter.id() == provider)
            .cloned();
        let cache = Arc::clone(&self.cache);
        let job = request.clone();
        if self
            .worker
            .start_cancellable(move |cancelled| ProviderResult {
                provider,
                result: search_page(adapter, &cache, &query, job, cancelled),
            })
            .is_ok()
        {
            self.active = Some((generation, request));
            Some(Event::Searching(generation, provider))
        } else {
            self.publish(
                generation,
                request,
                ProviderResult {
                    provider,
                    result: Err(Error::Worker),
                },
            )
        }
    }

    /// Collect incremental results for callers that want one completed batch.
    pub fn poll(&mut self) -> Option<Batch> {
        while let Some(event) = self.poll_event() {
            match event {
                Event::Completed(_, outcome) => self.collected.push(outcome),
                Event::Finished(generation) => {
                    return Some(Batch {
                        generation,
                        providers: std::mem::take(&mut self.collected),
                    });
                }
                Event::Searching(..) => {}
            }
        }
        None
    }

    fn publish(
        &mut self,
        generation: Generation,
        request: Request,
        mut outcome: ProviderResult,
    ) -> Option<Event> {
        let session = self
            .session
            .as_mut()
            .filter(|session| session.generation == generation)?;
        let provider = outcome.provider;
        match &mut outcome.result {
            Ok(page) => {
                let seen = &mut session.pages.entry(provider).or_default().seen;
                page.items.retain(|item| {
                    item.provider == provider
                        && seen.len() < MAX_SEEN_PER_PROVIDER
                        && seen.insert((item.source_id.clone(), item.revision.clone()))
                });
                if seen.len() >= MAX_SEEN_PER_PROVIDER {
                    page.next = None;
                }
                if let Some(cursor) = &page.next {
                    session.next.push(Request {
                        provider,
                        cursor: Some(cursor.clone()),
                    });
                }
            }
            Err(Error::Unavailable | Error::Query(_)) => {}
            Err(_) => session.retry.push(request),
        }
        self.finish_pending = self.pending.is_empty();
        Some(Event::Completed(generation, outcome))
    }
}

fn search_page(
    adapter: Option<Arc<dyn Provider>>,
    cache: &Mutex<VecDeque<Cached>>,
    query: &Query,
    request: Request,
    cancelled: &AtomicBool,
) -> Result<Page, Error> {
    let adapter = adapter.ok_or(Error::Unavailable)?;
    let cached = cache
        .lock()
        .ok()
        .and_then(|mut cache| cached_page(&mut cache, query, &request));
    if let Some(page) = cached {
        return Ok(page);
    }
    let mut page = adapter.search(query, request.cursor.as_ref(), cancelled)?;
    if page.next.is_some() && page.next == request.cursor {
        page.next = None;
    }
    if !cancelled.load(Ordering::Relaxed)
        && let Ok(mut cache) = cache.lock()
    {
        if cache.len() == CACHE_PAGES {
            cache.pop_front();
        }
        cache.push_back(Cached {
            provider: request.provider,
            query: query.clone(),
            cursor: request.cursor,
            page: page.clone(),
            time: Instant::now(),
        });
    }
    Ok(page)
}

fn cached_page(cache: &mut VecDeque<Cached>, query: &Query, request: &Request) -> Option<Page> {
    let now = Instant::now();
    cache.retain(|entry| now.duration_since(entry.time) < CACHE_AGE);
    cache
        .iter()
        .find(|entry| {
            entry.provider == request.provider
                && &entry.query == query
                && entry.cursor == request.cursor
        })
        .map(|entry| entry.page.clone())
}
