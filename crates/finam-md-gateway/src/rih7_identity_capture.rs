//! One-shot private output, standalone diagnostic feature only.
use crate::{auth, digest, protocol};
use broker_finam::{AccessToken, TokenDetailsResponse};
use chrono::{DateTime, FixedOffset, NaiveDate, Utc};
use reqwest::{Client, Method, Url};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    net::{Ipv4Addr, SocketAddr},
    time::{Duration, Instant},
};

const HOST: &str = "api.finam.ru";
const VENUE: &str = "RIH7@RTSX";
const ASSET: &str = "/v1/assets/RIH7@RTSX";
const SCHEDULE: &str = "/v1/assets/RIH7@RTSX/schedule";
const BEGIN: i64 = 1797195600000;
const END: i64 = BEGIN + 86400000;
const MAX_REPLY: usize = 65536;
type Hold = &'static str;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Inputs {
    tunnel_port: Option<u16>,
    account: String,
    separate_readonly_secret: String,
    lease_consumed: bool,
}

#[derive(Serialize, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
enum Stage {
    Issuance,
    TokenDetails,
    Asset,
    Schedule,
}
impl Stage {
    fn route(self) -> (&'static str, Method, &'static [&'static str]) {
        match self {
            Self::Issuance => ("/v1/sessions", Method::POST, &[]),
            Self::TokenDetails => ("/v1/sessions/details", Method::POST, &[]),
            Self::Asset => (ASSET, Method::GET, &["account_id"]),
            Self::Schedule => (SCHEDULE, Method::GET, &[]),
        }
    }
}
#[derive(Serialize)]
struct Receipt {
    stage: Stage,
    method: String,
    route: &'static str,
    query_keys: &'static [&'static str],
    requested_at_ms: i64,
    received_at_ms: Option<i64>,
    http_status: Option<u16>,
    transport_complete: bool,
    body_bytes: Option<usize>,
    body_sha256: Option<String>,
}

struct Guard {
    start_wall: i64,
    mono: Instant,
    last_wall: i64,
}
impl Guard {
    fn start() -> Result<Self, Hold> {
        let wall = Utc::now().timestamp_millis();
        need((BEGIN..END).contains(&wall), "NOT_AUTHORIZED_DATE_MSK")?;
        Ok(Self {
            start_wall: wall,
            mono: Instant::now(),
            last_wall: wall,
        })
    }
    fn time(&mut self, to_dispatch: bool) -> Result<i64, Hold> {
        let wall = Utc::now().timestamp_millis();
        let elapsed = self.mono.elapsed().as_millis() as i64;
        need(
            wall >= self.last_wall && (wall - self.start_wall - elapsed).abs() <= 1500,
            "CLOCK_BINDING",
        )?;
        need(
            elapsed < 28000 && (BEGIN..END).contains(&wall),
            "TIME_BOUND",
        )?;
        if to_dispatch {
            need(wall < END - 6000, "NO_REQUEST_NEAR_CUTOFF")?;
        }
        self.last_wall = wall;
        Ok(wall)
    }
}
fn need(ok: bool, code: Hold) -> Result<(), Hold> {
    if ok {
        Ok(())
    } else {
        Err(code)
    }
}
fn parse(raw: &[u8]) -> Result<Value, Hold> {
    protocol::strict::parse(std::str::from_utf8(raw).map_err(|_| "MALFORMED_UTF8")?)
        .map_err(|_| "STRICT_JSON")
}
fn identity(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 80
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
}
fn jwt(s: &str) -> bool {
    s.len() <= 8192
        && s.split('.').count() == 3
        && s.split('.').all(|p| {
            !p.is_empty()
                && p.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b))
        })
}
fn client(port: Option<u16>) -> Result<Client, Hold> {
    let c = Client::builder()
        .https_only(true)
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .retry(reqwest::retry::never())
        .http1_only()
        .pool_max_idle_per_host(0)
        .connect_timeout(Duration::from_secs(3))
        .timeout(Duration::from_secs(5));
    let c = if let Some(port) = port {
        need(port > 1024, "LOOPBACK_PORT")?;
        c.resolve(HOST, SocketAddr::from((Ipv4Addr::LOCALHOST, port)))
    } else {
        // The authorized VPS service uses its own DNS/network and verifies the
        // same real FINAM TLS origin. No local relay or alternate URL.
        c
    };
    c.build().map_err(|_| "CLIENT_INIT")
}

