//! Existing fixed-origin FINAM HTTP client + actual provider expiry. No model state.
use crate::{Error, Result};
use broker_finam::{
    AccessToken, FinamError, FinamErrorKind, FinamRestClient, SecretToken, TokenDetailsResponse,
};
use chrono::{DateTime, Utc};
use std::{
    sync::{
        atomic::{AtomicI64, Ordering},
        Arc,
    },
    time::{Duration, Instant},
};
use tokio::sync::Mutex;
#[derive(Clone)]
pub struct Grant {
    pub token: AccessToken,
    pub generation: u64,
    pub expires_at_ms: i64,
    renew_at: Instant,
}
struct State {
    grant: Option<Grant>,
    held: bool,
    last_wall: i64,
    generation: u64,
    last_expiry: Option<i64>,
}
pub struct Auth {
    pub client: FinamRestClient,
    secret: SecretToken,
    account: String,
    state: Mutex<State>,
    validated_until: AtomicI64,
}
pub fn classify(e: FinamError) -> Error {
    match e.kind() {
        FinamErrorKind::TransportTimeout
        | FinamErrorKind::TransportConnect
        | FinamErrorKind::TransportHttp
        | FinamErrorKind::ApiTimeout
        | FinamErrorKind::ApiServer
        | FinamErrorKind::ApiRateLimited => Error::AuthUnavailable,
        _ => Error::AuthBinding,
    }
}
impl Auth {
    pub fn new(secret: SecretToken, account: String) -> Result<Arc<Self>> {
        Ok(Arc::new(Self {
            client: FinamRestClient::shadow_auth_client().map_err(|_| Error::Config)?,
            secret,
            account,
            state: Mutex::new(State {
                grant: None,
                held: false,
                last_wall: Utc::now().timestamp_millis(),
                generation: 0,
                last_expiry: None,
            }),
            validated_until: AtomicI64::new(0),
        }))
    }
    pub async fn grant(&self) -> Result<Grant> {
        self.get_with(|| async {
            let r = self.client.auth(&self.secret).await.map_err(classify)?;
            let d = self
                .client
                .token_details_typed(&r.token)
                .await
                .map_err(classify)?;
            Ok((r.token, d))
        })
        .await
    }
    /// Established DATA may not outlive the last verified provider expiry if
    /// renewal is unavailable. Atomic read never blocks publication on HTTP.
    pub(crate) fn authorization_alive(&self, now_ms: i64) -> bool {
        now_ms < self.validated_until.load(Ordering::SeqCst)
    }
    pub(crate) async fn get_with<F, Fut>(&self, issue: F) -> Result<Grant>
    where
        F: FnOnce() -> Fut,
        Fut: std::future::Future<Output = Result<(AccessToken, TokenDetailsResponse)>>,
    {
        let mut s = tokio::time::timeout(Duration::from_secs(5), self.state.lock())
            .await
            .map_err(|_| Error::AuthUnavailable)?;
        let now = Utc::now().timestamp_millis();
        if s.held {
            return Err(Error::AuthBinding);
        }
        if now < s.last_wall {
            s.held = true;
            self.validated_until.store(0, Ordering::SeqCst);
            return Err(Error::Clock);
        }
        s.last_wall = now;
        if let Some(g) = &s.grant {
            if Instant::now() < g.renew_at && now < g.expires_at_ms - 120000 {
                return Ok(g.clone());
            }
        }
        let generation = s.generation.checked_add(1).ok_or(Error::AuthLifetime)?;
        s.generation = generation;
        // Invalidate cached credentials BEFORE await. If a read-only issuance
        // is cancelled, the next command must issue and validate a fresh grant;
        // it cannot reuse the old one. Security failures still latch terminal.
        s.grant = None;
        let response = tokio::time::timeout(Duration::from_secs(5), issue())
            .await
            .unwrap_or(Err(Error::AuthUnavailable));
        let (token, d) = match response {
            Ok(v) => v,
            Err(e) => {
                s.held = !e.retryable();
                if s.held {
                    self.validated_until.store(0, Ordering::SeqCst);
                }
                return Err(e);
            }
        };
        let end = Utc::now().timestamp_millis();
        if end < now {
            s.held = true;
            self.validated_until.store(0, Ordering::SeqCst);
            return Err(Error::Clock);
        }
        let g = match validate(token, &d, &self.account, end, Instant::now(), generation) {
            Ok(g) => g,
            Err(e) => {
                s.held = true;
                self.validated_until.store(0, Ordering::SeqCst);
                return Err(e);
            }
        };
        if s.last_expiry.is_some_and(|old| g.expires_at_ms <= old) {
            s.held = true;
            self.validated_until.store(0, Ordering::SeqCst);
            return Err(Error::AuthLifetime);
        }
        s.last_expiry = Some(g.expires_at_ms);
        self.validated_until
            .store(g.expires_at_ms, Ordering::SeqCst);
        s.grant = Some(g.clone());
        s.last_wall = end;
        s.held = false;
        Ok(g)
    }
}
fn validate(
    token: AccessToken,
    d: &TokenDetailsResponse,
    account: &str,
    now: i64,
    mono: Instant,
    generation: u64,
) -> Result<Grant> {
    if token.is_empty()
        || d.readonly != Some(true)
        || !d.account_ids.iter().any(|x| x == account)
        || !d.md_permissions.iter().any(|p| {
            p.mic.as_deref() == Some("RTSX")
                && p.delay_minutes == Some(0)
                && p.quote_level.as_deref() == Some("QUOTE_LEVEL_DEPTH_OF_MARKET")
        })
    {
        return Err(Error::AuthBinding);
    }
    let expiry = DateTime::parse_from_rfc3339(d.expires_at.as_deref().ok_or(Error::AuthLifetime)?)
        .map_err(|_| Error::AuthLifetime)?
        .timestamp_millis();
    let ttl = expiry
        .checked_sub(now)
        .filter(|x| *x > 150000 && *x <= 86400000)
        .ok_or(Error::AuthLifetime)?;
    Ok(Grant {
        token,
        generation,
        expires_at_ms: expiry,
        renew_at: mono + Duration::from_millis((ttl - 121000) as u64),
    })
}
#[cfg(test)]
pub(crate) fn fixture_grant() -> Grant {
    Grant {
        token: AccessToken::new("fixture-secret-never-log"),
        generation: 1,
        expires_at_ms: Utc::now().timestamp_millis() + 900000,
        renew_at: Instant::now() + Duration::from_secs(600),
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn unavailable_refresh_never_extends_verified_session_expiry() {
        let a = Auth::new(SecretToken::new("fixture-only"), "selected".into()).unwrap();
        let g = a
            .get_with(|| async {
                Ok((
                    AccessToken::new("fixture-access"),
                    details(Utc::now().timestamp_millis() + 900000),
                ))
            })
            .await
            .unwrap();
        assert!(a.authorization_alive(g.expires_at_ms - 1));
        assert!(!a.authorization_alive(g.expires_at_ms));
        a.state.lock().await.grant.as_mut().unwrap().renew_at = Instant::now();
        assert_eq!(
            a.get_with(|| async { Err(Error::AuthUnavailable) })
                .await
                .err(),
            Some(Error::AuthUnavailable)
        );
        assert!(a.authorization_alive(g.expires_at_ms - 1));
        assert!(!a.authorization_alive(g.expires_at_ms));
        let renewed = a
            .get_with(|| async {
                Ok((
                    AccessToken::new("fixture-renewed"),
                    details(Utc::now().timestamp_millis() + 1800000),
                ))
            })
            .await
            .unwrap();
        assert!(a.authorization_alive(g.expires_at_ms + 1));
        assert!(!a.authorization_alive(renewed.expires_at_ms));
        a.state.lock().await.grant.as_mut().unwrap().renew_at = Instant::now();
        let _ = a.get_with(|| async { Err(Error::AuthBinding) }).await;
        assert!(!a.authorization_alive(Utc::now().timestamp_millis()));
    }
    #[tokio::test]
    async fn cancelled_issuance_discards_cache_then_requires_new_verified_grant() {
        let a = Auth::new(SecretToken::new("fixture-only"), "selected".into()).unwrap();
        let timed =
            tokio::time::timeout(Duration::from_millis(1), a.get_with(std::future::pending)).await;
        assert!(timed.is_err());
        assert!(a.state.lock().await.grant.is_none());
        assert!(!a.state.lock().await.held);
        let g = a
            .get_with(|| async {
                Ok((
                    AccessToken::new("verified-after-cancellation"),
                    details(Utc::now().timestamp_millis() + 900000),
                ))
            })
            .await
            .unwrap();
        assert_eq!(g.generation, 2);
    }
    fn details(exp: i64) -> TokenDetailsResponse {
        serde_json::from_value(serde_json::json!({"account_ids":["other","selected"],"readonly":true,"expires_at":DateTime::from_timestamp_millis(exp).unwrap().to_rfc3339(),"md_permissions":[{"mic":"RTSX","delay_minutes":0,"quote_level":"QUOTE_LEVEL_DEPTH_OF_MARKET"}]})).unwrap()
    }
    #[test]
    fn provider_expiry_account_and_readonly_not_synthetic() {
        let n = Utc::now().timestamp_millis();
        let token = || AccessToken::new("fixture-only");
        assert!(validate(
            token(),
            &details(n + 900000),
            "selected",
            n,
            Instant::now(),
            1
        )
        .is_ok());
        for case in 0..6 {
            let mut d = details(n + 900000);
            match case {
                0 => d.readonly = Some(false),
                1 => d.account_ids = vec!["other".into()],
                2 => d.md_permissions.clear(),
                3 => d.expires_at = None,
                4 => d = details(n + 120000),
                _ => d = details(n + 86400001),
            }
            assert!(validate(token(), &d, "selected", n, Instant::now(), 1).is_err());
        }
    }
    #[tokio::test]
    async fn single_flight_cache_and_rotation() {
        let a = Auth::new(SecretToken::new("fixture-only"), "selected".into()).unwrap();
        let calls = std::sync::atomic::AtomicUsize::new(0);
        let issue = || async {
            calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            Ok((
                AccessToken::new("fixture-access"),
                details(Utc::now().timestamp_millis() + 900000),
            ))
        };
        let (x, y) = tokio::join!(a.get_with(issue), a.get_with(issue));
        assert_eq!(x.unwrap().generation, y.unwrap().generation);
        assert_eq!(calls.load(std::sync::atomic::Ordering::SeqCst), 1);
        a.state.lock().await.grant.as_mut().unwrap().renew_at = Instant::now();
        let g = a
            .get_with(|| async {
                Ok((
                    AccessToken::new("rotated-fixture"),
                    details(Utc::now().timestamp_millis() + 1800000),
                ))
            })
            .await
            .unwrap();
        assert_eq!(g.generation, 2);
    }
    #[tokio::test]
    async fn refresh_unavailable_retryable_binding_drift_terminal() {
        let a = Auth::new(SecretToken::new("fixture-only"), "selected".into()).unwrap();
        assert!(a
            .get_with(|| async { Err(Error::AuthUnavailable) })
            .await
            .is_err());
        assert!(!a.state.lock().await.held);
        let d = details(Utc::now().timestamp_millis() + 900000);
        a.get_with(|| async { Ok((AccessToken::new("fixture"), d)) })
            .await
            .unwrap();
        a.state.lock().await.grant.as_mut().unwrap().renew_at = Instant::now();
        let mut d = details(Utc::now().timestamp_millis() + 1800000);
        d.readonly = Some(false);
        assert_eq!(
            a.get_with(|| async { Ok((AccessToken::new("fixture"), d)) })
                .await
                .err(),
            Some(Error::AuthBinding)
        );
        assert!(a.state.lock().await.held);
    }
}
