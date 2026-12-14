//! MD supervisor with independent M1 pump and opt-in M10/session projection.
use crate::{
    auth::Auth,
    config::Config,
    journal::{Details, Event, Journal},
    protocol::{Observed, Protocol},
    publication::{Origin, Published, Publisher, Record},
    Error, Result,
};
use broker_core::event::Bar;
use broker_finam::{
    sparse_m10::{AdmittedClosedM1Snapshot, ClosedM1RequestPlan},
    PrimaryGetFailure, PrimaryGetMetadata, PrimaryGetReason, PrimaryGetRejection, SecretToken,
    ShadowInstrument, Stage8bP1fO2GetOnlyClientV1,
};
use chrono::{DateTime, Utc};
use futures_util::{SinkExt, StreamExt};
use std::{
    collections::BTreeMap,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::Duration,
};
use tokio::{
    sync::{mpsc, watch},
    time::Instant,
};
use tokio_tungstenite::{
    connect_async_with_config,
    tungstenite::{
        client::IntoClientRequest, http::HeaderValue, protocol::WebSocketConfig, Message,
    },
    MaybeTlsStream, WebSocketStream,
};
pub mod rest_resync;
pub mod upstream_diagnostics;
pub mod ws_diagnostics;

/// Production has only fixed-origin adapters. The loopback transport seam is
/// compiled exclusively into tests, never selected by config/env in a release.
pub(crate) struct Upstream {
    auth: Arc<Auth>,
    account: String,
    calendars: std::sync::Mutex<BTreeMap<ShadowInstrument, Arc<ScheduleCache>>>,
    #[cfg(test)]
    wire: Option<Arc<test_support::Wire>>,
}
struct ScheduleCache {
    calendar: std::sync::Mutex<Option<Arc<crate::m10::calendar::Calendar>>>,
    refresh: tokio::sync::Mutex<Instant>,
}
impl Default for ScheduleCache {
    fn default() -> Self {
        Self {
            calendar: Default::default(),
            refresh: tokio::sync::Mutex::new(Instant::now()),
        }
    }
}
impl Upstream {
    fn production(secret: SecretToken, account: String) -> Result<Arc<Self>> {
        Ok(Arc::new(Self {
            auth: Auth::new(secret, account.clone())?,
            account,
            calendars: Default::default(),
            #[cfg(test)]
            wire: None,
        }))
    }
    pub(crate) fn now(&self) -> i64 {
        self.auth.now()
    }
    fn rest_admission_now(&self) -> DateTime<Utc> {
        #[cfg(test)]
        if let Some(wire) = &self.wire {
            return wire.rest_now();
        }
        // The REST collector retains full DateTime precision. Rounding this
        // later sample to milliseconds can put it BEFORE an already received
        // response in the same millisecond. Telemetry may still use millis.
        Utc::now()
    }
    pub(crate) fn auth_generation(&self) -> u64 {
        self.auth.generation()
    }
    pub(crate) fn auth_recovery_enabled(&self) -> bool {
        self.auth.recovery_enabled()
    }
    pub(crate) fn check_auth_generation(&self, generation: u64) -> Result<()> {
        self.auth.check_generation(generation)
    }
    pub(crate) fn publication_permit(
        &self,
        generation: u64,
    ) -> Result<Option<crate::auth::PublicationPermit>> {
        self.auth.publication_permit(generation)
    }
    fn schedule_cache(&self, i: ShadowInstrument) -> Result<Arc<ScheduleCache>> {
        Ok(self
            .calendars
            .lock()
            .map_err(|_| Error::Calendar)?
            .entry(i)
            .or_default()
            .clone())
    }
    pub(crate) fn authority(&self, i: ShadowInstrument) -> crate::availability::Authority {
        let cal = self
            .schedule_cache(i)
            .ok()
            .and_then(|c| c.calendar.lock().ok().and_then(|v| v.clone()));
        crate::availability::Authority::at(cal.as_deref(), self.now())
    }
    pub(crate) async fn calendar(
        &self,
        i: ShadowInstrument,
        j: &Journal,
        tf: u32,
    ) -> Result<Arc<crate::m10::calendar::Calendar>> {
        let cache = self.schedule_cache(i)?;
        let mut refresh = tokio::time::timeout(Duration::from_secs(5), cache.refresh.lock())
            .await
            .map_err(|_| Error::UpstreamUnavailable)?;
        let old = cache
            .calendar
            .lock()
            .map_err(|_| Error::Calendar)?
            .clone()
            .filter(|c| c.fresh(self.now()).is_ok());
        if Instant::now() < *refresh {
            return old.ok_or(Error::UpstreamUnavailable);
        }
        // Set the retry boundary before await, including cancellation/STOP.
        *refresh = Instant::now() + Duration::from_secs(5);
        let fetched = async {
            let g = self.grant().await?;
            let snapshot = self.schedule_observed(i, &g.token, j, tf).await?;
            self.check_auth_generation(g.generation)?;
            Ok(snapshot)
        }
        .await;
        let raw = match fetched {
            Ok(v) => v,
            Err(e) if crate::availability::waiting(e) => return old.ok_or(e),
            Err(e) => return Err(e),
        };
        let metadata = upstream_diagnostics::schedule_metadata(&raw);
        let cal = Arc::new(
            crate::m10::calendar::Calendar::admit(raw, i, self.now()).map_err(|e| {
                upstream_diagnostics::admission(
                    j,
                    upstream_diagnostics::Operation::Schedule,
                    tf,
                    self.auth_generation(),
                    None,
                    metadata,
                    e,
                )
                .err()
                .unwrap_or(e)
            })?,
        );
        *cache.calendar.lock().map_err(|_| Error::Calendar)? = Some(cal.clone());
        *refresh = Instant::now() + Duration::from_secs(900);
        j.emit(
            Event::CalendarReady,
            0,
            Details {
                timeframe_seconds: Some(tf),
                rows: Some(cal.days.len()),
                ..Default::default()
            },
        )?;
        Ok(cal)
    }
    pub(crate) async fn grant(&self) -> Result<crate::auth::Grant> {
        #[cfg(test)]
        if let Some(wire) = &self.wire {
            return self.auth.get_with(|| wire.issue()).await;
        }
        self.auth.grant().await
    }
    pub(crate) fn authorization_alive(&self, now: i64) -> bool {
        self.auth.authorization_alive(now)
    }
    #[cfg(test)]
    pub(crate) async fn schedule(
        &self,
        i: ShadowInstrument,
        token: &broker_finam::AccessToken,
    ) -> Result<broker_finam::PrimaryScheduleSnapshotV1> {
        #[cfg(test)]
        if let Some(wire) = &self.wire {
            return wire.schedule(i, token).await;
        }
        self.schedule_observed(i, token, &Journal::new("unused-test".into(), i), 600)
            .await
    }
    async fn schedule_observed(
        &self,
        i: ShadowInstrument,
        token: &broker_finam::AccessToken,
        j: &Journal,
        tf: u32,
    ) -> Result<broker_finam::PrimaryScheduleSnapshotV1> {
        #[cfg(test)]
        if let Some(wire) = &self.wire {
            return wire.schedule(i, token).await.map_err(|e| {
                upstream_diagnostics::fixture_failure(
                    j,
                    upstream_diagnostics::Operation::Schedule,
                    tf,
                    self.auth_generation(),
                    None,
                    e,
                )
            });
        }
        let client = if i == ShadowInstrument::Imoexf {
            Stage8bP1fO2GetOnlyClientV1::new(self.account.clone())
        } else {
            Stage8bP1fO2GetOnlyClientV1::for_shadow_instrument(self.account.clone(), i)
        }
        .map_err(|_| Error::Config)?;
        let mut meta = PrimaryGetMetadata::default();
        let result = tokio::time::timeout(
            Duration::from_secs(5),
            client.fetch_schedule_primary_diagnosed(
                token,
                &std::sync::atomic::AtomicU64::new(0),
                &mut meta,
            ),
        )
        .await;
        result
            .unwrap_or_else(|_| {
                Err(PrimaryGetRejection::new(
                    PrimaryGetFailure::Timeout,
                    PrimaryGetReason::Deadline,
                    &meta,
                ))
            })
            .map_err(|e| {
                upstream_diagnostics::fetch(
                    j,
                    upstream_diagnostics::Operation::Schedule,
                    tf,
                    self.auth_generation(),
                    None,
                    e,
                    Error::Calendar,
                )
            })
    }
    #[cfg(test)]
    pub(crate) async fn history(
        &self,
        i: ShadowInstrument,
        token: &broker_finam::AccessToken,
        plan: &ClosedM1RequestPlan,
    ) -> Result<broker_finam::sparse_m10::ClosedM1SnapshotEvidenceV1> {
        #[cfg(test)]
        if let Some(wire) = &self.wire {
            return wire.history(i, token, plan).await;
        }
        self.history_observed(i, token, plan, &Journal::new("unused-test".into(), i))
            .await
    }
    pub(crate) async fn history_observed(
        &self,
        i: ShadowInstrument,
        token: &broker_finam::AccessToken,
        plan: &ClosedM1RequestPlan,
        j: &Journal,
    ) -> Result<broker_finam::sparse_m10::ClosedM1SnapshotEvidenceV1> {
        let range = Some((
            plan.start().timestamp_millis(),
            plan.end().timestamp_millis(),
        ));
        #[cfg(test)]
        if let Some(wire) = &self.wire {
            return wire.history(i, token, plan).await.map_err(|e| {
                upstream_diagnostics::fixture_failure(
                    j,
                    upstream_diagnostics::Operation::M10History,
                    600,
                    self.auth_generation(),
                    range,
                    e,
                )
            });
        }
        let mut meta = PrimaryGetMetadata::default();
        let result = tokio::time::timeout(
            Duration::from_secs(5),
            self.history_diagnosed(i, token, plan, &mut meta),
        )
        .await;
        result
            .unwrap_or_else(|_| {
                Err(PrimaryGetRejection::new(
                    PrimaryGetFailure::Timeout,
                    PrimaryGetReason::Deadline,
                    &meta,
                ))
            })
            .map_err(|e| {
                upstream_diagnostics::fetch(
                    j,
                    upstream_diagnostics::Operation::M10History,
                    600,
                    self.auth_generation(),
                    range,
                    e,
                    Error::Protocol,
                )
            })
    }
    async fn history_diagnosed(
        &self,
        i: ShadowInstrument,
        token: &broker_finam::AccessToken,
        plan: &ClosedM1RequestPlan,
        meta: &mut PrimaryGetMetadata,
    ) -> std::result::Result<
        broker_finam::sparse_m10::ClosedM1SnapshotEvidenceV1,
        PrimaryGetRejection,
    > {
        #[cfg(test)]
        if let Some(wire) = &self.wire {
            return wire.history_diagnosed(i, token, plan, meta).await;
        }
        let client = if i == ShadowInstrument::Imoexf {
            Stage8bP1fO2GetOnlyClientV1::new(self.account.clone())
        } else {
            Stage8bP1fO2GetOnlyClientV1::for_shadow_instrument(self.account.clone(), i)
        }
        .map_err(|_| {
            PrimaryGetRejection::new(PrimaryGetFailure::Integrity, PrimaryGetReason::Route, meta)
        })?;
        client
            .fetch_closed_m1_primary_diagnosed(
                token,
                plan,
                &std::sync::atomic::AtomicU64::new(0),
                meta,
            )
            .await
    }
}

