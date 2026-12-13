//! Existing fixed-origin FINAM HTTP client + actual provider expiry. No model state.
use crate::{Error, Result};
use broker_finam::{
    AccessToken, FinamError, FinamErrorKind, FinamRestClient, SecretToken, TokenDetailsResponse,
};
use chrono::DateTime;
#[cfg(test)]
use chrono::Utc;
use std::{
    sync::{
        atomic::{AtomicI64, AtomicU64, Ordering},
        Arc,
    },
    time::Duration,
};
use tokio::sync::Mutex;
use tokio::time::Instant;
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
    validated_generation: AtomicU64,
    clock: crate::availability::Clock,
    transient_diagnostics: AtomicU64,
    terminal_diagnostics: AtomicU64,
}
pub fn classify(e: FinamError) -> Error {
    if let FinamError::Http(error) = e {
        let r = broker_finam::PrimaryGetRejection::transport(error, false, &Default::default());
        return if r.retryable() {
            Error::AuthUnavailable
        } else {
            Error::AuthBinding
        };
    }
    match e.kind() {
        FinamErrorKind::TransportTimeout
        | FinamErrorKind::ApiTimeout
        | FinamErrorKind::ApiRateLimited => Error::AuthUnavailable,
        FinamErrorKind::ApiServer
            if matches!(
                e,
                FinamError::Api {
                    status: 500 | 502 | 503 | 504,
                    ..
                }
            ) =>
        {
            Error::AuthUnavailable
        }
        _ => Error::AuthBinding,
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum AuthStage {
    Issuance,
    TokenDetails,
}

impl AuthStage {
    fn label(self) -> &'static str {
        match self {
            Self::Issuance => "ISSUANCE",
            Self::TokenDetails => "TOKEN_DETAILS",
        }
    }
}

/// Keep the provider provenance through the single-flight attempt. It deliberately
/// carries no provider body, secret or token and does not change policy.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum AttemptFailure {
    Provider {
        stage: AuthStage,
        status: Option<u16>,
        disposition: Error,
    },
    Local(Error),
}

impl AttemptFailure {
    fn disposition(self) -> Error {
        match self {
            Self::Provider { disposition, .. } | Self::Local(disposition) => disposition,
        }
    }
}

