use axum::{
    body::Body,
    http::{HeaderValue, Request, Response, StatusCode},
};
use dashmap::DashMap;
use std::{
    future::Future,
    pin::Pin,
    sync::Arc,
    task::{Context, Poll},
    time::{Duration, Instant},
};
use tower::{Layer, Service};

/// Token bucket entry per key.
struct Bucket {
    tokens: f64,
    last_refill: Instant,
}

/// Per-key rate limiter using token bucket algorithm.
#[derive(Clone)]
pub(crate) struct RateLimiter {
    buckets: Arc<DashMap<String, Bucket>>,
    capacity: f64,
    refill_rate: f64,
}

impl RateLimiter {
    pub(crate) fn new(requests_per_second: f64, burst: u32) -> Self {
        let limiter = Self {
            buckets: Arc::new(DashMap::new()),
            capacity: burst as f64,
            refill_rate: requests_per_second,
        };

        // Spawn cleanup task to evict stale entries every 60s
        let buckets = limiter.buckets.clone();
        tokio::spawn(async move {
            let mut interval = tokio::time::interval(Duration::from_secs(60));
            loop {
                interval.tick().await;
                let cutoff = Instant::now() - Duration::from_secs(120);
                buckets.retain(|_, v| v.last_refill > cutoff);
            }
        });

        limiter
    }

    fn try_acquire(&self, key: &str) -> bool {
        let now = Instant::now();
        let mut entry = self.buckets.entry(key.to_string()).or_insert(Bucket {
            tokens: self.capacity,
            last_refill: now,
        });

        let elapsed = now.duration_since(entry.last_refill).as_secs_f64();
        entry.tokens = (entry.tokens + elapsed * self.refill_rate).min(self.capacity);
        entry.last_refill = now;

        if entry.tokens >= 1.0 {
            entry.tokens -= 1.0;
            true
        } else {
            false
        }
    }
}

/// Tower Layer that applies per-IP rate limiting.
#[derive(Clone)]
pub(crate) struct RateLimitLayer {
    limiter: RateLimiter,
}

impl RateLimitLayer {
    pub(crate) fn new(requests_per_second: f64, burst: u32) -> Self {
        Self {
            limiter: RateLimiter::new(requests_per_second, burst),
        }
    }
}

impl<S> Layer<S> for RateLimitLayer {
    type Service = RateLimitService<S>;

    fn layer(&self, inner: S) -> Self::Service {
        RateLimitService {
            inner,
            limiter: self.limiter.clone(),
        }
    }
}

/// Tower Service that checks rate limits before forwarding requests.
/// Identifies clients by X-Forwarded-For or X-Real-IP headers.
#[derive(Clone)]
pub(crate) struct RateLimitService<S> {
    inner: S,
    limiter: RateLimiter,
}

impl<S> Service<Request<Body>> for RateLimitService<S>
where
    S: Service<Request<Body>, Response = Response<Body>> + Clone + Send + 'static,
    S::Future: Send + 'static,
{
    type Response = Response<Body>;
    type Error = S::Error;
    type Future = Pin<Box<dyn Future<Output = Result<Self::Response, Self::Error>> + Send>>;

    fn poll_ready(&mut self, cx: &mut Context<'_>) -> Poll<Result<(), Self::Error>> {
        self.inner.poll_ready(cx)
    }

    fn call(&mut self, req: Request<Body>) -> Self::Future {
        // Extract client IP from proxy headers
        let key = req
            .headers()
            .get("x-forwarded-for")
            .and_then(|v| v.to_str().ok())
            .map(|s| s.split(',').next().unwrap_or("unknown").trim().to_string())
            .or_else(|| {
                req.headers()
                    .get("x-real-ip")
                    .and_then(|v| v.to_str().ok())
                    .map(|s| s.to_string())
            })
            .unwrap_or_else(|| "unknown".to_string());

        if !self.limiter.try_acquire(&key) {
            return Box::pin(async {
                Ok(Response::builder()
                    .status(StatusCode::TOO_MANY_REQUESTS)
                    .header("Retry-After", HeaderValue::from_static("1"))
                    .header("Content-Type", HeaderValue::from_static("application/json"))
                    .body(Body::from(
                        r#"{"error":"too many requests, please try again later","code":"rate_limit_exceeded"}"#,
                    ))
                    .expect("static rate-limit response must build"))
            });
        }

        let mut inner = self.inner.clone();
        Box::pin(async move { inner.call(req).await })
    }
}