pub async fn run(c: Config, secret: SecretToken) -> Result<()> {
    c.validate()?;
    let auth = Upstream::production(secret, c.account_id.clone())?;
    supervise(c, auth).await
}
async fn supervise(c: Config, auth: Arc<Upstream>) -> Result<()> {
    c.validate()?;
    let c = Arc::new(c);
    let (stop, rx) = watch::channel(false);
    let signal = operator_signal();
    tokio::pin!(signal);
    let runtime = if c.continuous.is_some() {
        let token = crate::continuous::instance_token(&c)?;
        let result = tokio::select! {biased;r=&mut signal=>{r?;None},r=crate::continuous::Runtime::open(&c,token.clone())=>Some(r)};
        match result {
            Some(result) => Some(result?),
            None => {
                crate::continuous::cancel_open(&c, &token)?;
                return Ok(());
            }
        }
    } else {
        None
    };
    if c.continuous
        .as_ref()
        .is_some_and(|k| k.auth_opaque_connect_recovery)
    {
        auth.auth
            .enable_recovery(runtime.clone().ok_or(Error::Config)?)?;
    }
    let mut tasks = tokio::task::JoinSet::new();
    let mut workers = 0usize;
    for i in &c.instruments {
        let (c, a, s, r) = (c.clone(), auth.clone(), stop.clone(), rx.clone());
        let i = *i;
        let (coverage_tx, coverage_rx) = watch::channel(None);
        let j = Arc::new(match &runtime {
            Some(r) => Journal::continuous(c.run_id.clone(), i, r.clone()),
            None => Journal::new(c.run_id.clone(), i),
        });
        if c.m10 && runtime.as_ref().map_or(true, |r| !r.held(i, 600)) {
            workers += 1;
            let (c, a, s, r, j) = (c.clone(), auth.clone(), stop.clone(), rx.clone(), j.clone());
            tasks.spawn(async move {
                let result = crate::m10::run(c, a, i, j.clone(), coverage_rx, r).await;
                if let Err(e) = result {
                    if let Some(r) = j.runtime() {
                        if let Err(error) = r.latch(i, 600, e) {
                            let _ = s.send(true);
                            return (false, Err(error));
                        }
                    }
                    if crate::continuous::security(e) {
                        let _ = s.send(true);
                    }
                    let _ = j.emit(
                        Event::SourceHold,
                        0,
                        Details {
                            timeframe_seconds: Some(600),
                            reason: Some(e),
                            ..Default::default()
                        },
                    );
                }
                (false, result)
            });
        }
        if runtime.as_ref().is_some_and(|r| r.held(i, 60)) {
            continue;
        }
        workers += 1;
        tasks.spawn(async move {
            let result = worker_feed(c, a, i, j.clone(), s.clone(), r, coverage_tx).await;
            if let Err(e) = result {
                if let Some(r) = j.runtime() {
                    if let Err(error) = r.latch(i, 60, e) {
                        let _ = s.send(true);
                        return (false, Err(error));
                    }
                }
                let _ = j.emit(
                    if crate::continuous::security(e) {
                        Event::SecurityHold
                    } else {
                        Event::SourceHold
                    },
                    0,
                    Details {
                        reason: Some(e),
                        ..Default::default()
                    },
                );
            }
            (false, result)
        });
    }
    if let Some(r) = &runtime {
        let (r, s, rx) = (r.clone(), stop.clone(), rx.clone());
        tasks.spawn(async move { (true, r.monitor(s, rx).await) });
    }
    if let Some(r) = &runtime {
        let (r, s, rx) = (r.clone(), stop.clone(), rx.clone());
        tasks.spawn(async move { (true, r.calendar_watch(s, rx).await) });
    }
    let timeout = lifetime(c.run_for_seconds);
    tokio::pin!(timeout);
    let mut failed = runtime.as_ref().is_some_and(|r| r.has_holds());
    let mut unclean = false;
    loop {
        if workers == 0 {
            break;
        }
        tokio::select! {
         _=&mut timeout=>break,
         r=&mut signal=>{failed|=r.is_err();break},
         next=tasks.join_next()=>match next {
             None=>break,
             Some(Ok((monitor,result)))=>{
                 failed|=result.is_err();
                 if monitor {if result.is_err(){break}}else{workers=workers.saturating_sub(1)}
             },
             Some(Err(_))=>{failed=true;unclean=true;if let Some(r)=&runtime{r.mark_unclean();}break},
         },
         _=async{let mut r=rx.clone();while !*r.borrow_and_update(){if r.changed().await.is_err(){break}}}=>break,
        }
    }
    let _ = stop.send(true);
    let joined = tokio::time::timeout(Duration::from_secs(5), async {
        while let Some(r) = tasks.join_next().await {
            account_drain(r, &mut failed, &mut unclean, runtime.as_deref());
        }
    })
    .await;
    if joined.is_err() {
        tasks.abort_all();
        while tasks.join_next().await.is_some() {}
        if let Some(r) = &runtime {
            let _ = r.finish(false, true).await;
        }
        return Err(Error::Stopped);
    }
    if let Some(r) = &runtime {
        r.finish(!unclean, failed).await?;
    }
    if failed {
        Err(if runtime.is_some() {
            Error::LifecycleHold
        } else {
            Error::Protocol
        })
    } else {
        Ok(())
    }
}
pub(crate) fn account_drain(
    r: std::result::Result<(bool, Result<()>), tokio::task::JoinError>,
    failed: &mut bool,
    unclean: &mut bool,
    runtime: Option<&crate::continuous::Runtime>,
) {
    match r {
        Ok((_, Ok(()))) => {}
        Ok((_, Err(_))) => *failed = true,
        Err(_) => {
            *failed = true;
            *unclean = true;
            if let Some(r) = runtime {
                r.mark_unclean();
            }
        }
    }
}
pub(crate) async fn lifetime(seconds: Option<u64>) {
    match seconds {
        Some(seconds) => tokio::time::sleep(Duration::from_secs(seconds)).await,
        None => std::future::pending::<()>().await,
    }
}
async fn operator_signal() -> Result<()> {
    #[cfg(unix)]
    {
        let mut term = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
            .map_err(|_| Error::Config)?;
        tokio::select! {r=tokio::signal::ctrl_c()=>r.map_err(|_|Error::Config)?,_=term.recv()=>{}}
    }
    #[cfg(not(unix))]
    {
        tokio::signal::ctrl_c().await.map_err(|_| Error::Config)?;
    }
    Ok(())
}

