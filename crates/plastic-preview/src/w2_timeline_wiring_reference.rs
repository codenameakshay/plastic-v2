use super::*;

#[test]
fn reference_admits_only_supported_https_hosts_and_not_local_inputs() {
    for link in ["https://youtu.be/abc", "https://www.instagram.com/p/123", "https://vm.tiktok.com/x"] {
        assert!(supported_reference(link), "{link}");
    }
    for link in ["file:///tmp/source.mp4", "http://youtu.be/id", "https://youtube.com.example.com/x",
        "https://youtube.com@127.0.0.1/x", "https://127.0.0.1/x", "https://youtu.be\\broken/x",
        "https://www.youtube.com/", "https://youtu.be/a\n--download"] {
        assert!(!supported_reference(link), "{link}");
    }
}

#[test]
fn cancelling_reference_import_signals_the_worker_before_dropping_it() {
    let (send, recv) = std::sync::mpsc::channel::<Result<Output>>();
    let cancel = Cancel::default();
    let mut reference = ReferenceLink {
        preview: None,
        pending: Some((cancel.clone(), recv, std::thread::spawn(|| {}))),
        status: Some("Downloading reference…".into()),
    };

    reference.cancel();

    assert!(cancel.is_cancelled());
    assert!(reference.pending.is_none());
    drop(send);
}

#[test]
fn completed_reference_download_is_published_into_media_only_after_staging() -> Result<()> {
    let nonce = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)?.as_nanos();
    let root = std::env::temp_dir().join(format!("w2-reference-publish-{}-{nonce}", std::process::id()));
    std::fs::create_dir_all(root.join("project"))?;
    // The editor opens projects by canonical path; macOS temp_dir is behind /var -> /private/var.
    let root = root.canonicalize()?;
    let stage = root.join(".reference-stage");
    std::fs::create_dir(&stage)?;
    let clip = stage.join("clip.mp4");
    std::fs::write(&clip, b"completed reference")?;
    let mut file = ImportFile { dir: stage.clone(), path: clip, id: "reference-test".into(), keep: false };

    file.publish(&root.join("project"))?;

    assert!(!stage.exists());
    assert_eq!(file.path, root.join("project/media/reference-test/clip.mp4"));
    assert_eq!(std::fs::read(&file.path)?, b"completed reference");
    drop(file);
    assert!(!root.join("project/media/reference-test").exists());
    std::fs::remove_dir_all(root)?;
    Ok(())
}
