use base64::{engine::general_purpose::STANDARD, Engine};
use minisign_verify::{PublicKey, Signature};
#[test]
#[ignore = "requires the signed installer selected by OBHOD_SIGNED_INSTALLER"]
fn release_signature_feed() {
    use std::{
        io::{BufRead, BufReader, Write},
        net::TcpListener,
    };
    use tauri::test::{mock_builder, mock_context, noop_assets};
    use tauri_plugin_updater::UpdaterExt;
    let path = std::env::var("OBHOD_SIGNED_INSTALLER").unwrap();
    let config: serde_json::Value =
        serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
    let actual_version = config["version"].as_str().unwrap();
    let signature = std::fs::read_to_string(format!("{path}.sig")).unwrap();
    for (advertised, tamper, accept) in [
        (actual_version, false, true),
        ("9999.0.1", false, false),
        (actual_version, true, false),
    ] {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let mut context = mock_context(noop_assets());
        context.package_info_mut().version = "0.0.0".parse().unwrap();
        context.config_mut().plugins.0.insert(
            "updater".into(),
            serde_json::json!({
                "pubkey":config["plugins"]["updater"]["pubkey"], "requireSignedVersion":true,
                "dangerousInsecureTransportProtocol":true,"endpoints":[format!("{url}/latest.json")]
            }),
        );
        let app = mock_builder()
            .plugin(tauri_plugin_updater::Builder::new().build())
            .build(context)
            .unwrap();
        let feed=serde_json::to_vec(&serde_json::json!({"version":advertised,"platforms":{"windows-x86_64":{"url":format!("{url}/setup.exe"),"signature":signature.trim()}}})).unwrap();
        let mut installer = std::fs::read(&path).unwrap();
        if tamper {
            installer[0] ^= 1
        }
        let server = std::thread::spawn(move || {
            for (route, body) in [("/latest.json", feed), ("/setup.exe", installer)] {
                let (mut socket, _) = listener.accept().unwrap();
                let mut reader = BufReader::new(&socket);
                let mut first = String::new();
                reader.read_line(&mut first).unwrap();
                assert!(first.starts_with(&format!("GET {route} ")));
                for line in reader.lines() {
                    if line.unwrap().is_empty() {
                        break;
                    }
                }
                write!(
                    socket,
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                )
                .unwrap();
                socket.write_all(&body).unwrap();
            }
        });
        tauri::async_runtime::block_on(async {
            let u = app
                .updater_builder()
                .no_proxy()
                .timeout(std::time::Duration::from_secs(10))
                .build()
                .unwrap();
            let update = u.check().await.unwrap().expect("Expected a newer release");
            assert_eq!(update.download(|_, _| {}, || {}).await.is_ok(), accept);
        });
        server.join().unwrap();
    }
}
#[test]
#[ignore = "requires the signed installer selected by OBHOD_SIGNED_INSTALLER"]
fn release_signature() {
    let path = std::env::var("OBHOD_SIGNED_INSTALLER").unwrap();
    let config: serde_json::Value =
        serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
    let decode = |s: &str| String::from_utf8(STANDARD.decode(s.trim()).unwrap()).unwrap();
    let public = PublicKey::decode(&decode(
        config["plugins"]["updater"]["pubkey"].as_str().unwrap(),
    ))
    .unwrap();
    let signature = Signature::decode(&decode(
        &std::fs::read_to_string(format!("{path}.sig")).unwrap(),
    ))
    .unwrap();
    let mut bytes = std::fs::read(path).unwrap();
    public.verify(&bytes, &signature, true).unwrap();
    bytes[0] ^= 1;
    assert!(public.verify(&bytes, &signature, true).is_err());
}