async fn request(
    g: &mut Guard,
    c: &Client,
    stage: Stage,
    account: &str,
    value: &str,
    receipts: &mut Vec<Receipt>,
) -> Result<Vec<u8>, Hold> {
    let expected = [
        Stage::Issuance,
        Stage::TokenDetails,
        Stage::Asset,
        Stage::Schedule,
    ];
    need(
        expected.get(receipts.len()) == Some(&stage),
        "NO_REPEAT_OR_WRONG_STAGE",
    )?;
    let (path, method, query_keys) = stage.route();
    let mut url = Url::parse(&format!("https://{HOST}{path}")).map_err(|_| "FIXED_URL")?;
    if stage == Stage::Asset {
        url.query_pairs_mut().append_pair("account_id", account);
    }
    let mut r = Receipt {
        stage,
        method: method.to_string(),
        route: path,
        query_keys,
        requested_at_ms: g.time(true)?,
        received_at_ms: None,
        http_status: None,
        transport_complete: false,
        body_bytes: None,
        body_sha256: None,
    };
    let result = async {
        let mut builder = c.request(method, url).header("Accept-Encoding", "identity");
        builder = match stage {
            Stage::Issuance => builder.json(&json!({"secret":value})),
            Stage::TokenDetails => builder.json(&json!({"token":value})),
            Stage::Asset | Stage::Schedule => builder.header("Authorization", value),
        };
        let mut response = builder.send().await.map_err(|_| "HTTP_TRANSPORT")?;
        r.http_status = Some(response.status().as_u16());
        let expected = response.content_length();
        need(
            expected.is_none_or(|n| n <= MAX_REPLY as u64),
            "RESPONSE_TOO_LARGE",
        )?;
        need(
            response
                .headers()
                .get("content-encoding")
                .is_none_or(|h| h.as_bytes() == b"identity"),
            "UNEXPECTED_ENCODING",
        )?;
        let mut b = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(|_| "RESPONSE_INCOMPLETE")? {
            need(b.len() + chunk.len() <= MAX_REPLY, "RESPONSE_TOO_LARGE")?;
            b.extend_from_slice(&chunk);
        }
        need(
            expected.is_none_or(|n| n == b.len() as u64),
            "RESPONSE_INCOMPLETE",
        )?;
        let received = g.time(false)?;
        r.received_at_ms = Some(received);
        r.transport_complete = true;
        r.body_bytes = Some(b.len());
        r.body_sha256 = Some(digest(&b));
        need(received - r.requested_at_ms <= 5000, "REQUEST_TIME_BOUND")?;
        need(r.http_status == Some(200), "HTTP_REJECTED_NO_RETRY")?;
        Ok(b)
    }
    .await;
    receipts.push(r);
    result
}

fn msk_date(v: &Value) -> Result<NaiveDate, Hold> {
    let tz = FixedOffset::east_opt(10800).ok_or("MSK_OFFSET")?;
    let raw = v.as_str().ok_or("EXPIRY_FIELD")?;
    DateTime::parse_from_rfc3339(raw)
        .map(|d| d.with_timezone(&tz).date_naive())
        .map_err(|_| "EXPIRY_FORMAT")
}