async fn worker_feed(
    c: Arc<Config>,
    auth: Arc<Upstream>,
    i: ShadowInstrument,
    j: Arc<Journal>,
    stop: watch::Sender<bool>,
    mut rx: watch::Receiver<bool>,
    coverage: watch::Sender<Option<crate::m10::Coverage>>,
) -> Result<()> {
    if c.continuous.is_some() != j.runtime().is_some() {
        return Err(Error::Config);
    }
    j.emit(Event::Start, 0, Details::default())?;
    let mut generation = 0u64;
    let recovery = crate::recovery::Recovery::default();
    // Subscription and data commands must not forgive each other's failures.
    let data_recovery = crate::recovery::Recovery::default();
    let mut attempts = 0u32;
    let mut waiting = crate::availability::Wait::default();
    loop {
        if *rx.borrow() {
            break;
        }
        generation = generation.checked_add(1).ok_or(Error::Range)?;
        let progress = Arc::new(AtomicBool::new(false));
        let work = iteration(
            c.clone(),
            auth.clone(),
            i,
            j.clone(),
            generation,
            progress.clone(),
            &mut waiting,
            (
                rx.clone(),
                coverage.clone(),
                recovery.clone(),
                data_recovery.clone(),
            ),
        );
        let result = work.await;
        if *rx.borrow() {
            break;
        }
        if progress.load(Ordering::SeqCst) {
            attempts = 0;
        }
        match result {
            Ok(()) => break,
            Err(e) if !e.retryable() => {
                if crate::continuous::security(e) {
                    let _ = stop.send(true);
                }
                return Err(e);
            }
            Err(e) => {
                if crate::availability::waiting(e) {
                    recovery.wait_availability()?;
                    data_recovery.wait_availability()?;
                } else {
                    recovery.failed()?;
                    if matches!(
                        e,
                        Error::RedisUnavailable
                            | Error::InventoryChanged
                            | Error::ProjectionChanged
                            | Error::CandidateInputsChanged
                            | Error::Backpressure
                    ) {
                        data_recovery.failed()?;
                    }
                }
                waiting.emit_m1(
                    &j,
                    generation,
                    Some(e),
                    auth.authority(i),
                    &data_recovery,
                    &recovery,
                    auth.auth_generation(),
                )?;
                j.emit(
                    Event::TransportLost,
                    generation,
                    Details {
                        reason: Some(e),
                        ..Default::default()
                    },
                )?;
                let base = [1000u64, 2000, 4000, 8000, 16000, 30000][(attempts as usize).min(5)];
                attempts = attempts.saturating_add(1);
                let jitter = (std::process::id() as u64 + generation * 17) % 401;
                let delay = recovery
                    .cap(Duration::from_millis(base * (800 + jitter) / 1000))
                    .as_millis() as u64;
                j.emit(
                    Event::Backoff,
                    generation,
                    Details {
                        reason: Some(e),
                        delay_ms: Some(delay),
                        ..Default::default()
                    },
                )?;
                tokio::select! {_=rx.changed()=>break,_=tokio::time::sleep(Duration::from_millis(delay))=>{}}
            }
        }
    }
    j.emit(Event::Stopped, generation, Details::default())?;
    Ok(())
}
#[cfg(test)]
async fn worker(
    c: Arc<Config>,
    auth: Arc<Upstream>,
    i: ShadowInstrument,
    j: Arc<Journal>,
    stop: watch::Sender<bool>,
    rx: watch::Receiver<bool>,
) -> Result<()> {
    worker_feed(c, auth, i, j, stop, rx, watch::channel(None).0).await
}

