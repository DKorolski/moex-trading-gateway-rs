//! Closed, bounded transport evidence BEFORE tungstenite's error is consumed.
//! No URL/headers/body/close reason/Error Display/source strings are serialized.
use super::*;
use serde::Serialize;
use tokio_tungstenite::tungstenite::{protocol::frame::coding::CloseCode, Error as W};

#[derive(Debug, Clone, Copy, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Stage {
    Connect,
    Read,
    WriteSubscribe,
    WritePing,
    WriteFlush,
    Close,
    Handshake,
    Pong,
}
#[derive(Debug, Clone, Copy, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Category {
    Io,
    HttpUpgrade,
    Tls,
    Protocol,
    ResetWithoutClose,
    ConnectionClosed,
    EndOfStream,
    CloseFrame,
    Capacity,
    Utf8,
    WriteBufferFull,
    Deadline,
    MissingPong,
    Unknown,
}
#[derive(Debug, Clone, Copy, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum IoKind {
    Refused,
    Reset,
    Aborted,
    TimedOut,
    NotConnected,
    UnexpectedEof,
    PermissionDenied,
    InvalidData,
    Other,
}
#[derive(Debug, Clone, Serialize)]
pub struct Diagnostic {
    pub stage: Stage,
    pub category: Category,
    pub io_kind: Option<IoKind>,
    pub raw_os_error: Option<i32>,
    pub http_status: Option<u16>,
    pub close_code: Option<u16>,
    pub connection_auth_generation: u64,
    pub shared_auth_generation: u64,
    pub retryable: bool,
}
pub(super) struct Context<'a> {
    j: &'a Journal,
    upstream: &'a Upstream,
    grant: &'a crate::auth::Grant,
    generation: u64,
}
impl<'a> Context<'a> {
    pub fn new(
        j: &'a Journal,
        upstream: &'a Upstream,
        grant: &'a crate::auth::Grant,
        generation: u64,
    ) -> Self {
        Self {
            j,
            upstream,
            grant,
            generation,
        }
    }
    fn base(&self, stage: Stage, category: Category) -> Diagnostic {
        Diagnostic {
            stage,
            category,
            io_kind: None,
            raw_os_error: None,
            http_status: None,
            close_code: None,
            connection_auth_generation: self.grant.generation,
            shared_auth_generation: self.upstream.auth_generation(),
            retryable: false,
        }
    }
    fn emit(&self, mut d: Diagnostic, error: Error) -> Error {
        d.retryable = error.retryable();
        self.j
            .emit_bounded(
                Event::WsTransportRejected,
                self.generation,
                Details {
                    auth_generation: Some(self.grant.generation),
                    shared_auth_generation: Some(self.upstream.auth_generation()),
                    reason: Some(error),
                    ws_transport: Some(d),
                    ..Default::default()
                },
            )
            .err()
            .unwrap_or(error)
    }
    pub fn socket(&self, stage: Stage, error: W) -> Error {
        let category = match &error {
            W::Io(_) => Category::Io,
            W::Http(_) => Category::HttpUpgrade,
            W::Tls(_) => Category::Tls,
            W::Protocol(
                tokio_tungstenite::tungstenite::error::ProtocolError::ResetWithoutClosingHandshake,
            ) => Category::ResetWithoutClose,
            W::Protocol(_) => Category::Protocol,
            W::ConnectionClosed | W::AlreadyClosed => Category::ConnectionClosed,
            W::Capacity(_) => Category::Capacity,
            W::Utf8 => Category::Utf8,
            W::WriteBufferFull(_) => Category::WriteBufferFull,
            _ => Category::Unknown,
        };
        let mut d = self.base(stage, category);
        if let W::Io(e) = &error {
            d.io_kind = Some(match e.kind() {
                std::io::ErrorKind::ConnectionRefused => IoKind::Refused,
                std::io::ErrorKind::ConnectionReset => IoKind::Reset,
                std::io::ErrorKind::ConnectionAborted => IoKind::Aborted,
                std::io::ErrorKind::TimedOut => IoKind::TimedOut,
                std::io::ErrorKind::NotConnected => IoKind::NotConnected,
                std::io::ErrorKind::UnexpectedEof => IoKind::UnexpectedEof,
                std::io::ErrorKind::PermissionDenied => IoKind::PermissionDenied,
                std::io::ErrorKind::InvalidData => IoKind::InvalidData,
                _ => IoKind::Other,
            });
            d.raw_os_error = e.raw_os_error();
        }
        if let W::Http(response) = &error {
            d.http_status = Some(response.status().as_u16());
        }
        self.emit(d, socket_error(error))
    }
    pub fn deadline(&self, stage: Stage) -> Error {
        self.emit(
            self.base(stage, Category::Deadline),
            if matches!(stage, Stage::Handshake) {
                Error::SubscribeTimeout
            } else {
                Error::UpstreamUnavailable
            },
        )
    }
    pub fn pong_timeout(&self) -> Error {
        self.emit(
            self.base(Stage::Pong, Category::MissingPong),
            Error::Heartbeat,
        )
    }
    pub fn eof(&self) -> Error {
        self.emit(
            self.base(Stage::Read, Category::EndOfStream),
            Error::UpstreamUnavailable,
        )
    }
    pub fn close(&self, code: Option<CloseCode>) -> Error {
        let mut d = self.base(Stage::Close, Category::CloseFrame);
        d.close_code = code.map(u16::from);
        self.emit(d, close_error(code))
    }
    pub async fn write(
        &self,
        stage: Stage,
        work: impl std::future::Future<Output = std::result::Result<(), W>>,
    ) -> Result<()> {
        tokio::time::timeout(Duration::from_secs(2), work)
            .await
            .map_err(|_| self.deadline(stage))?
            .map_err(|e| self.socket(stage, e))
    }
    pub fn connected(
        &self,
        result: std::result::Result<std::result::Result<Socket, W>, tokio::time::error::Elapsed>,
    ) -> Result<Socket> {
        result
            .map_err(|_| self.deadline(Stage::Connect))?
            .map_err(|e| self.socket(Stage::Connect, e))
    }
}
