//! Keep one desktop instance per library and deliver subsequent connector links.
use std::{
    fs::{File, OpenOptions},
    os::unix::{fs::PermissionsExt, net::UnixDatagram},
    path::{Path, PathBuf},
    time::Duration,
};

pub enum Registration {
    Primary(Activation),
    Forwarded,
    Disabled,
}

pub struct Activation {
    socket: UnixDatagram,
    path: PathBuf,
    _lock: File,
}

impl Activation {
    pub fn register(
        directory: &Path,
        argument: Option<&str>,
    ) -> Result<Registration, Box<dyn std::error::Error>> {
        let Some(runtime) = std::env::var_os("XDG_RUNTIME_DIR") else {
            return Ok(Registration::Disabled);
        };
        std::fs::create_dir_all(directory)?;
        let id = prometheia_library::AgentLibrary::source_library_id(directory)?;
        let path = PathBuf::from(runtime).join(format!("prometheia-gpui-{}.sock", &id[..24]));
        let lock = OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(directory.join("gpui-activation.lock"))?;
        if lock.try_lock().is_err() {
            let socket = UnixDatagram::unbound()?;
            for _ in 0..30 {
                if socket
                    .send_to(argument.unwrap_or_default().as_bytes(), &path)
                    .is_ok()
                {
                    return Ok(Registration::Forwarded);
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            return Err(
                "The running Prometheia preview did not accept the activation request.".into(),
            );
        }
        if path.exists() {
            std::fs::remove_file(&path)?;
        }
        let socket = UnixDatagram::bind(&path)?;
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600))?;
        socket.set_nonblocking(true)?;
        Ok(Registration::Primary(Self {
            socket,
            path,
            _lock: lock,
        }))
    }

    pub fn receive(&self) -> Option<String> {
        let mut bytes = [0; 16_385];
        let length = self.socket.recv(&mut bytes).ok()?;
        if length == bytes.len() {
            return None;
        }
        String::from_utf8(bytes[..length].to_vec()).ok()
    }
}

impl Drop for Activation {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}