type Socket = WebSocketStream<MaybeTlsStream<tokio::net::TcpStream>>;
struct Batch {
    rows: Vec<Bar>,
    received: i64,
    bound: bool,
}
async fn pump(
    mut ws: Socket,
    grant: crate::auth::Grant,
    i: ShadowInstrument,
    j: Arc<Journal>,
    gen: u64,
    tx: mpsc::Sender<Batch>,
    sent: Arc<AtomicBool>,
    auth: Arc<Upstream>,
) -> Result<()> {
    let mut p = Protocol::new(i);
    let diagnostic = ws_diagnostics::Context::new(&j, &auth, &grant, gen);
    let began = Instant::now();
    let mut last_rx = auth.now();
    let mut last_ping = Instant::now();
    let mut pong: Option<(Instant, Vec<u8>)> = None;
    let mut tick = tokio::time::interval(Duration::from_secs(1));
    loop {
        tokio::select! {
         _=tick.tick()=>{
          if !p.bound()&&began.elapsed()>Duration::from_secs(5)&&!p_handshake_sent(&p){return Err(diagnostic.deadline(ws_diagnostics::Stage::Handshake))}
          if pong.as_ref().is_some_and(|(at,_)|at.elapsed()>Duration::from_secs(5)){return Err(diagnostic.pong_timeout())}
          if pong.is_none()&&last_ping.elapsed()>=Duration::from_secs(15){let payload=gen.to_be_bytes().to_vec();diagnostic.write(ws_diagnostics::Stage::WritePing,ws.send(Message::Ping(payload.clone()))).await?;pong=Some((Instant::now(),payload));last_ping=Instant::now();j.emit(Event::Heartbeat,gen,Details{received_at_ms:Some(last_rx),..Default::default()})?;}
         },
         message=ws.next()=>{
          let message=message.ok_or_else(||diagnostic.eof())?.map_err(|e|diagnostic.socket(ws_diagnostics::Stage::Read,e))?;let now=DateTime::<Utc>::from_timestamp_millis(auth.now()).ok_or(Error::Clock)?;last_rx=now.timestamp_millis();
          match message {
           Message::Text(text)=>{
            let observed = match p.receive_diagnosed(&text,now) {
             Ok(value)=>value,
             Err(rejected)=>{
              let mut diagnostic=rejected.diagnostic;diagnostic.connection_age_ms=Some(began.elapsed().as_millis() as u64);
              j.emit_bounded(Event::ProtocolRejected,gen,Details{auth_generation:Some(grant.generation),shared_auth_generation:Some(auth.auth_generation()),protocol:Some(diagnostic),..Default::default()})?;
              return Err(rejected.error);
             }
            };
            match observed {
            Observed::Handshake=>{j.emit(Event::Handshake,gen,Details::default())?;if now.timestamp_millis()>=grant.expires_at_ms-1000{return Err(Error::AuthUnavailable)}let request=broker_finam::build_ws_subscribe_bars_request(i.venue_symbol(),"TIME_FRAME_M1",&grant.token);diagnostic.write(ws_diagnostics::Stage::WriteSubscribe,ws.send(Message::Text(request.to_string()))).await?;p.sent()?;sent.store(true,Ordering::SeqCst);j.emit(Event::SubscribeSent,gen,Details::default())?;},
            Observed::Closed=>{
             j.emit_bounded(Event::ProtocolControl,gen,Details{auth_generation:Some(grant.generation),protocol:Some(crate::protocol::Diagnostic::new(crate::protocol::Stage::Control,crate::protocol::Reason::SessionClosed,crate::protocol::FrameKind::Text,text.len(),Error::Closed)),..Default::default()})?;
             return Err(Error::UpstreamUnavailable);
            },Observed::Ignored=>{},
            Observed::Bars{bound_now,rows,snapshot_rows}=>{
             if bound_now{j.emit(Event::BarsSubscriptionBound,gen,Details::default())?;}
             j.emit(Event::BarsReceived,gen,Details{rows:Some(rows.len()),first_open_ms:rows.iter().map(|b|b.open_ts.timestamp_millis()).min(),last_open_ms:rows.iter().map(|b|b.open_ts.timestamp_millis()).max(),received_at_ms:Some(last_rx),history_snapshot_rows:Some(snapshot_rows),..Default::default()})?;
             tx.try_send(Batch{rows,received:last_rx,bound:true}).map_err(|_|Error::Backpressure)?;
            },
           }},
           Message::Ping(_)=>{diagnostic.write(ws_diagnostics::Stage::WriteFlush,ws.flush()).await?;},
           Message::Pong(payload)=>{if pong.as_ref().is_some_and(|(_,p)|p==&payload){pong=None;}},
           Message::Close(frame)=>return Err(diagnostic.close(frame.as_ref().map(|f|f.code))),
           other=>{
            let (kind,size)=match other {Message::Binary(b)=>(crate::protocol::FrameKind::Binary,b.len()),_=>(crate::protocol::FrameKind::Other,0)};
            j.emit_bounded(Event::ProtocolRejected,gen,Details{auth_generation:Some(grant.generation),protocol:Some(crate::protocol::Diagnostic::new(crate::protocol::Stage::Pump,crate::protocol::Reason::MessageKind,kind,size,Error::Protocol)),..Default::default()})?;
            return Err(Error::Protocol);
           },
          }
         }
        }
    }
}
fn p_handshake_sent(p: &Protocol) -> bool {
    p.subscription_sent()
}
fn socket_error(e: tokio_tungstenite::tungstenite::Error) -> Error {
    use tokio_tungstenite::tungstenite::{error::ProtocolError, Error as W};
    match e {
        W::ConnectionClosed
        | W::AlreadyClosed
        | W::Protocol(ProtocolError::ResetWithoutClosingHandshake) => Error::UpstreamUnavailable,
        W::Io(e)
            if matches!(
                e.kind(),
                std::io::ErrorKind::ConnectionRefused
                    | std::io::ErrorKind::ConnectionReset
                    | std::io::ErrorKind::ConnectionAborted
                    | std::io::ErrorKind::TimedOut
                    | std::io::ErrorKind::NotConnected
                    | std::io::ErrorKind::UnexpectedEof
            ) =>
        {
            Error::UpstreamUnavailable
        }
        W::Http(r) if matches!(r.status().as_u16(), 408 | 429 | 500 | 502 | 503 | 504) => {
            Error::UpstreamUnavailable
        }
        W::Http(r) if matches!(r.status().as_u16(), 401 | 403) => Error::AuthBinding,
        _ => Error::Protocol,
    }
}
fn close_error(
    code: Option<tokio_tungstenite::tungstenite::protocol::frame::coding::CloseCode>,
) -> Error {
    use tokio_tungstenite::tungstenite::protocol::frame::coding::CloseCode as C;
    match code {
        None | Some(C::Normal | C::Away | C::Abnormal | C::Restart | C::Again | C::Error) => {
            Error::UpstreamUnavailable
        }
        _ => Error::Protocol,
    }
}

