use std::time::Duration;

use tokio::net::TcpStream;
use tokio::sync::Semaphore;
use std::sync::Arc;

/// Scans `<prefix>.1`..`<prefix>.254` on TCP port `port` (e.g. `10.0.55`, 22) for reachable SSH hosts.
pub async fn scan_subnet_ssh(prefix: &str, port: u16) -> Vec<String> {
    let sem = Arc::new(Semaphore::new(32));
    let mut tasks = Vec::with_capacity(254);
    for last in 1u8..=254u8 {
        let ip = format!("{prefix}.{last}");
        let permit = Arc::clone(&sem);
        tasks.push(tokio::spawn(async move {
            let Ok(_p) = permit.acquire().await else {
                return None;
            };
            let res = tokio::time::timeout(
                Duration::from_millis(300),
                TcpStream::connect((ip.as_str(), port)),
            )
            .await;
            matches!(res, Ok(Ok(_))).then_some(ip)
        }));
    }
    let mut found = Vec::new();
    for task in tasks {
        if let Ok(Some(ip)) = task.await {
            found.push(ip);
        }
    }
    found
}
