use serde::{Deserialize, Serialize};
use std::{
    net::IpAddr,
    time::{Duration, Instant},
};

#[derive(Clone, Copy, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum Method {
    Dns,
    Icmp,
    Tcp,
    Https,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Plan {
    pub strategies: Vec<String>,
    hosts: Vec<String>,
    methods: Vec<Method>,
    timeout: u64,
}

#[derive(Serialize, Clone)]
pub struct ResultRow {
    host: String,
    method: Method,
    outcome: &'static str,
    milliseconds: u64,
    status: Option<u16>,
}

impl Plan {
    pub fn valid(&self) -> bool {
        !self.strategies.is_empty()
            && self.strategies.len() <= 64
            && self.hosts.len() <= 264
            && !self.hosts.is_empty()
            && !self.methods.is_empty()
            && self.methods.len() <= 4
            && (50..=30000).contains(&self.timeout)
            && self.hosts.iter().all(|host| {
                host.parse::<IpAddr>().is_ok()
                    || (host.len() <= 253
                        && host.split('.').all(|label| {
                            !label.is_empty()
                                && label.len() <= 63
                                && label.as_bytes()[0].is_ascii_alphanumeric()
                                && label.as_bytes()[label.len() - 1].is_ascii_alphanumeric()
                                && label
                                    .bytes()
                                    .all(|c| c.is_ascii_alphanumeric() || c == b'-')
                        }))
            })
    }

    pub fn run(&self, cancelled: impl Fn() -> bool) -> Vec<ResultRow> {
        let _ = rustls::crypto::ring::default_provider().install_default();
        tauri::async_runtime::block_on(async {
            let client = reqwest::Client::builder()
                .no_proxy()
                .redirect(reqwest::redirect::Policy::none())
                .build()
                .ok();
            let timeout = Duration::from_millis(self.timeout);
            let limit = std::sync::Arc::new(tokio::sync::Semaphore::new(16));
            let mut tasks = tokio::task::JoinSet::new();
            for host in &self.hosts {
                for &method in &self.methods {
                    let host = host.clone();
                    let client = client.clone();
                    let limit = limit.clone();
                    tasks.spawn(async move {
                        let _permit = limit.acquire_owned().await.expect("semaphore stays open");
                        let start = Instant::now();
                        let result =
                            tokio::time::timeout(timeout, probe(client, &host, method, timeout))
                                .await;
                        let (outcome, status) = match result {
                            Ok(Some(status)) => ("ok", status),
                            Ok(None) => ("failed", None),
                            Err(_) => ("timeout", None),
                        };
                        ResultRow {
                            host,
                            method,
                            outcome,
                            status,
                            milliseconds: start.elapsed().as_millis() as u64,
                        }
                    });
                }
            }
            let mut rows = Vec::new();
            while !cancelled() {
                match tokio::time::timeout(Duration::from_millis(100), tasks.join_next()).await {
                    Ok(Some(Ok(row))) => rows.push(row),
                    Ok(None) => break,
                    _ => {}
                }
            }
            rows.sort_by(|a, b| (&a.host, a.method as u8).cmp(&(&b.host, b.method as u8)));
            rows
        })
    }
}

fn icmp_echo(address: IpAddr, timeout: Duration) -> bool {
    use std::ptr::null;
    use windows_sys::Win32::{
        Foundation::INVALID_HANDLE_VALUE,
        NetworkManagement::IpHelper::*,
        Networking::WinSock::{AF_INET6, IN6_ADDR, IN6_ADDR_0, SOCKADDR_IN6},
    };
    let message = [0u8; 32];
    let mut buffer = [0u64; 32];
    let length = size_of_val(&buffer) as u32;
    let timeout = timeout.as_millis() as u32;
    // The aligned buffer holds the response header, payload and ICMP error data.
    unsafe {
        let handle = match address {
            IpAddr::V4(_) => IcmpCreateFile(),
            IpAddr::V6(_) => Icmp6CreateFile(),
        };
        if handle == INVALID_HANDLE_VALUE {
            return false;
        }
        let reply = buffer.as_mut_ptr().cast();
        let ok = match address {
            IpAddr::V4(ip) => {
                let count = IcmpSendEcho(
                    handle,
                    u32::from_ne_bytes(ip.octets()),
                    message.as_ptr().cast(),
                    message.len() as u16,
                    null(),
                    reply,
                    length,
                    timeout,
                );
                count != 0 && (*buffer.as_ptr().cast::<ICMP_ECHO_REPLY>()).Status == IP_SUCCESS
            }
            IpAddr::V6(ip) => {
                let source = SOCKADDR_IN6 {
                    sin6_family: AF_INET6,
                    ..Default::default()
                };
                let destination = SOCKADDR_IN6 {
                    sin6_family: AF_INET6,
                    sin6_addr: IN6_ADDR {
                        u: IN6_ADDR_0 { Byte: ip.octets() },
                    },
                    ..Default::default()
                };
                let count = Icmp6SendEcho2(
                    handle,
                    std::ptr::null_mut(),
                    None,
                    null(),
                    &source,
                    &destination,
                    message.as_ptr().cast(),
                    message.len() as u16,
                    null(),
                    reply,
                    length,
                    timeout,
                );
                count != 0 && (*buffer.as_ptr().cast::<ICMPV6_ECHO_REPLY_LH>()).Status == IP_SUCCESS
            }
        };
        IcmpCloseHandle(handle);
        ok
    }
}

async fn probe(
    client: Option<reqwest::Client>,
    host: &str,
    method: Method,
    timeout: Duration,
) -> Option<Option<u16>> {
    match method {
        Method::Dns => tokio::net::lookup_host((host, 443))
            .await
            .ok()?
            .next()
            .map(|_| None),
        Method::Tcp => tokio::net::TcpStream::connect((host, 443))
            .await
            .ok()
            .map(|_| None),
        Method::Https => {
            let authority = if host.parse::<std::net::Ipv6Addr>().is_ok() {
                format!("[{host}]")
            } else {
                host.into()
            };
            // A response, including a 4xx, confirms DNS, TCP, TLS and HTTP reachability.
            Some(Some(
                client?
                    .get(format!("https://{authority}/"))
                    .send()
                    .await
                    .ok()?
                    .status()
                    .as_u16(),
            ))
        }
        Method::Icmp => {
            let address = tokio::net::lookup_host((host, 0)).await.ok()?.next()?.ip();
            tokio::task::spawn_blocking(move || icmp_echo(address, timeout))
                .await
                .ok()?
                .then_some(None)
        }
    }
}