async fn connect(
    upstream: &Upstream,
    grant: &crate::auth::Grant,
    j: &Journal,
    gen: u64,
) -> Result<Socket> {
    let diagnostic = ws_diagnostics::Context::new(j, upstream, grant, gen);
    #[cfg(test)]
    if let Some(wire) = &upstream.wire {
        return diagnostic
            .connected(tokio::time::timeout(Duration::from_secs(5), wire.connect()).await);
    }
    let _ = upstream;
    let mut request = "wss://api.finam.ru/ws"
        .into_client_request()
        .map_err(|_| Error::Config)?;
    let mut header = HeaderValue::from_str(grant.token.as_str()).map_err(|_| Error::AuthBinding)?;
    header.set_sensitive(true);
    request.headers_mut().insert("Authorization", header);
    let config = WebSocketConfig {
        write_buffer_size: 0,
        max_write_buffer_size: 512 * 1024,
        max_message_size: Some(256 * 1024),
        max_frame_size: Some(256 * 1024),
        ..Default::default()
    };
    diagnostic.connected(
        tokio::time::timeout(Duration::from_secs(5), async {
            connect_async_with_config(request, Some(config), true)
                .await
                .map(|v| v.0)
        })
        .await,
    )
}
async fn iteration(
    c: Arc<Config>,
    auth: Arc<Upstream>,
    i: ShadowInstrument,
    j: Arc<Journal>,
    gen: u64,
    progress: Arc<AtomicBool>,
    availability: &mut crate::availability::Wait,
    signals: (
        watch::Receiver<bool>,
        watch::Sender<Option<crate::m10::Coverage>>,
        crate::recovery::Recovery,
        crate::recovery::Recovery,
    ),
) -> Result<()> {
    let (mut stop, coverage, recovery, data_recovery) = signals;
    struct ClearCoverage(watch::Sender<Option<crate::m10::Coverage>>);
    impl Drop for ClearCoverage {
        fn drop(&mut self) {
            self.0.send_replace(None);
        }
    }
    coverage.send_replace(None);
    let _coverage_guard = ClearCoverage(coverage.clone());
    let setup = async {
        let mut publisher = Publisher::connect(&c.redis_url, &c.prefix(), i)
            .await?
            .with_runtime(j.runtime().cloned());
        j.emit(Event::RedisConnected, gen, Details::default())?;
        let previous = publisher.checkpoint().await?;
        j.emit(
            Event::CheckpointLoaded,
            gen,
            Details {
                cursor_open_ms: previous.as_ref().map(|r| r.open_ms),
                ..Default::default()
            },
        )?;
        let _calendar = auth.calendar(i, &j, 60).await?;
        let grant = auth.grant().await?;
        publisher.set_auth_permit(auth.publication_permit(grant.generation)?);
        j.emit(
            Event::AuthReady,
            gen,
            Details {
                auth_generation: Some(grant.generation),
                expires_at_ms: Some(grant.expires_at_ms),
                ..Default::default()
            },
        )?;
        j.emit(Event::WsConnecting, gen, Details::default())?;
        let socket = connect(&auth, &grant, &j, gen).await?;
        j.emit(Event::WsConnected, gen, Details::default())?;
        Ok::<_, Error>((publisher, previous, socket, grant))
    };
    let (publisher, previous, socket, grant) = tokio::select! {
        biased;
        _=wait_stop(&mut stop)=>return Ok(()),
        result=recovery.limit(setup)=>result?,
    };
    let subscription_auth_generation = grant.generation;
    let (tx, mut frames) = mpsc::channel(1024);
    let sent = Arc::new(AtomicBool::new(false));
    let mut handle = tokio::spawn(pump(
        socket,
        grant,
        i,
        j.clone(),
        gen,
        tx,
        sent.clone(),
        auth.clone(),
    ));
    // Abort-on-drop covers STOP/cancellation even during a REST request.
    struct Abort(tokio::task::AbortHandle);
    impl Drop for Abort {
        fn drop(&mut self) {
            self.0.abort();
        }
    }
    let _guard = Abort(handle.abort_handle());
    let mut joined = false;
    let result = {
        let work = async {
            let synced = resync(
                &c,
                &auth,
                &publisher,
                i,
                &j,
                gen,
                (
                    &progress,
                    previous.as_ref().map(|r| r.open_ms),
                    &data_recovery,
                    &recovery,
                ),
            );
            tokio::pin!(synced);
            tokio::select! {r=&mut handle=>{joined=true;return r.map_err(|_|Error::Closed)?},r=recovery.limit(data_recovery.limit(&mut synced))=>r?}
            // Known closed/no-gap work can legitimately contain no REST call.
            // It still cannot bypass an unresolved subscription's remainder.
            recovery.usable()?;
            let subscribed = async {
                while !sent.load(Ordering::SeqCst) {
                    tokio::time::sleep(Duration::from_millis(10)).await;
                }
                Ok(())
            };
            tokio::select! {r=&mut handle=>{joined=true;return r.map_err(|_|Error::Closed)?},r=recovery.limit(subscribed)=>r?}
            let observing_since = Some(Instant::now());
            j.emit(
                Event::TransportObserving,
                gen,
                Details {
                    fresh_bar_observed: Some(false),
                    ..Default::default()
                },
            )?;
            let mut pending: BTreeMap<i64, (Bar, i64)> = BTreeMap::new();
            let mut ready = false;
            let mut bound = false;
            let mut bound_from = None;
            let mut last_verified_ws_close: Option<i64> = None;
            let mut tick = tokio::time::interval(Duration::from_secs(1));
            let mut refresh = tokio::time::interval(Duration::from_secs(30));
            let mut renewal = tokio::task::JoinSet::new();
            loop {
                tokio::select! {
                 biased;
                 r=&mut handle=>{joined=true;return r.map_err(|_|Error::Closed)?},
                 batch=frames.recv()=>{let b=batch.ok_or(Error::Closed)?;if b.bound&&!bound{recovery.progressed();}bound|=b.bound;if b.bound&&bound_from.is_none(){bound_from=Some((b.received.div_euclid(60000)+1)*60000)}for row in b.rows{pending.insert(row.open_ts.timestamp_millis(),(row,b.received));}if pending.len()>1024{return Err(Error::Backpressure)}},
                 _=refresh.tick()=>{if renewal.is_empty(){let a=auth.clone();renewal.spawn(async move{a.grant().await});}},
                 outcome=renewal.join_next(),if !renewal.is_empty()=>{match outcome.ok_or(Error::AuthUnavailable)?.map_err(|_|Error::AuthUnavailable)?{Ok(g)=>j.emit(Event::AuthReady,gen,Details{auth_generation:Some(g.generation),expires_at_ms:Some(g.expires_at_ms),..Default::default()})?,Err(e)if e.retryable()=>{},Err(e)=>return Err(e)}},
                 _=tick.tick()=>{
                  let now=auth.now();if !auth.auth.authorization_alive(now){return Err(Error::AuthUnavailable)}publisher.check_auth_permit()?;let closed:Vec<_>=pending.keys().copied().take_while(|k|k.saturating_add(61000)<=now).collect();
                  for key in closed {let (mut bar,received)=pending.remove(&key).ok_or(Error::Range)?;bar.is_final=true;
                   let source=if bar.source_kind==broker_core::MarketDataSourceKind::LiveStream{Origin::WsObserved}else{Origin::RestRecovery};
                   // A forming row was received earlier; finalization time is separate from
                   // its original network receipt, never retimed to pretend Live delivery.
                   let record=Record::from_bar(&bar,i,source,received,now,gen)?;
                   let outcome=data_recovery.limit(publish(&publisher,&record,&j,gen,&progress,&data_recovery)).await?;
                   // An exact canonical duplicate is real fresh WS observation,
                   // not a new canonical append and never retrospective LIVE.
                   if source==Origin::WsObserved&&matches!(outcome,Some(Published::Appended|Published::ExactDuplicate)) {
                    last_verified_ws_close=Some(last_verified_ws_close.map_or(record.close_ms,|old|old.max(record.close_ms)));
                   }
                  }
                  publisher.check_auth_permit()?;
                  if let Some(from_ms)=bound_from {coverage.send_replace(Some(crate::m10::Coverage{generation:gen,from_ms,through_ms:(now-1000).div_euclid(60000)*60000,observed_at_ms:now,auth_generation:subscription_auth_generation}));}
                  // Schedule HTTP never blocks the physical pump. This finite
                  // branch is raced by STOP and the same active recovery budget.
                  let _cal=auth.calendar(i,&j,60).await?;
                  let phase=auth.authority(i).phase;
                  availability.emit_m1(&j,gen,None,auth.authority(i),&data_recovery,&recovery,auth.auth_generation())?;
                  let fresh=last_verified_ws_close.is_some_and(|close|close<=now&&now.saturating_sub(close)<=180000);
                  if bound&&!ready&&matches!(phase,crate::availability::Phase::Trading|crate::availability::Phase::Auction)&&pending.iter().all(|(k,_)|k.saturating_add(61000)>now)&&fresh{let cp=publisher.checkpoint().await?;publisher.check_auth_permit()?;j.emit(Event::Ready,gen,Details{cursor_open_ms:cp.as_ref().map(|r|r.open_ms),fresh_bar_observed:Some(true),..Default::default()})?;ready=true;}
                  if ready&&!fresh{ready=false;j.emit(Event::TransportObserving,gen,Details{fresh_bar_observed:Some(false),..Default::default()})?;}
                  if ready&&!matches!(phase,crate::availability::Phase::Trading|crate::availability::Phase::Auction){ready=false;j.emit(Event::TransportObserving,gen,Details{fresh_bar_observed:Some(false),..Default::default()})?;}
                  if stable_connection(observing_since,Instant::now()){progress.store(true,Ordering::SeqCst);recovery.progressed();}
                 },
                }
            }
        };
        tokio::select! {biased;_=wait_stop(&mut stop)=>Ok(()),r=work=>r}
    };
    if !joined {
        handle.abort();
        let _ = handle.await;
    }
    result
}

