//! End-to-end loopback benchmarks for the private OpenSSH, Samba and MinIO fixtures.
//! Report cold connect+list, 64 KiB preview and whole-operation throughput.
use hics_fm_storage::native::Browser;
use sha2::{Digest, Sha256};
use std::time::Instant;
use zeroize::Zeroizing;

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    hics_fm_storage::StoragePaths::from_environment()?.install()?;
    let port = std::env::var("HICS_BENCH_PORT")?.parse::<u16>()?;
    let scheme = std::env::args().nth(1).ok_or("scheme")?;
    let home = std::env::var("HOME")?;
    let account = std::env::var("USER").unwrap_or_default();
    let ssh = scheme == "sftp";
    let profile = std::env::var("HICS_BENCH_PROFILE").unwrap_or_else(|_| "loopback".into());
    let wan = ssh && profile == "wan";
    let (share, user, limits) = match scheme.as_str() {
        "sftp"
            if home.starts_with("/var/tmp/dpfm/")
                && std::path::Path::new(&home).join(".jump-test").is_file() =>
        {
            (
                home.trim_start_matches('/'),
                account.as_str(),
                if wan { [1800., 700., 15., 20.] } else { [600., 200., 60., 80.] },
            )
        },
        "s3" => ("fixture", "fixture", [800., 300., 20., 30.]),
        "ftp" => ("fixture", "fixture", [900., 250., 30., 40.]),
        "davs" => ("fixture", "fixture", [400., 250., 30., 40.]),
        "smb" => ("files", "nobody", [400., 150., 80., 90.]),
        _ => return Err("loopback fixtures only".into()),
    };
    let url = format!("{scheme}://127.0.0.1:{port}/{share}/budget/");
    let secret =
        Zeroizing::new(if ssh { String::new() } else { std::env::var("HICS_BENCH_SECRET")? });
    let local = tempfile::tempdir_in("/var/tmp/dpfm")?;
    let folder = format!("file://{}", local.path().display());
    let mut data = vec![0u8; 100_000_000];
    getrandom::fill(&mut data).map_err(|_| "random fixture")?;
    let digest = Sha256::digest(&data);
    std::fs::write(local.path().join("source"), data)?;
    let start = Instant::now();
    let early = std::sync::Arc::new(std::sync::OnceLock::new());
    let callback = early.clone();
    let (mut browser, view) = hics_fm_storage::native::observe_listing(
        Browser::login(&url, user.into(), secret, ssh, false),
        move |rows| {
            assert!(callback.set((start.elapsed(), rows)).is_ok(), "duplicate preliminary batch");
        },
    )
    .await?;
    let list = start.elapsed().as_secs_f64() * 1000.;
    let batch_ms = if ssh {
        let (elapsed, payload) = early.get().ok_or("missing SFTP batch")?;
        let batch: serde_json::Value = serde_json::from_str(payload)?;
        let names = batch["items"].as_array().ok_or("missing names")?;
        assert!((1..=128).contains(&names.len()));
        for row in names {
            assert!(view["items"].as_array().is_some_and(|all| {
                all.iter()
                    .any(|item| item["label"] == row["label"] && item["folder"] == row["folder"])
            }));
        }
        Some(elapsed.as_secs_f64() * 1000.)
    } else {
        None
    };
    let rows = view["items"].as_array().ok_or("no listing")?;
    assert_eq!(rows.len(), 1000);
    for (i, row) in rows.iter().enumerate() {
        assert_eq!(row["label"], format!("file-{i:04}.txt"));
    }
    let start = Instant::now();
    let preview = browser.select(0).await?;
    let first = start.elapsed().as_secs_f64() * 1000.;
    assert_eq!(preview["preview"].as_str().map(str::len), Some(65536));
    let start = Instant::now();
    let view =
        browser.create("upload", -1, &format!("{folder}/source"), "transfer.bin", None).await?;
    let write = 100. / start.elapsed().as_secs_f64();
    let index = view["items"]
        .as_array()
        .ok_or("missing listing")?
        .iter()
        .position(|v| {
            v["label"] == "transfer.bin"
                || (scheme == "ftp"
                    && v["label"].as_str().is_some_and(|s| s.ends_with("-transfer.bin")))
        })
        .ok_or("missing transfer")?;
    let saved = view["items"][index]["label"].as_str().ok_or("missing name")?;
    if scheme == "ftp" {
        let id = saved.strip_suffix("-transfer.bin").ok_or("missing FTP prefix")?;
        assert!(id.len() == 32 && id.bytes().all(|ch| ch.is_ascii_hexdigit()));
    }
    let start = Instant::now();
    browser.download(i32::try_from(index)?, &folder).await?;
    let read = 100. / start.elapsed().as_secs_f64();
    assert_eq!(Sha256::digest(std::fs::read(local.path().join(saved))?), digest);
    #[cfg(all(feature = "network-acceptance", feature = "native-sftp"))]
    let operations = if ssh { Some(browser.benchmark_upload().await?) } else { None };
    #[cfg(not(all(feature = "network-acceptance", feature = "native-sftp")))]
    let operations: Option<(u128, u128)> = None;
    let ok = list <= limits[0] && first <= limits[1] && write >= limits[2] && read >= limits[3];
    println!(
        "NET_BUDGET={}",
        serde_json::json!({"scheme":scheme,"profile":profile,"operations_us":operations,"first_batch_ms":batch_ms,"list_ms":list,"preview_ms":first,"write_MBps":write,"read_MBps":read,"within_targets":ok})
    );
    if !ok && std::env::var_os("HICS_NET_ENFORCE").is_some() {
        return Err("§10.1 target missed".into());
    }
    Ok(())
}
