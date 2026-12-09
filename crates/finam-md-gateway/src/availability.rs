//! External availability waiting is not an unresolved-data recovery episode.
//! Closed enums only; no provider strings or secret-bearing error Display.
use crate::{
    journal::{Details, Event, Journal},
    m10::calendar::Calendar,
    Error, Result,
};
use serde::{Deserialize, Serialize};

#[derive(Clone, Default)]
pub(crate) struct Clock {
    #[cfg(test)]
    anchor: Option<(i64, tokio::time::Instant)>,
    #[cfg(test)]
    frozen: bool,
}
impl Clock {
    #[cfg(test)]
    pub(crate) fn rest_now(&self) -> chrono::DateTime<chrono::Utc> {
        // Controlled night fixtures use the same logical clock for collection
        // and admission. Ordinary loopback REST keeps full wall-clock precision.
        if self.anchor.is_some() {
            return chrono::DateTime::from_timestamp_millis(self.now())
                .expect("valid controlled fixture clock");
        }
        chrono::Utc::now()
    }
    pub(crate) fn now(&self) -> i64 {
        #[cfg(test)]
        if let Some((wall, mono)) = self.anchor {
            return wall
                + if self.frozen {
                    0
                } else {
                    mono.elapsed().as_millis() as i64
                };
        }
        chrono::Utc::now().timestamp_millis()
    }
    #[cfg(test)]
    pub(crate) fn fixture(wall: i64) -> Self {
        Self {
            anchor: Some((wall, tokio::time::Instant::now())),
            frozen: false,
        }
    }
    #[cfg(test)]
    pub(crate) fn frozen(wall: i64) -> Self {
        Self {
            anchor: Some((wall, tokio::time::Instant::now())),
            frozen: true,
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Phase {
    Quiet,
    Trading,
    Auction,
    Unknown,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Authority {
    pub phase: Phase,
    pub evaluated_at_ms: i64,
    pub received_at_ms: Option<i64>,
    pub valid_until_ms: Option<i64>,
    pub interval: Option<(i64, i64)>,
    pub schedule_sha256: Option<String>,
}
impl Authority {
    pub(crate) fn at(cal: Option<&Calendar>, now: i64) -> Self {
        cal.and_then(|c| c.authority(now).ok()).unwrap_or(Self {
            phase: Phase::Unknown,
            evaluated_at_ms: now,
            received_at_ms: None,
            valid_until_ms: None,
            interval: None,
            schedule_sha256: None,
        })
    }
}
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum State {
    WaitSession,
    WaitSchedule,
    WaitAuthRefresh,
    WaitUpstream,
    Recovering,
    Observing,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Observation {
    pub state: State,
    pub authority: Authority,
    pub reason: Option<Error>,
    pub active_gap_remaining_ms: Option<u64>,
    pub transition_sequence: u64,
    pub gap_episode_id: Option<u64>,
    pub active_subscription_remaining_ms: Option<u64>,
    pub subscription_episode_id: Option<u64>,
    pub shared_auth_generation: u64,
}
#[derive(Default)]
pub(crate) struct Wait {
    last: Option<(State, Phase, Option<Error>)>,
    episode: u64,
    authority_key: Option<(Option<String>, Option<(i64, i64)>, Option<i64>)>,
    last_auth_generation: u64,
    last_budget_episodes: Option<(Option<u64>, Option<u64>)>,
}
impl Wait {
    pub(crate) fn emit(
        &mut self,
        j: &Journal,
        tf: u32,
        generation: u64,
        error: Option<Error>,
        authority: Authority,
        recovery: &crate::recovery::Recovery,
        auth_generation: u64,
    ) -> Result<()> {
        self.emit_commands(
            j,
            tf,
            generation,
            error,
            authority,
            recovery,
            None,
            auth_generation,
        )
    }
    pub(crate) fn emit_m1(
        &mut self,
        j: &Journal,
        generation: u64,
        error: Option<Error>,
        authority: Authority,
        data: &crate::recovery::Recovery,
        subscription: &crate::recovery::Recovery,
        auth_generation: u64,
    ) -> Result<()> {
        self.emit_commands(
            j,
            60,
            generation,
            error,
            authority,
            data,
            Some(subscription),
            auth_generation,
        )
    }
    fn emit_commands(
        &mut self,
        j: &Journal,
        tf: u32,
        generation: u64,
        error: Option<Error>,
        authority: Authority,
        recovery: &crate::recovery::Recovery,
        subscription: Option<&crate::recovery::Recovery>,
        auth_generation: u64,
    ) -> Result<()> {
        let state = match error {
            Some(Error::AuthUnavailable) => State::WaitAuthRefresh,
            Some(Error::UpstreamUnavailable | Error::Heartbeat)
                if authority.phase == Phase::Unknown =>
            {
                State::WaitSchedule
            }
            Some(Error::UpstreamUnavailable | Error::Heartbeat)
                if authority.phase == Phase::Quiet =>
            {
                State::WaitSession
            }
            Some(Error::UpstreamUnavailable | Error::Heartbeat) => State::WaitUpstream,
            Some(_) => State::Recovering,
            None if authority.phase == Phase::Unknown => State::WaitSchedule,
            None => State::Observing,
        };
        let key = (state, authority.phase, error);
        // Same Schedule body can be revalidated with a later real collection
        // time. Do not retain its old expiry indefinitely in the status cache.
        let authority_key = (
            authority.schedule_sha256.clone(),
            authority.interval,
            authority.received_at_ms,
        );
        let episodes = (recovery.episode(), subscription.and_then(|r| r.episode()));
        if self.last != Some(key)
            || self.authority_key.as_ref() != Some(&authority_key)
            || self.last_auth_generation != auth_generation
            || self.last_budget_episodes != Some(episodes)
        {
            self.episode = self.episode.checked_add(1).ok_or(Error::Range)?;
            j.emit(
                Event::AvailabilityState,
                generation,
                Details {
                    timeframe_seconds: Some(tf),
                    availability: Some(Observation {
                        state,
                        authority,
                        reason: error,
                        active_gap_remaining_ms: recovery.remaining_ms(),
                        transition_sequence: self.episode,
                        gap_episode_id: recovery.episode(),
                        active_subscription_remaining_ms: subscription
                            .and_then(|r| r.remaining_ms()),
                        subscription_episode_id: subscription.and_then(|r| r.episode()),
                        shared_auth_generation: auth_generation,
                    }),
                    ..Default::default()
                },
            )?;
            self.last = Some(key);
            self.authority_key = Some(authority_key);
            self.last_auth_generation = auth_generation;
            self.last_budget_episodes = Some(episodes);
        }
        Ok(())
    }
}
pub(crate) fn waiting(error: Error) -> bool {
    matches!(
        error,
        Error::UpstreamUnavailable | Error::AuthUnavailable | Error::Heartbeat
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn n04_authority_never_invents_quiet_outside_coverage_or_after_expiry() {
        let at = chrono::Utc::now();
        let base = at.timestamp_millis().div_euclid(600000) * 600000;
        let iso = |n| {
            chrono::DateTime::<chrono::Utc>::from_timestamp_millis(n)
                .unwrap()
                .to_rfc3339()
        };
        let raw=serde_json::json!({"symbol":"IMOEXF@RTSX","sessions":[{"type":"CLOSED","interval":{"start_time":iso(base-600000),"end_time":iso(base+600000)}}]}).to_string();
        let cal = Calendar::admit(
            broker_finam::PrimaryScheduleSnapshotV1 {
                endpoint: "https://api.finam.ru/v1/assets/IMOEXF@RTSX/schedule".into(),
                symbol: "IMOEXF@RTSX".into(),
                requested_at: at,
                received_at: at,
                status: 200,
                transport_complete: true,
                declared_body_bytes: Some(raw.len() as u64),
                response_sha256: crate::digest(raw.as_bytes()),
                raw_body: raw,
            },
            broker_finam::ShadowInstrument::Imoexf,
            at.timestamp_millis(),
        )
        .unwrap();
        assert_eq!(
            Authority::at(Some(&cal), at.timestamp_millis()).phase,
            Phase::Quiet
        );
        assert_eq!(
            Authority::at(Some(&cal), base + 600000).phase,
            Phase::Unknown
        );
        assert_eq!(
            Authority::at(Some(&cal), at.timestamp_millis() + 86400001).phase,
            Phase::Unknown
        );
        assert_eq!(
            Authority::at(None, at.timestamp_millis()).phase,
            Phase::Unknown
        );
        assert!(cal.closed_m1(base, base + 60000, at.timestamp_millis()));
        assert!(!cal.closed_m1(base + 600000, base + 660000, at.timestamp_millis()));
        assert!(!cal.closed_m1(base, base + 60000, at.timestamp_millis() + 86400001));
        let j = Journal::new(
            "authority-cache-fixture".into(),
            broker_finam::ShadowInstrument::Imoexf,
        );
        let r = crate::recovery::Recovery::default();
        let mut wait = Wait::default();
        let old = Authority::at(Some(&cal), at.timestamp_millis());
        wait.emit(&j, 60, 1, None, old.clone(), &r, 1).unwrap();
        let mut refreshed = old.clone();
        refreshed.received_at_ms = old.received_at_ms.map(|v| v + 900000);
        refreshed.valid_until_ms = old.valid_until_ms.map(|v| v + 900000);
        wait.emit(&j, 60, 1, None, refreshed.clone(), &r, 1)
            .unwrap();
        wait.emit(&j, 60, 1, None, refreshed.clone(), &r, 1)
            .unwrap();
        assert_eq!(j.fixture_lines().len(), 2);
        wait.emit(&j, 60, 1, None, refreshed.clone(), &r, 2)
            .unwrap();
        assert_eq!(j.fixture_lines().len(), 3);
        assert_eq!(
            j.fixture_lines()[2]["details"]["availability"]["authority"]["valid_until_ms"],
            refreshed.valid_until_ms.unwrap()
        );
    }
}