pub(crate) async fn wait_stop(stop: &mut watch::Receiver<bool>) {
    while !*stop.borrow_and_update() {
        if stop.changed().await.is_err() {
            return;
        }
    }
}

#[cfg(test)]
fn fresh_ws_record(record: Option<&Record>, now: i64) -> bool {
    record.is_some_and(|r| {
        r.source == Origin::WsObserved
            && r.close_ms <= now
            && now.saturating_sub(r.close_ms) <= 180000
    })
}
fn stable_connection(ready_since: Option<Instant>, now: Instant) -> bool {
    ready_since.is_some_and(|at| {
        now.checked_duration_since(at)
            .is_some_and(|d| d >= Duration::from_secs(60))
    })
}

async fn publish(
    p: &Publisher,
    r: &Record,
    j: &Journal,
    gen: u64,
    progress: &AtomicBool,
    recovery: &crate::recovery::Recovery,
) -> Result<Option<Published>> {
    recovery.check()?;
    if !j.permits(60, r.open_ms, r.close_ms)? {
        j.emit_bounded(
            Event::PublicationVeto,
            gen,
            Details {
                last_open_ms: Some(r.open_ms),
                reason: Some(Error::CalendarVeto),
                ..Default::default()
            },
        )?;
        return Ok(None);
    }
    let receipt = p.publish_confirmed(r).await?;
    recovery.check()?;
    let event = match receipt.outcome {
        Published::Appended => {
            if r.source == Origin::WsObserved {
                if let Some(runtime) = j.runtime() {
                    runtime.observed_ws(r.instrument, r.open_ms, r.received_at_ms)?;
                }
            }
            progress.store(true, Ordering::SeqCst);
            recovery.progressed();
            if r.source == Origin::WsObserved && r.received_at_ms > r.close_ms + 1000 {
                j.emit(
                    Event::LateBarObserved,
                    gen,
                    Details {
                        last_open_ms: Some(r.open_ms),
                        received_at_ms: Some(r.received_at_ms),
                        finalized_at_ms: Some(r.finalized_at_ms),
                        ..Default::default()
                    },
                )?;
            }
            Event::BarPublished
        }
        Published::ExactDuplicate => {
            if r.source == Origin::WsObserved {
                if let Some(runtime) = j.runtime() {
                    runtime.observed_ws(r.instrument, r.open_ms, r.received_at_ms)?;
                }
            }
            Event::DuplicateSuppressed
        }
        Published::RevisionObserved => Event::RevisionObserved,
    };
    j.emit(
        event,
        gen,
        Details {
            last_open_ms: Some(r.open_ms),
            received_at_ms: Some(r.received_at_ms),
            finalized_at_ms: Some(r.finalized_at_ms),
            confirmed_at_ms: receipt.confirmed_at_ms,
            ..Default::default()
        },
    )?;
    Ok(Some(receipt.outcome))
}
async fn resync(
    c: &Config,
    a: &Upstream,
    p: &Publisher,
    i: ShadowInstrument,
    j: &Journal,
    gen: u64,
    frontier: (
        &AtomicBool,
        Option<i64>,
        &crate::recovery::Recovery,
        &crate::recovery::Recovery,
    ),
) -> Result<()> {
    let (progress, previous, recovery, subscription) = frontier;
    let cut = (a.now() - 1000).div_euclid(60000) * 60000;
    let calendar = a.calendar(i, j, 60).await?;
    let mut start = previous
        .map_or(cut - i64::from(c.bootstrap_minutes) * 60000, |v| v - 120000)
        .max(60000);
    j.emit(
        Event::ResyncStarted,
        gen,
        Details {
            first_open_ms: Some(start),
            last_open_ms: Some(cut),
            cursor_open_ms: previous,
            ..Default::default()
        },
    )?;
    let mut attempt = 0u64;
    while start < cut {
        let end = (start + 15 * 60000).min(cut);
        let g = a.grant().await?;
        let known = p.known_range(start, end).await?;
        if known.is_empty()
            && (start..end)
                .step_by(60000)
                .all(|open| calendar.closed_m1(open, open + 60000, a.now()))
        {
            start = end;
            recovery.resolved_through(end);
            continue;
        }
        let begin = DateTime::<Utc>::from_timestamp_millis(start).ok_or(Error::Range)?;
        let finish = DateTime::<Utc>::from_timestamp_millis(end).ok_or(Error::Range)?;
        let plan =
            ClosedM1RequestPlan::new(begin, finish, vec![finish]).map_err(|_| Error::Range)?;
        attempt = attempt.checked_add(1).ok_or(Error::Range)?;
        let evidence = rest_resync::fetch(a, i, &g, &plan, j, gen, attempt).await?;
        p.check_auth_permit()?;
        a.check_auth_generation(g.generation)?;
        // The endpoint is usable now. Enforce the retained remainder BEFORE
        // admission, canonical writes, CAS and readback, not after a new error.
        recovery.usable()?;
        subscription.usable()?;
        let received = evidence.parts.first().map(|p| p.received_at);
        let diagnostic =
            rest_resync::Diagnostic::snapshot(i, gen, g.generation, attempt, &plan, &evidence);
        let admitted = rest_resync::admit_at(
            i,
            evidence,
            &plan,
            j,
            diagnostic.clone(),
            a.rest_admission_now(),
        )?;
        let received = received.ok_or(Error::Protocol)?; // admit above diagnoses missing parts
        if known.iter().any(|r| {
            !admitted
                .bars()
                .any(|b| b.open_ts.timestamp_millis() == r.open_ms)
        }) {
            rest_resync::reject(j, diagnostic.inventory_missing(), Error::CanonicalIntegrity)?;
            return Err(Error::CanonicalIntegrity);
        }
        for b in admitted.bars() {
            let r = Record::from_bar(
                b,
                i,
                Origin::RestRecovery,
                received.timestamp_millis(),
                received.timestamp_millis(),
                gen,
            )?;
            publish(p, &r, j, gen, progress, recovery).await?;
        }
        start = end;
        recovery.resolved_through(end);
    }
    let cursor = p.checkpoint().await?.map(|r| r.open_ms);
    p.check_auth_permit()?;
    j.emit(
        Event::ResyncCompleted,
        gen,
        Details {
            cursor_open_ms: cursor,
            ..Default::default()
        },
    )
}

