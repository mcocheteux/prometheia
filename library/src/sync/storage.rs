use super::{SyncTarget, digest_file};
use crate::{Error, Result};
use std::ffi::OsStr;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use tempfile::{NamedTempFile, TempPath};

pub(super) enum Storage {
    Folder(PathBuf),
    Remote(Remote),
}
impl Storage {
    pub fn new(target: &SyncTarget, library: &Path) -> Result<Self> {
        match target {
            SyncTarget::Folder { path } => {
                let base = Path::new(path).canonicalize()?;
                if !base.is_dir() {
                    return Err(Error::Invalid("Choose an existing synced folder.".into()));
                }
                let root = base.join("Prometheia");
                if root.starts_with(library.canonicalize()?) {
                    return Err(Error::Invalid(
                        "Choose a folder outside the local library.".into(),
                    ));
                }
                Ok(Self::Folder(root))
            }
            SyncTarget::Rclone { remote, directory } => {
                if remote.is_empty()
                    || remote.starts_with('-')
                    || !remote
                        .chars()
                        .all(|c| c.is_alphanumeric() || matches!(c, '_' | '-' | '.' | ' '))
                {
                    return Err(Error::Invalid(
                        "Enter a configured rclone remote name.".into(),
                    ));
                }
                Ok(Self::Remote(Remote {
                    root: remote_path(remote, directory)?,
                    config: None,
                    connection: None,
                }))
            }
            SyncTarget::Cloud {
                connection,
                directory,
                ..
            } => {
                let config = super::cloud::config_path(library, connection)?;
                if !config.is_file() || config.is_symlink() {
                    return Err(Error::Invalid(
                        "Reconnect your cloud storage in Sync settings.".into(),
                    ));
                }
                Ok(Self::Remote(Remote {
                    root: remote_path("storage", directory)?,
                    config: Some(config),
                    connection: Some(connection.clone()),
                }))
            }
        }
    }

    pub fn label(&self) -> String {
        match self {
            Self::Folder(path) => format!("folder:{}", path.display()),
            Self::Remote(remote) => match &remote.connection {
                Some(id) => format!("cloud:{id}:{}", remote.root),
                None => format!("rclone:{}", remote.root),
            },
        }
    }

    pub fn prepare(&self) -> Result<()> {
        match self {
            Self::Folder(root) => {
                if root.is_symlink() {
                    return Err(Error::Invalid(
                        "The Prometheia sync folder cannot be a symbolic link.".into(),
                    ));
                }
                for child in ["revisions", "pdfs"] {
                    if root.join(child).is_symlink() {
                        return Err(Error::Invalid(
                            "The sync storage contains a linked directory.".into(),
                        ));
                    }
                    fs::create_dir_all(root.join(child))?;
                }
            }
            Self::Remote(remote) => {
                for child in ["revisions", "pdfs"] {
                    // Fail promptly if storage is unreachable before transfers begin.
                    remote.run(&[
                        "mkdir".as_ref(),
                        "--retries".as_ref(),
                        "1".as_ref(),
                        "--low-level-retries".as_ref(),
                        "2".as_ref(),
                        format!("{}/{child}", remote.root).as_ref(),
                    ])?;
                }
            }
        }
        Ok(())
    }

    pub fn list(&self, directory: &str) -> Result<Vec<String>> {
        match self {
            Self::Folder(root) => {
                let mut names = Vec::new();
                for entry in fs::read_dir(root.join(directory))? {
                    let entry = entry?;
                    if entry.file_type()?.is_file()
                        && let Some(name) = entry.file_name().to_str()
                    {
                        names.push(name.into());
                    }
                }
                Ok(names)
            }
            Self::Remote(remote) => {
                let result = remote.command(
                    &[
                        "lsf".as_ref(),
                        "--files-only".as_ref(),
                        format!("{}/{directory}", remote.root).as_ref(),
                    ],
                    true,
                )?;
                Ok(String::from_utf8_lossy(&result.stdout)
                    .lines()
                    .map(str::to_owned)
                    .collect())
            }
        }
    }

    pub fn read_revision(&self, name: &str) -> Result<Vec<u8>> {
        match self {
            Self::Folder(root) => Ok(fs::read(root.join("revisions").join(name))?),
            Self::Remote(remote) => Ok(remote
                .run(&[
                    "cat".as_ref(),
                    format!("{}/revisions/{name}", remote.root).as_ref(),
                ])?
                .stdout),
        }
    }

    pub fn publish_revision(&self, name: &str, data: &[u8]) -> Result<()> {
        match self {
            Self::Folder(root) => {
                let folder = root.join("revisions");
                let path = folder.join(name);
                let mut staged = NamedTempFile::new_in(&folder)?;
                staged.write_all(data)?;
                staged.as_file().sync_all()?;
                match staged.persist_noclobber(&path) {
                    Ok(_) => Ok(()),
                    Err(error)
                        if error.error.kind() == std::io::ErrorKind::AlreadyExists
                            && fs::read(path)? == data =>
                    {
                        Ok(())
                    }
                    Err(error) => Err(error.error.into()),
                }
            }
            Self::Remote(remote) => {
                let mut staged = NamedTempFile::new()?;
                staged.write_all(data)?;
                remote.run(&[
                    "copyto".as_ref(),
                    "--immutable".as_ref(),
                    staged.path().as_os_str(),
                    format!("{}/revisions/{name}", remote.root).as_ref(),
                ])?;
                Ok(())
            }
        }
    }

