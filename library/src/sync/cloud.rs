use super::{SyncStatus, SyncTarget, storage};
use crate::{Error, Library, Result};
use serde::{Deserialize, Serialize};
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};
use tempfile::{NamedTempFile, TempDir};
use url::Url;

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum CloudProvider {
    Drive,
    Dropbox,
    Onedrive,
    Webdav,
}

impl CloudProvider {
    fn backend(self) -> &'static str {
        match self {
            Self::Drive => "drive",
            Self::Dropbox => "dropbox",
            Self::Onedrive => "onedrive",
            Self::Webdav => "webdav",
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CloudConnection {
    provider: CloudProvider,
    directory: String,
    automatic: bool,
    webdav: Option<WebDav>,
    google: Option<GoogleClient>,
}

#[derive(Deserialize)]
struct WebDav {
    url: String,
    username: String,
    password: String,
    vendor: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct GoogleClient {
    client_id: String,
    client_secret: String,
}

fn bundled_google_client() -> Option<GoogleClient> {
    let client = GoogleClient {
        client_id: option_env!("PROMETHEIA_GOOGLE_CLIENT_ID")?.to_owned(),
        client_secret: option_env!("PROMETHEIA_GOOGLE_CLIENT_SECRET")?.to_owned(),
    };
    client.valid().then_some(client)
}

pub fn has_google_client() -> bool {
    bundled_google_client().is_some()
}

impl GoogleClient {
    fn valid(&self) -> bool {
        self.client_id.ends_with(".apps.googleusercontent.com")
            && !self.client_id.starts_with('.')
            && self.client_id.len() < 512
            && self
                .client_id
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'-' | b'_'))
            && !self.client_secret.is_empty()
            && self.client_secret.len() < 512
            && self
                .client_secret
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
    }
}

#[derive(Serialize)]
#[serde(tag = "step", rename_all = "lowercase")]
pub enum CloudStep {
    Question { question: CloudQuestion },
    Connected { status: SyncStatus },
    Cancelled,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all(deserialize = "PascalCase"))]
pub struct CloudQuestion {
    name: String,
    help: String,
    default: serde_json::Value,
    #[serde(default)]
    examples: Option<Vec<CloudChoice>>,
    required: bool,
    exclusive: bool,
    #[serde(rename(deserialize = "IsPassword"))]
    password: bool,
    #[serde(rename(deserialize = "Type"))]
    kind: String,
    #[serde(skip_deserializing)]
    message: Option<String>,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all(deserialize = "PascalCase"))]
struct CloudChoice {
    value: String,
    help: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct ConfigOutput {
    state: String,
    option: Option<CloudQuestion>,
    #[serde(default)]
    error: String,
}

#[derive(Default)]
pub struct CloudSetup {
    active: Mutex<Option<Arc<Attempt>>>,
}

struct Attempt {
    staging: TempDir,
    cancelled: AtomicBool,
    provider: CloudProvider,
    managed_google: bool,
    directory: String,
    automatic: bool,
    pending: Mutex<Option<ConfigOutput>>,
}

impl CloudSetup {
    pub fn start(&self, library: &Library, details: CloudConnection) -> Result<CloudStep> {
        let managed_google = matches!(details.provider, CloudProvider::Drive)
            && details.google.is_none()
            && has_google_client();
        if managed_google && !details.directory.is_empty() {
            return Err(invalid(
                "The built-in Google connection uses the Prometheia folder in My Drive.",
            ));
        }
        storage::remote_path("storage", &details.directory)?;
        let attempt = Arc::new(Attempt {
            staging: TempDir::new()?,
            cancelled: AtomicBool::new(false),
            provider: details.provider,
            managed_google,
            directory: details.directory,
            automatic: details.automatic,
            pending: Mutex::new(None),
        });
        {
            let mut active = self.active()?;
            if active.is_some() {
                return Err(invalid("A cloud connection is already in progress."));
            }
            *active = Some(Arc::clone(&attempt));
        }
        let result = (|| {
            if matches!(attempt.provider, CloudProvider::Webdav) {
                let webdav = details
                    .webdav
                    .ok_or_else(|| invalid("Enter your WebDAV server details."))?;
                attempt.configure_webdav(webdav)?;
                return self.finish(library, &attempt);
            }
            let output = if matches!(attempt.provider, CloudProvider::Drive) {
                let client = details
                    .google
                    .or_else(bundled_google_client)
                    .filter(GoogleClient::valid)
                    .ok_or_else(|| invalid("Enter a Google OAuth desktop client ID and secret."))?;
                attempt.configure_google(client)?;
                // Keep Google OAuth in one rclone process. Resuming it in a new
                // process resets the backend's requested scope to full Drive.
                if managed_google {
                    attempt.command(
                        &[
                            "config",
                            "update",
                            "storage",
                            "--non-interactive",
                            "config_is_local=true",
                            "config_change_team_drive=false",
                        ],
                        None,
                    )?
                } else {
                    attempt.command(&["config", "update", "storage", "--non-interactive"], None)?
                }
            } else {
                attempt.command(
                    &[
                        "config",
                        "create",
                        "storage",
                        attempt.provider.backend(),
                        "--non-interactive",
                    ],
                    None,
                )?
            };
            self.handle_output(library, &attempt, output)
        })();
        self.complete(&attempt, result)
    }

