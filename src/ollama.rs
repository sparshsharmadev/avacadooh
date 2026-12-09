use std::{
    env, fs,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::{Arc, Mutex},
    time::Duration,
};

use tokio::{io::AsyncWriteExt, sync::watch};

const OLLAMA_VERSION: &str = "v0.40.21";

#[derive(Clone)]
enum SetupStatus {
    Idle,
    Running(String),
    Ready,
    Failed(String),
}

#[derive(Default)]
struct ManagedProcess {
    child: Option<Child>,
    closed: bool,
}

impl ManagedProcess {
    fn terminate(&mut self) {
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

pub struct OllamaSetup {
    client: reqwest::Client,
    base: String,
    bind_address: String,
    status: watch::Sender<SetupStatus>,
    process: Mutex<ManagedProcess>,
}

impl OllamaSetup {
    pub fn new(client: reqwest::Client, base: &str) -> Option<Arc<Self>> {
        let url = reqwest::Url::parse(base).ok()?;
        let host = url.host_str()?;
        if url.scheme() != "http"
            || url.path() != "/"
            || url.query().is_some()
            || url.fragment().is_some()
            || !url.username().is_empty()
            || url.password().is_some()
            || !matches!(host, "localhost" | "127.0.0.1" | "[::1]")
        {
            return None;
        }

        Some(Arc::new(Self {
            client,
            base: base.to_string(),
            bind_address: format!("{host}:{}", url.port_or_known_default()?),
            status: watch::Sender::new(SetupStatus::Idle),
            process: Mutex::default(),
        }))
    }

    pub fn status(&self) -> (String, bool) {
        match &*self.status.borrow() {
            SetupStatus::Idle => ("Starting Ollama…".into(), true),
            SetupStatus::Running(message) => (message.clone(), true),
            SetupStatus::Ready => ("ready".into(), false),
            SetupStatus::Failed(error) => (format!("Setup failed: {error}"), false),
        }
    }

    pub fn start(self: &Arc<Self>) {
        if self.status.send_if_modified(|status| {
            if matches!(status, SetupStatus::Running(_)) {
                return false;
            }
            *status = SetupStatus::Running("Checking for Ollama…".into());
            true
        }) {
            let setup = Arc::clone(self);
            tokio::spawn(async move {
                let status = match setup.prepare().await {
                    Ok(()) => SetupStatus::Ready,
                    Err(error) => SetupStatus::Failed(error),
                };
                setup.status.send_replace(status);
            });
        }
    }

    pub async fn wait_until_ready(self: &Arc<Self>) -> Result<(), String> {
        let mut status = self.status.subscribe();
        let running = matches!(*status.borrow(), SetupStatus::Running(_));
        if !running {
            if self.ping().await {
                return Ok(());
            }
            self.start();
        }
        let result = status
            .wait_for(|status| matches!(status, SetupStatus::Ready | SetupStatus::Failed(_)))
            .await
            .map_err(|_| "Ollama setup ended unexpectedly".to_string())?;
        match &*result {
            SetupStatus::Failed(error) => Err(format!("Setup failed: {error}")),
            _ => Ok(()),
        }
    }

    fn progress(&self, message: impl Into<String>) {
        self.status
            .send_replace(SetupStatus::Running(message.into()));
    }

    async fn ping(&self) -> bool {
        super::fetch_installed_models(&self.client, &self.base)
            .await
            .0
    }

    async fn prepare(&self) -> Result<(), String> {
        if self.ping().await {
            return Ok(());
        }

        let data_dir = data_dir()?;
        let managed = data_dir.join("ollama");
        let binary = match find_ollama(&managed) {
            Some(binary) => binary,
            None => self.install(&data_dir, &managed).await?,
        };

        self.progress("Starting Ollama…");
        fs::create_dir_all(&data_dir)
            .map_err(|err| format!("Could not create the app data folder: {err}"))?;
        let log_path = data_dir.join("ollama.log");
        let log = fs::File::create(&log_path)
            .map_err(|err| format!("Could not open the Ollama log: {err}"))?;
        let stderr = log
            .try_clone()
            .map_err(|err| format!("Could not open the Ollama log: {err}"))?;
        let mut command = Command::new(&binary);
        command
            .arg("serve")
            .env("OLLAMA_HOST", &self.bind_address)
            .stdin(Stdio::null())
            .stdout(Stdio::from(log))
            .stderr(Stdio::from(stderr));
        #[cfg(target_os = "windows")]
        {
            use std::os::windows::process::CommandExt;
            command.creation_flags(0x0800_0000);
        }
        {
            let mut process = self.process.lock().unwrap();
            if process.closed {
                return Err("Avacadooh is shutting down".into());
            }
            process.terminate();
            process.child = Some(
                command
                    .spawn()
                    .map_err(|err| format!("Could not start {}: {err}", binary.display()))?,
            );
        }

        let deadline = tokio::time::Instant::now() + Duration::from_secs(45);
        loop {
            if self.ping().await {
                return Ok(());
            }
            if let Some(status) = self
                .process
                .lock()
                .unwrap()
                .child
                .as_mut()
                .and_then(|child| child.try_wait().ok().flatten())
            {
                return Err(format!(
                    "Ollama exited with {status}. See {}",
                    log_path.display()
                ));
            }
            if tokio::time::Instant::now() >= deadline {
                self.process.lock().unwrap().terminate();
                return Err(format!(
                    "Ollama took too long to start. See {}",
                    log_path.display()
                ));
            }
            tokio::time::sleep(Duration::from_millis(500)).await;
        }
    }

    async fn install(&self, data_dir: &Path, managed: &Path) -> Result<PathBuf, String> {
        let (asset, expected_digest) = match (env::consts::OS, env::consts::ARCH) {
            ("windows", "x86_64") => ("ollama-windows-amd64.zip", "fa72024c5efea1161a595d09838e045f2a100feb8ab0c01f4d5b3c9d92c64130"),
            ("linux", "x86_64") => ("ollama-linux-amd64.tar.zst", "cd138f8e33433ad7d5c227859e7dc04f6333e69fb1ad1729da5d972602064d7b"),
            ("linux", "aarch64") => ("ollama-linux-arm64.tar.zst", "3c1ea88ea926ff2996ded5d2062a4fca3cccde198b2b3997603b10d121a8be67"),
            (os, arch) => {
                return Err(format!(
                    "Automatic Ollama setup is unavailable for {os} {arch}"
                ));
            }
        };
        self.progress("Downloading Ollama for first-time setup…");
        fs::create_dir_all(data_dir)
            .map_err(|err| format!("Could not create the app data folder: {err}"))?;
        let staging = tempfile::Builder::new()
            .prefix("ollama-setup-")
            .tempdir_in(data_dir)
            .map_err(|err| format!("Could not create a temporary setup folder: {err}"))?;
        let archive = staging.path().join(asset);
        let mut file = tokio::fs::File::create(&archive)
            .await
            .map_err(|err| format!("Could not create the Ollama archive: {err}"))?;
        let url =
            format!("https://github.com/ollama/ollama/releases/download/{OLLAMA_VERSION}/{asset}");
        let stall_timeout = Duration::from_secs(60);
        let mut response = tokio::time::timeout(stall_timeout, self.client.get(url).send())
            .await
            .map_err(|_| "Timed out connecting to the Ollama download".to_string())?
            .and_then(reqwest::Response::error_for_status)
            .map_err(|err| format!("Could not download Ollama: {err}"))?;
        let total = response.content_length().filter(|total| *total > 0);
        let mut digest = ring::digest::Context::new(&ring::digest::SHA256);
        let mut downloaded = 0;
        let mut last_label = String::new();
        while let Some(chunk) = tokio::time::timeout(stall_timeout, response.chunk())
            .await
            .map_err(|_| "The Ollama download stalled. Select Download to retry.".to_string())?
            .map_err(|err| format!("Ollama download was interrupted: {err}"))?
        {
            file.write_all(&chunk)
                .await
                .map_err(|err| format!("Could not save the Ollama archive: {err}"))?;
            digest.update(&chunk);
            downloaded += chunk.len() as u64;
            let progress = match total {
                Some(total) => format!("{}%", downloaded * 100 / total),
                None => format!("{} MiB", downloaded / 1_048_576),
            };
            if progress != last_label {
                self.progress(format!("Downloading Ollama ({progress})…"));
                last_label = progress;
            }
        }
        file.flush()
            .await
            .map_err(|err| format!("Could not save the Ollama archive: {err}"))?;
        drop(file);

        let digest = digest.finish();
        if digest.as_ref().iter().copied().enumerate().any(|(index, byte)| {
            let pair = &expected_digest[index * 2..index * 2 + 2];
            u8::from_str_radix(pair, 16).ok() != Some(byte)
        }) {
            return Err("The Ollama archive did not match the official checksum. Select Download to retry.".into());
        }

        self.progress("Extracting Ollama…");
        let managed = managed.to_path_buf();
        tokio::task::spawn_blocking(move || {
            let extracted = staging.path().join("runtime");
            fs::create_dir(&extracted)
                .map_err(|err| format!("Could not create the Ollama runtime folder: {err}"))?;
            extract(&archive, &extracted)
                .map_err(|err| format!("Could not extract Ollama: {err}"))?;
            if !runtime_binary(&extracted).is_file() {
                return Err("The Ollama archive does not contain the expected executable".into());
            }
            if let Err(err) = fs::rename(extracted, &managed)
                && !runtime_binary(&managed).is_file()
            {
                return Err(format!("Could not save the Ollama runtime: {err}"));
            }
            Ok(runtime_binary(&managed))
        })
        .await
        .map_err(|err| format!("Ollama extraction ended unexpectedly: {err}"))?
    }

    pub fn stop(&self) {
        if let Ok(mut process) = self.process.lock() {
            process.closed = true;
            process.terminate();
        }
    }
}

impl Drop for OllamaSetup {
    fn drop(&mut self) {
        self.stop();
    }
}

fn data_dir() -> Result<PathBuf, String> {
    if cfg!(target_os = "windows") {
        return env::var_os("LOCALAPPDATA")
            .map(|path| PathBuf::from(path).join("Avacadooh"))
            .ok_or_else(|| "Could not locate the Windows app data folder (LOCALAPPDATA)".into());
    }
    let local_data = env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .or_else(|| env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/share")));
    local_data
        .map(|path| path.join("avacadooh"))
        .ok_or_else(|| "Could not locate the user data folder".into())
}

fn runtime_binary(root: &Path) -> PathBuf {
    root.join(if cfg!(target_os = "windows") {
        "ollama.exe"
    } else {
        "bin/ollama"
    })
}

fn find_ollama(managed: &Path) -> Option<PathBuf> {
    let binary = runtime_binary(managed);
    if binary.is_file() {
        return Some(binary);
    }
    let exe = if cfg!(target_os = "windows") {
        "ollama.exe"
    } else {
        "ollama"
    };
    let mut locations: Vec<_> = env::var_os("PATH")
        .iter()
        .flat_map(env::split_paths)
        .collect();
    if cfg!(target_os = "windows") {
        locations.extend(
            env::var_os("LOCALAPPDATA").map(|path| PathBuf::from(path).join("Programs/Ollama")),
        );
        locations
            .extend(env::var_os("ProgramFiles").map(|path| PathBuf::from(path).join("Ollama")));
    } else {
        locations.extend([PathBuf::from("/usr/local/bin"), PathBuf::from("/usr/bin")]);
        locations.extend(managed.parent().map(|path| path.join("bin")));
    }
    locations
        .into_iter()
        .filter(|path| path.is_absolute())
        .map(|path| path.join(exe))
        .find(|path| path.is_file())
}

#[cfg(target_os = "linux")]
fn extract(archive: &Path, destination: &Path) -> std::io::Result<()> {
    let reader = zstd::Decoder::new(fs::File::open(archive)?)?;
    tar::Archive::new(reader).unpack(destination)
}

#[cfg(target_os = "windows")]
fn extract(archive: &Path, destination: &Path) -> std::io::Result<()> {
    zip::ZipArchive::new(fs::File::open(archive)?)?.extract(destination)?;
    Ok(())
}

#[cfg(not(any(target_os = "linux", target_os = "windows")))]
fn extract(_: &Path, _: &Path) -> std::io::Result<()> {
    Err(std::io::ErrorKind::Unsupported.into())
}
