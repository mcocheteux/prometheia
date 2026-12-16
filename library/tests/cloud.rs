use prometheia_library::cloud::{CloudConnection, CloudSetup, CloudStep};
use prometheia_library::{Library, ReferenceEdit, SyncTarget};
use serde_json::json;
use std::fs;
use std::net::{TcpListener, TcpStream};
use std::process::{Child, Command, Stdio};
use std::time::Duration;
use tempfile::tempdir;

fn webdav(url: &str, password: &str) -> CloudConnection {
    serde_json::from_value(json!({
        "provider": "webdav",
        "directory": "Research",
        "automatic": false,
        "webdav": { "url": url, "username": "reader", "password": password, "vendor": "other" },
    }))
    .unwrap()
}

#[test]
fn rejects_public_http_credentials_without_saving_a_connection() {
    let dir = tempdir().unwrap();
    let library = Library::open(dir.path()).unwrap();
    let setup = CloudSetup::default();
    let error = setup
        .start(&library, webdav("http://example.org/dav/", "password"))
        .err()
        .unwrap();
    assert!(error.to_string().contains("HTTPS"));
    assert!(library.sync_status().unwrap().target.is_none());
    assert!(!dir.path().join("cloud").exists());
}

struct Server(Child);

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[test]
#[ignore = "requires rclone on PATH for a real authenticated WebDAV server"]
fn connects_syncs_reconnects_and_forgets_webdav_credentials() {
    let remote = tempdir().unwrap();
    let first = tempdir().unwrap();
    let second = tempdir().unwrap();
    let socket = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = socket.local_addr().unwrap();
    drop(socket);
    let _server = Server(
        Command::new("rclone")
            .args(["serve", "webdav"])
            .arg(remote.path())
            .args([
                "--addr",
                &address.to_string(),
                "--user",
                "reader",
                "--pass",
                "test-password",
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap(),
    );
    for _ in 0..50 {
        if TcpStream::connect(address).is_ok() {
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }

    let a = Library::open(first.path()).unwrap();
    let b = Library::open(second.path()).unwrap();
    let setup = CloudSetup::default();
    let url = format!("http://{address}/");
    let connect = |library| match setup.start(library, webdav(&url, "test-password")).unwrap() {
        CloudStep::Connected { status } => match status.target.unwrap() {
            SyncTarget::Cloud { connection, .. } => connection,
            _ => panic!("expected a managed cloud target"),
        },
        _ => panic!("expected WebDAV to connect"),
    };
    let original = connect(&a);
    let original_config = first.path().join("cloud").join(&original);
    assert!(
        !fs::read_to_string(&original_config)
            .unwrap()
            .contains("test-password")
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            fs::metadata(&original_config).unwrap().permissions().mode() & 0o777,
            0o600
        );
    }

    assert!(setup.start(&a, webdav(&url, "wrong-password")).is_err());
    assert!(original_config.is_file());

    connect(&b);
    let source = first.path().join("sample.pdf");
    fs::write(&source, b"%PDF-1.4\nWebDAV test PDF").unwrap();
    a.add_pdf(&source).unwrap();
    assert_eq!(a.sync_configured(false).unwrap().uploaded_pdfs, 1);
    assert_eq!(b.sync_configured(false).unwrap().downloaded_pdfs, 1);

    let paper = b.snapshot().unwrap().references[0].id.clone();
    a.edit_reference(
        &paper,
        ReferenceEdit {
            fields: [("pages".into(), "18–23".into())].into(),
            ..ReferenceEdit::default()
        },
    )
    .unwrap();
    b.update_reference(&paper, "Edited in the cloud", "", "")
        .unwrap();
    b.sync_configured(false).unwrap();
    let replacement = connect(&a);
    assert_ne!(replacement, original);
    assert!(!original_config.exists());
    assert!(a.sync_configured(false).unwrap().updated_library);
    b.sync_configured(false).unwrap();
    for library in [&a, &b] {
        let snapshot = library.snapshot().unwrap();
        assert_eq!(snapshot.references.len(), 1);
        let reference = &snapshot.references[0];
        assert_eq!(reference.title, "Edited in the cloud");
        assert_eq!(reference.fields["pages"], "18–23");
        assert_eq!(
            library.pdf(&reference.attachments[0].id).unwrap(),
            b"%PDF-1.4\nWebDAV test PDF"
        );
    }

    a.configure_sync(None, false).unwrap();
    assert!(a.sync_status().unwrap().target.is_none());
    assert_eq!(fs::read_dir(first.path().join("cloud")).unwrap().count(), 0);
    assert!(remote.path().join("Research/Prometheia/revisions").is_dir());
}