    pub fn upload_pdf(&self, digest: &str, file: &Path) -> Result<()> {
        let filename = format!("{digest}.pdf");
        match self {
            Self::Folder(root) => install_copy(file, &root.join("pdfs").join(filename), digest, false),
            Self::Remote(remote) => {
                if digest_file(file)? != digest {
                    return Err(invalid_pdf());
                }
                remote.run(&[
                    "copyto".as_ref(),
                    "--immutable".as_ref(),
                    file.as_os_str(),
                    format!("{}/pdfs/{filename}", remote.root).as_ref(),
                ])?;
                Ok(())
            }
        }
    }

    pub fn download_pdf(&self, digest: &str, destination: &Path) -> Result<()> {
        let filename = format!("{digest}.pdf");
        match self {
            Self::Folder(root) => {
                install_copy(&root.join("pdfs").join(filename), destination, digest, true)
            }
            Self::Remote(remote) => {
                // Close the staging file so rclone can replace it on Windows.
                let staged = NamedTempFile::new_in(destination.parent().expect("PDF has parent"))?
                    .into_temp_path();
                remote.run(&[
                    "copyto".as_ref(),
                    format!("{}/pdfs/{filename}", remote.root).as_ref(),
                    staged.as_os_str(),
                ])?;
                install(staged, destination, digest, true)
            }
        }
    }
}

fn install_copy(source: &Path, destination: &Path, digest: &str, repair: bool) -> Result<()> {
    let mut staged = NamedTempFile::new_in(destination.parent().expect("PDF has parent"))?;
    std::io::copy(&mut fs::File::open(source)?, &mut staged)?;
    install(staged.into_temp_path(), destination, digest, repair)
}

fn install(staged: TempPath, destination: &Path, digest: &str, repair: bool) -> Result<()> {
    if digest_file(&staged)? != digest {
        return Err(invalid_pdf());
    }
    fs::OpenOptions::new().write(true).open(&staged)?.sync_all()?;
    match staged.persist_noclobber(destination) {
        Ok(_) => Ok(()),
        Err(error) if error.error.kind() == std::io::ErrorKind::AlreadyExists => {
            if digest_file(destination)? == digest {
                Ok(())
            } else if repair {
                error.path.persist(destination).map_err(|error| error.error.into())
            } else {
                Err(invalid_pdf())
            }
        }
        Err(error) => Err(error.error.into()),
    }
}

fn invalid_pdf() -> Error {
    Error::Invalid(
        "A synced PDF does not match its stored checksum. The library was left untouched.".into(),
    )
}

pub(super) fn rclone(arguments: &[&OsStr]) -> Result<Output> {
    run_rclone(rclone_command(None), arguments, false)
}

fn run_rclone(
    mut command: Command,
    arguments: &[&OsStr],
    allow_missing_directory: bool,
) -> Result<Output> {
    let result = command
        .args(arguments)
        .stdin(Stdio::null())
        .output()
        .map_err(|error| {
            if error.kind() == std::io::ErrorKind::NotFound {
                Error::Invalid(
                    "The cloud storage helper is missing. Reinstall Prometheia or install rclone."
                        .into(),
                )
            } else {
                error.into()
            }
        })?;
    if result.status.success() || (allow_missing_directory && result.status.code() == Some(3)) {
        return Ok(result);
    }
    if command.get_args().any(|arg| arg == "--config") {
        return Err(Error::Invalid(
            "Cloud sync failed. Check your connection and storage access, then try again.".into(),
        ));
    }
    let stderr = String::from_utf8_lossy(&result.stderr);
    let detail = stderr
        .trim()
        .lines()
        .last()
        .unwrap_or("Check the remote and try again.");
    Err(Error::Invalid(format!(
        "rclone could not sync: {}",
        detail.chars().take(400).collect::<String>()
    )))
}

pub(super) struct Remote {
    root: String,
    config: Option<PathBuf>,
    connection: Option<String>,
}

impl Remote {
    fn run(&self, arguments: &[&OsStr]) -> Result<Output> {
        self.command(arguments, false)
    }

    fn command(&self, arguments: &[&OsStr], allow_missing_directory: bool) -> Result<Output> {
        run_rclone(
            rclone_command(self.config.as_deref()),
            arguments,
            allow_missing_directory,
        )
    }
}

pub(super) fn remote_path(remote: &str, directory: &str) -> Result<String> {
    let sub = directory.trim_matches('/');
    if sub.split('/').any(|part| matches!(part, "." | ".."))
        || sub.contains(['\\', ':'])
        || sub.chars().any(char::is_control)
    {
        return Err(Error::Invalid(
            "Choose a regular folder inside this remote.".into(),
        ));
    }
    Ok(if sub.is_empty() {
        format!("{remote}:Prometheia")
    } else {
        format!("{remote}:{sub}/Prometheia")
    })
}

pub(super) fn rclone_command(config: Option<&Path>) -> Command {
    let bundled = std::env::current_exe().ok().map(|exe| {
        exe.with_file_name(format!("prometheia-rclone{}", std::env::consts::EXE_SUFFIX))
    });
    let mut command = Command::new(
        bundled
            .filter(|file| file.is_file())
            .unwrap_or_else(|| PathBuf::from("rclone")),
    );
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;

        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    if let Some(config) = config {
        command.arg("--config").arg(config);
        for (name, _) in std::env::vars_os() {
            if name.to_string_lossy().starts_with("RCLONE_") {
                command.env_remove(name);
            }
        }
        // Never start remote control or emit diagnostic contents for a managed account.
        command.args(["--log-level", "ERROR", "--contimeout", "10s"]);
    }
    command
}
