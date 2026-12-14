//! Existing fixed-origin FINAM HTTP client + actual provider expiry. No model state.
use crate::{Error, Result};
use broker_finam::{
    AccessToken, FinamError, FinamErrorKind, FinamRestClient, PrimaryGetRejection, SecretToken,
    TokenDetailsResponse,
};
use chrono::DateTime;
#[cfg(test)]
use chrono::Utc;
use std::{
    sync::{
        atomic::{AtomicI64, AtomicU64, Ordering},
        Arc, OnceLock,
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
    outage: Option<AuthOutage>,
    terminal: Option<Error>,
}
const AUTH_RECOVERY_BUDGET: Duration = Duration::from_secs(600);
const AUTH_RETRY_SPACING: Duration = Duration::from_secs(5);
const AUTH_ATTEMPT_TIMEOUT: Duration = Duration::from_secs(5);
const QUARANTINED: u64 = u64::MAX;

struct AuthOutage {
    deadline: Instant,
    retry_at: Instant,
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
    recovery: OnceLock<Arc<crate::continuous::Runtime>>,
    // First generation admitted after successful recovery. Routine refresh
    // does not invalidate already authenticated WS subscriptions.
    first_admitted_generation: AtomicU64,
}

#[derive(Clone)]
pub(crate) struct PublicationPermit {
    auth: Arc<Auth>,
    generation: u64,
}

impl PublicationPermit {
    pub(crate) fn check(&self) -> Result<()> {
        self.auth.check_generation(self.generation)
    }
    pub(crate) fn check_for(&self, runtime: &crate::continuous::Runtime) -> Result<()> {
        if !self
            .auth
            .recovery
            .get()
            .is_some_and(|r| std::ptr::eq(r.as_ref(), runtime))
        {
            return Err(Error::LifecycleHold);
        }
        self.check()
    }
}

pub fn classify(e: FinamError) -> Error {
    match e {
        FinamError::Http(error) => transport_disposition(&PrimaryGetRejection::transport(
            error,
            false,
            &Default::default(),
        )),
        other => classify_non_transport(&other),
    }
}

fn transport_disposition(rejection: &PrimaryGetRejection) -> Error {
    if rejection.retryable() {
        Error::AuthUnavailable
    } else {
        Error::AuthBinding
    }
}

fn classify_non_transport(e: &FinamError) -> Error {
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

/// A separate class from HTTP denial; only the opt-in policy can recover it.
#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
enum AvailabilityCandidate {
    IssuanceOpaqueConnectNoResponse,
}

fn issuance_availability_candidate(
    stage: AuthStage,
    http_status: Option<u16>,
    rejection: Option<&PrimaryGetRejection>,
) -> Option<AvailabilityCandidate> {
    if stage != AuthStage::Issuance || http_status.is_some() {
        return None;
    }
    let rejection = rejection?;
    // Keep the exact observed shape until broader cases are qualified.
    (rejection.opaque_connect_without_response()
        && rejection.metadata.transport.as_ref()?.source_depth == 2)
        .then_some(AvailabilityCandidate::IssuanceOpaqueConnectNoResponse)
}

/// Keep the provider provenance through the single-flight attempt. It deliberately
/// carries no provider body, secret or token and does not change policy.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum AttemptFailure {
    Provider {
        stage: AuthStage,
        status: Option<u16>,
        disposition: Error,
        availability_candidate: Option<AvailabilityCandidate>,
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
                outage: None,
                terminal: None,
            }),
            validated_until: AtomicI64::new(0),
            validated_generation: AtomicU64::new(0),
            clock,
            transient_diagnostics: AtomicU64::new(0),
            terminal_diagnostics: AtomicU64::new(0),
            recovery: OnceLock::new(),
            first_admitted_generation: AtomicU64::new(QUARANTINED),
        }))
    }
    pub(crate) fn enable_recovery(&self, runtime: Arc<crate::continuous::Runtime>) -> Result<()> {
        self.recovery.set(runtime).map_err(|_| Error::Config)
    }
    pub(crate) fn recovery_enabled(&self) -> bool {
        self.recovery.get().is_some()
    }
    pub(crate) fn check_generation(&self, generation: u64) -> Result<()> {
        if !self.recovery_enabled() {
            return Ok(());
        }
        let floor = self.first_admitted_generation.load(Ordering::SeqCst);
        if generation == QUARANTINED
            || generation < floor
            || generation > self.generation()
            || !self.authorization_alive(self.now())
            || floor != self.first_admitted_generation.load(Ordering::SeqCst)
        {
            return Err(Error::AuthUnavailable);
        }
        Ok(())
    }
    pub(crate) fn publication_permit(
        self: &Arc<Self>,
        generation: u64,
    ) -> Result<Option<PublicationPermit>> {
        self.check_generation(generation)?;
        Ok(self.recovery_enabled().then(|| PublicationPermit {
            auth: self.clone(),
            generation,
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
        let (transport, status, result) = match error {
            FinamError::Http(error) => {
                let status = error.status().map(|status| status.as_u16());
                let r = PrimaryGetRejection::transport(error, false, &Default::default());
                let disposition = transport_disposition(&r);
                (Some(r), status, disposition)
            }
            other => {
                let status = match &other {
                    FinamError::Api { status, .. } => Some(*status),
                    _ => None,
                };
                (None, status, classify_non_transport(&other))
            }
        };
        let availability_candidate =
            issuance_availability_candidate(stage, status, transport.as_ref());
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
            let mut value = serde_json::json!({"schema":"finam.md.auth-diagnostic.v1","pid":std::process::id(),"at_ms":self.now(),"stage":stage.label(),"shared_auth_generation":self.generation(),"reason":result,"http_status":status,
                "transport":transport.as_ref().and_then(|r| r.metadata.transport.as_ref())});
            if let Some(candidate) = availability_candidate {
                value["availability_candidate"] = serde_json::json!(candidate);
                value["recovery_policy"] = serde_json::json!(if self.recovery_enabled() {
                    "OPAQUE_ISSUANCE_OPT_IN"
                } else {
                    "DISABLED"
                });
            }
            let _ = writeln!(std::io::stderr().lock(), "{value}");
        }
        AttemptFailure::Provider {
            stage,
            status,
            disposition: result,
            availability_candidate,
        }
    }
    /// Established DATA may not outlive the last verified provider expiry if
    /// renewal is unavailable. Atomic read never blocks publication on HTTP.
    pub(crate) fn authorization_alive(&self, now_ms: i64) -> bool {
        now_ms < self.validated_until.load(Ordering::SeqCst)
    }
    fn quarantine(&self) {
        self.first_admitted_generation
            .store(QUARANTINED, Ordering::SeqCst);
        self.validated_until.store(0, Ordering::SeqCst);
    }
    fn terminal(&self, state: &mut State, error: Error) -> Error {
        self.quarantine();
        state.grant = None;
        state.outage = None;
        state.held = true;
        // All opted-in workers must preserve the same terminal witness.
        // Keep the accepted subsequent-call mapping when the policy is disabled.
        state.terminal = self.recovery_enabled().then_some(error);
        error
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
            return Err(s.terminal.unwrap_or(Error::AuthBinding));
        }
        if now < s.last_wall {
            return Err(self.terminal(&mut s, Error::Clock));
        }
        s.last_wall = now;
        if let Some(g) = &s.grant {
            if Instant::now() < g.renew_at && now < g.expires_at_ms - 120000 {
                return Ok(g.clone());
            }
        }
        let mut until = Instant::now() + AUTH_ATTEMPT_TIMEOUT;
        if let (Some(runtime), Some(outage)) = (self.recovery.get(), s.outage.as_mut()) {
            let mono = Instant::now();
            if mono >= outage.deadline {
                return Err(self.terminal(&mut s, Error::AuthRecoveryExhausted));
            }
            if mono < outage.retry_at {
                return Err(Error::AuthUnavailable);
            }
            let deadline = outage.deadline;
            // Reserve the next send time before waiting on Redis or auth, so
            // cancellation and concurrently waking lanes cannot cause a burst.
            outage.retry_at = mono + AUTH_RETRY_SPACING;
            match tokio::time::timeout_at(deadline, runtime.reconcile_pending()).await {
                Ok(Ok(_)) => {}
                Ok(Err(Error::RedisUnavailable)) => {
                    return Err(if Instant::now() < deadline {
                        Error::AuthUnavailable
                    } else {
                        self.terminal(&mut s, Error::AuthRecoveryExhausted)
                    })
                }
                Ok(Err(error)) => return Err(self.terminal(&mut s, error)),
                Err(_) => return Err(self.terminal(&mut s, Error::AuthRecoveryExhausted)),
            }
            if Instant::now() >= deadline {
                return Err(self.terminal(&mut s, Error::AuthRecoveryExhausted));
            }
            // Space actual ISSUANCE sends, not only the start of reconciliation.
            outage.retry_at = Instant::now() + AUTH_RETRY_SPACING;
            until = deadline.min(Instant::now() + AUTH_ATTEMPT_TIMEOUT);
        }
        let Some(generation) = s.generation.checked_add(1).filter(|g| *g < QUARANTINED) else {
            return Err(self.terminal(&mut s, Error::AuthLifetime));
        };
        s.generation = generation;
        // Invalidate cached credentials BEFORE await. If a read-only issuance
        // is cancelled, the next command must issue and validate a fresh grant;
        // it cannot reuse the old one. Security failures still latch terminal.
        s.grant = None;
        let response = tokio::time::timeout_at(until, issue())
            .await
            .unwrap_or(Err(AttemptFailure::Local(Error::AuthUnavailable)));
        if s.outage
            .as_ref()
            .is_some_and(|o| Instant::now() >= o.deadline)
        {
            return Err(self.terminal(&mut s, Error::AuthRecoveryExhausted));
        }
        let (token, d) = match response {
            Ok(v) => v,
            Err(failure) => {
                if self.recovery_enabled()
                    && s.last_expiry.is_some()
                    && matches!(
                        failure,
                        AttemptFailure::Provider {
                            stage: AuthStage::Issuance,
                            status: None,
                            availability_candidate: Some(
                                AvailabilityCandidate::IssuanceOpaqueConnectNoResponse
                            ),
                            ..
                        }
                    )
                {
                    self.quarantine();
                    let mono = Instant::now();
                    s.outage.get_or_insert(AuthOutage {
                        deadline: mono + AUTH_RECOVERY_BUDGET,
                        retry_at: mono + AUTH_RETRY_SPACING,
                    });
                    return Err(Error::AuthUnavailable);
                }
                let e = failure.disposition();
                return Err(if e.retryable() {
                    e
                } else {
                    self.terminal(&mut s, e)
                });
            }
        };
        let end = self.now();
        if end < now {
            return Err(self.terminal(&mut s, Error::Clock));
        }
        let g = match validate(token, &d, &self.account, end, Instant::now(), generation) {
            Ok(g) => g,
            Err(e) => return Err(self.terminal(&mut s, e)),
        };
        if s.last_expiry.is_some_and(|old| g.expires_at_ms <= old) {
            return Err(self.terminal(&mut s, Error::AuthLifetime));
        }
        s.last_expiry = Some(g.expires_at_ms);
        self.validated_until
            .store(g.expires_at_ms, Ordering::SeqCst);
        self.validated_generation
            .store(g.generation, Ordering::SeqCst);
        if self.first_admitted_generation.load(Ordering::SeqCst) == QUARANTINED {
            self.first_admitted_generation
                .store(g.generation, Ordering::SeqCst);
        }
        s.outage = None;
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
pub(crate) mod tests {
    use super::*;
    use broker_finam::{PrimaryGetFailure, PrimaryGetReason};

    struct FixtureResolver;

    impl reqwest::dns::Resolve for FixtureResolver {
        fn resolve(&self, _: reqwest::dns::Name) -> reqwest::dns::Resolving {
            Box::pin(async { Err(std::io::Error::other("synthetic opaque connect").into()) })
        }
    }

    async fn local_opaque_error() -> reqwest::Error {
        reqwest::Client::builder()
            .no_proxy()
            .dns_resolver(Arc::new(FixtureResolver))
            .build()
            .unwrap()
            .post("https://a1-fixture.invalid/v1/sessions")
            .send()
            .await
            .unwrap_err()
    }

    async fn observed_20261214_connect() -> PrimaryGetRejection {
        // Populate the actual typed diagnostic from the sanitized 05:00:11
        // projection, not a purported reconstruction of the raw network error.
        let error = local_opaque_error().await;
        let mut r = PrimaryGetRejection::transport(error, false, &Default::default());
        r.failure = PrimaryGetFailure::Unavailable;
        r.reason = PrimaryGetReason::UnknownTransport;
        let t = r.metadata.transport.as_mut().unwrap();
        t.is_connect = true;
        t.is_request = true;
        t.is_timeout = false;
        t.is_body = false;
        t.is_decode = false;
        t.tls_error = false;
        t.source_truncated = false;
        t.source_depth = 2;
        assert!(!t.io.is_empty());
        t.io.truncate(1);
        t.io[0].kind = "Other".into();
        t.io[0].raw_os_error = None;
        r
    }

    pub(crate) async fn fixture_issue(a: &Auth, ttl_ms: i64) -> Result<Grant> {
        a.get_with(|| async { Ok((AccessToken::new("fixture-only"), details(a.now() + ttl_ms))) })
            .await
    }

    pub(crate) async fn fixture_renew_now(a: &Auth) {
        a.state.lock().await.grant.as_mut().unwrap().renew_at = Instant::now();
    }

    pub(crate) async fn fixture_opaque_failure(a: &Auth) -> Result<Grant> {
        let evidence = observed_20261214_connect().await;
        a.get_with_attempt(|| async {
            Err(AttemptFailure::Provider {
                stage: AuthStage::Issuance,
                status: None,
                disposition: transport_disposition(&evidence),
                availability_candidate: issuance_availability_candidate(
                    AuthStage::Issuance,
                    None,
                    Some(&evidence),
                ),
            })
        })
        .await
    }

    pub(crate) async fn fixture_outage_deadline(a: &Auth) -> Instant {
        a.state.lock().await.outage.as_ref().unwrap().deadline
    }

    pub(crate) async fn fixture_allow_retry(a: &Auth) {
        a.state.lock().await.outage.as_mut().unwrap().retry_at = Instant::now();
    }

    pub(crate) async fn fixture_exhaust(a: &Auth) {
        a.state.lock().await.outage.as_mut().unwrap().deadline = Instant::now();
    }

    pub(crate) async fn fixture_http_denial(a: &Auth, status: u16) -> Result<Grant> {
        a.get_with_attempt(|| async {
            Err(a.reject(
                FinamError::Api {
                    status,
                    body_kind: None,
                    body_keys: vec![],
                    body_len: 0,
                    body_sha256: crate::digest(b""),
                },
                AuthStage::Issuance,
            ))
        })
        .await
    }

    #[tokio::test]
    async fn a1_opaque_candidate_requires_issuance_and_complete_positive_evidence() {
        let observed = observed_20261214_connect().await;
        assert_eq!(
            issuance_availability_candidate(AuthStage::Issuance, None, Some(&observed)),
            Some(AvailabilityCandidate::IssuanceOpaqueConnectNoResponse)
        );
        assert!(!observed.retryable()); // Shared GET policy stays unchanged.
        assert_eq!(
            issuance_availability_candidate(AuthStage::TokenDetails, None, Some(&observed)),
            None
        );
        for status in [200, 401, 403, 429, 503] {
            assert_eq!(
                issuance_availability_candidate(AuthStage::Issuance, Some(status), Some(&observed)),
                None
            );
        }
        assert_eq!(
            issuance_availability_candidate(AuthStage::Issuance, None, None),
            None
        );
        for mutate in [
            |r: &mut PrimaryGetRejection| r.metadata.http_status = Some(401),
            |r: &mut PrimaryGetRejection| r.metadata.transport_complete = true,
            |r: &mut PrimaryGetRejection| r.metadata.declared_body_bytes = Some(0),
            |r: &mut PrimaryGetRejection| r.metadata.observed_body_bytes = 1,
            |r: &mut PrimaryGetRejection| r.metadata.response_sha256 = Some("a".repeat(64)),
            |r: &mut PrimaryGetRejection| r.metadata.transport = None,
            |r: &mut PrimaryGetRejection| r.reason = PrimaryGetReason::Connect,
            |r: &mut PrimaryGetRejection| r.metadata.transport.as_mut().unwrap().tls_error = true,
            |r: &mut PrimaryGetRejection| {
                r.metadata.transport.as_mut().unwrap().source_truncated = true
            },
            |r: &mut PrimaryGetRejection| r.metadata.transport.as_mut().unwrap().source_depth = 3,
            |r: &mut PrimaryGetRejection| r.metadata.transport.as_mut().unwrap().is_timeout = true,
            |r: &mut PrimaryGetRejection| r.metadata.transport.as_mut().unwrap().is_connect = false,
            |r: &mut PrimaryGetRejection| r.metadata.transport.as_mut().unwrap().is_request = false,
            |r: &mut PrimaryGetRejection| r.metadata.transport.as_mut().unwrap().is_body = true,
            |r: &mut PrimaryGetRejection| r.metadata.transport.as_mut().unwrap().is_decode = true,
            |r: &mut PrimaryGetRejection| r.metadata.transport.as_mut().unwrap().io.clear(),
            |r: &mut PrimaryGetRejection| {
                r.metadata.transport.as_mut().unwrap().io[0].raw_os_error = Some(13)
            },
            |r: &mut PrimaryGetRejection| {
                r.metadata.transport.as_mut().unwrap().io[0].kind = "PermissionDenied".into()
            },
        ] as [fn(&mut PrimaryGetRejection); 18]
        {
            let mut unrelated = observed.clone();
            mutate(&mut unrelated);
            assert_eq!(
                issuance_availability_candidate(AuthStage::Issuance, None, Some(&unrelated)),
                None
            );
        }
    }

    #[tokio::test]
    async fn a1_candidate_is_not_runtime_authority_to_retry_or_publish() {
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
        a.state.lock().await.grant.as_mut().unwrap().renew_at = Instant::now();
        let failure = AttemptFailure::Provider {
            stage: AuthStage::Issuance,
            status: None,
            disposition: Error::AuthBinding,
            availability_candidate: issuance_availability_candidate(
                AuthStage::Issuance,
                None,
                Some(&observed_20261214_connect().await),
            ),
        };
        assert_eq!(
            a.get_with_attempt(|| async { Err(failure) }).await.err(),
            Some(Error::AuthBinding)
        );
        assert!(!a.authorization_alive(a.now()));
        assert_eq!(a.generation(), g.generation);
        assert_eq!(
            a.get_with_attempt(|| async { panic!("no second ISSUANCE under Disabled policy") })
                .await
                .err(),
            Some(Error::AuthBinding)
        );
    }

    #[tokio::test]
    async fn a1_actual_tls_handshake_rejection_is_not_opaque_availability() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let endpoint = format!("https://{}/v1/sessions", listener.local_addr().unwrap());
        let server = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut record = [0; 5];
            socket.read_exact(&mut record).await.unwrap();
            assert_eq!(record[0], 22); // TLS handshake record.
            let len = usize::from(u16::from_be_bytes([record[3], record[4]]));
            let mut hello = vec![0; len];
            socket.read_exact(&mut hello).await.unwrap();
            socket
                .write_all(b"HTTP/1.1 400 Bad Request\r\n\r\n")
                .await
                .unwrap();
            socket.shutdown().await.unwrap();
        });
        let error = reqwest::Client::builder()
            .no_proxy()
            .timeout(Duration::from_secs(2))
            .build()
            .unwrap()
            .post(endpoint)
            .send()
            .await
            .unwrap_err();
        server.await.unwrap();
        assert!(PrimaryGetRejection::transport_diagnostic(&error).tls_error);
        let a = Auth::new(SecretToken::new("fixture-only"), "selected".into()).unwrap();
        assert_eq!(
            a.reject(FinamError::Http(error), AuthStage::Issuance),
            AttemptFailure::Provider {
                stage: AuthStage::Issuance,
                status: None,
                disposition: Error::AuthBinding,
                availability_candidate: None,
            }
        );
    }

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
                    availability_candidate: None,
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
                    availability_candidate: None,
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