fn positive(v: &Value) -> Result<Decimal, Hold> {
    let s = v
        .as_str()
        .or_else(|| {
            v.as_object()
                .filter(|o| o.len() == 1)?
                .get("value")?
                .as_str()
        })
        .ok_or("DECIMAL_FIELD")?;
    need(
        !s.is_empty()
            && s.len() <= 28
            && s.as_bytes()[0].is_ascii_digit()
            && s.as_bytes()[s.len() - 1].is_ascii_digit()
            && s.bytes().all(|b| b.is_ascii_digit() || b == b'.'),
        "DECIMAL_FORMAT",
    )?;
    let d: Decimal = s.parse().map_err(|_| "DECIMAL_FORMAT")?;
    need(d > Decimal::ZERO && d.scale() <= 9, "DECIMAL_RANGE")?;
    Ok(d)
}

fn project_asset(raw: &[u8]) -> Result<Value, Hold> {
    let a = parse(raw)?;
    for (field, expected) in [
        ("ticker", "RIH7"),
        ("mic", "RTSX"),
        ("board", "FUT"),
        ("name", "RTS-3.27"),
        ("type", "FUTURES"),
    ] {
        need(a[field].as_str() == Some(expected), "ASSET_BINDING")?;
    }
    need(
        a.get("symbol").is_none_or(|s| s.as_str() == Some(VENUE)),
        "ASSET_SYMBOL",
    )?;
    let id = a["id"].as_str().ok_or("ASSET_ID")?;
    need(
        !id.is_empty()
            && id.len() <= 18
            && !id.starts_with('0')
            && id.bytes().all(|b| b.is_ascii_digit())
            && !["4631091", "3447194", "5436517"].contains(&id),
        "ASSET_ID",
    )?;
    let decimals = a["decimals"]
        .as_u64()
        .filter(|n| *n <= 9)
        .ok_or("TICK_SCALE")? as u32;
    let step = positive(&a["min_step"])?;
    need(step.fract() == Decimal::ZERO, "TICK_SCALE")?;
    let tick = (step / Decimal::new(10_i64.pow(decimals), 0)).normalize();
    let f = &a["future_details"];
    let expiry = msk_date(&f["expiration_date"])?;
    need(
        expiry == NaiveDate::from_ymd_opt(2027, 3, 18).unwrap(),
        "ASSET_EXPIRY",
    )?;
    if let Some(declared) = a.get("expiration_date").filter(|d| !d.is_null()) {
        need(
            declared["year"].as_u64() == Some(2027)
                && declared["month"].as_u64() == Some(3)
                && declared["day"].as_u64() == Some(18),
            "EXPIRY_DISAGREEMENT",
        )?;
    }
    if let Some(last) = f.get("last_trade_date").filter(|d| !d.is_null()) {
        need(msk_date(last)? == expiry, "LAST_TRADE_DISAGREEMENT")?;
    }
    let lot = positive(&a["lot_size"])?;
    let size = positive(&f["contract_size"])?;
    Ok(
        json!({"asset_id":id,"venue":VENUE,"name":"RTS-3.27","price_tick":tick.to_string(),"decimals":decimals,
              "asset_lot_size":lot.to_string(),"contract_size":size.to_string(),"expiry_msk":expiry.to_string(),
              "contract_expiration_wire":f["expiration_date"]}),
    )
}

fn schedule_header(raw: &[u8]) -> Result<usize, Hold> {
    let s = parse(raw)?;
    need(s["symbol"].as_str() == Some(VENUE), "SCHEDULE_SYMBOL")?;
    let rows = s["sessions"]
        .as_array()
        .filter(|a| !a.is_empty() && a.len() <= 512)
        .ok_or("SCHEDULE_SHAPE")?;
    Ok(rows.len())
}

