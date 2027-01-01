use cec_playback::{read_phys_addr, Error};

#[cfg(target_os = "linux")]
#[test]
fn missing_node_is_an_open_error_with_enoent() {
    let err = read_phys_addr("/dev/cec-does-not-exist").unwrap_err();
    match &err {
        Error::Io { context, source } => {
            assert_eq!(*context, "open");
            assert_eq!(source.kind(), std::io::ErrorKind::NotFound);
            assert_eq!(source.raw_os_error(), Some(2)); // ENOENT
        }
        other => panic!("want Error::Io, got {other:?}"),
    }
    assert!(err.to_string().starts_with("cec: open: "), "{err}");
}

#[cfg(target_os = "linux")]
#[test]
fn non_cec_node_is_a_wrapped_ioctl_error() {
    let err = read_phys_addr("/dev/null").unwrap_err();
    match &err {
        Error::Io { context, source } => {
            assert_eq!(*context, "read physical address");
            assert_eq!(source.raw_os_error(), Some(25)); // ENOTTY
        }
        other => panic!("want Error::Io, got {other:?}"),
    }
    assert!(
        err.to_string().starts_with("cec: read physical address: "),
        "{err}"
    );
}

#[cfg(not(target_os = "linux"))]
#[test]
fn unsupported_off_linux() {
    assert!(matches!(
        read_phys_addr("/dev/cec0"),
        Err(Error::Unsupported)
    ));
    // Takes any path type, like Adapter::open.
    assert!(matches!(
        read_phys_addr(std::path::PathBuf::from("/dev/cec0")),
        Err(Error::Unsupported)
    ));
}