#[cfg(test)]
mod test_support;
#[cfg(test)]
mod tests {
    use super::*;
    use tokio::net::TcpListener;
    #[test]
    fn quiet_but_bound_resynced_connection_recovers_without_requiring_a_trade() {
        let at = Instant::now();
        assert!(!stable_connection(None, at + Duration::from_secs(600)));
        assert!(!stable_connection(Some(at), at + Duration::from_secs(59)));
        assert!(stable_connection(Some(at), at + Duration::from_secs(60)));
        assert!(!stable_connection(Some(at + Duration::from_secs(1)), at));
    }
    #[tokio::test]
    async fn already_latched_stop_does_not_wait_for_a_second_notification() {
        let (_tx, mut rx) = watch::channel(true);
        tokio::time::timeout(Duration::from_millis(10), wait_stop(&mut rx))
            .await
            .unwrap();
    }
    #[test]
    fn rest_resync_is_not_fresh_ws_evidence() {
        let mut r = crate::publication::tests::record();
        let now = r.close_ms + 2000;
        assert!(fresh_ws_record(Some(&r), now));
        r.source = Origin::RestRecovery;
        assert!(!fresh_ws_record(Some(&r), now));
        r.source = Origin::WsObserved;
        assert!(!fresh_ws_record(Some(&r), r.close_ms - 1));
        assert!(!fresh_ws_record(Some(&r), r.close_ms + 180001));
        assert!(!fresh_ws_record(None, now));
    }
    #[tokio::test]
    async fn four_actual_loopback_subscriptions_and_close_events() {
        let journal = Arc::new(Journal::new(
            "fixture-loopback-not-finam".into(),
            ShadowInstrument::Imoexf,
        ));
        for generation in 1..=4 {
            let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let address = listener.local_addr().unwrap();
            let server = tokio::spawn(async move {
                let (tcp, _) = listener.accept().await.unwrap();
                let mut ws = tokio_tungstenite::accept_async(tcp).await.unwrap();
                ws.send(Message::Text(
                    r#"{"type":"EVENT","eventInfo":{"event":"HANDSHAKE_SUCCESS"}}"#.into(),
                ))
                .await
                .unwrap();
                let request = ws.next().await.unwrap().unwrap();
                let Message::Text(request) = request else {
                    panic!("missing SUBSCRIBE")
                };
                let v: serde_json::Value = serde_json::from_str(&request).unwrap();
                assert_eq!(v["action"], "SUBSCRIBE");
                assert_eq!(v["type"], "BARS");
                assert_eq!(v["data"]["symbol"], "IMOEXF@RTSX");
                assert_eq!(v["token"], "fixture-secret-never-log");
                let label =
                    DateTime::<Utc>::from_timestamp(Utc::now().timestamp().div_euclid(60) * 60, 0)
                        .unwrap();
                let frame = serde_json::json!({"type":"DATA","subscriptionType":"BARS","subscriptionKey":"fixture-key-not-logged","payload":{"symbol":"IMOEXF@RTSX","timeframe":"TIME_FRAME_M1","bars":[{"timestamp":label.to_rfc3339(),"open":"2000","high":"2001","low":"1999","close":"2000.5","volume":"1"}]}});
                ws.send(Message::Text(frame.to_string())).await.unwrap();
                tokio::time::sleep(Duration::from_millis(20)).await;
                ws.close(None).await.unwrap();
            });
            let (socket, _) = tokio_tungstenite::connect_async(format!("ws://{address}"))
                .await
                .unwrap();
            let (tx, mut rx) = mpsc::channel(8);
            let task = tokio::spawn(pump(
                socket,
                crate::auth::fixture_grant(),
                ShadowInstrument::Imoexf,
                journal.clone(),
                generation,
                tx,
                Arc::new(AtomicBool::new(false)),
                Upstream::production(SecretToken::new("fixture-only"), "fixture-selected".into())
                    .unwrap(),
            ));
            let batch = tokio::time::timeout(Duration::from_secs(2), rx.recv())
                .await
                .unwrap()
                .unwrap();
            assert!(batch.bound);
            assert_eq!(batch.rows.len(), 1);
            assert!(!batch.rows[0].is_final);
            let result = tokio::time::timeout(Duration::from_secs(2), task)
                .await
                .unwrap()
                .unwrap();
            assert_eq!(result.err(), Some(Error::UpstreamUnavailable));
            server.await.unwrap();
            journal
                .emit(
                    Event::TransportLost,
                    generation,
                    Details {
                        reason: Some(Error::Closed),
                        ..Default::default()
                    },
                )
                .unwrap();
        }
    }
    #[tokio::test]
    async fn malformed_first_data_cannot_establish_ready() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let peer = tokio::spawn(async move {
            let (tcp, _) = listener.accept().await.unwrap();
            let mut s = tokio_tungstenite::accept_async(tcp).await.unwrap();
            s.send(Message::Text(
                r#"{"type":"DATA","subscriptionType":"BARS","subscriptionKey":"fixture"}"#.into(),
            ))
            .await
            .unwrap();
        });
        let (socket, _) = tokio_tungstenite::connect_async(format!("ws://{address}"))
            .await
            .unwrap();
        let (tx, mut rx) = mpsc::channel(8);
        let j = Arc::new(Journal::new(
            "fixture-malformed".into(),
            ShadowInstrument::Imoexf,
        ));
        assert_eq!(
            pump(
                socket,
                crate::auth::fixture_grant(),
                ShadowInstrument::Imoexf,
                j,
                1,
                tx,
                Arc::new(AtomicBool::new(false)),
                Upstream::production(SecretToken::new("fixture-only"), "fixture-selected".into())
                    .unwrap(),
            )
            .await
            .err(),
            Some(Error::Protocol)
        );
        assert!(rx.recv().await.is_none());
        peer.await.unwrap();
    }
}