fn admit_schedule(raw: &[u8], r: &Receipt, now: i64) -> Result<Vec<(i64, i64, u8)>, Hold> {
    let raw_string = std::str::from_utf8(raw).map_err(|_| "MALFORMED_UTF8")?;
    let snap = broker_finam::PrimaryScheduleSnapshotV1 {
        endpoint: format!("https://{HOST}{SCHEDULE}"),
        symbol: VENUE.into(),
        requested_at: DateTime::from_timestamp_millis(r.requested_at_ms).ok_or("SCHEDULE_CLOCK")?,
        received_at: DateTime::from_timestamp_millis(r.received_at_ms.ok_or("SCHEDULE_CLOCK")?)
            .ok_or("SCHEDULE_CLOCK")?,
        status: r.http_status.ok_or("SCHEDULE_STATUS")?,
        transport_complete: r.transport_complete,
        declared_body_bytes: None,
        response_sha256: r.body_sha256.clone().ok_or("SCHEDULE_HASH")?,
        raw_body: raw_string.into(),
    };
    crate::m10::calendar::check_rih7_schedule(&snap, now).map_err(|_| "RUST_CALENDAR_ADMISSION")
}

pub async fn capture(input: &mut [u8]) -> Value {
    let mut receipts = Vec::with_capacity(4);
    let mut asset = None;
    let mut schedule = None;
    let mut projection = None;
    let mut count = None;
    let mut windows = None;
    let mut verified_expiry = None;
    let data = serde_json::from_slice::<Inputs>(input);
    input.fill(0);
    let task = async {
        let mut guard = Guard::start()?;
        let i = data.map_err(|_| "PRIVATE_INPUT")?;
        need(i.lease_consumed && identity(&i.account), "OPERATOR_SCOPE")?;
        let key = i.separate_readonly_secret;
        need(
            !key.is_empty() && key.len() <= 4096 && key.bytes().all(|b| b.is_ascii_graphic()),
            "KEY_FORMAT",
        )?;
        let client = client(i.tunnel_port)?;
        let mut issued = request(
            &mut guard,
            &client,
            Stage::Issuance,
            &i.account,
            &key,
            &mut receipts,
        )
        .await?;
        drop(key);
        let v = parse(&issued);
        issued.fill(0);
        let token = v?
            .get("token")
            .and_then(Value::as_str)
            .filter(|s| jwt(s))
            .ok_or("ISSUANCE_MISSING_JWT")?
            .to_owned();
        let mut raw_details = request(
            &mut guard,
            &client,
            Stage::TokenDetails,
            &i.account,
            &token,
            &mut receipts,
        )
        .await?;
        let validated_json = parse(&raw_details);
        raw_details.fill(0);
        let details: TokenDetailsResponse =
            serde_json::from_value(validated_json?).map_err(|_| "TOKEN_DETAILS_SCHEMA")?;
        let auth_time = guard.time(false)?;
        // Same function and exact predicates as the pinned production source.
        let grant = auth::validate(
            AccessToken::new(token),
            &details,
            &i.account,
            auth_time,
            tokio::time::Instant::now(),
            1,
        )
        .map_err(|e| {
            if e == crate::Error::AuthLifetime {
                "AUTH_LIFETIME"
            } else {
                "AUTH_BINDING"
            }
        })?;
        verified_expiry = Some(grant.expires_at_ms);
        for stage in [Stage::Asset, Stage::Schedule] {
            need(
                grant.expires_at_ms - guard.time(false)? > 120000,
                "INSUFFICIENT_VALIDATED_LIFETIME",
            )?;
            let raw = request(
                &mut guard,
                &client,
                stage,
                &i.account,
                grant.token.as_str(),
                &mut receipts,
            )
            .await?;
            if stage == Stage::Asset {
                asset = Some(raw);
                projection = Some(project_asset(asset.as_deref().ok_or("ASSET_WIRE")?)?);
            } else {
                schedule = Some(raw);
                count = Some(schedule_header(
                    schedule.as_deref().ok_or("SCHEDULE_WIRE")?,
                )?);
                windows = Some(admit_schedule(
                    schedule.as_deref().ok_or("SCHEDULE_WIRE")?,
                    receipts.last().ok_or("SCHEDULE_RECEIPT")?,
                    guard.time(false)?,
                )?);
            }
        }
        Ok::<(), Hold>(())
    }
    .await;
    json!({"public":{"schema":"finam.rih7.identity-capture.v1",
        "status":if task.is_ok() {"IDENTITY_CAPTURED_RUST_CALENDAR_RULES_PASS"}else{"HOLD_NO_REPEAT"},
        "reason":task.err(),"receipts":receipts,"verified_expiry_ms":verified_expiry,
        "auth_binding_validated":verified_expiry.is_some(),"asset_projection":projection,
        "schedule_intervals":count,"normalized_schedule_windows":windows,
        "orders":false,"ws":false,"bars":false,"redis_writes":0,"lifecycle":0},
        "private":{"asset_raw":asset,"schedule_raw":schedule}})
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn four_exact_routes_and_moscow_day() {
        assert_eq!(
            Utc.timestamp_millis_opt(BEGIN).unwrap().to_rfc3339(),
            "2026-12-13T21:00:00+00:00"
        );
        assert_eq!(
            Utc.timestamp_millis_opt(END).unwrap().to_rfc3339(),
            "2026-12-14T21:00:00+00:00"
        );
        assert_eq!(Stage::Issuance.route().1, Method::POST);
        assert_eq!(Stage::TokenDetails.route().0, "/v1/sessions/details");
        assert_eq!(
            Stage::Asset.route(),
            (ASSET, Method::GET, &["account_id"][..])
        );
        assert_eq!(Stage::Schedule.route(), (SCHEDULE, Method::GET, &[][..]));
    }
    #[test]
    fn wrong_contract_rejected_and_tick_is_scaled_integer() {
        let mut x = json!({"id":"999999999999999991","ticker":"RIH7","mic":"RTSX","board":"FUT","name":"RTS-3.27","type":"FUTURES","decimals":1,
            "min_step":"25","lot_size":{"value":"1"},
            "future_details":{"contract_size":{"value":"1"},"expiration_date":"2027-03-17T21:00:00Z"}});
        assert_eq!(
            project_asset(&serde_json::to_vec(&x).unwrap()).unwrap()["price_tick"],
            "2.5"
        );
        x["id"] = json!("5436517");
        assert_eq!(
            project_asset(&serde_json::to_vec(&x).unwrap()).unwrap_err(),
            "ASSET_ID"
        );
        assert!(schedule_header(br#"{"symbol":"RIZ6@RTSX","sessions":[{}]}"#).is_err());
    }
    #[test]
    fn captured_schedule_uses_real_calendar_overlap_and_freshness_rules() {
        let r = |b: &[u8]| Receipt {
            stage: Stage::Schedule,
            method: "GET".into(),
            route: SCHEDULE,
            query_keys: &[],
            requested_at_ms: BEGIN + 1000,
            received_at_ms: Some(BEGIN + 1200),
            http_status: Some(200),
            transport_complete: true,
            body_bytes: Some(b.len()),
            body_sha256: Some(digest(b)),
        };
        let mut s = json!({"symbol":VENUE,"sessions":[{"type":"CORE_TRADING",
            "interval":{"start_time":"2026-12-14T07:00:00+03:00","end_time":"2026-12-14T19:00:00+03:00"}}]});
        let body = serde_json::to_vec(&s).unwrap();
        assert_eq!(
            admit_schedule(&body, &r(&body), BEGIN + 1500)
                .unwrap()
                .len(),
            1
        );
        assert!(admit_schedule(&body, &r(&body), BEGIN + 86400000 + 1500).is_err());
        s["sessions"].as_array_mut().unwrap().push(json!({"type":"CLOSED",
            "interval":{"start_time":"2026-12-14T08:00:00+03:00","end_time":"2026-12-14T09:00:00+03:00"}}));
        let conflicting = serde_json::to_vec(&s).unwrap();
        assert_eq!(
            admit_schedule(&conflicting, &r(&conflicting), BEGIN + 1500).unwrap_err(),
            "RUST_CALENDAR_ADMISSION"
        );
    }
    use chrono::TimeZone;
}
