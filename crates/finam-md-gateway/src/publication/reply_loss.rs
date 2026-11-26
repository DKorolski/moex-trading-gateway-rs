//! Real Redis committed append with the TCP reply intentionally discarded.
use super::*;
use std::{
    io,
    pin::Pin,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    net::{tcp::OwnedReadHalf, TcpListener, TcpStream},
    task::{JoinHandle, JoinSet},
};

fn frame(
    reader: &mut BufReader<OwnedReadHalf>,
    depth: u32,
) -> Pin<Box<dyn std::future::Future<Output = io::Result<Vec<u8>>> + Send + '_>> {
    Box::pin(async move {
        if depth > 32 {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let mut raw = Vec::new();
        reader.read_until(b'\n', &mut raw).await?;
        if raw.len() < 3 || raw.len() > 8192 || !raw.ends_with(b"\r\n") {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        let number = || {
            std::str::from_utf8(&raw[1..raw.len() - 2])
                .ok()
                .and_then(|s| s.parse::<i64>().ok())
                .ok_or_else(|| io::Error::from(io::ErrorKind::InvalidData))
        };
        match raw[0] {
            b'$' => {
                let n = number()?;
                if !(-1..=1048576).contains(&n) {
                    return Err(io::ErrorKind::InvalidData.into());
                }
                if n >= 0 {
                    let mut body = vec![0; n as usize + 2];
                    reader.read_exact(&mut body).await?;
                    if !body.ends_with(b"\r\n") {
                        return Err(io::ErrorKind::InvalidData.into());
                    }
                    raw.extend(body);
                }
            }
            b'*' => {
                let n = number()?;
                if !(-1..=1024).contains(&n) {
                    return Err(io::ErrorKind::InvalidData.into());
                }
                for _ in 0..n {
                    raw.extend(frame(reader, depth + 1).await?);
                }
            }
            b'+' | b'-' | b':' => {}
            _ => return Err(io::ErrorKind::InvalidData.into()),
        }
        Ok(raw)
    })
}
struct Proxy(JoinHandle<()>);
impl Drop for Proxy {
    fn drop(&mut self) {
        self.0.abort();
    }
}

#[tokio::test]
#[ignore = "requires a disposable local Redis, never operational Redis"]
async fn real_redis_committed_append_reply_loss_is_exactly_once() {
    let url = std::env::var("FINAM_MD_TEST_REDIS_URL").expect("explicit disposable Redis");
    let info = redis::Client::open(url.as_str())
        .unwrap()
        .get_connection_info()
        .clone();
    assert!((1..=15).contains(&info.redis.db));
    let redis::ConnectionAddr::Tcp(host, port) = info.addr else {
        panic!("TCP fixture only")
    };
    assert_eq!(host, "127.0.0.1");
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let proxy_url = format!(
        "redis://127.0.0.1:{}/{}",
        listener.local_addr().unwrap().port(),
        info.redis.db
    );
    let dropped = Arc::new(AtomicBool::new(false));
    let flag = dropped.clone();
    let _proxy = Proxy(tokio::spawn(async move {
        let mut peers = JoinSet::new();
        loop {
            tokio::select! {
                r=listener.accept()=>{
                    let (client,_)=r.unwrap();let flag=flag.clone();let host=host.clone();
                    peers.spawn(async move {
                        let server=TcpStream::connect((host.as_str(),port)).await.unwrap();
                        let (mut cr,mut cw)=client.into_split();let (sr,mut sw)=server.into_split();
                        let mut sr=BufReader::new(sr);
                        tokio::select!{
                            _=tokio::io::copy(&mut cr,&mut sw)=>{},
                            _=async {
                                while let Ok(reply)=frame(&mut sr,0).await {
                                    if reply==b"*1\r\n$8\r\nAPPENDED\r\n"&&!flag.swap(true,Ordering::SeqCst){return}
                                    if cw.write_all(&reply).await.is_err(){return}
                                }
                            }=>{},
                        }
                    });
                },
                _=peers.join_next(),if !peers.is_empty()=>{},
            }
        }
    }));
    let prefix = format!("finam_md_v1:lost-reply-fixture-{}", std::process::id());
    let i = ShadowInstrument::Imoexf;
    let proxy = Publisher::connect(&proxy_url, &prefix, i).await.unwrap();
    let record = super::tests::record();
    assert_eq!(
        proxy.publish_confirmed(&record).await.err(),
        Some(Error::RedisUnavailable)
    );
    assert!(
        dropped.load(Ordering::SeqCst),
        "reply was not actually discarded"
    );
    let recovered = Publisher::connect(&url, &prefix, i).await.unwrap();
    assert_eq!(recovered.checkpoint().await.unwrap().unwrap(), record);
    let before_readback = chrono::Utc::now().timestamp_millis();
    let receipt = recovered.publish_confirmed(&record).await.unwrap();
    assert_eq!(receipt.outcome, Published::ExactDuplicate);
    assert!(receipt.confirmed_at_ms.unwrap() >= before_readback);
    assert!(receipt.confirmed_at_ms.unwrap() >= record.candidate_at_ms);
    assert_eq!(recovered.checkpoint().await.unwrap().unwrap(), record);
    let mut conn = redis::Client::open(url.as_str())
        .unwrap()
        .get_multiplexed_async_connection()
        .await
        .unwrap();
    let len: usize = redis::cmd("XLEN")
        .arg(format!("{prefix}:imoexf:m1"))
        .query_async(&mut conn)
        .await
        .unwrap();
    assert_eq!(len, 1);
    // Wrong stored type is integrity, not a transport timeout/reconnect loop.
    let bad_prefix = format!("{prefix}-wrongtype");
    let _: () = redis::cmd("SET")
        .arg(format!("{bad_prefix}:imoexf:m1"))
        .arg("corrupt-fixture-type")
        .query_async(&mut conn)
        .await
        .unwrap();
    let bad = Publisher::connect(&url, &bad_prefix, i).await.unwrap();
    assert_eq!(
        bad.checkpoint().await.err(),
        Some(Error::CanonicalIntegrity)
    );
    println!("REDIS_REPLY_LOSS_FIXTURE_PASS actual_committed_reply_dropped=true retained_exact_record=true redis_rows=1 finam=false");
}