    pub fn answer(&self, library: &Library, answer: &str) -> Result<CloudStep> {
        let attempt = self
            .active()?
            .clone()
            .ok_or_else(|| invalid("Start the connection again."))?;
        let mut pending = attempt
            .pending
            .lock()
            .map_err(|_| invalid("Start the connection again."))?;
        let Some(output) = pending.take() else {
            return Err(invalid("There is no sign-in question to answer."));
        };
        let question = output
            .option
            .as_ref()
            .expect("pending output has a question");
        if !question.accepts(answer) {
            *pending = Some(output);
            return Err(invalid("Choose an available option."));
        }
        drop(pending);
        let result = attempt
            .advance(&output.state, answer)
            .and_then(|output| self.handle_output(library, &attempt, output));
        self.complete(&attempt, result)
    }

    pub fn cancel(&self) -> Result<()> {
        if let Some(attempt) = self.active()?.take() {
            attempt.cancelled.store(true, Ordering::Relaxed);
        }
        Ok(())
    }

    fn active(&self) -> Result<MutexGuard<'_, Option<Arc<Attempt>>>> {
        self.active
            .lock()
            .map_err(|_| invalid("Restart Prometheia to connect cloud storage."))
    }

    fn handle_output(
        &self,
        library: &Library,
        attempt: &Attempt,
        mut bytes: Vec<u8>,
    ) -> Result<CloudStep> {
        // rclone opens the browser itself. Consume the generic browser prompt automatically.
        loop {
            if bytes.iter().all(u8::is_ascii_whitespace) {
                return self.finish(library, attempt);
            }
            let output: ConfigOutput = serde_json::from_slice(&bytes)
                .map_err(|_| invalid("Cloud sign-in did not finish. Try connecting again."))?;
            if output.state.is_empty() {
                return self.finish(library, attempt);
            }
            let mut question = output.option.ok_or_else(|| {
                invalid("Cloud sign-in could not continue. Try connecting again.")
            })?;
            if attempt.managed_google {
                return Err(invalid(
                    "The Google connection could not use per-file access. Update Prometheia and try again.",
                ));
            }
            if question.name == "config_is_local" {
                bytes = attempt.advance(&output.state, "true")?;
                continue;
            }
            if question.password {
                return Err(invalid(
                    "Cloud sign-in requires another authorization method. Try again in your system browser.",
                ));
            }
            if !output.error.is_empty() {
                question.message =
                    Some("That choice could not be used. Choose another option.".into());
            }
            // Keep the state opaque and accept browser answers only for the current question.
            *attempt
                .pending
                .lock()
                .map_err(|_| invalid("Start the connection again."))? = Some(ConfigOutput {
                state: output.state,
                option: Some(question.clone()),
                error: String::new(),
            });
            return Ok(CloudStep::Question { question });
        }
    }

