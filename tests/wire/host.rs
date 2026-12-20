//! Drive the standalone process or its locally built Linux container over Connect.

use std::{
    net::TcpListener,
    process::{Child, Command, Stdio},
    time::Duration,
};

use serde_json::{Value, json};
use tempfile::NamedTempFile;
use tokio::time::sleep;

struct Container {
    engine: &'static str,
    name: String,
}

pub struct Host {
    process: Child,
    container: Option<Container>,
    _secret: NamedTempFile,
    base: String,
    client: reqwest::Client,
}

impl Host {
    pub async fn start(upstream: &str) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind test socket");
        let listen = listener.local_addr().expect("bound address");
        let secret = NamedTempFile::new().expect("temporary fixture file");
        std::fs::write(secret.path(), "fixture-only\n").expect("fixture credential");
        let mut container = None;
        let mut cmd = if let Ok(image) = std::env::var("TMDB_TEST_IMAGE") {
            // Run the same assertions against the distroless image. The non-root
            // user only sees this generated test fixture, mounted read-only.
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(secret.path(), std::fs::Permissions::from_mode(0o444))
                    .expect("readable fixture");
            }
            assert!(!image.starts_with('-') && !image.is_empty());
            let instance = format!("tmdb-test-{}-{}", std::process::id(), listen.port());
            let engine = match std::env::var("TMDB_TEST_ENGINE").as_deref() {
                Ok("docker") => "docker",
                Ok("podman") | Err(_) => "podman",
                _ => panic!("expected docker or podman"),
            };
            let mut cmd = Command::new(engine);
            cmd.args([
                "run",
                "--rm",
                "--pull=never",
                "--read-only",
                "--network=host",
                "--cap-drop=all",
                "--security-opt=no-new-privileges",
                "--name",
                &instance,
                "-v",
                &format!("{}:/run/secrets/tmdb:ro", secret.path().display()),
                "-e",
                "TMDB_API_KEY_FILE=file:///run/secrets/tmdb",
                "-e",
                "TMDB_AUTH_MODE=api_key",
                "-e",
                &format!("TMDB_API_BASE={upstream}"),
                "-e",
                &format!("SUYORI_LISTEN_ADDR={listen}"),
                &image,
            ]);
            container = Some(Container {
                engine,
                name: instance,
            });
            cmd
        } else {
            let mut cmd = Command::new(env!("CARGO_BIN_EXE_suyori-plugin-metadata-tmdb"));
            cmd.env_clear()
                .env("TMDB_AUTH_MODE", "api_key")
                .env(
                    "TMDB_API_KEY_FILE",
                    format!("file://{}", secret.path().display()),
                )
                .env("TMDB_API_BASE", upstream)
                .env("SUYORI_LISTEN_ADDR", listen.to_string());
            cmd
        };
        drop(listener);
        let process = cmd
            .stdout(Stdio::null())
            .spawn()
            .expect("launch standalone host");
        let mut host = Self {
            process,
            container,
            _secret: secret,
            base: format!("http://{listen}"),
            client: reqwest::Client::builder()
                .no_proxy()
                .timeout(Duration::from_secs(5))
                .build()
                .expect("client"),
        };
        for _ in 0..150 {
            assert!(
                host.process.try_wait().expect("host status").is_none(),
                "server exited at startup"
            );
            if let Ok(response) = host
                .client
                .get(format!("{}/healthz", host.base))
                .send()
                .await
            {
                assert!(
                    response.status().is_success(),
                    "health returned {}",
                    response.status()
                );
                return host;
            }
            sleep(Duration::from_millis(40)).await;
        }
        panic!("plugin health never became ready")
    }

    async fn call(&self, method: &str, body: Value) -> (reqwest::StatusCode, Value) {
        let response = self
            .client
            .post(format!("{}/suyori.plugin.v1.{method}", self.base))
            .header("Connect-Protocol-Version", "1")
            .json(&body)
            .send()
            .await
            .expect("RPC transport");
        let status = response.status();
        let bytes = response.bytes().await.expect("response body");
        assert!(
            !String::from_utf8_lossy(&bytes).contains("fixture-only"),
            "credential leaked through RPC response"
        );
        (
            status,
            serde_json::from_slice(&bytes).expect("JSON RPC response"),
        )
    }

    pub async fn rpc(&self, method: &str, body: Value) -> Value {
        let (status, value) = self.call(method, body).await;
        assert_eq!(status, reqwest::StatusCode::OK, "{method} {value}");
        value
    }

    pub async fn error(&self, method: &str, body: Value, code: &str) {
        let (status, value) = self.call(method, body).await;
        assert!(!status.is_success(), "{method} unexpectedly passed");
        assert_eq!(value["code"], code, "{method} {value}");
    }

    pub async fn health(&self, expected: &str) {
        let response = self.rpc("PluginService/HealthCheck", json!({})).await;
        assert_eq!(response["state"], expected);
    }
}

impl Drop for Host {
    fn drop(&mut self) {
        if let Some(container) = &self.container {
            let _ = Command::new(container.engine)
                .args(["stop", "--time=2", &container.name])
                .stdout(Stdio::null())
                .status();
        } else {
            let _ = self.process.kill();
        }
        let _ = self.process.wait();
    }
}