impl Auth {
    pub fn new(secret: SecretToken, account: String) -> Result<Arc<Self>> {
        Self::with_clock(secret, account, crate::availability::Clock::default())
    }
    pub(crate) fn with_clock(
        secret: SecretToken,
        account: String,
        clock: crate::availability::Clock,
    ) -> Result<Arc<Self>> {
        let now = clock.now();
        Ok(Arc::new(Self {
            client: FinamRestClient::shadow_auth_client().map_err(|_| Error::Config)?,
            secret,
            account,
            state: Mutex::new(State {
                grant: None,
                held: false,
                last_wall: now,
                generation: 0,
                last_expiry: None,
            }),
            validated_until: AtomicI64::new(0),
            validated_generation: AtomicU64::new(0),
            clock,
            transient_diagnostics: AtomicU64::new(0),
            terminal_diagnostics: AtomicU64::new(0),
        }))
    }
    pub(crate) fn now(&self) -> i64 {
        self.clock.now()
    }
    pub(crate) fn generation(&self) -> u64 {
        self.validated_generation.load(Ordering::SeqCst)
    }
    pub async fn grant(&self) -> Result<Grant> {
        self.get_with_attempt(|| async {
            let r = self
                .client
                .auth(&self.secret)
                .await
                .map_err(|e| self.reject(e, AuthStage::Issuance))?;
            let d = self
                .client
                .token_details_typed(&r.token)
                .await
                .map_err(|e| self.reject(e, AuthStage::TokenDetails))?;
            Ok((r.token, d))
        })
        .await
    }
    fn reject(&self, error: FinamError, stage: AuthStage) -> AttemptFailure {
        use std::io::Write;
        let transport = if let FinamError::Http(ref error) = error {
            Some(broker_finam::PrimaryGetRejection::transport_diagnostic(
                error,
            ))
        } else {
            None
        };
        let status = if let FinamError::Api { status, .. } = &error {
            Some(*status)
        } else {
            None
        };
        let result = classify(error);
        let budget = if result == Error::AuthUnavailable {
            &self.transient_diagnostics
        } else {
            &self.terminal_diagnostics
        };
        if budget
            .fetch_update(Ordering::SeqCst, Ordering::SeqCst, |n| {
                (n < 16).then_some(n + 1)
            })
            .is_ok()
        {
            let value = serde_json::json!({"schema":"finam.md.auth-diagnostic.v1","pid":std::process::id(),"at_ms":self.now(),"stage":stage.label(),"shared_auth_generation":self.generation(),"reason":result,"http_status":status,"transport":transport});
            let _ = writeln!(std::io::stderr().lock(), "{value}");
        }
        AttemptFailure::Provider {
            stage,
            status,
            disposition: result,
        }
    }
    /// Established DATA may not outlive the last verified provider expiry if
    /// renewal is unavailable. Atomic read never blocks publication on HTTP.
    pub(crate) fn authorization_alive(&self, now_ms: i64) -> bool {
        now_ms < self.validated_until.load(Ordering::SeqCst)
    }
    #[cfg(test)]
    pub(crate) async fn get_with<F, Fut>(&self, issue: F) -> Result<Grant>
    where
        F: FnOnce() -> Fut,
        Fut: std::future::Future<Output = Result<(AccessToken, TokenDetailsResponse)>>,
    {
        self.get_with_attempt(|| async { issue().await.map_err(AttemptFailure::Local) })
            .await
    }
    async fn get_with_attempt<F, Fut>(&self, issue: F) -> Result<Grant>
    where
        F: FnOnce() -> Fut,
        Fut: std::future::Future<
            Output = std::result::Result<(AccessToken, TokenDetailsResponse), AttemptFailure>,
        >,
    {
        let mut s = tokio::time::timeout(Duration::from_secs(5), self.state.lock())
            .await
            .map_err(|_| Error::AuthUnavailable)?;
        let now = self.now();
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
            .unwrap_or(Err(AttemptFailure::Local(Error::AuthUnavailable)));
        let (token, d) = match response {
            Ok(v) => v,
            Err(failure) => {
                // Recovery is not enabled. The typed failure survives to this
                // decision, but all existing terminal/transient rules stand.
                let e = failure.disposition();
                s.held = !e.retryable();
                if s.held {
                    self.validated_until.store(0, Ordering::SeqCst);
                }
                return Err(e);
            }
        };
        let end = self.now();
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
        self.validated_generation
            .store(g.generation, Ordering::SeqCst);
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
    #[test]
    fn auth_http_allowlist_is_closed_and_diagnostics_have_separate_caps() {
        let a = Auth::new(
            SecretToken::new("dummy-private-auth"),
            "fixture-selected".into(),
        )
        .unwrap();
        for code in [401, 403, 408, 429, 500, 501, 502, 503, 504, 599] {
            let error = FinamError::Api {
                status: code,
                body_kind: Some("private-must-not-log".into()),
                body_keys: vec![],
                body_len: 99,
                body_sha256: "a".repeat(64),
            };
            let expected = if matches!(code, 408 | 429 | 500 | 502 | 503 | 504) {
                Error::AuthUnavailable
            } else {
                Error::AuthBinding
            };
            assert_eq!(
                a.reject(error, AuthStage::TokenDetails),
                AttemptFailure::Provider {
                    stage: AuthStage::TokenDetails,
                    status: Some(code),
                    disposition: expected,
                }
            );
        }
        for _ in 0..50 {
            let _ = a.reject(
                FinamError::Api {
                    status: 503,
                    body_kind: None,
                    body_keys: vec![],
                    body_len: 0,
                    body_sha256: String::new(),
                },
                AuthStage::Issuance,
            );
        }
        assert_eq!(a.transient_diagnostics.load(Ordering::SeqCst), 16);
        assert_eq!(a.terminal_diagnostics.load(Ordering::SeqCst), 4);
    }
    #[tokio::test]
    async fn default_path_keeps_both_401_stages_terminal_without_confirmation() {
        for stage in [AuthStage::Issuance, AuthStage::TokenDetails] {
            let a = Auth::new(SecretToken::new("fixture-only"), "selected".into()).unwrap();
            a.get_with(|| async {
                Ok((
                    AccessToken::new("fixture-access"),
                    details(Utc::now().timestamp_millis() + 900000),
                ))
            })
            .await
            .unwrap();
            a.state.lock().await.grant.as_mut().unwrap().renew_at = Instant::now();
            let denied = a.reject(
                FinamError::Api {
                    status: 401,
                    body_kind: None,
                    body_keys: vec![],
                    body_len: 0,
                    body_sha256: String::new(),
                },
                stage,
            );
            assert_eq!(
                denied,
                AttemptFailure::Provider {
                    stage,
                    status: Some(401),
                    disposition: Error::AuthBinding,
                }
            );
            let first = a.get_with_attempt(|| async { Err(denied) }).await;
            assert_eq!(first.err(), Some(Error::AuthBinding));
            let second = a
                .get_with_attempt(|| async { panic!("no second dispatch under Disabled policy") })
                .await;
            assert_eq!(second.err(), Some(Error::AuthBinding));
            assert!(!a.authorization_alive(a.now()));
        }
    }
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