    fn finish(&self, library: &Library, attempt: &Attempt) -> Result<CloudStep> {
        // Check the account before saving it or creating anything on the provider.
        attempt.command(
            &["lsf", "storage:", "--max-depth", "1", "--retries", "1"],
            None,
        )?;
        let active = self.active()?;
        if !active
            .as_ref()
            .is_some_and(|current| std::ptr::eq(current.as_ref(), attempt))
        {
            return Ok(CloudStep::Cancelled);
        }
        let config_dir = library.directory.join("cloud");
        let mut builder = fs::DirBuilder::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            builder.mode(0o700);
        }
        match builder.create(&config_dir) {
            Ok(()) => {}
            Err(error)
                if error.kind() == io::ErrorKind::AlreadyExists
                    && config_dir.is_dir()
                    && !config_dir.is_symlink() => {}
            Err(error) => return Err(error.into()),
        }
        let mut saved = NamedTempFile::with_prefix_in("account-", &config_dir)?;
        io::copy(&mut fs::File::open(attempt.config())?, &mut saved)?;
        saved.as_file().sync_all()?;
        let connection = saved
            .path()
            .file_name()
            .and_then(|name| name.to_str())
            .ok_or_else(|| invalid("Could not save your cloud connection."))?
            .to_owned();
        let target = SyncTarget::Cloud {
            provider: attempt.provider,
            directory: attempt.directory.clone(),
            connection,
        };
        let (_, path) = saved.keep().map_err(|err| err.error)?;
        match library.configure_sync(Some(target), attempt.automatic) {
            Ok(status) => Ok(CloudStep::Connected { status }),
            Err(error) => {
                let _ = fs::remove_file(path);
                Err(error)
            }
        }
    }

    fn complete(&self, attempt: &Arc<Attempt>, result: Result<CloudStep>) -> Result<CloudStep> {
        let mut active = self.active()?;
        if !active
            .as_ref()
            .is_some_and(|current| Arc::ptr_eq(current, attempt))
        {
            return if matches!(result, Ok(CloudStep::Connected { .. })) {
                result
            } else {
                Ok(CloudStep::Cancelled)
            };
        }
        if !matches!(result, Ok(CloudStep::Question { .. })) {
            *active = None;
        }
        result
    }
}

impl CloudQuestion {
    fn accepts(&self, answer: &str) -> bool {
        if answer.len() > 4096
            || answer.chars().any(char::is_control)
            || (self.required && answer.is_empty())
        {
            return false;
        }
        !self.exclusive
            || self
                .examples
                .as_ref()
                .is_some_and(|choices| choices.iter().any(|choice| choice.value == answer))
    }
}

impl Attempt {
    fn config(&self) -> PathBuf {
        self.staging.path().join("rclone.conf")
    }

    fn advance(&self, state: &str, answer: &str) -> Result<Vec<u8>> {
        self.command(
            &[
                "config",
                "update",
                "storage",
                "--non-interactive",
                "--continue",
                "--state",
                state,
                "--result",
                answer,
            ],
            None,
        )
    }

    fn configure_google(&self, client: GoogleClient) -> Result<()> {
        let scope = if self.managed_google {
            "drive.file"
        } else {
            "drive"
        };
        let config = format!(
            "[storage]\ntype = drive\nclient_id = {}\nclient_secret = {}\nscope = {scope}\n",
            client.client_id, client.client_secret
        );
        self.write_config(&config)
    }

    fn write_config(&self, contents: &str) -> Result<()> {
        let mut config = NamedTempFile::new_in(self.staging.path())?;
        config.write_all(contents.as_bytes())?;
        config.persist(self.config()).map_err(|err| err.error)?;
        Ok(())
    }

    fn configure_webdav(&self, details: WebDav) -> Result<()> {
        let url = Url::parse(details.url.trim())
            .map_err(|_| invalid("Enter a full WebDAV server URL."))?;
        let has_credentials = !details.username.is_empty() || !details.password.is_empty();
        let loopback = match url.host() {
            Some(url::Host::Ipv4(address)) => address.is_loopback(),
            Some(url::Host::Ipv6(address)) => address.is_loopback(),
            Some(url::Host::Domain("localhost")) => true,
            _ => false,
        };
        if !matches!(url.scheme(), "http" | "https")
            || !url.has_host()
            || !url.username().is_empty()
            || url.password().is_some()
            || url.fragment().is_some()
            || url.query().is_some()
        {
            return Err(invalid(
                "Enter a WebDAV URL without a query, fragment, or embedded credentials.",
            ));
        }
        if url.scheme() != "https" && has_credentials && !loopback {
            return Err(invalid(
                "Use an HTTPS WebDAV URL when sending a username or password.",
            ));
        }
        if details.password.len() > 4096
            || details.username.len() > 1024
            || details.username.trim() != details.username
            || details.username.starts_with(['"', '\''])
            || details.username.chars().any(char::is_control)
            || details.password.contains(['\n', '\r', '\0'])
            || !matches!(details.vendor.as_str(), "other" | "nextcloud" | "owncloud")
        {
            return Err(invalid(
                "Check the WebDAV username, password, and server type.",
            ));
        }
        let encoded = if details.password.is_empty() {
            String::new()
        } else {
            let bytes = self.command(&["obscure", "-"], Some(&details.password))?;
            let value = String::from_utf8_lossy(&bytes).trim().to_owned();
            if value.is_empty()
                || !value
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-'))
            {
                return Err(invalid("Could not store the WebDAV password."));
            }
            value
        };
        // Credentials stay in the private config and never appear in subprocess arguments.
        self.write_config(&format!(
            "[storage]\ntype = webdav\nurl = {url}\nvendor = {}\nuser = {}\npass = {encoded}\n",
            details.vendor, details.username
        ))
    }

    fn command(&self, arguments: &[&str], secret: Option<&str>) -> Result<Vec<u8>> {
        if self.cancelled.load(Ordering::Relaxed) {
            return Err(invalid("Cloud connection cancelled."));
        }
        let mut command = storage::rclone_command(Some(&self.config()));
        // The account check can list an entire root. Discard its output.
        let capture = arguments[0] != "lsf";
        let mut stdout = tempfile::tempfile()?;
        command
            .args(arguments)
            .stdin(if secret.is_some() {
                Stdio::piped()
            } else {
                Stdio::null()
            })
            .stdout(if capture {
                Stdio::from(stdout.try_clone()?)
            } else {
                Stdio::null()
            })
            .stderr(Stdio::null());
        let mut child = command.spawn().map_err(|error| {
            if error.kind() == io::ErrorKind::NotFound {
                invalid("The cloud storage helper is missing. Reinstall Prometheia.")
            } else {
                error.into()
            }
        })?;
        let outcome = (|| {
            if let Some(secret) = secret {
                child
                    .stdin
                    .take()
                    .expect("password input is piped")
                    .write_all(secret.as_bytes())?;
            }
            let deadline = Instant::now() + Duration::from_secs(if capture { 300 } else { 30 });
            loop {
                if self.cancelled.load(Ordering::Relaxed) {
                    return Err(invalid("Cloud connection cancelled."));
                }
                if let Some(status) = child.try_wait()? {
                    if !status.success() {
                        return Err(invalid(if matches!(self.provider, CloudProvider::Webdav) {
                            "Could not connect to WebDAV. Check the URL and credentials and try again."
                        } else {
                            "Could not finish cloud sign-in. Check your browser and try again."
                        }));
                    }
                    break;
                }
                if Instant::now() >= deadline {
                    return Err(invalid("Cloud connection timed out. Try again."));
                }
                std::thread::sleep(Duration::from_millis(100));
            }
            use std::io::{Read, Seek};
            stdout.rewind()?;
            let mut bytes = Vec::new();
            stdout.take(1024 * 1024).read_to_end(&mut bytes)?;
            Ok(bytes)
        })();
        if outcome.is_err() {
            let _ = child.kill();
            let _ = child.wait();
        }
        outcome
    }
}

pub(super) fn config_path(library: &Path, connection: &str) -> Result<PathBuf> {
    let valid = connection
        .strip_prefix("account-")
        .is_some_and(|id| id.len() == 6 && id.bytes().all(|byte| byte.is_ascii_alphanumeric()));
    if !valid {
        return Err(invalid("Invalid cloud connection."));
    }
    Ok(library.join("cloud").join(connection))
}

fn invalid(message: &str) -> Error {
    Error::Invalid(message.into())
}
